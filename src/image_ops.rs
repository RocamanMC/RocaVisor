use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{Color32, ColorImage};
use image::{DynamicImage, RgbaImage};

use crate::natural_sort::natural_cmp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

pub fn sort_files(files: &mut [PathBuf], mode: SortMode, asc: bool) {
    match mode {
        SortMode::Name => {
            files.sort_by(|a, b| {
                let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let ord = natural_cmp(na, nb);
                if asc { ord } else { ord.reverse() }
            });
        }
        SortMode::Date => {
            let mut keyed: Vec<(PathBuf, SystemTime)> = files
                .iter()
                .map(|p| {
                    let t = fs::metadata(p)
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    (p.clone(), t)
                })
                .collect();
            keyed.sort_by(|a, b| {
                let ord = a.1.cmp(&b.1);
                if asc { ord } else { ord.reverse() }
            });
            for (dst, (src, _)) in files.iter_mut().zip(keyed.into_iter()) {
                *dst = src;
            }
        }
        SortMode::Size => {
            let mut keyed: Vec<(PathBuf, u64)> = files
                .iter()
                .map(|p| {
                    let sz = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                    (p.clone(), sz)
                })
                .collect();
            keyed.sort_by(|a, b| {
                let ord = a.1.cmp(&b.1);
                if asc { ord } else { ord.reverse() }
            });
            for (dst, (src, _)) in files.iter_mut().zip(keyed.into_iter()) {
                *dst = src;
            }
        }
    }
}

pub fn transfer_file_to_dir(src: &Path, dst_dir: &Path, is_move: bool) -> Result<PathBuf, String> {
    let fname = src
        .file_name()
        .ok_or("No se pudo obtener el nombre del archivo")?;
    let mut target = dst_dir.join(fname);

    // Si ya existe en destino, evitar sobrescribir silenciosamente
    if target.exists() && target != src {
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "imagen".to_string());
        let ext = src
            .extension()
            .map(|s| format!(".{}", s.to_string_lossy()))
            .unwrap_or_default();
        let mut n = 1usize;
        loop {
            let cand = dst_dir.join(format!("{stem}_{n}{ext}"));
            if !cand.exists() {
                target = cand;
                break;
            }
            n += 1;
        }
    }

    if is_move {
        if fs::rename(src, &target).is_err() {
            // Fallback entre discos distintos: copiar y borrar origen
            fs::copy(src, &target).map_err(|e| format!("No se pudo copiar al destino: {e}"))?;
            fs::remove_file(src).map_err(|e| format!("Se copió pero no se pudo quitar el origen: {e}"))?;
        }
    } else {
        fs::copy(src, &target).map_err(|e| format!("No se pudo copiar: {e}"))?;
    }

    Ok(target)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageAdjustments {
    pub brightness: f32, // -100..=100
    pub contrast: f32,   // -100..=100
    pub saturation: f32, // -100..=100
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Default for ImageAdjustments {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            flip_h: false,
            flip_v: false,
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
    }

    #[inline]
    fn adjust_rgb(r: u8, g: u8, b: u8, bright: f32, contrast_factor: f32, sat_factor: f32) -> (u8, u8, u8) {
        let mut rf = r as f32 + bright;
        let mut gf = g as f32 + bright;
        let mut bf = b as f32 + bright;

        rf = (rf - 128.0) * contrast_factor + 128.0;
        gf = (gf - 128.0) * contrast_factor + 128.0;
        bf = (bf - 128.0) * contrast_factor + 128.0;

        let luma = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
        rf = luma + (rf - luma) * sat_factor;
        gf = luma + (gf - luma) * sat_factor;
        bf = luma + (bf - luma) * sat_factor;

        (
            rf.clamp(0.0, 255.0) as u8,
            gf.clamp(0.0, 255.0) as u8,
            bf.clamp(0.0, 255.0) as u8,
        )
    }

    pub fn apply_to_rgba(&self, mut img: RgbaImage) -> RgbaImage {
        if self.flip_h {
            img = DynamicImage::ImageRgba8(img).fliph().into_rgba8();
        }
        if self.flip_v {
            img = DynamicImage::ImageRgba8(img).flipv().into_rgba8();
        }
        if self.brightness.abs() >= 0.01 || self.contrast.abs() >= 0.01 || self.saturation.abs() >= 0.01 {
            let bright = self.brightness * 1.4;
            let c = (self.contrast / 100.0).clamp(-0.99, 1.0);
            let contrast_factor = ((1.0 + c) / (1.0 - c * 0.85)).clamp(0.1, 4.0);
            let sat_factor = (1.0 + self.saturation / 100.0).max(0.0);
            for px in img.pixels_mut() {
                let (r, g, b) = Self::adjust_rgb(px[0], px[1], px[2], bright, contrast_factor, sat_factor);
                px[0] = r;
                px[1] = g;
                px[2] = b;
            }
        }
        img
    }

    pub fn apply_to_color_image(&self, src: &ColorImage) -> ColorImage {
        let w = src.width();
        let h = src.height();
        let bright = self.brightness * 1.4;
        let c = (self.contrast / 100.0).clamp(-0.99, 1.0);
        let contrast_factor = ((1.0 + c) / (1.0 - c * 0.85)).clamp(0.1, 4.0);
        let sat_factor = (1.0 + self.saturation / 100.0).max(0.0);

        let mut pixels = vec![Color32::TRANSPARENT; w * h];
        for y in 0..h {
            let sy = if self.flip_v { h - 1 - y } else { y };
            for x in 0..w {
                let sx = if self.flip_h { w - 1 - x } else { x };
                let p = src.pixels[sy * w + sx];
                let (r, g, b) = Self::adjust_rgb(p.r(), p.g(), p.b(), bright, contrast_factor, sat_factor);
                pixels[y * w + x] = Color32::from_rgba_unmultiplied(r, g, b, p.a());
            }
        }
        ColorImage {
            size: [w, h],
            pixels,
        }
    }
}
