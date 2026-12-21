use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use serde::Deserialize;

const EMBEDDED_VISUAL_SCRIPT: &str = include_str!("../scripts/visual_search.py");

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Deserialize)]
struct SearchHit {
    path: String,
}

pub enum AiEvent {
    IndexProgress(usize, usize),
    IndexDone(String),
    SearchDone(HashSet<String>),
    Error(String),
}

fn app_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(base.join("RocaVisor"))
}

fn ensure_visual_script() -> Result<PathBuf, String> {
    let dir = app_data_dir().ok_or_else(|| "No se encontró APPDATA".to_string())?;
    fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear carpeta de datos: {e}"))?;
    let script_path = dir.join("visual_search.py");
    fs::write(&script_path, EMBEDDED_VISUAL_SCRIPT)
        .map_err(|e| format!("No se pudo preparar visual_search.py: {e}"))?;
    Ok(script_path)
}

fn make_python_cmd(script: &Path) -> Command {
    let mut cmd = Command::new("python");
    cmd.arg(script).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Indexa visualmente una carpeta con CLIP ONNX en un proceso Python aparte.
/// Al terminar el proceso se cierra y devuelve toda la RAM a Windows.
pub fn spawn_visual_index(folder: PathBuf) -> Receiver<AiEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let script = match ensure_visual_script() {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(AiEvent::Error(e));
                return;
            }
        };
        let mut cmd = make_python_cmd(&script);
        cmd.args(["index", "--folder", &folder.to_string_lossy()]);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(AiEvent::Error(format!(
                    "No se pudo lanzar Python para IA visual: {e}"
                )));
                return;
            }
        };

        let mut last_done = String::new();
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("PROGRESS ") {
                    if let Some((a, b)) = rest.split_once('/') {
                        if let (Ok(d), Ok(tot)) = (a.parse::<usize>(), b.parse::<usize>()) {
                            let _ = tx.send(AiEvent::IndexProgress(d, tot));
                        }
                    }
                } else if t.starts_with("DONE ") {
                    last_done = t.to_string();
                }
            }
        }

        match child.wait() {
            Ok(st) if st.success() => {
                let summary = if last_done.is_empty() {
                    "Indexado visual IA completado".to_string()
                } else {
                    last_done.replace("DONE ", "IA listo · ")
                };
                let _ = tx.send(AiEvent::IndexDone(summary));
            }
            Ok(st) => {
                let _ = tx.send(AiEvent::Error(format!("IA visual salió con código {st}")));
            }
            Err(e) => {
                let _ = tx.send(AiEvent::Error(format!("Error esperando IA visual: {e}")));
            }
        }
    });
    rx
}

/// Busca fotos por significado visual usando el índice CLIP existente.
pub fn spawn_visual_search(query: String) -> Receiver<AiEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let script = match ensure_visual_script() {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(AiEvent::Error(e));
                return;
            }
        };
        let mut cmd = make_python_cmd(&script);
        cmd.args(["search", "--query", &query]);

        let output = match cmd.output() {
            Ok(o) => o,
            Err(e) => {
                let _ = tx.send(AiEvent::Error(format!("No se pudo buscar con IA: {e}")));
                return;
            }
        };

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            let msg = err.lines().last().unwrap_or("Error en búsqueda IA");
            let _ = tx.send(AiEvent::Error(msg.to_string()));
            return;
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        let json_line = raw.trim().lines().last().unwrap_or("[]");
        match serde_json::from_str::<Vec<SearchHit>>(json_line) {
            Ok(hits) => {
                let set = hits.into_iter().map(|h| h.path.to_lowercase()).collect();
                let _ = tx.send(AiEvent::SearchDone(set));
            }
            Err(e) => {
                let _ = tx.send(AiEvent::Error(format!("Respuesta IA no válida: {e}")));
            }
        }
    });
    rx
}
