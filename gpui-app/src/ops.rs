use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use image::{imageops, RgbaImage};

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

pub fn load_preview_source_rgba(path: &Path, max_dim: u32) -> Option<RgbaImage> {
    let dyn_img = image::open(path).ok()?;
    let w = dyn_img.width();
    let h = dyn_img.height();
    let resized = if w > max_dim || h > max_dim {
        dyn_img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        dyn_img
    };
    Some(resized.to_rgba8())
}

pub fn render_preview_from_cache(src: &RgbaImage, adj: &ImageAdjustments) -> Result<PathBuf, String> {
    let out = adj.apply_to_rgba(src.clone());
    // Un solo archivo fijo reutilizado (sin llenar %TEMP% ni re-decodificar desde disco)
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = temp_dir();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("live_prev_") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let out_path = dir.join(format!("live_prev_{stamp}.png"));
    out.save(&out_path)
        .map_err(|e| format!("Error vista previa: {e}"))?;
    Ok(out_path)
}

pub fn build_transformed_preview(path: &Path, adj: &ImageAdjustments) -> Result<PathBuf, String> {
    if adj.is_identity() {
        return Ok(path.to_path_buf());
    }
    let dyn_img = image::open(path).map_err(|e| format!("No se pudo abrir: {e}"))?;
    let out = adj.apply_to_rgba(dyn_img.to_rgba8());
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let out_path = temp_dir().join(format!("preview_{stamp}.png"));
    out.save(&out_path)
        .map_err(|e| format!("Error generando vista previa: {e}"))?;
    Ok(out_path)
}

pub fn copy_image_to_clipboard_ex(
    path: &Path,
    adj: &ImageAdjustments,
    strokes: Option<&[DrawStroke]>,
    crop: Option<(f32, f32, f32, f32)>,
) -> Result<(), String> {
    let dyn_img = image::open(path).map_err(|e| format!("Error abriendo imagen: {e}"))?;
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
    let dyn_img = image::open(path).map_err(|e| format!("Error abriendo imagen: {e}"))?;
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
    let dyn_img = image::open(path).ok()?;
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
