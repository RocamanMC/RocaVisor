use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::loader::decode_thumbnail;

const THUMB_MAX_DIM: u32 = 160;
const MAX_THUMB_CACHE: usize = 360;

enum ThumbState {
    Ready(ColorImage),
    Failed,
}

struct Shared {
    queue: VecDeque<PathBuf>,
    queued: HashSet<PathBuf>,
    in_flight: HashSet<PathBuf>,
    decoded: HashMap<PathBuf, ThumbState>,
    shutdown: bool,
}

/// Cargador ligero de miniaturas en segundo plano para la tira inferior y la vista de cuadrícula.
pub struct ThumbnailManager {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    textures: HashMap<PathBuf, TextureHandle>,
    failed: HashSet<PathBuf>,
    order: VecDeque<PathBuf>,
    ctx: egui::Context,
    workers: Vec<thread::JoinHandle<()>>,
}

impl ThumbnailManager {
    pub fn new(ctx: egui::Context) -> Self {
        let shared = Arc::new((
            Mutex::new(Shared {
                queue: VecDeque::new(),
                queued: HashSet::new(),
                in_flight: HashSet::new(),
                decoded: HashMap::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));

        let mut workers = Vec::with_capacity(2);
        for id in 0..2 {
            let shared_c = Arc::clone(&shared);
            let ctx_c = ctx.clone();
            let handle = thread::Builder::new()
                .name(format!("rocavisor-thumb-{id}"))
                .spawn(move || thumb_worker(shared_c, ctx_c))
                .expect("No se pudo iniciar worker de miniaturas");
            workers.push(handle);
        }

        Self {
            shared,
            textures: HashMap::new(),
            failed: HashSet::new(),
            order: VecDeque::new(),
            ctx,
            workers,
        }
    }

    pub fn clear(&mut self) {
        self.textures.clear();
        self.failed.clear();
        self.order.clear();
        let (lock, _) = &*self.shared;
        let mut s = lock.lock().unwrap();
        s.queue.clear();
        s.queued.clear();
        s.decoded.clear();
    }

    pub fn remove_path(&mut self, path: &Path) {
        self.textures.remove(path);
        self.failed.remove(path);
        let (lock, _) = &*self.shared;
        let mut s = lock.lock().unwrap();
        s.decoded.remove(path);
        s.queued.remove(path);
    }

    /// Transfiere a GPU las miniaturas recién decodificadas (llamar 1 vez por frame).
    pub fn poll_ready(&mut self) {
        let ready: Vec<(PathBuf, ThumbState)> = {
            let (lock, _) = &*self.shared;
            let mut s = lock.lock().unwrap();
            s.decoded.drain().collect()
        };

        for (path, state) in ready {
            match state {
                ThumbState::Ready(ci) => {
                    let key = format!("thumb_{}", path.to_string_lossy());
                    let tex = self.ctx.load_texture(key, ci, TextureOptions::LINEAR);
                    self.textures.insert(path.clone(), tex);
                    self.order.push_back(path);
                    while self.order.len() > MAX_THUMB_CACHE {
                        if let Some(old) = self.order.pop_front() {
                            self.textures.remove(&old);
                        }
                    }
                }
                ThumbState::Failed => {
                    self.failed.insert(path);
                }
            }
        }
    }

    /// Devuelve la textura y su tamaño original en píxeles si ya está lista,
    /// o encola su decodificación sin bloquear.
    pub fn get_or_request(&mut self, path: &Path) -> Option<(egui::TextureId, egui::Vec2)> {
        if let Some(tex) = self.textures.get(path) {
            return Some((tex.id(), tex.size_vec2()));
        }
        if self.failed.contains(path) {
            return None;
        }

        let (lock, cvar) = &*self.shared;
        let mut s = lock.lock().unwrap();
        if !s.queued.contains(path) && !s.in_flight.contains(path) && !s.decoded.contains_key(path) {
            let pb = path.to_path_buf();
            s.queue.push_back(pb.clone());
            s.queued.insert(pb);
            // Evitar que la cola crezca descontroladamente al hacer scroll rápido
            while s.queue.len() > 160 {
                if let Some(old) = s.queue.pop_front() {
                    s.queued.remove(&old);
                }
            }
            cvar.notify_one();
        }
        None
    }

    pub fn is_failed(&self, path: &Path) -> bool {
        self.failed.contains(path)
    }
}

impl Drop for ThumbnailManager {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut s = lock.lock().unwrap();
            s.shutdown = true;
            s.queue.clear();
        }
        cvar.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

fn thumb_worker(shared: Arc<(Mutex<Shared>, Condvar)>, ctx: egui::Context) {
    loop {
        let path = {
            let (lock, cvar) = &*shared;
            let mut s = lock.lock().unwrap();
            loop {
                if s.shutdown {
                    return;
                }
                if let Some(p) = s.queue.pop_back() {
                    s.queued.remove(&p);
                    if s.in_flight.contains(&p) {
                        continue;
                    }
                    s.in_flight.insert(p.clone());
                    break p;
                }
                s = cvar.wait(s).unwrap();
            }
        };

        let result = decode_thumbnail(&path, THUMB_MAX_DIM);

        let notify = {
            let (lock, _) = &*shared;
            let mut s = lock.lock().unwrap();
            s.in_flight.remove(&path);
            if s.shutdown {
                false
            } else {
                match result {
                    Ok(ci) => s.decoded.insert(path, ThumbState::Ready(ci)),
                    Err(_) => s.decoded.insert(path, ThumbState::Failed),
                };
                true
            }
        };

        if notify {
            ctx.request_repaint();
        }
    }
}
