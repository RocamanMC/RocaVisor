use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use gpui::RenderImage;
use image::imageops::FilterType;

use crate::ops::{decode_any_image, rgba_to_render_image};

const MAX_THUMBS: usize = 300;
const THUMB_MAX_DIM: u32 = 220;
const MAX_FULL: usize = 7;
const FULL_MAX_DIM: u32 = 4096;

type WorkQueue = Arc<(Mutex<VecDeque<PathBuf>>, Condvar)>;

pub struct BgImageCache {
    thumbs: HashMap<PathBuf, Arc<RenderImage>>,
    thumb_order: VecDeque<PathBuf>,
    thumb_pending: HashSet<PathBuf>,
    thumb_failed: HashSet<PathBuf>,
    thumb_queue: WorkQueue,
    thumb_rx: Receiver<(PathBuf, Option<Arc<RenderImage>>)>,

    full: HashMap<PathBuf, (Arc<RenderImage>, (u32, u32))>,
    full_order: VecDeque<PathBuf>,
    full_pending: HashSet<PathBuf>,
    full_failed: HashSet<PathBuf>,
    full_queue: WorkQueue,
    full_rx: Receiver<(PathBuf, Option<(Arc<RenderImage>, (u32, u32))>)>,
}

fn load_thumb_render(path: &Path) -> Option<Arc<RenderImage>> {
    let img = decode_any_image(path).ok()?;
    let thumb = if img.width() > THUMB_MAX_DIM || img.height() > THUMB_MAX_DIM {
        img.resize(THUMB_MAX_DIM, THUMB_MAX_DIM, FilterType::Triangle)
    } else {
        img
    };
    Some(rgba_to_render_image(thumb.to_rgba8()))
}

fn load_full_render(path: &Path) -> Option<(Arc<RenderImage>, (u32, u32))> {
    let img = decode_any_image(path).ok()?;
    let orig_dims = (img.width(), img.height());
    let fitted = if img.width() > FULL_MAX_DIM || img.height() > FULL_MAX_DIM {
        img.resize(FULL_MAX_DIM, FULL_MAX_DIM, FilterType::Triangle)
    } else {
        img
    };
    Some((rgba_to_render_image(fitted.to_rgba8()), orig_dims))
}

impl BgImageCache {
    pub fn new() -> Self {
        let thumb_queue: WorkQueue = Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
        let (thumb_tx, thumb_rx) = mpsc::channel();
        for i in 0..2 {
            let q = Arc::clone(&thumb_queue);
            let tx = thumb_tx.clone();
            let _ = thread::Builder::new()
                .name(format!("rv-thumb-{i}"))
                .spawn(move || loop {
                    let path = {
                        let (lock, cvar) = &*q;
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while guard.is_empty() {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        guard.pop_front()
                    };
                    if let Some(p) = path {
                        let res = load_thumb_render(&p);
                        if tx.send((p, res)).is_err() {
                            break;
                        }
                    }
                });
        }

        let full_queue: WorkQueue = Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
        let (full_tx, full_rx) = mpsc::channel();
        {
            let q = Arc::clone(&full_queue);
            let tx = full_tx;
            let _ = thread::Builder::new()
                .name("rv-preload".to_string())
                .spawn(move || loop {
                    let path = {
                        let (lock, cvar) = &*q;
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while guard.is_empty() {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        guard.pop_front()
                    };
                    if let Some(p) = path {
                        let res = load_full_render(&p);
                        if tx.send((p, res)).is_err() {
                            break;
                        }
                    }
                });
        }

        Self {
            thumbs: HashMap::new(),
            thumb_order: VecDeque::new(),
            thumb_pending: HashSet::new(),
            thumb_failed: HashSet::new(),
            thumb_queue,
            thumb_rx,
            full: HashMap::new(),
            full_order: VecDeque::new(),
            full_pending: HashSet::new(),
            full_failed: HashSet::new(),
            full_queue,
            full_rx,
        }
    }

    pub fn get_thumb(&self, path: &Path) -> Option<Arc<RenderImage>> {
        self.thumbs.get(path).cloned()
    }

    pub fn get_full(&self, path: &Path) -> Option<(Arc<RenderImage>, (u32, u32))> {
        self.full.get(path).cloned()
    }

    pub fn has_pending(&self) -> bool {
        !self.thumb_pending.is_empty() || !self.full_pending.is_empty()
    }

    pub fn request_thumbs(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        let mut pushed = false;
        let (lock, cvar) = &*self.thumb_queue;
        if let Ok(mut q) = lock.lock() {
            for pb in paths {
                if !self.thumbs.contains_key(&pb)
                    && !self.thumb_pending.contains(&pb)
                    && !self.thumb_failed.contains(&pb)
                {
                    self.thumb_pending.insert(pb.clone());
                    q.push_back(pb);
                    pushed = true;
                }
            }
            if pushed {
                cvar.notify_all();
            }
        }
    }

    pub fn request_full(&mut self, path: &Path, high_priority: bool) {
        if self.full.contains_key(path)
            || self.full_pending.contains(path)
            || self.full_failed.contains(path)
        {
            return;
        }
        let pb = path.to_path_buf();
        self.full_pending.insert(pb.clone());
        let (lock, cvar) = &*self.full_queue;
        if let Ok(mut q) = lock.lock() {
            if high_priority {
                q.push_front(pb);
            } else {
                q.push_back(pb);
            }
            cvar.notify_one();
        }
    }

    pub fn preload_around(&mut self, files: &[PathBuf], current: usize) {
        if files.is_empty() {
            return;
        }
        if let Some(p) = files.get(current) {
            self.request_full(p, true);
        }
        let len = files.len() as isize;
        for delta in [1_isize, -1, 2, -2] {
            let idx = (current as isize + delta).rem_euclid(len) as usize;
            if idx != current {
                self.request_full(&files[idx], false);
            }
        }
        // Precargar también miniaturas cercanas para la tira inferior
        let start = current.saturating_sub(14);
        let end = (current + 15).min(files.len());
        let strip_paths: Vec<PathBuf> = (start..end).map(|i| files[i].clone()).collect();
        self.request_thumbs(strip_paths);
    }

    /// Drena resultados listos sin bloquear. Devuelve `true` si llegó al menos una textura nueva.
    pub fn drain(&mut self) -> bool {
        let mut updated = false;

        while let Ok((p, res)) = self.thumb_rx.try_recv() {
            self.thumb_pending.remove(&p);
            if let Some(img) = res {
                if !self.thumbs.contains_key(&p) {
                    if self.thumb_order.len() >= MAX_THUMBS {
                        if let Some(old) = self.thumb_order.pop_front() {
                            self.thumbs.remove(&old);
                        }
                    }
                    self.thumb_order.push_back(p.clone());
                }
                self.thumbs.insert(p, img);
                updated = true;
            } else {
                self.thumb_failed.insert(p);
            }
        }

        while let Ok((p, res)) = self.full_rx.try_recv() {
            self.full_pending.remove(&p);
            if let Some(entry) = res {
                if !self.full.contains_key(&p) {
                    if self.full_order.len() >= MAX_FULL {
                        if let Some(old) = self.full_order.pop_front() {
                            self.full.remove(&old);
                        }
                    }
                    self.full_order.push_back(p.clone());
                }
                self.full.insert(p, entry);
                updated = true;
            } else {
                self.full_failed.insert(p);
            }
        }

        updated
    }

    pub fn clear_for_new_folder(&mut self) {
        self.thumbs.clear();
        self.thumb_order.clear();
        self.thumb_failed.clear();
        self.full.clear();
        self.full_order.clear();
        self.full_failed.clear();
        if let Ok(mut q) = self.thumb_queue.0.lock() {
            q.clear();
        }
        if let Ok(mut q) = self.full_queue.0.lock() {
            q.clear();
        }
        self.thumb_pending.clear();
        self.full_pending.clear();
    }
}
