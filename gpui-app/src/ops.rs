use std::borrow::Cow;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::RenderImage;
use image::codecs::gif::GifDecoder;
use image::{imageops, AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageReader, RgbaImage};

use crate::draw::{crop_rgba, rasterize_strokes_onto_rgba, DrawStroke};
use crate::natural_sort::natural_cmp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    Name,
    Date,
    Size,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Nombre",
            Self::Date => "Fecha",
            Self::Size => "Tamaño",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ImageAdjustments {
    pub brightness: f32, // -100..=100
    pub contrast: f32,   // -100..=100
    pub saturation: f32, // -100..=100
    pub flip_h: bool,
    pub flip_v: bool,
    pub rotation: u8, // 0..=3 (×90° clockwise)
}

impl Default for ImageAdjustments {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            flip_h: false,
            flip_v: false,
            rotation: 0,
        }
    }
}

impl ImageAdjustments {
    pub fn is_identity(&self) -> bool {
        self.brightness.abs() < 0.01
            && self.contrast.abs() < 0.01
            && self.saturation.abs() < 0.01
            && !self.flip_h
            && !self.flip_v
            && (self.rotation % 4) == 0
    }

    pub fn apply_to_rgba(&self, mut img: RgbaImage) -> RgbaImage {
        if self.flip_h {
            img = imageops::flip_horizontal(&img);
        }
        if self.flip_v {
            img = imageops::flip_vertical(&img);
        }
        img = match self.rotation % 4 {
            1 => imageops::rotate90(&img),
            2 => imageops::rotate180(&img),
            3 => imageops::rotate270(&img),
            _ => img,
        };
        if self.brightness.abs() < 0.01
            && self.contrast.abs() < 0.01
            && self.saturation.abs() < 0.01
        {
            return img;
        }
        let b = (self.brightness / 100.0) * 128.0;
        let c = ((self.contrast + 100.0) / 100.0).powi(2);
        let s = (self.saturation + 100.0) / 100.0;
        for px in img.pixels_mut() {
            let mut r = px[0] as f32;
            let mut g = px[1] as f32;
            let mut bl = px[2] as f32;
            r = ((r - 128.0) * c + 128.0) + b;
            g = ((g - 128.0) * c + 128.0) + b;
            bl = ((bl - 128.0) * c + 128.0) + b;
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * bl;
            px[0] = (lum + (r - lum) * s).clamp(0.0, 255.0) as u8;
            px[1] = (lum + (g - lum) * s).clamp(0.0, 255.0) as u8;
            px[2] = (lum + (bl - lum) * s).clamp(0.0, 255.0) as u8;
        }
        img
    }
}

pub fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("RocaVisor_GPUI");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Convierte un `RgbaImage` a `Arc<gpui::RenderImage>` (BGRA) directo en RAM/GPU.
/// Cero archivos temporales en disco, cero parpadeo.
pub fn rgba_to_render_image(mut rgba: RgbaImage) -> Arc<RenderImage> {
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(rgba)]))
}

/// Decodifica cualquier formato soportado (SVG vía `resvg`, HEIC/HEIF/AVIF vía Windows WIC,
/// y PNG/JPG/WEBP/GIF/BMP/ICO/TIFF/TGA/QOI respetando orientación EXIF).
pub fn decode_any_image(path: &Path) -> Result<DynamicImage, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "svg" {
        return decode_svg(path, 2048);
    }

    if matches!(ext.as_str(), "heic" | "heif" | "avif") {
        let (w, h, rgba) = crate::wic::decode_with_wic(path)?;
        let buf = RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("WIC inválido")?;
        return Ok(DynamicImage::ImageRgba8(buf));
    }

    let reader = ImageReader::open(path)
        .map_err(|e| format!("No se pudo abrir: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Formato desconocido: {e}"))?;

    if let Ok(mut decoder) = reader.into_decoder() {
        let orientation = decoder.orientation().ok();
        if let Ok(mut dyn_img) = DynamicImage::from_decoder(decoder) {
            if let Some(o) = orientation {
                dyn_img.apply_orientation(o);
            }
            return Ok(dyn_img);
        }
    }

    if let Ok((w, h, rgba)) = crate::wic::decode_with_wic(path) {
        if let Some(buf) = RgbaImage::from_raw(w as u32, h as u32, rgba) {
            return Ok(DynamicImage::ImageRgba8(buf));
        }
    }
    Err("No se pudo decodificar la imagen".to_string())
}

fn decode_svg(path: &Path, max_dim: u32) -> Result<DynamicImage, String> {
    let data = fs::read(path).map_err(|e| format!("Error leyendo SVG: {e}"))?;
    let opts = resvg::usvg::Options::default();
    let tree =
        resvg::usvg::Tree::from_data(&data, &opts).map_err(|e| format!("SVG inválido: {e}"))?;
    let size = tree.size();
    let w = size.width().max(1.0);
    let h = size.height().max(1.0);
    let scale = (max_dim as f32 / w.max(h)).clamp(0.05, 4.0);
    let out_w = (w * scale).round().max(1.0) as u32;
    let out_h = (h * scale).round().max(1.0) as u32;
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(out_w, out_h).ok_or("No se pudo renderizar SVG")?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut out = pixmap.take();
    for px in out.chunks_exact_mut(4) {
        let a = px[3] as u16;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u16 * 255) / a).min(255) as u8;
            px[1] = ((px[1] as u16 * 255) / a).min(255) as u8;
            px[2] = ((px[2] as u16 * 255) / a).min(255) as u8;
        }
    }
    let buf = RgbaImage::from_raw(out_w, out_h, out).ok_or("Buffer SVG inválido")?;
    Ok(DynamicImage::ImageRgba8(buf))
}

/// Si el archivo es un GIF animado (>1 fotograma), devuelve todos los fotogramas con sus delays.
pub fn load_gif_frames(path: &Path) -> Option<Vec<(Arc<RenderImage>, Duration)>> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if ext != "gif" {
        return None;
    }
    let file = File::open(path).ok()?;
    let decoder = GifDecoder::new(BufReader::new(file)).ok()?;
    let mut out = Vec::new();
    for frame_res in decoder.into_frames().take(300) {
        let Ok(frame) = frame_res else { break };
        let (numer, denom) = frame.delay().numer_denom_ms();
        let ms = if denom == 0 { 100 } else { (numer / denom).max(16) };
        let rgba = frame.into_buffer();
        out.push((rgba_to_render_image(rgba), Duration::from_millis(ms as u64)));
    }
    if out.len() > 1 { Some(out) } else { None }
}

pub fn load_preview_source_rgba(path: &Path, max_dim: u32) -> Option<RgbaImage> {
    let dyn_img = decode_any_image(path).ok()?;
    let w = dyn_img.width();
    let h = dyn_img.height();
    let resized = if w > max_dim || h > max_dim {
        dyn_img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        dyn_img
    };
    Some(resized.to_rgba8())
}

pub fn load_render_image(path: &Path, max_dim: u32) -> Option<Arc<RenderImage>> {
    load_preview_source_rgba(path, max_dim).map(rgba_to_render_image)
}

pub fn copy_image_to_clipboard_ex(
    path: &Path,
    adj: &ImageAdjustments,
    strokes: Option<&[DrawStroke]>,
    crop: Option<(f32, f32, f32, f32)>,
) -> Result<(), String> {
    let dyn_img = decode_any_image(path)?;
    let mut rgba = adj.apply_to_rgba(dyn_img.to_rgba8());
    if let Some(st) = strokes {
        if !st.is_empty() {
            rasterize_strokes_onto_rgba(&mut rgba, st);
        }
    }
    if let Some(cr) = crop {
        rgba = crop_rgba(&rgba, cr);
    }
    let data = arboard::ImageData {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        bytes: Cow::Owned(rgba.into_raw()),
    };
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Portapapeles: {e}"))?;
    cb.set_image(data).map_err(|e| format!("No se pudo copiar: {e}"))
}

pub fn save_image_as_ex(
    path: &Path,
    adj: &ImageAdjustments,
    strokes: Option<&[DrawStroke]>,
    crop: Option<(f32, f32, f32, f32)>,
) -> Result<Option<PathBuf>, String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imagen");
    let Some(dst) = rfd::FileDialog::new()
        .set_file_name(format!("{stem}_editada.png"))
        .add_filter("PNG", &["png"])
        .add_filter("JPEG", &["jpg", "jpeg"])
        .add_filter("WebP", &["webp"])
        .save_file()
    else {
        return Ok(None);
    };
    let dyn_img = decode_any_image(path)?;
    let mut rgba = adj.apply_to_rgba(dyn_img.to_rgba8());
    if let Some(st) = strokes {
        if !st.is_empty() {
            rasterize_strokes_onto_rgba(&mut rgba, st);
        }
    }
    if let Some(cr) = crop {
        rgba = crop_rgba(&rgba, cr);
    }
    rgba.save(&dst)
        .map_err(|e| format!("Error al guardar: {e}"))?;
    Ok(Some(dst))
}

pub fn sample_cached_pixel(rgba: &RgbaImage, u: f32, v: f32) -> (u8, u8, u8) {
    let x = ((u.clamp(0.0, 1.0) * (rgba.width() as f32 - 1.0)).round() as u32)
        .min(rgba.width().saturating_sub(1));
    let y = ((v.clamp(0.0, 1.0) * (rgba.height() as f32 - 1.0)).round() as u32)
        .min(rgba.height().saturating_sub(1));
    let p = rgba.get_pixel(x, y);
    (p[0], p[1], p[2])
}

pub fn load_adjusted_rgba(path: &Path, adj: &ImageAdjustments) -> Option<RgbaImage> {
    let dyn_img = decode_any_image(path).ok()?;
    Some(adj.apply_to_rgba(dyn_img.to_rgba8()))
}

pub fn paste_image_from_clipboard() -> Result<PathBuf, String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Portapapeles: {e}"))?;
    let img = cb
        .get_image()
        .map_err(|_| "No hay ninguna imagen en el portapapeles".to_string())?;
    let rgba = RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
        .ok_or_else(|| "Formato de imagen no válido".to_string())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = temp_dir().join(format!("portapapeles_{stamp}.png"));
    rgba.save(&path)
        .map_err(|e| format!("Error guardando captura: {e}"))?;
    Ok(path)
}

pub fn reveal_in_explorer(path: &Path) {
    #[cfg(windows)]
    {
        let _ = Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
}

pub fn transfer_file_to_dir(src: &Path, dst_dir: &Path, move_file: bool) -> Result<PathBuf, String> {
    let name = src
        .file_name()
        .ok_or_else(|| "Nombre de archivo no válido".to_string())?;
    let dst = dst_dir.join(name);
    if dst == src {
        return Err("La carpeta de destino es la misma".to_string());
    }
    if dst.exists() {
        return Err("Ya existe un archivo con ese nombre en el destino".to_string());
    }
    if move_file {
        if fs::rename(src, &dst).is_err() {
            fs::copy(src, &dst).map_err(|e| format!("Error copiando: {e}"))?;
            fs::remove_file(src).map_err(|e| format!("Error moviendo: {e}"))?;
        }
    } else {
        fs::copy(src, &dst).map_err(|e| format!("Error copiando: {e}"))?;
    }
    Ok(dst)
}

pub fn sort_files(files: &mut [PathBuf], mode: SortMode, asc: bool) {
    files.sort_by(|a, b| {
        let ord = match mode {
            SortMode::Name => {
                let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
                natural_cmp(na, nb)
            }
            SortMode::Date => {
                let da = fs::metadata(a).and_then(|m| m.modified()).ok();
                let db = fs::metadata(b).and_then(|m| m.modified()).ok();
                da.cmp(&db)
            }
            SortMode::Size => {
                let sa = fs::metadata(a).map(|m| m.len()).unwrap_or(0);
                let sb = fs::metadata(b).map(|m| m.len()).unwrap_or(0);
                sa.cmp(&sb)
            }
        };
        if asc { ord } else { ord.reverse() }
    });
}
