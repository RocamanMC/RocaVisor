use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use crate::natural_sort::natural_cmp;

pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "tif", "tiff", "tga", "qoi", "svg", "heic",
    "heif", "avif",
];

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

pub struct ScanResult {
    pub folder: PathBuf,
    pub files: Vec<PathBuf>,
    pub initial_index: usize,
    pub scan_id: u64,
}

/// Escanea una carpeta en segundo plano para nunca bloquear la interfaz,
/// aunque contenga miles de imágenes.
pub fn spawn_folder_scan(
    folder: PathBuf,
    target_file: Option<PathBuf>,
    scan_id: u64,
) -> Receiver<ScanResult> {
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        let mut entries: Vec<(String, PathBuf)> = Vec::new();

        if let Ok(read_dir) = fs::read_dir(&folder) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if is_supported_image(&path)
                    && entry.file_type().map(|t| t.is_file()).unwrap_or(false)
                {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    entries.push((name, path));
                }
            }
        }

        entries.sort_by(|a, b| natural_cmp(&a.0, &b.0));

        let files: Vec<PathBuf> = entries.into_iter().map(|(_, p)| p).collect();

        let initial_index = if let Some(ref target) = target_file {
            let target_norm = normalize_for_cmp(target);
            files
                .iter()
                .position(|p| normalize_for_cmp(p) == target_norm)
                .unwrap_or(0)
        } else {
            0
        };

        let _ = tx.send(ScanResult {
            folder,
            files,
            initial_index,
            scan_id,
        });
    });

    rx
}

fn normalize_for_cmp(path: &Path) -> String {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    canonical.to_string_lossy().to_lowercase()
}
