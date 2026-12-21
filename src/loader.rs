use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use egui::ColorImage;
use image::codecs::gif::GifDecoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageReader, RgbaImage};

use crate::wic;

/// Número de imágenes adyacentes que se precargan a cada lado de la actual.
pub const PRELOAD_RADIUS: usize = 4;
/// Límite aproximado de memoria RAM para la caché de imágenes decodificadas (512 MB).
const MAX_CACHE_BYTES: usize = 512 * 1024 * 1024;
/// Límite de fotogramas para animaciones GIF gigantes.
const MAX_GIF_FRAMES: usize = 300;
/// Dimensión máxima al rasterizar SVG.
const SVG_MAX_DIM: u32 = 2048;

#[derive(Clone)]
pub struct AnimFrame {
    pub image: ColorImage,
    pub delay: Duration,
}

#[derive(Clone)]
pub enum ImageData {
    Static(ColorImage),
    Animated(Vec<AnimFrame>),
}

#[derive(Clone)]
pub struct LoadedImage {
    pub path: PathBuf,
    pub width: usize,
    pub height: usize,
    pub file_size: u64,
    pub format_label: String,
    pub data: ImageData,
    pub approx_bytes: usize,
}

#[derive(Clone)]
pub enum CacheEntry {
    Ready(Arc<LoadedImage>),
    Error(String),
}

struct SharedState {
    generation: u64,
    current_index: usize,
    files: Vec<PathBuf>,
    cache: HashMap<PathBuf, CacheEntry>,
    in_flight: HashSet<PathBuf>,
    priority_queue: Vec<(PathBuf, u64)>,
    shutdown: bool,
}

/// Motor de carga y precarga en paralelo con ventana deslizante y descarte de tareas obsoletas.
pub struct ImageLoader {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    ctx: egui::Context,
    workers: Vec<thread::JoinHandle<()>>,
}

impl ImageLoader {
    pub fn new(ctx: egui::Context) -> Self {
        let num_workers = thread::available_parallelism()
            .map(|n| n.get().clamp(2, 4))
            .unwrap_or(2);

        let shared = Arc::new((
            Mutex::new(SharedState {
                generation: 0,
                current_index: 0,
                files: Vec::new(),
                cache: HashMap::new(),
                in_flight: HashSet::new(),
                priority_queue: Vec::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));

        let mut workers = Vec::with_capacity(num_workers);
        for id in 0..num_workers {
            let shared_clone = Arc::clone(&shared);
            let ctx_clone = ctx.clone();
            let handle = thread::Builder::new()
                .name(format!("rocavisor-worker-{id}"))
                .spawn(move || worker_loop(shared_clone, ctx_clone))
                .expect("No se pudo iniciar el hilo de carga de imágenes");
            workers.push(handle);
        }

        Self {
            shared,
            ctx,
            workers,
        }
    }

    /// Reemplaza la lista completa de archivos (al abrir una nueva carpeta).
    pub fn set_files(&self, files: Vec<PathBuf>, initial_index: usize) {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock().unwrap();
            state.generation = state.generation.wrapping_add(1);
            state.files = files;
            state.current_index = initial_index;
            state.cache.clear();
            state.in_flight.clear();
            rebuild_queue(&mut state);
        }
        cvar.notify_all();
        self.ctx.request_repaint();
    }

    /// Actualiza la lista tras eliminar un archivo sin vaciar toda la caché en RAM.
    pub fn remove_path(&self, removed: &Path, new_index: usize) {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock().unwrap();
            state.generation = state.generation.wrapping_add(1);
            state.files.retain(|p| p != removed);
            state.cache.remove(removed);
            state.in_flight.remove(removed);
            state.current_index = new_index.min(state.files.len().saturating_sub(1));
            evict_outside_window(&mut state);
            rebuild_queue(&mut state);
        }
        cvar.notify_all();
        self.ctx.request_repaint();
    }

    /// Actualiza la posición actual y recalcula la ventana de precarga.
    /// Descarta automáticamente las solicitudes obsoletas si el usuario navega rápido.
    pub fn focus(&self, index: usize) {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock().unwrap();
            if state.files.is_empty() || index >= state.files.len() {
                return;
            }
            if state.current_index == index && !state.priority_queue.is_empty() {
                return;
            }
            state.generation = state.generation.wrapping_add(1);
            state.current_index = index;
            evict_outside_window(&mut state);
            rebuild_queue(&mut state);
        }
        cvar.notify_all();
    }

    /// Consulta si una imagen ya está decodificada en memoria (sin bloquear).
    pub fn get(&self, path: &Path) -> Option<CacheEntry> {
        let (lock, _) = &*self.shared;
        let state = lock.lock().unwrap();
        state.cache.get(path).cloned()
    }

    /// Devuelve cuántas imágenes hay actualmente en caché (para la barra de info).
    pub fn cache_count(&self) -> usize {
        let (lock, _) = &*self.shared;
        let state = lock.lock().unwrap();
        state.cache.len()
    }
}

impl Drop for ImageLoader {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock().unwrap();
            state.shutdown = true;
            state.priority_queue.clear();
        }
        cvar.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn desired_window_indices(current: usize, len: usize) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let mut order = Vec::with_capacity(1 + PRELOAD_RADIUS * 2);
    order.push(current);
    for offset in 1..=PRELOAD_RADIUS {
        if current + offset < len {
            order.push(current + offset);
        }
        if current >= offset {
            order.push(current - offset);
        }
    }
    order
}

fn rebuild_queue(state: &mut SharedState) {
    state.priority_queue.clear();
    let gen = state.generation;
    let indices = desired_window_indices(state.current_index, state.files.len());
    for idx in indices.into_iter().rev() {
        let path = &state.files[idx];
        if !state.cache.contains_key(path) && !state.in_flight.contains(path) {
            state.priority_queue.push((path.clone(), gen));
        }
    }
}

fn evict_outside_window(state: &mut SharedState) {
    let keep: HashSet<&Path> = desired_window_indices(state.current_index, state.files.len())
        .into_iter()
        .map(|i| state.files[i].as_path())
        .collect();

    state.cache.retain(|path, _| keep.contains(path.as_path()));

    let mut total_bytes: usize = state
        .cache
        .values()
        .map(|e| match e {
            CacheEntry::Ready(img) => img.approx_bytes,
            CacheEntry::Error(_) => 0,
        })
        .sum();

    if total_bytes <= MAX_CACHE_BYTES {
        return;
    }

    let indices_far_first: Vec<usize> =
        desired_window_indices(state.current_index, state.files.len())
            .into_iter()
            .rev()
            .collect();

    for idx in indices_far_first {
        if idx == state.current_index || total_bytes <= MAX_CACHE_BYTES {
            break;
        }
        let path = &state.files[idx];
        if let Some(removed) = state.cache.remove(path) {
            if let CacheEntry::Ready(img) = removed {
                total_bytes = total_bytes.saturating_sub(img.approx_bytes);
            }
        }
    }
}

fn worker_loop(shared: Arc<(Mutex<SharedState>, Condvar)>, ctx: egui::Context) {
    loop {
        let (path, job_gen) = {
            let (lock, cvar) = &*shared;
            let mut state = lock.lock().unwrap();
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(item) = state.priority_queue.pop() {
                    if state.cache.contains_key(&item.0) || state.in_flight.contains(&item.0) {
                        continue;
                    }
                    state.in_flight.insert(item.0.clone());
                    break item;
                }
                state = cvar.wait(state).unwrap();
            }
        };

        let result = decode_image(&path);

        let should_repaint = {
            let (lock, _) = &*shared;
            let mut state = lock.lock().unwrap();
            state.in_flight.remove(&path);

            let still_in_window = desired_window_indices(state.current_index, state.files.len())
                .into_iter()
                .any(|i| state.files[i] == path);

            let is_current = state
                .files
                .get(state.current_index)
                .map(|p| p == &path)
                .unwrap_or(false);

            if still_in_window && !state.shutdown {
                let entry = match result {
                    Ok(img) => CacheEntry::Ready(Arc::new(img)),
                    Err(err) => CacheEntry::Error(err),
                };
                state.cache.insert(path, entry);
                evict_outside_window(&mut state);
                is_current || job_gen == state.generation
            } else {
                false
            }
        };

        if should_repaint {
            ctx.request_repaint();
        }
    }
}

pub fn decode_thumbnail(path: &Path, max_dim: u32) -> Result<ColorImage, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let rgba: RgbaImage = if ext == "svg" {
        let (w, h, buf) = decode_svg(path, max_dim)?;
        RgbaImage::from_raw(w as u32, h as u32, buf).ok_or("SVG inválido")?
    } else if matches!(ext.as_str(), "heic" | "heif" | "avif") {
        let (w, h, buf) = wic::decode_with_wic(path)?;
        let img = RgbaImage::from_raw(w as u32, h as u32, buf).ok_or("WIC inválido")?;
        DynamicImage::ImageRgba8(img)
            .resize(max_dim, max_dim, FilterType::Triangle)
            .into_rgba8()
    } else {
        let reader = ImageReader::open(path)
            .map_err(|e| format!("{e}"))?
            .with_guessed_format()
            .map_err(|e| format!("{e}"))?;
        let mut decoder = reader.into_decoder().map_err(|e| format!("{e}"))?;
        let orientation = decoder.orientation().ok();
        let mut dyn_img = DynamicImage::from_decoder(decoder).map_err(|e| format!("{e}"))?;
        if let Some(o) = orientation {
            dyn_img.apply_orientation(o);
        }
        dyn_img
            .resize(max_dim, max_dim, FilterType::Triangle)
            .into_rgba8()
    };

    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

pub fn decode_image(path: &Path) -> Result<LoadedImage, String> {
    let file_size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let ext_label = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "IMG".to_string());

    // Ruta SVG en Rust puro (resvg)
    if ext_label == "SVG" {
        let (width, height, rgba) = decode_svg(path, SVG_MAX_DIM)?;
        let approx_bytes = width.saturating_mul(height).saturating_mul(4);
        let color_image = ColorImage::from_rgba_unmultiplied([width, height], &rgba);
        return Ok(LoadedImage {
            path: path.to_path_buf(),
            width,
            height,
            file_size,
            format_label: "SVG".to_string(),
            data: ImageData::Static(color_image),
            approx_bytes,
        });
    }

    // Ruta nativa Windows WIC para HEIC / HEIF / AVIF
    if matches!(ext_label.as_str(), "HEIC" | "HEIF" | "AVIF") {
        let (width, height, rgba) = wic::decode_with_wic(path)?;
        let approx_bytes = width.saturating_mul(height).saturating_mul(4);
        let color_image = ColorImage::from_rgba_unmultiplied([width, height], &rgba);
        return Ok(LoadedImage {
            path: path.to_path_buf(),
            width,
            height,
            file_size,
            format_label: ext_label,
            data: ImageData::Static(color_image),
            approx_bytes,
        });
    }

    // Ruta especial para GIFs animados
    if ext_label == "GIF" {
        if let Ok(loaded) = decode_gif(path, file_size) {
            return Ok(loaded);
        }
    }

    let reader = ImageReader::open(path)
        .map_err(|e| format!("No se pudo abrir el archivo: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("No se pudo detectar el formato: {e}"))?;

    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("Error al iniciar el decodificador: {e}"))?;

    let orientation = decoder.orientation().ok();
    let mut dynamic = match DynamicImage::from_decoder(decoder) {
        Ok(img) => img,
        Err(e) => {
            // Fallback WIC si el crate image no soporta una variante exótica
            if let Ok((width, height, rgba)) = wic::decode_with_wic(path) {
                let approx_bytes = width.saturating_mul(height).saturating_mul(4);
                let color_image = ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                return Ok(LoadedImage {
                    path: path.to_path_buf(),
                    width,
                    height,
                    file_size,
                    format_label: ext_label,
                    data: ImageData::Static(color_image),
                    approx_bytes,
                });
            }
            return Err(format!("No se pudo decodificar la imagen: {e}"));
        }
    };

    if let Some(orient) = orientation {
        dynamic.apply_orientation(orient);
    }

    let rgba = dynamic.into_rgba8();
    let width = rgba.width() as usize;
    let height = rgba.height() as usize;
    let approx_bytes = width.saturating_mul(height).saturating_mul(4);
    let color_image = ColorImage::from_rgba_unmultiplied([width, height], rgba.as_raw());

    Ok(LoadedImage {
        path: path.to_path_buf(),
        width,
        height,
        file_size,
        format_label: ext_label,
        data: ImageData::Static(color_image),
        approx_bytes,
    })
}

fn decode_svg(path: &Path, max_dim: u32) -> Result<(usize, usize, Vec<u8>), String> {
    let data = fs::read(path).map_err(|e| format!("No se pudo leer el SVG: {e}"))?;
    let opts = resvg::usvg::Options::default();
    let tree =
        resvg::usvg::Tree::from_data(&data, &opts).map_err(|e| format!("SVG inválido: {e}"))?;

    let size = tree.size();
    let w = size.width().max(1.0);
    let h = size.height().max(1.0);
    let max_side = w.max(h);
    let scale = (max_dim as f32 / max_side).min(4.0).max(0.05);

    let out_w = (w * scale).round().max(1.0) as u32;
    let out_h = (h * scale).round().max(1.0) as u32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(out_w, out_h)
        .ok_or("No se pudo crear el lienzo para renderizar el SVG")?;

    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny-skia usa RGBA premultiplicado -> des-premultiplicar para egui ColorImage
    let mut out = pixmap.take();
    for px in out.chunks_exact_mut(4) {
        let a = px[3] as u16;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u16 * 255) / a).min(255) as u8;
            px[1] = ((px[1] as u16 * 255) / a).min(255) as u8;
            px[2] = ((px[2] as u16 * 255) / a).min(255) as u8;
        }
    }

    Ok((out_w as usize, out_h as usize, out))
}

fn decode_gif(path: &Path, file_size: u64) -> Result<LoadedImage, String> {
    let file = File::open(path).map_err(|e| format!("No se pudo abrir GIF: {e}"))?;
    let decoder =
        GifDecoder::new(BufReader::new(file)).map_err(|e| format!("GIF inválido: {e}"))?;

    let mut frames = Vec::new();
    let mut width = 0usize;
    let mut height = 0usize;
    let mut approx_bytes = 0usize;

    for frame_res in decoder.into_frames().take(MAX_GIF_FRAMES) {
        let frame = frame_res.map_err(|e| format!("Error en fotograma GIF: {e}"))?;
        let (numer, denom) = frame.delay().numer_denom_ms();
        let ms = if denom == 0 {
            100
        } else {
            (numer / denom).max(16)
        };
        let buf = frame.into_buffer();
        width = buf.width() as usize;
        height = buf.height() as usize;
        approx_bytes = approx_bytes.saturating_add(width.saturating_mul(height).saturating_mul(4));
        let image = ColorImage::from_rgba_unmultiplied([width, height], buf.as_raw());
        frames.push(AnimFrame {
            image,
            delay: Duration::from_millis(ms as u64),
        });
    }

    if frames.is_empty() {
        return Err("GIF sin fotogramas".to_string());
    }

    if frames.len() == 1 {
        let first = frames.pop().unwrap();
        Ok(LoadedImage {
            path: path.to_path_buf(),
            width,
            height,
            file_size,
            format_label: "GIF".to_string(),
            data: ImageData::Static(first.image),
            approx_bytes,
        })
    } else {
        Ok(LoadedImage {
            path: path.to_path_buf(),
            width,
            height,
            file_size,
            format_label: format!("GIF ({} frames)", frames.len()),
            data: ImageData::Animated(frames),
            approx_bytes,
        })
    }
}
