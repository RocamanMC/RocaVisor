use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use serde::Deserialize;

const EMBEDDED_OCR_SCRIPT: &str = include_str!("../scripts/ocr_index.ps1");

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Deserialize)]
struct OcrEntryRaw {
    #[serde(default)]
    text: String,
}

#[derive(Debug, Default)]
pub struct OcrIndex {
    entries: HashMap<String, String>,
}

impl OcrIndex {
    pub fn load() -> Self {
        let Some(path) = ocr_index_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(map) = serde_json::from_str::<HashMap<String, OcrEntryRaw>>(&raw) else {
            return Self::default();
        };
        let entries = map
            .into_iter()
            .filter_map(|(k, v)| {
                let lower = v.text.trim().to_lowercase();
                if lower.is_empty() {
                    None
                } else {
                    Some((k.to_lowercase(), lower))
                }
            })
            .collect();
        Self { entries }
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn matches(&self, path: &Path, query_lower: &str) -> bool {
        let key = path.to_string_lossy().to_lowercase();
        self.entries
            .get(&key)
            .map(|txt| txt.contains(query_lower))
            .unwrap_or(false)
    }
}

pub enum OcrEvent {
    Progress(usize, usize),
    Done(String),
    Error(String),
}

fn app_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(base.join("RocaVisor"))
}

pub fn ocr_index_path() -> Option<PathBuf> {
    Some(app_data_dir()?.join("ocr_index.json"))
}

fn ensure_ocr_script() -> Result<PathBuf, String> {
    let dir = app_data_dir().ok_or_else(|| "No se encontró APPDATA".to_string())?;
    fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear carpeta de datos: {e}"))?;
    let script_path = dir.join("ocr_index.ps1");
    fs::write(&script_path, EMBEDDED_OCR_SCRIPT)
        .map_err(|e| format!("No se pudo preparar script OCR: {e}"))?;
    Ok(script_path)
}

/// Ejecuta el indexador OCR de Windows en un proceso aparte (sin ventana de consola)
/// para que `rocavisor.exe` no cargue nada en RAM y al terminar se libere todo.
pub fn spawn_ocr_index(folder: PathBuf) -> Receiver<OcrEvent> {
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        let script = match ensure_ocr_script() {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(OcrEvent::Error(e));
                return;
            }
        };
        let Some(out_path) = ocr_index_path() else {
            let _ = tx.send(OcrEvent::Error("Ruta de índice OCR no válida".to_string()));
            return;
        };

        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script.to_string_lossy(),
            "-Folder",
            &folder.to_string_lossy(),
            "-Output",
            &out_path.to_string_lossy(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(OcrEvent::Error(format!("No se pudo iniciar OCR: {e}")));
                return;
            }
        };

        let mut last_done = String::new();
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("PROGRESS ") {
                    if let Some((a, b)) = rest.split_once('/') {
                        if let (Ok(done), Ok(total)) = (a.parse::<usize>(), b.parse::<usize>()) {
                            let _ = tx.send(OcrEvent::Progress(done, total));
                        }
                    }
                } else if trimmed.starts_with("DONE ") {
                    last_done = trimmed.to_string();
                }
            }
        }

        match child.wait() {
            Ok(status) if status.success() => {
                let summary = if last_done.is_empty() {
                    "Indexado OCR completado".to_string()
                } else {
                    last_done.replace("DONE ", "OCR listo · ")
                };
                let _ = tx.send(OcrEvent::Done(summary));
            }
            Ok(status) => {
                let _ = tx.send(OcrEvent::Error(format!("OCR salió con código {status}")));
            }
            Err(e) => {
                let _ = tx.send(OcrEvent::Error(format!("Error esperando OCR: {e}")));
            }
        }
    });

    rx
}
