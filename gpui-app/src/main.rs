#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/ai.rs"]
#[allow(dead_code)]
mod ai;
#[path = "../../src/config.rs"]
#[allow(dead_code)]
mod config;
#[path = "../../src/metadata.rs"]
#[allow(dead_code)]
mod metadata;
#[path = "../../src/natural_sort.rs"]
#[allow(dead_code)]
mod natural_sort;
#[path = "../../src/ocr.rs"]
#[allow(dead_code)]
mod ocr;
#[path = "../../src/scanner.rs"]
#[allow(dead_code)]
mod scanner;
#[path = "../../src/wic.rs"]
#[allow(dead_code)]
mod wic;

mod assets;
mod cache;
mod draw;
mod ops;
mod theme;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai::{spawn_visual_index, spawn_visual_search, AiEvent};
use assets::EmbeddedAssets;
use cache::BgImageCache;
use config::{AppConfig, CanvasBg, UiTheme, WheelMode};
use gpui::prelude::FluentBuilder;
use gpui::*;
use metadata::extract_metadata;
use ocr::{spawn_ocr_index, OcrEvent, OcrIndex};
use draw::{contain_rect, normalize_crop, CropAspect, DrawStroke, DrawTool};
use ops::{
    copy_image_to_clipboard_ex, load_adjusted_rgba, load_preview_source_rgba, load_render_image,
    paste_image_from_clipboard, reveal_in_explorer, rgba_to_render_image, sample_cached_pixel,
    save_image_as_ex, sort_files, transfer_file_to_dir, ImageAdjustments, SortMode,
};
use scanner::{spawn_folder_scan, ScanResult};
use theme::{icon_btn, icon_label_btn, menu_row, pill_choice, svg_icon, toggle_row, Palette};

fn file_name_str(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("?")
        .to_string()
}

fn format_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 {
        format!("{:.2} MB", b / (1024.0 * 1024.0))
    } else if b >= 1024.0 {
        format!("{:.1} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn ext_upper(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "IMG".to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CropDragMode {
    New,
    Move,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelDrag {
    InfoMove,
    InfoResize,
    EditorMove,
    ThicknessSlide,
    EditorSlide(char), // 'b', 'c', 's'
}

struct RocaVisorGpui {
    focus_handle: FocusHandle,
    config: AppConfig,

    folder: Option<PathBuf>,
    files: Vec<PathBuf>,
    current: usize,
    scanning: bool,
    scan_id_counter: u64,
    scan_rx: Option<Receiver<ScanResult>>,

    // UI overlays
    settings_open: bool,
    shortcuts_open: bool,
    grid_mode: bool,
    context_menu_pos: Option<Point<Pixels>>,
    delete_confirm_open: bool,
    rename_open: bool,
    rename_text: String,

    // Transformaciones & Editor rápido (en RAM/GPU, sin parpadeo ni disco)
    zoom_scale: f32,
    pan_a: (f32, f32),
    pan_b: (f32, f32),
    pan_drag_start: Option<(Point<Pixels>, (f32, f32), bool)>, // (origin, orig_pan, is_b)
    adj: ImageAdjustments,
    rot_undo: Vec<u8>,
    preview_image: Option<Arc<RenderImage>>,
    editor_src_cache: Option<image::RgbaImage>,
    last_preview_at: Instant,
    editor_open: bool,

    // Comparador lado a lado (V) con textura y dimensiones cacheadas en RAM
    compare_mode: bool,
    compare_path: Option<PathBuf>,
    compare_image: Option<Arc<RenderImage>>,
    compare_dims: (u32, u32),
    compare_sync: bool,
    compare_zoom_b: f32,

    // Caché asíncrona en segundo plano: miniaturas reales + precarga ±2
    bg_cache: BgImageCache,
    bg_polling: bool,
    current_file_size: Option<u64>,

    // Metadatos ocultos (Info)
    meta_path: Option<PathBuf>,
    meta_entries: Vec<(String, String)>,

    // Galería: búsqueda y ordenación
    search_query: String,
    search_focused: bool,
    sort_mode: SortMode,
    sort_asc: bool,

    // OCR local (0 MB) & IA visual opcional (CLIP ONNX)
    ocr_index: OcrIndex,
    #[allow(dead_code)]
    ocr_rx: Option<Receiver<OcrEvent>>,
    #[allow(dead_code)]
    ocr_status: Option<String>,
    #[allow(dead_code)]
    ai_rx: Option<Receiver<AiEvent>>,
    #[allow(dead_code)]
    ai_status: Option<String>,
    ai_filter: Option<HashSet<String>>,

    // Presentación & Toasts
    slideshow_active: bool,
    toast: Option<(String, Instant)>,
    fullscreen: bool,

    // Recorte interactivo (K)
    crop_mode: bool,
    crop_aspect: CropAspect,
    crop_rect: Option<(f32, f32, f32, f32)>,
    crop_undo: Vec<Option<(f32, f32, f32, f32)>>,
    crop_drag_start: Option<(f32, f32)>,
    crop_drag_mode: Option<CropDragMode>,
    crop_drag_orig: Option<(f32, f32, f32, f32)>,
    crop_hover_mode: Option<CropDragMode>,

    // Pincel / formas rápidas (M)
    draw_mode: bool,
    draw_tool: DrawTool,
    draw_color: u32,
    draw_thickness: f32,
    draw_strokes: Vec<DrawStroke>,
    draw_redo: Vec<DrawStroke>,
    draw_active: bool,
    eraser_mode: bool,
    saved_drawings: HashMap<PathBuf, Vec<DrawStroke>>,

    // Cuentagotas de color (Q) con caché RGBA en RAM para 120 FPS instantáneos
    eyedropper_mode: bool,
    eyedropper_cache: Option<image::RgbaImage>,
    hovered_color: Option<(u8, u8, u8, Point<Pixels>)>,

    // Paneles flotantes arrastrables y redimensionables
    info_pos: (f32, f32),
    info_size: (f32, f32),
    editor_pos: (f32, f32),
    panel_drag: Option<(PanelDrag, Point<Pixels>, (f32, f32))>,
    thickness_bar_origin_x: f32,
    thickness_bar_width: f32,
    adj_bar_origin_x: f32,
    adj_bar_width: f32,

    // Dimensiones del lienzo actual (para mapear ratón -> imagen [0..1])
    last_stage_origin: Point<Pixels>,
    last_stage_size: Size<Pixels>,
    current_img_dims: (u32, u32),
    stage_hover_edge: i8, // -1 izquierda, 0 ninguno, 1 derecha
    gif_frames: Vec<(Arc<RenderImage>, Duration)>,
    gif_idx: usize,
    gif_gen: u64,
}

fn image_rect_local(
    stage_w: f32,
    stage_h: f32,
    img_w: f32,
    img_h: f32,
    zoom: f32,
    pan: (f32, f32),
) -> (f32, f32, f32, f32) {
    let pad = 32.0_f32;
    let sw = (stage_w - pad * 2.0).max(1.0);
    let sh = (stage_h - pad * 2.0).max(1.0);
    let (rx, ry, rw, rh) = contain_rect(sw, sh, img_w, img_h);
    let zw = rw * zoom;
    let zh = rh * zoom;
    let left = pad + rx + pan.0 - (zw - rw) * 0.5;
    let top = pad + ry + pan.1 - (zh - rh) * 0.5;
    (left, top, zw, zh)
}

impl RocaVisorGpui {
    fn new(cx: &mut Context<Self>, initial: Option<PathBuf>, config: AppConfig) -> Self {
        let mut app = Self {
            focus_handle: cx.focus_handle(),
            config,
            folder: None,
            files: Vec::new(),
            current: 0,
            scanning: false,
            scan_id_counter: 0,
            scan_rx: None,
            settings_open: false,
            shortcuts_open: false,
            grid_mode: false,
            context_menu_pos: None,
            delete_confirm_open: false,
            rename_open: false,
            rename_text: String::new(),
            zoom_scale: 1.0,
            pan_a: (0.0, 0.0),
            pan_b: (0.0, 0.0),
            pan_drag_start: None,
            adj: ImageAdjustments::default(),
            rot_undo: Vec::new(),
            preview_image: None,
            editor_src_cache: None,
            last_preview_at: Instant::now() - Duration::from_secs(1),
            editor_open: false,
            compare_mode: false,
            compare_path: None,
            compare_image: None,
            compare_dims: (1, 1),
            compare_sync: false,
            compare_zoom_b: 1.0,
            bg_cache: BgImageCache::new(),
            bg_polling: false,
            current_file_size: None,
            meta_path: None,
            meta_entries: Vec::new(),
            search_query: String::new(),
            search_focused: false,
            sort_mode: SortMode::Name,
            sort_asc: true,
            ocr_index: OcrIndex::load(),
            ocr_rx: None,
            ocr_status: None,
            ai_rx: None,
            ai_status: None,
            ai_filter: None,
            slideshow_active: false,
            toast: None,
            fullscreen: false,
            crop_mode: false,
            crop_aspect: CropAspect::Free,
            crop_rect: None,
            crop_undo: Vec::new(),
            crop_drag_start: None,
            crop_drag_mode: None,
            crop_drag_orig: None,
            crop_hover_mode: None,
            draw_mode: false,
            draw_tool: DrawTool::Freehand,
            draw_color: 0xf84848,
            draw_thickness: 5.0,
            draw_strokes: Vec::new(),
            draw_redo: Vec::new(),
            draw_active: false,
            eraser_mode: false,
            saved_drawings: HashMap::new(),
            eyedropper_mode: false,
            eyedropper_cache: None,
            hovered_color: None,
            info_pos: (16.0, 62.0),
            info_size: (310.0, 340.0),
            editor_pos: (-1.0, 62.0),
            panel_drag: None,
            thickness_bar_origin_x: 0.0,
            thickness_bar_width: 110.0,
            adj_bar_origin_x: 0.0,
            adj_bar_width: 160.0,
            last_stage_origin: point(px(0.0), px(52.0)),
            last_stage_size: size(px(1200.0), px(640.0)),
            current_img_dims: (1, 1),
            stage_hover_edge: 0,
            gif_frames: Vec::new(),
            gif_idx: 0,
            gif_gen: 0,
        };
        if let Some(p) = initial {
            app.load_path(p, cx);
        }
        app
    }

    fn save_cfg(&self) {
        self.config.save();
    }

    fn set_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_millis(2400)));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2500))
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some((_, until)) = &app.toast {
                    if Instant::now() >= *until {
                        app.toast = None;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn load_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let (folder, target) = if path.is_dir() {
            (path, None)
        } else if let Some(parent) = path.parent() {
            (parent.to_path_buf(), Some(path))
        } else {
            return;
        };

        // Si cambiamos de carpeta, limpiamos la caché en segundo plano
        if self.folder.as_ref() != Some(&folder) {
            self.bg_cache.clear_for_new_folder();
        }
        // Si abrimos un archivo concreto, lo mostramos al instante sin esperar al escaneo
        self.folder = Some(folder.clone());
        if let Some(ref tf) = target {
            self.files = vec![tf.clone()];
            self.current = 0;
            self.reset_image_state();
            self.sync_metadata();
            self.schedule_preload(cx);
        }
        self.scan_id_counter = self.scan_id_counter.wrapping_add(1);
        let id = self.scan_id_counter;
        self.scan_rx = Some(spawn_folder_scan(folder, target, id));
        self.scanning = true;
        cx.notify();

        // Sondeo ligero en segundo plano hasta que termine el escaneo
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let result = app.scan_rx.as_ref().and_then(|rx| rx.try_recv().ok());
                    if let Some(res) = result {
                        app.scan_rx = None;
                        app.scanning = false;
                        if res.scan_id == app.scan_id_counter {
                            app.folder = Some(res.folder);
                            app.files = res.files;
                            app.current = res
                                .initial_index
                                .min(app.files.len().saturating_sub(1));
                            app.sync_metadata();
                            app.schedule_preload(cx);
                            if app.grid_mode {
                                app.request_gallery_thumbs(cx);
                            }
                        }
                        cx.notify();
                        false
                    } else {
                        app.scanning
                    }
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    fn ensure_bg_poll(&mut self, cx: &mut Context<Self>) {
        if self.bg_polling || !self.bg_cache.has_pending() {
            return;
        }
        self.bg_polling = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(24))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let updated = app.bg_cache.drain();
                    if updated {
                        if let Some(p) = app.files.get(app.current) {
                            if let Some((_, dims)) = app.bg_cache.get_full(p) {
                                app.current_img_dims = dims;
                            }
                        }
                        cx.notify();
                    }
                    if app.bg_cache.has_pending() {
                        true
                    } else {
                        app.bg_polling = false;
                        false
                    }
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    fn start_gif_if_needed(&mut self, cx: &mut Context<Self>) {
        self.gif_gen = self.gif_gen.wrapping_add(1);
        self.gif_frames.clear();
        self.gif_idx = 0;
        let Some(path) = self.files.get(self.current).cloned() else {
            return;
        };
        let is_gif = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("gif"))
            .unwrap_or(false);
        if !is_gif {
            return;
        }
        let gen_id = self.gif_gen;
        cx.spawn(async move |this, cx| {
            let frames = cx
                .background_executor()
                .spawn(async move { ops::load_gif_frames(&path) })
                .await;
            let Some(frames) = frames else {
                return;
            };
            let ok = this
                .update(cx, |app, cx| {
                    if app.gif_gen != gen_id {
                        return false;
                    }
                    app.gif_frames = frames;
                    app.gif_idx = 0;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !ok {
                return;
            }
            loop {
                let delay = this
                    .update(cx, |app, _| {
                        if app.gif_gen != gen_id || app.gif_frames.is_empty() {
                            return None;
                        }
                        Some(app.gif_frames[app.gif_idx % app.gif_frames.len()].1)
                    })
                    .ok()
                    .flatten();
                let Some(d) = delay else { break };
                cx.background_executor().timer(d).await;
                let keep = this
                    .update(cx, |app, cx| {
                        if app.gif_gen != gen_id || app.gif_frames.is_empty() {
                            return false;
                        }
                        app.gif_idx = (app.gif_idx + 1) % app.gif_frames.len();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    fn schedule_preload(&mut self, cx: &mut Context<Self>) {
        self.bg_cache.preload_around(&self.files, self.current);
        self.ensure_bg_poll(cx);
        self.start_gif_if_needed(cx);
    }

    fn request_gallery_thumbs(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self
            .filtered_indices()
            .into_iter()
            .take(300)
            .map(|i| self.files[i].clone())
            .collect();
        self.bg_cache.request_thumbs(paths);
        self.ensure_bg_poll(cx);
    }

    fn reset_image_state(&mut self) {
        if !self.config.lock_zoom_across_images {
            self.zoom_scale = 1.0;
        }
        self.pan_a = (0.0, 0.0);
        self.pan_drag_start = None;
        self.adj = ImageAdjustments::default();
        self.rot_undo.clear();
        self.preview_image = None;
        self.editor_src_cache = None;
        self.crop_rect = None;
        self.crop_drag_start = None;
        self.crop_drag_mode = None;
        self.crop_drag_orig = None;
        self.crop_hover_mode = None;
        self.crop_undo.clear();
        self.eyedropper_cache = None;
        self.hovered_color = None;
        if let Some(p) = self.files.get(self.current) {
            if let Some((_, dims)) = self.bg_cache.get_full(p) {
                self.current_img_dims = dims;
            } else {
                self.current_img_dims = image::image_dimensions(p).unwrap_or((1, 1));
            }
            self.current_file_size = std::fs::metadata(p).ok().map(|m| m.len());
            self.draw_strokes = self.saved_drawings.get(p).cloned().unwrap_or_default();
        } else {
            self.current_file_size = None;
            self.draw_strokes.clear();
        }
        self.draw_redo.clear();
        self.draw_active = false;
    }

    fn save_current_strokes(&mut self) {
        if let Some(p) = self.files.get(self.current).cloned() {
            if self.draw_strokes.is_empty() {
                self.saved_drawings.remove(&p);
            } else {
                self.saved_drawings.insert(p, self.draw_strokes.clone());
            }
        }
    }

    fn effective_img_dims(&self) -> (u32, u32) {
        if (self.adj.rotation % 2) == 1 {
            (self.current_img_dims.1, self.current_img_dims.0)
        } else {
            self.current_img_dims
        }
    }

    fn pos_to_uv_raw(&self, pos: Point<Pixels>) -> (f32, f32, f32, f32) {
        let dims = self.effective_img_dims();
        let (left, top, zw, zh) = image_rect_local(
            f32::from(self.last_stage_size.width),
            f32::from(self.last_stage_size.height),
            dims.0 as f32,
            dims.1 as f32,
            self.zoom_scale,
            self.pan_a,
        );
        let ix = f32::from(self.last_stage_origin.x) + left;
        let iy = f32::from(self.last_stage_origin.y) + top;
        let u = (f32::from(pos.x) - ix) / zw.max(1.0);
        let v = (f32::from(pos.y) - iy) / zh.max(1.0);
        (u, v, zw, zh)
    }

    fn pos_to_uv(&self, pos: Point<Pixels>) -> Option<(f32, f32)> {
        let (u, v, _, _) = self.pos_to_uv_raw(pos);
        Some((u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)))
    }

    fn cancel_stage_drags(&mut self) -> bool {
        let mut changed = false;
        if self.pan_drag_start.take().is_some() {
            changed = true;
        }
        if self.crop_drag_mode.is_some() {
            self.crop_drag_mode = None;
            self.crop_drag_start = None;
            self.crop_drag_orig = None;
            if let Some((u0, v0, u1, v1)) = self.crop_rect {
                if (u1 - u0).abs() < 0.01 || (v1 - v0).abs() < 0.01 {
                    self.crop_rect = None;
                }
            }
            changed = true;
        }
        if self.draw_active {
            self.draw_active = false;
            // Descartar trazos fantasma de 1 solo punto (clics accidentales)
            if let Some(last) = self.draw_strokes.last() {
                if last.points.len() < 2 {
                    self.draw_strokes.pop();
                }
            }
            self.save_current_strokes();
            changed = true;
        }
        changed
    }

    fn finish_all_drags(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = self.cancel_stage_drags();
        if let Some((drag, _, _)) = self.panel_drag.take() {
            if matches!(drag, PanelDrag::EditorSlide(_)) {
                self.rebuild_preview(cx);
            }
            changed = true;
        }
        changed
    }

    fn rotate_by(&mut self, steps: u8, cx: &mut Context<Self>) {
        self.rot_undo.push(self.adj.rotation);
        if self.rot_undo.len() > 32 {
            self.rot_undo.remove(0);
        }
        self.adj.rotation = (self.adj.rotation + steps) % 4;
        self.rebuild_preview(cx);
    }

    fn undo_last(&mut self, cx: &mut Context<Self>) {
        if self.draw_mode {
            if let Some(st) = self.draw_strokes.pop() {
                self.draw_redo.push(st);
                self.save_current_strokes();
                self.set_toast("Trazo deshecho", cx);
            }
        } else if self.crop_mode {
            if let Some(prev) = self.crop_undo.pop() {
                self.crop_rect = prev;
                self.set_toast("Recorte deshecho", cx);
            }
        } else if let Some(prev_rot) = self.rot_undo.pop() {
            self.adj.rotation = prev_rot;
            self.rebuild_preview(cx);
            self.set_toast("Rotación deshecha", cx);
        }
        cx.notify();
    }

    fn redo_last(&mut self, cx: &mut Context<Self>) {
        if self.draw_mode {
            if let Some(st) = self.draw_redo.pop() {
                self.draw_strokes.push(st);
                self.save_current_strokes();
                self.set_toast("Trazo rehecho", cx);
            }
        }
        cx.notify();
    }

    fn sync_metadata(&mut self) {
        if !self.config.show_info || !self.config.show_metadata {
            return;
        }
        let cur = self.files.get(self.current).cloned();
        if cur != self.meta_path {
            self.meta_entries = cur
                .as_deref()
                .map(extract_metadata)
                .unwrap_or_default();
            self.meta_path = cur;
        }
    }

    fn ensure_eyedropper_cache(&mut self) {
        if self.eyedropper_cache.is_none() {
            if let Some(path) = self.files.get(self.current) {
                self.eyedropper_cache = load_adjusted_rgba(path, &self.adj);
            }
        }
    }

    fn hit_test_crop_handle(rect: (f32, f32, f32, f32), uv: (f32, f32), tol_u: f32, tol_v: f32) -> CropDragMode {
        let (u0, v0, u1, v1) = rect;
        let near_l = (uv.0 - u0).abs() <= tol_u && uv.1 >= v0 - tol_v && uv.1 <= v1 + tol_v;
        let near_r = (uv.0 - u1).abs() <= tol_u && uv.1 >= v0 - tol_v && uv.1 <= v1 + tol_v;
        let near_t = (uv.1 - v0).abs() <= tol_v && uv.0 >= u0 - tol_u && uv.0 <= u1 + tol_u;
        let near_b = (uv.1 - v1).abs() <= tol_v && uv.0 >= u0 - tol_u && uv.0 <= u1 + tol_u;
        match (near_l, near_r, near_t, near_b) {
            (true, _, true, _) => CropDragMode::TopLeft,
            (_, true, true, _) => CropDragMode::TopRight,
            (true, _, _, true) => CropDragMode::BottomLeft,
            (_, true, _, true) => CropDragMode::BottomRight,
            (true, _, _, _) => CropDragMode::Left,
            (_, true, _, _) => CropDragMode::Right,
            (_, _, true, _) => CropDragMode::Top,
            (_, _, _, true) => CropDragMode::Bottom,
            _ if uv.0 >= u0 && uv.0 <= u1 && uv.1 >= v0 && uv.1 <= v1 => CropDragMode::Move,
            _ => CropDragMode::New,
        }
    }

    fn rebuild_preview(&mut self, cx: &mut Context<Self>) {
        self.eyedropper_cache = None;
        if self.adj.is_identity() {
            self.preview_image = None;
            cx.notify();
            return;
        }
        if self.editor_src_cache.is_none() {
            if let Some(path) = self.files.get(self.current) {
                // 640px max para vista previa instantánea (<2ms) en RAM sin saturar la GPU
                self.editor_src_cache = load_preview_source_rgba(path, 640);
            }
        }
        if let Some(ref src) = self.editor_src_cache {
            let out = self.adj.apply_to_rgba(src.clone());
            self.preview_image = Some(rgba_to_render_image(out));
        }
        self.last_preview_at = Instant::now();
        cx.notify();
    }

    fn open_file(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = rfd::FileDialog::new()
            .add_filter(
                "Imágenes",
                &[
                    "png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "tif", "tiff", "tga", "qoi",
                ],
            )
            .pick_file()
        {
            self.load_path(file, cx);
            self.settings_open = false;
            self.context_menu_pos = None;
            cx.notify();
        }
    }

    fn open_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.load_path(dir, cx);
            self.settings_open = false;
            self.context_menu_pos = None;
            cx.notify();
        }
    }

    fn nav(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.files.is_empty() {
            return;
        }
        self.save_current_strokes();
        let len = self.files.len() as isize;
        self.current = (self.current as isize + delta).rem_euclid(len) as usize;
        self.reset_image_state();
        self.sync_metadata();
        self.schedule_preload(cx);
        cx.notify();
    }

    fn start_compare_picker(&mut self, cx: &mut Context<Self>) {
        let mut dlg = rfd::FileDialog::new()
            .set_title("Elegir segunda foto para comparar (B)")
            .add_filter(
                "Imágenes",
                &[
                    "png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "tif", "tiff", "tga", "qoi",
                ],
            );
        if let Some(cur) = self.files.get(self.current) {
            if let Some(parent) = cur.parent() {
                dlg = dlg.set_directory(parent);
            }
        }
        if let Some(chosen) = dlg.pick_file() {
            self.compare_dims = image::image_dimensions(&chosen).unwrap_or((1, 1));
            self.compare_image = load_render_image(&chosen, 1600);
            self.compare_path = Some(chosen);
            self.compare_mode = true;
            self.compare_zoom_b = 1.0;
            self.pan_b = (0.0, 0.0);
            self.grid_mode = false;
            self.context_menu_pos = None;
            cx.notify();
        }
    }

    fn toggle_slideshow(&mut self, cx: &mut Context<Self>) {
        if self.files.len() < 2 {
            return;
        }
        self.slideshow_active = !self.slideshow_active;
        if self.slideshow_active {
            let secs = self.config.slideshow_secs.max(1);
            self.set_toast(format!("Presentación iniciada ({secs}s)"), cx);
            self.schedule_slideshow_tick(cx);
        } else {
            self.set_toast("Presentación pausada", cx);
        }
        cx.notify();
    }

    fn schedule_slideshow_tick(&self, cx: &mut Context<Self>) {
        let secs = self.config.slideshow_secs.max(1);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(secs))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.slideshow_active && app.files.len() > 1 {
                    app.nav(1, cx);
                    app.schedule_slideshow_tick(cx);
                }
            });
        })
        .detach();
    }

    fn copy_current_image(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.files.get(self.current).cloned() {
            let st = if self.draw_mode && !self.draw_strokes.is_empty() {
                Some(self.draw_strokes.as_slice())
            } else {
                None
            };
            let cr = if self.crop_mode { self.crop_rect } else { None };
            match copy_image_to_clipboard_ex(&path, &self.adj, st, cr) {
                Ok(()) => self.set_toast("Imagen copiada al portapapeles", cx),
                Err(e) => self.set_toast(e, cx),
            }
        }
    }

    fn paste_image(&mut self, cx: &mut Context<Self>) {
        match paste_image_from_clipboard() {
            Ok(p) => {
                self.load_path(p, cx);
                self.set_toast("Imagen pegada desde el portapapeles", cx);
            }
            Err(e) => self.set_toast(e, cx),
        }
    }

    fn save_current_as(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.files.get(self.current).cloned() {
            let st = if self.draw_mode && !self.draw_strokes.is_empty() {
                Some(self.draw_strokes.as_slice())
            } else {
                None
            };
            let cr = if self.crop_mode { self.crop_rect } else { None };
            match save_image_as_ex(&path, &self.adj, st, cr) {
                Ok(Some(dst)) => self.set_toast(format!("Guardado: {}", file_name_str(&dst)), cx),
                Ok(None) => {}
                Err(e) => self.set_toast(e, cx),
            }
        }
    }

    fn transfer_current(&mut self, move_file: bool, cx: &mut Context<Self>) {
        let Some(src) = self.files.get(self.current).cloned() else {
            return;
        };
        let title = if move_file {
            "Mover imagen a carpeta"
        } else {
            "Copiar imagen a carpeta"
        };
        let Some(dst_dir) = rfd::FileDialog::new().set_title(title).pick_folder() else {
            return;
        };
        match transfer_file_to_dir(&src, &dst_dir, move_file) {
            Ok(_) => {
                if move_file {
                    self.files.remove(self.current);
                    if self.current >= self.files.len() && !self.files.is_empty() {
                        self.current = self.files.len() - 1;
                    }
                    self.reset_image_state();
                    self.sync_metadata();
                    self.set_toast("Imagen movida", cx);
                } else {
                    self.set_toast("Imagen copiada a la carpeta", cx);
                }
            }
            Err(e) => self.set_toast(e, cx),
        }
    }

    fn request_delete(&mut self, cx: &mut Context<Self>) {
        if self.files.is_empty() {
            return;
        }
        if self.config.confirm_delete {
            self.delete_confirm_open = true;
            cx.notify();
        } else {
            self.execute_delete(cx);
        }
    }

    fn execute_delete(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.files.get(self.current).cloned() else {
            return;
        };
        match trash::delete(&path) {
            Ok(()) => {
                self.files.remove(self.current);
                if self.current >= self.files.len() && !self.files.is_empty() {
                    self.current = self.files.len() - 1;
                }
                self.reset_image_state();
                self.sync_metadata();
                self.set_toast("Imagen enviada a la papelera", cx);
            }
            Err(e) => self.set_toast(format!("Error al borrar: {e}"), cx),
        }
        self.delete_confirm_open = false;
        cx.notify();
    }

    fn execute_rename(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.files.get(self.current).cloned() else {
            return;
        };
        let new_name = self.rename_text.trim().to_string();
        if new_name.is_empty() || new_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        {
            self.set_toast("Nombre de archivo no válido", cx);
            return;
        }
        let Some(parent) = old.parent() else { return };
        let dst = parent.join(&new_name);
        if dst == old {
            self.rename_open = false;
            cx.notify();
            return;
        }
        if dst.exists() {
            self.set_toast("Ya existe un archivo con ese nombre", cx);
            return;
        }
        match std::fs::rename(&old, &dst) {
            Ok(()) => {
                self.files[self.current] = dst;
                self.sync_metadata();
                self.rename_open = false;
                self.set_toast(format!("Renombrado a {new_name}"), cx);
            }
            Err(e) => self.set_toast(format!("Error al renombrar: {e}"), cx),
        }
        cx.notify();
    }

    fn apply_sort(&mut self, mode: SortMode, asc: bool, cx: &mut Context<Self>) {
        let cur_path = self.files.get(self.current).cloned();
        self.sort_mode = mode;
        self.sort_asc = asc;
        sort_files(&mut self.files, mode, asc);
        if let Some(cp) = cur_path {
            if let Some(pos) = self.files.iter().position(|p| p == &cp) {
                self.current = pos;
            }
        }
        cx.notify();
    }

    #[allow(dead_code)]
    fn start_ocr(&mut self, cx: &mut Context<Self>) {
        if self.ocr_rx.is_some() {
            return;
        }
        let Some(folder) = self.folder.clone() else {
            self.set_toast("Abre primero una carpeta", cx);
            return;
        };
        self.ocr_rx = Some(spawn_ocr_index(folder));
        self.ocr_status = Some("OCR...".to_string());
        self.set_toast("Indexando texto OCR en segundo plano", cx);
        self.poll_ocr_loop(cx);
    }

    #[allow(dead_code)]
    fn poll_ocr_loop(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let events: Vec<OcrEvent> = {
                        let Some(ref rx) = app.ocr_rx else {
                            return false;
                        };
                        let mut b = Vec::new();
                        while let Ok(ev) = rx.try_recv() {
                            b.push(ev);
                        }
                        b
                    };
                    let mut done = false;
                    for ev in events {
                        match ev {
                            OcrEvent::Progress(d, t) => {
                                app.ocr_status = Some(format!("OCR {d}/{t}"));
                                cx.notify();
                            }
                            OcrEvent::Done(s) => {
                                app.ocr_index = OcrIndex::load();
                                app.ocr_status = None;
                                app.set_toast(format!("{s} ({} con texto)", app.ocr_index.count()), cx);
                                done = true;
                            }
                            OcrEvent::Error(e) => {
                                app.ocr_status = None;
                                app.set_toast(e, cx);
                                done = true;
                            }
                        }
                    }
                    if done {
                        app.ocr_rx = None;
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    #[allow(dead_code)]
    fn start_ai_index(&mut self, cx: &mut Context<Self>) {
        if self.ai_rx.is_some() {
            return;
        }
        let Some(folder) = self.folder.clone() else {
            self.set_toast("Abre primero una carpeta", cx);
            return;
        };
        self.ai_rx = Some(spawn_visual_index(folder));
        self.ai_status = Some("IA...".to_string());
        self.set_toast("Indexando con CLIP (1ª vez ~150 MB)", cx);
        self.poll_ai_loop(cx);
    }

    #[allow(dead_code)]
    fn start_ai_search(&mut self, cx: &mut Context<Self>) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.set_toast("Escribe qué quieres buscar", cx);
            return;
        }
        if self.ai_rx.is_some() {
            return;
        }
        self.ai_rx = Some(spawn_visual_search(q));
        self.ai_status = Some("Buscando...".to_string());
        cx.notify();
        self.poll_ai_loop(cx);
    }

    #[allow(dead_code)]
    fn poll_ai_loop(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let keep = this
                .update(cx, |app, cx| {
                    let events: Vec<AiEvent> = {
                        let Some(ref rx) = app.ai_rx else {
                            return false;
                        };
                        let mut b = Vec::new();
                        while let Ok(ev) = rx.try_recv() {
                            b.push(ev);
                        }
                        b
                    };
                    let mut done = false;
                    for ev in events {
                        match ev {
                            AiEvent::IndexProgress(d, t) => {
                                app.ai_status = Some(if t > 0 {
                                    format!("IA {d}/{t}")
                                } else {
                                    "IA modelo...".to_string()
                                });
                                cx.notify();
                            }
                            AiEvent::IndexDone(s) => {
                                app.ai_status = None;
                                app.set_toast(s, cx);
                                done = true;
                            }
                            AiEvent::SearchDone(hits) => {
                                let c = hits.len();
                                app.ai_filter = Some(hits);
                                app.ai_status = None;
                                app.set_toast(format!("IA: {c} coincidencia(s)"), cx);
                                done = true;
                            }
                            AiEvent::Error(e) => {
                                app.ai_status = None;
                                app.set_toast(e, cx);
                                done = true;
                            }
                        }
                    }
                    if done {
                        app.ai_rx = None;
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() && self.ai_filter.is_none() {
            return (0..self.files.len()).collect();
        }
        self.files
            .iter()
            .enumerate()
            .filter(|(_, path)| {
                let by_name = !q.is_empty() && file_name_str(path).to_lowercase().contains(&q);
                let by_ocr = !q.is_empty() && self.ocr_index.matches(path, &q);
                let by_ai = self
                    .ai_filter
                    .as_ref()
                    .map(|set| set.contains(&path.to_string_lossy().to_lowercase()))
                    .unwrap_or(false);
                by_name || by_ocr || by_ai
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn canvas_bg_hex(&self, p: Palette) -> u32 {
        match self.config.canvas_bg {
            CanvasBg::Ambient | CanvasBg::Dark | CanvasBg::Checker => p.stage_bg,
            CanvasBg::Black => 0x050506,
            CanvasBg::Gray => 0x383a3f,
        }
    }

    fn render_titlebar(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_max = window.is_maximized();
        let has_img = !self.files.is_empty();
        let win_w = f32::from(window.viewport_size().width);
        let compact = win_w < 980.0;
        let hide_title = win_w < 780.0;
        let current_name = self
            .files
            .get(self.current)
            .map(|pb| file_name_str(pb))
            .unwrap_or_else(|| "RocaView".to_string());

        let left_btn = |id: &'static str, icon: &'static str, label: &'static str, active: bool| {
            if compact {
                icon_btn(id, icon, p, active).into_any_element()
            } else {
                icon_label_btn(id, icon, label, p, active).into_any_element()
            }
        };

        div()
            .w_full()
            .h(px(52.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(rgb(p.bar))
            .border_b_1()
            .border_color(rgb(p.border))
            .pl_3()
            // Izquierda: icono real + botones (compactos en ventanas estrechas)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(img(p.app_icon).w(px(26.0)).h(px(26.0)).rounded(px(7.0)).mr_1())
                    .child(
                        div()
                            .id("btn-open-wrap")
                            .on_click(cx.listener(|this, _, _, cx| this.open_file(cx)))
                            .child(left_btn("btn-open", "icons/image.svg", "Abrir", false)),
                    )
                    .child(
                        div()
                            .id("btn-folder-wrap")
                            .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx)))
                            .child(left_btn("btn-folder", "icons/folder.svg", "Carpeta", false)),
                    )
                    .child(
                        div()
                            .id("btn-grid-wrap")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.grid_mode = !this.grid_mode;
                                if this.grid_mode {
                                    this.request_gallery_thumbs(cx);
                                }
                                cx.notify();
                            }))
                            .child(left_btn(
                                "btn-grid",
                                "icons/grid.svg",
                                if self.grid_mode { "Visor" } else { "Galería" },
                                self.grid_mode,
                            )),
                    )
                    .child(
                        div()
                            .id("btn-strip-wrap")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.show_filmstrip = !this.config.show_filmstrip;
                                this.save_cfg();
                                cx.notify();
                            }))
                            .child(left_btn(
                                "btn-strip",
                                "icons/strip.svg",
                                "Miniaturas",
                                self.config.show_filmstrip,
                            )),
                    ),
            )
            // Centro: zona arrastrable con nombre del archivo actual
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_2()
                    .window_control_area(WindowControlArea::Drag)
                    .when(!hide_title, |d| {
                        d.child(
                            div()
                                .min_w_0()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.text))
                                .truncate()
                                .child(current_name),
                        )
                    }),
            )
            // Derecha: herramientas (se recortan antes que los controles) + controles fijos
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1p5()
                            .min_w_0()
                            .overflow_hidden()
                    .child(
                        icon_btn("btn-zout", "icons/zoom-out.svg", p, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.zoom_scale = (this.zoom_scale / 1.2).max(0.25);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        icon_btn(
                            "btn-fit",
                            "icons/fit.svg",
                            p,
                            (self.zoom_scale - 1.0).abs() >= 0.01
                                || self.pan_a.0.abs() > 0.5
                                || self.pan_a.1.abs() > 0.5,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.zoom_scale = 1.0;
                            this.pan_a = (0.0, 0.0);
                            this.pan_b = (0.0, 0.0);
                            this.compare_zoom_b = 1.0;
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_btn("btn-zin", "icons/zoom-in.svg", p, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.zoom_scale = (this.zoom_scale * 1.25).min(16.0);
                                cx.notify();
                            }),
                        ),
                    )
                    .when(has_img, |d| {
                        d.child(
                            icon_btn("btn-editor", "icons/sliders.svg", p, self.editor_open)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editor_open = !this.editor_open;
                                    this.settings_open = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            icon_btn("btn-rot", "icons/rotate.svg", p, (self.adj.rotation % 4) != 0)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.rotate_by(1, cx);
                                })),
                        )
                        .child(
                            icon_btn("btn-crop", "icons/crop.svg", p, self.crop_mode).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.cancel_stage_drags();
                                    this.crop_mode = !this.crop_mode;
                                    if this.crop_mode {
                                        this.draw_mode = false;
                                        this.eyedropper_mode = false;
                                        this.compare_mode = false;
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            icon_btn("btn-draw", "icons/pencil.svg", p, self.draw_mode).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.cancel_stage_drags();
                                    this.draw_mode = !this.draw_mode;
                                    if this.draw_mode {
                                        this.crop_mode = false;
                                        this.eyedropper_mode = false;
                                        this.compare_mode = false;
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            icon_btn("btn-eye", "icons/eyedropper.svg", p, self.eyedropper_mode)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_stage_drags();
                                    this.eyedropper_mode = !this.eyedropper_mode;
                                    if this.eyedropper_mode {
                                        this.crop_mode = false;
                                        this.compare_mode = false;
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        icon_btn(
                            "btn-play",
                            if self.slideshow_active {
                                "icons/pause.svg"
                            } else {
                                "icons/play.svg"
                            },
                            p,
                            self.slideshow_active,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_slideshow(cx))),
                    )
                    .child(
                        icon_btn(
                            "btn-fs",
                            if self.fullscreen {
                                "icons/minimize.svg"
                            } else {
                                "icons/fullscreen.svg"
                            },
                            p,
                            self.fullscreen,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.toggle_fullscreen();
                            this.fullscreen = !this.fullscreen;
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_btn("btn-info", "icons/info.svg", p, self.config.show_info).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.config.show_info = !this.config.show_info;
                                this.sync_metadata();
                                this.save_cfg();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        icon_btn("btn-settings", "icons/settings.svg", p, self.settings_open)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings_open = !this.settings_open;
                                this.context_menu_pos = None;
                                cx.notify();
                            })),
                    ),
                    )
                    .child(div().flex_shrink_0().w(px(1.0)).h(px(22.0)).mx_1().bg(rgb(p.border)))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .h_full()
                            .child(
                                div()
                                    .id("win-min")
                                    .w(px(44.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .window_control_area(WindowControlArea::Min)
                                    .hover(|s| s.bg(rgb(p.btn_hover)))
                                    .child(svg_icon("icons/win-min.svg", 15.0, p.text)),
                            )
                            .child(
                                div()
                                    .id("win-max")
                                    .w(px(44.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .window_control_area(WindowControlArea::Max)
                                    .hover(|s| s.bg(rgb(p.btn_hover)))
                                    .child(svg_icon(
                                        if is_max {
                                            "icons/win-restore.svg"
                                        } else {
                                            "icons/win-max.svg"
                                        },
                                        13.0,
                                        p.text,
                                    )),
                            )
                            .child(
                                div()
                                    .id("win-close")
                                    .w(px(44.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0xe81123)))
                                    .on_click(cx.listener(|_, _, window, _| {
                                        window.remove_window();
                                    }))
                                    .child(svg_icon("icons/win-close.svg", 15.0, p.text)),
                            ),
                    ),
            )
    }

    fn render_settings_popover(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("settings-backdrop")
            .absolute()
            .top(px(52.0))
            .left_0()
            .right_0()
            .bottom_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("settings-card")
                    .absolute()
                    .top(px(10.0))
                    .right(px(16.0))
                    .w(px(320.0))
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_2p5()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child("Ajustes"),
                            )
                            .child(
                                div()
                                    .id("close-settings")
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(p.btn_hover)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open = false;
                                        cx.notify();
                                    }))
                                    .child(svg_icon("icons/x.svg", 14.0, p.muted)),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(div().text_xs().text_color(rgb(p.muted)).child("Tema"))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_1p5()
                                            .child(
                                                theme::theme_card_btn(
                                                    "t-emerald",
                                                    "app-icon.png",
                                                    "Esmeralda",
                                                    p,
                                                    self.config.ui_theme == UiTheme::EmeraldRock,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.config.ui_theme = UiTheme::EmeraldRock;
                                                    theme::apply_window_icon(window, UiTheme::EmeraldRock);
                                                    this.save_cfg();
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                theme::theme_card_btn(
                                                    "t-warm",
                                                    "app-icon-warm.png",
                                                    "Ámbar",
                                                    p,
                                                    self.config.ui_theme == UiTheme::WarmEditorial,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.config.ui_theme = UiTheme::WarmEditorial;
                                                    theme::apply_window_icon(window, UiTheme::WarmEditorial);
                                                    this.save_cfg();
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                theme::theme_card_btn(
                                                    "t-neon",
                                                    "app-icon-neon.png",
                                                    "Neón",
                                                    p,
                                                    self.config.ui_theme == UiTheme::CyberNeon,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.config.ui_theme = UiTheme::CyberNeon;
                                                    theme::apply_window_icon(window, UiTheme::CyberNeon);
                                                    this.save_cfg();
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_1p5()
                                            .child(
                                                theme::theme_card_btn(
                                                    "t-crimson",
                                                    "app-icon-crimson.png",
                                                    "Carmesí",
                                                    p,
                                                    self.config.ui_theme == UiTheme::CrimsonVelvet,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.config.ui_theme = UiTheme::CrimsonVelvet;
                                                    theme::apply_window_icon(window, UiTheme::CrimsonVelvet);
                                                    this.save_cfg();
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                theme::theme_card_btn(
                                                    "t-amethyst",
                                                    "app-icon-amethyst.png",
                                                    "Amatista",
                                                    p,
                                                    self.config.ui_theme == UiTheme::RoyalAmethyst,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.config.ui_theme = UiTheme::RoyalAmethyst;
                                                    theme::apply_window_icon(window, UiTheme::RoyalAmethyst);
                                                    this.save_cfg();
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                theme::theme_card_btn(
                                                    "t-gold",
                                                    "app-icon-gold.png",
                                                    "Oro",
                                                    p,
                                                    self.config.ui_theme == UiTheme::SolarGold,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.config.ui_theme = UiTheme::SolarGold;
                                                    theme::apply_window_icon(window, UiTheme::SolarGold);
                                                    this.save_cfg();
                                                    cx.notify();
                                                })),
                                            ),
                                    ),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                toggle_row("sw-strip", "Tira de miniaturas (T)", self.config.show_filmstrip, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.show_filmstrip = !this.config.show_filmstrip;
                                        this.save_cfg();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle_row("sw-info", "Panel de información (I)", self.config.show_info, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.show_info = !this.config.show_info;
                                        this.sync_metadata();
                                        this.save_cfg();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle_row("sw-meta", "Metadatos ocultos en Info", self.config.show_metadata, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.show_metadata = !this.config.show_metadata;
                                        this.sync_metadata();
                                        this.save_cfg();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle_row("sw-lockz", "Fijar zoom al cambiar (Z)", self.config.lock_zoom_across_images, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.lock_zoom_across_images = !this.config.lock_zoom_across_images;
                                        this.save_cfg();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle_row("sw-del", "Confirmar al borrar", self.config.confirm_delete, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.confirm_delete = !this.config.confirm_delete;
                                        this.save_cfg();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(div().text_xs().text_color(rgb(p.muted)).child("Presentación (segundos)"))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_1p5()
                                    .children([1u64, 2, 3, 5, 10].into_iter().map(|s| {
                                        pill_choice(
                                            ("sl", s as usize),
                                            format!("{s}s"),
                                            p,
                                            self.config.slideshow_secs == s,
                                        )
                                        .flex_1()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.config.slideshow_secs = s;
                                            this.save_cfg();
                                            cx.notify();
                                        }))
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .child(
                                pill_choice(
                                    "btn-bg-cycle",
                                    format!("Fondo: {}", self.config.canvas_bg.label()),
                                    p,
                                    false,
                                )
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.config.canvas_bg = this.config.canvas_bg.next();
                                    this.save_cfg();
                                    cx.notify();
                                })),
                            )
                            .child(
                                pill_choice(
                                    "btn-wheel-cycle",
                                    self.config.wheel_mode.label(),
                                    p,
                                    false,
                                )
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.config.wheel_mode = this.config.wheel_mode.toggle();
                                    this.save_cfg();
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
                    .child(
                        icon_label_btn(
                            "set-editor",
                            "icons/sliders.svg",
                            if self.editor_open {
                                "Cerrar editor rápido (E)"
                            } else {
                                "Editor rápido (E)"
                            },
                            p,
                            self.editor_open,
                        )
                        .justify_center()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.editor_open = !this.editor_open;
                            this.settings_open = false;
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_label_btn(
                            "set-shortcuts",
                            "icons/info.svg",
                            "Atajos de teclado (F1)",
                            p,
                            self.shortcuts_open,
                        )
                        .justify_center()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shortcuts_open = true;
                            this.settings_open = false;
                            cx.notify();
                        })),
                    ),
            )
    }

    fn render_shortcuts_dialog(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let section = |title: &'static str, rows: &'static [(&'static str, &'static str)]| {
            div()
                .flex_1()
                .min_w_0()
                .p_3()
                .rounded(px(10.0))
                .bg(rgb(p.bg))
                .border_1()
                .border_color(rgb(p.border))
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.accent))
                        .pb_1()
                        .child(title),
                )
                .children(rows.iter().map(|(keys, desc)| {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .py_0p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(p.text))
                                .child(*desc),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(5.0))
                                .bg(rgb(p.btn_bg))
                                .border_1()
                                .border_color(rgb(p.border))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(p.muted))
                                .child(*keys),
                        )
                }))
        };

        div()
            .id("shortcuts-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.shortcuts_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("shortcuts-card")
                    .w(px(680.0))
                    .max_w_full()
                    .mx_4()
                    .p_5()
                    .rounded(px(14.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(svg_icon("icons/info.svg", 16.0, p.accent))
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(p.text))
                                            .child("Atajos de teclado"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("shortcuts-close")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(p.btn_hover)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.shortcuts_open = false;
                                        cx.notify();
                                    }))
                                    .child(svg_icon("icons/x.svg", 14.0, p.muted)),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(section(
                                "Navegación y vistas",
                                &[
                                    ("← / → · A / D", "Foto anterior / siguiente"),
                                    ("Espacio", "Siguiente foto"),
                                    ("Inicio / Fin", "Primera / última foto"),
                                    ("G", "Galería de miniaturas"),
                                    ("T", "Tira de miniaturas"),
                                    ("P / F5", "Presentación automática"),
                                    ("F11", "Pantalla completa"),
                                    ("H", "Ocultar / mostrar barras"),
                                ],
                            ))
                            .child(section(
                                "Herramientas y edición",
                                &[
                                    ("K", "Recortar imagen"),
                                    ("M", "Pincel, formas y goma"),
                                    ("Q", "Cuentagotas (#HEX)"),
                                    ("E", "Editor rápido"),
                                    ("V", "Comparar lado a lado"),
                                    ("R / L", "Rotar derecha / izquierda"),
                                    ("Ctrl+Z / Y", "Deshacer / rehacer"),
                                ],
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(section(
                                "Archivo y portapapeles",
                                &[
                                    ("O", "Abrir imagen"),
                                    ("Ctrl+S", "Guardar / exportar como"),
                                    ("Ctrl+Shift+C", "Copiar imagen"),
                                    ("Ctrl+C", "Copiar ruta"),
                                    ("Ctrl+V", "Pegar imagen"),
                                    ("F2", "Renombrar archivo"),
                                    ("Supr", "Enviar a la papelera"),
                                ],
                            ))
                            .child(section(
                                "Paneles y ratón",
                                &[
                                    ("I", "Información y metadatos"),
                                    ("S", "Ajustes"),
                                    ("F1", "Ver / ocultar atajos"),
                                    ("Esc", "Cerrar modo o panel"),
                                    ("Rueda", "Zoom (Ctrl+rueda: foto)"),
                                    ("Arrastrar", "Mover imagen con zoom"),
                                    ("Clic derecho", "Menú contextual"),
                                ],
                            )),
                    ),
            )
    }

    fn render_context_menu(&self, pos: Point<Pixels>, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let has_img = !self.files.is_empty();
        div()
            .id("ctx-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.context_menu_pos = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("ctx-card")
                    .absolute()
                    .left(pos.x)
                    .top(pos.y)
                    .w(px(268.0))
                    .p_2()
                    .rounded(px(12.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .when(has_img, |d| {
                        d.child(
                            menu_row("cm-copy-img", "icons/copy.svg", "Copiar imagen", "Ctrl+Shift+C", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu_pos = None;
                                    this.copy_current_image(cx);
                                })),
                        )
                        .child(
                            menu_row("cm-paste", "icons/image.svg", "Pegar imagen", "Ctrl+V", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu_pos = None;
                                    this.paste_image(cx);
                                })),
                        )
                        .child(
                            menu_row("cm-path", "icons/folder.svg", "Copiar ruta", "Ctrl+C", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(pb) = this.files.get(this.current) {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            pb.to_string_lossy().into_owned(),
                                        ));
                                        this.set_toast("Ruta copiada", cx);
                                    }
                                    this.context_menu_pos = None;
                                })),
                        )
                        .child(
                            menu_row("cm-name", "icons/copy.svg", "Copiar nombre", "", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(pb) = this.files.get(this.current) {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            file_name_str(pb),
                                        ));
                                        this.set_toast("Nombre copiado", cx);
                                    }
                                    this.context_menu_pos = None;
                                })),
                        )
                        .child(div().w_full().h(px(1.0)).my_1().bg(rgb(p.border)))
                        .child(
                            menu_row("cm-save", "icons/save.svg", "Exportar como...", "Ctrl+S", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu_pos = None;
                                    this.save_current_as(cx);
                                })),
                        )
                        .child(
                            menu_row("cm-exp", "icons/folder.svg", "Abrir en Explorador", "", p, false)
                                .on_click(cx.listener(|this, _, _, _| {
                                    if let Some(pb) = this.files.get(this.current) {
                                        reveal_in_explorer(pb);
                                    }
                                    this.context_menu_pos = None;
                                })),
                        )
                        .child(
                            menu_row("cm-crop", "icons/crop.svg", "Recortar imagen", "K", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_stage_drags();
                                    this.crop_mode = !this.crop_mode;
                                    this.draw_mode = false;
                                    this.eyedropper_mode = false;
                                    this.context_menu_pos = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            menu_row("cm-draw", "icons/pencil.svg", "Pincel / formas", "M", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_stage_drags();
                                    this.draw_mode = !this.draw_mode;
                                    this.crop_mode = false;
                                    this.eyedropper_mode = false;
                                    this.context_menu_pos = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            menu_row("cm-eye", "icons/eyedropper.svg", "Cuentagotas de color", "Q", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_stage_drags();
                                    this.eyedropper_mode = !this.eyedropper_mode;
                                    this.crop_mode = false;
                                    this.context_menu_pos = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            menu_row("cm-cmp", "icons/compare.svg", "Comparar con otra foto...", "V", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_compare_picker(cx);
                                })),
                        )
                        .child(
                            menu_row("cm-edit", "icons/sliders.svg", "Editor rápido", "E", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editor_open = !this.editor_open;
                                    this.context_menu_pos = None;
                                    cx.notify();
                                })),
                        )
                        .child(div().w_full().h(px(1.0)).my_1().bg(rgb(p.border)))
                        .child(
                            menu_row("cm-ren", "icons/pencil.svg", "Renombrar...", "F2", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(pb) = this.files.get(this.current) {
                                        this.rename_text = file_name_str(pb);
                                        this.rename_open = true;
                                    }
                                    this.context_menu_pos = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            menu_row("cm-move", "icons/folder.svg", "Mover a carpeta...", "", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu_pos = None;
                                    this.transfer_current(true, cx);
                                })),
                        )
                        .child(
                            menu_row("cm-copy-dir", "icons/copy.svg", "Copiar a carpeta...", "", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu_pos = None;
                                    this.transfer_current(false, cx);
                                })),
                        )
                        .child(div().w_full().h(px(1.0)).my_1().bg(rgb(p.border)))
                        .child(
                            menu_row("cm-del", "icons/trash.svg", "Enviar a papelera", "Supr", p, true)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu_pos = None;
                                    this.request_delete(cx);
                                })),
                        )
                    })
                    .when(!has_img, |d| {
                        d.child(
                            menu_row("cm-paste-empty", "icons/image.svg", "Pegar imagen", "Ctrl+V", p, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu_pos = None;
                                    this.paste_image(cx);
                                })),
                        )
                    }),
            )
    }

    fn render_editor_panel(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ex = if self.editor_pos.0 < 0.0 {
            (f32::from(window.viewport_size().width) - 306.0).max(16.0)
        } else {
            self.editor_pos.0
        };
        let ey = self.editor_pos.1;
        div()
            .id("editor-card")
            .absolute()
            .left(px(ex))
            .top(px(ey))
            .w(px(290.0))
            .p_4()
            .rounded(px(14.0))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.border))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_3()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("editor-drag-hdr")
                    .cursor_grab()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                            this.panel_drag = Some((PanelDrag::EditorMove, ev.position, (ex, ey)));
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(svg_icon("icons/sliders.svg", 15.0, p.accent))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child("Editor rápido"),
                            ),
                    )
                    .child(
                        div()
                            .id("close-editor")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(p.btn_hover)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor_open = false;
                                cx.notify();
                            }))
                            .child(svg_icon("icons/x.svg", 13.0, p.muted)),
                    ),
            )
            .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
            .child(self.adj_row("Brillo", self.adj.brightness, p, "b", cx))
            .child(self.adj_row("Contraste", self.adj.contrast, p, "c", cx))
            .child(self.adj_row("Saturación", self.adj.saturation, p, "s", cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        pill_choice("ed-fh", "Espejo H", p, self.adj.flip_h)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.adj.flip_h = !this.adj.flip_h;
                                this.rebuild_preview(cx);
                            })),
                    )
                    .child(
                        pill_choice("ed-fv", "Espejo V", p, self.adj.flip_v)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.adj.flip_v = !this.adj.flip_v;
                                this.rebuild_preview(cx);
                            })),
                    ),
            )
            .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        pill_choice("ed-reset", "Restablecer", p, false)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.adj = ImageAdjustments::default();
                                this.preview_image = None;
                                this.eyedropper_cache = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        pill_choice("ed-copy", "Copiar", p, true)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_current_image(cx);
                            })),
                    )
                    .child(
                        pill_choice("ed-save", "Guardar", p, false)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_current_as(cx);
                            })),
                    ),
            )
    }

    fn adj_row(
        &self,
        label: &'static str,
        val: f32,
        p: Palette,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pct = ((val + 100.0) / 200.0).clamp(0.0, 1.0);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(rgb(p.muted)).child(label))
                    .child(
                        div()
                            .text_color(rgb(p.text))
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("{val:+.0}")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        pill_choice((key, 0usize), "−", p, false).w(px(28.0)).on_click(
                            cx.listener(move |this, _, _, cx| {
                                match key {
                                    "b" => this.adj.brightness = (this.adj.brightness - 15.0).clamp(-100.0, 100.0),
                                    "c" => this.adj.contrast = (this.adj.contrast - 15.0).clamp(-100.0, 100.0),
                                    _ => this.adj.saturation = (this.adj.saturation - 20.0).clamp(-100.0, 100.0),
                                }
                                this.rebuild_preview(cx);
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id(("adj-sl", key.as_bytes()[0] as usize))
                            .relative()
                            .flex_1()
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let ch = key.chars().next().unwrap_or('b');
                                    this.panel_drag =
                                        Some((PanelDrag::EditorSlide(ch), ev.position, (0.0, 0.0)));
                                    if this.adj_bar_width > 1.0 {
                                        let t = ((f32::from(ev.position.x) - this.adj_bar_origin_x)
                                            / this.adj_bar_width)
                                            .clamp(0.0, 1.0);
                                        let nv = (-100.0 + t * 200.0).round();
                                        match ch {
                                            'b' => this.adj.brightness = nv,
                                            'c' => this.adj.contrast = nv,
                                            _ => this.adj.saturation = nv,
                                        }
                                        cx.notify();
                                    }
                                }),
                            )
                            .child(
                                canvas(
                                    {
                                        let view = cx.entity().clone();
                                        move |bounds, _, cx| {
                                            let _ = view.update(cx, |this, _| {
                                                this.adj_bar_origin_x = f32::from(bounds.origin.x);
                                                this.adj_bar_width =
                                                    f32::from(bounds.size.width).max(1.0);
                                            });
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(6.0))
                                    .rounded(px(999.0))
                                    .bg(rgb(p.border))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .w(relative(pct))
                                            .h_full()
                                            .rounded(px(999.0))
                                            .bg(rgb(p.accent)),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(relative(pct))
                                    .ml(px(-5.0))
                                    .w(px(11.0))
                                    .h(px(11.0))
                                    .rounded(px(999.0))
                                    .bg(rgb(p.text))
                                    .border_2()
                                    .border_color(rgb(p.accent))
                                    .shadow_sm(),
                            ),
                    )
                    .child(
                        pill_choice((key, 1usize), "+", p, false).w(px(28.0)).on_click(
                            cx.listener(move |this, _, _, cx| {
                                match key {
                                    "b" => this.adj.brightness = (this.adj.brightness + 15.0).clamp(-100.0, 100.0),
                                    "c" => this.adj.contrast = (this.adj.contrast + 15.0).clamp(-100.0, 100.0),
                                    _ => this.adj.saturation = (this.adj.saturation + 20.0).clamp(-100.0, 100.0),
                                }
                                this.rebuild_preview(cx);
                            }),
                        ),
                    ),
            )
    }

    fn render_crop_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let aspects = [
            CropAspect::Free,
            CropAspect::R1x1,
            CropAspect::R16x9,
            CropAspect::R4x3,
            CropAspect::R9x16,
        ];
        div()
            .absolute()
            .top(px(62.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("crop-bar-card")
                    .px_3()
                    .py_2()
                    .rounded(px(12.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1p5()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(aspects.into_iter().enumerate().map(|(i, asp)| {
                        pill_choice(("asp", i), asp.label(), p, self.crop_aspect == asp).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.crop_aspect = asp;
                                cx.notify();
                            }),
                        )
                    }))
                    .child(div().w(px(1.0)).h(px(20.0)).mx_1().bg(rgb(p.border)))
                    .child(
                        icon_btn("crop-undo", "icons/undo.svg", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))),
                    )
                    .child(
                        pill_choice("crop-copy", "Copiar", p, true)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_current_image(cx))),
                    )
                    .child(
                        pill_choice("crop-save", "Guardar", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.save_current_as(cx))),
                    )
                    .child(
                        pill_choice("crop-close", "Cerrar", p, false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.crop_mode = false;
                                this.crop_rect = None;
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    fn render_draw_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = [
            ("icons/pencil.svg", DrawTool::Freehand),
            ("icons/line.svg", DrawTool::Line),
            ("icons/arrow.svg", DrawTool::Arrow),
            ("icons/square.svg", DrawTool::Rect),
        ];
        let colors: [u32; 8] = [
            0xf84848, 0xfb923c, 0xfacc15, 0x4ade80, 0x38bdf8, 0xc084fc, 0xf8fafc, 0x121216,
        ];
        let frac = ((self.draw_thickness - 1.0) / 39.0).clamp(0.0, 1.0);
        let slider_w = 110.0_f32;
        let knob_x = (slider_w * frac - 6.0).clamp(0.0, slider_w - 12.0);
        let dot_d = (self.draw_thickness * 0.72).clamp(4.0, 22.0);

        div()
            .absolute()
            .top(px(62.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("draw-bar-card")
                    .px_3()
                    .py_2()
                    .rounded(px(12.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // 6 iconos SVG nítidos: Lápiz, Línea, Flecha, Rectángulo, Goma y Cuentagotas
                    .children(tools.into_iter().enumerate().map(|(i, (icon, tool))| {
                        icon_btn(
                            ("dt", i),
                            icon,
                            p,
                            !self.eyedropper_mode && !self.eraser_mode && self.draw_tool == tool,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.draw_tool = tool;
                            this.eyedropper_mode = false;
                            this.eraser_mode = false;
                            cx.notify();
                        }))
                    }))
                    .child(
                        icon_btn("dt-eraser", "icons/eraser.svg", p, self.eraser_mode).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.eraser_mode = !this.eraser_mode;
                                if this.eraser_mode {
                                    this.eyedropper_mode = false;
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        icon_btn("dt-eye", "icons/eyedropper.svg", p, self.eyedropper_mode)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.eyedropper_mode = !this.eyedropper_mode;
                                if this.eyedropper_mode {
                                    this.eraser_mode = false;
                                    this.ensure_eyedropper_cache();
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(1.0)).h(px(22.0)).bg(rgb(p.border)))
                    // 8 colores circulares
                    .children(colors.into_iter().enumerate().map(|(i, c)| {
                        let sel = self.draw_color == c;
                        div()
                            .id(("dc", i))
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(999.0))
                            .bg(rgb(c))
                            .border_2()
                            .border_color(rgb(if sel { p.accent } else { p.border }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.draw_color = c;
                                cx.notify();
                            }))
                    }))
                    .child(div().w(px(1.0)).h(px(22.0)).bg(rgb(p.border)))
                    // Deslizador de grosor + vista previa circular en vivo
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("thickness-slider")
                                    .relative()
                                    .w(px(slider_w))
                                    .h(px(22.0))
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                            this.panel_drag = Some((
                                                PanelDrag::ThicknessSlide,
                                                ev.position,
                                                (this.draw_thickness, 0.0),
                                            ));
                                            if this.thickness_bar_width > 1.0 {
                                                let t = ((f32::from(ev.position.x)
                                                    - this.thickness_bar_origin_x)
                                                    / this.thickness_bar_width)
                                                    .clamp(0.0, 1.0);
                                                this.draw_thickness = (1.0 + t * 39.0).round();
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .child(
                                        canvas(
                                            {
                                                let view = cx.entity().clone();
                                                move |bounds, _, cx| {
                                                    let _ = view.update(cx, |this, _| {
                                                        this.thickness_bar_origin_x =
                                                            f32::from(bounds.origin.x);
                                                        this.thickness_bar_width =
                                                            f32::from(bounds.size.width).max(1.0);
                                                    });
                                                }
                                            },
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .size_full(),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(5.0))
                                            .rounded(px(999.0))
                                            .bg(rgb(p.border))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .w(relative(frac))
                                                    .h_full()
                                                    .rounded(px(999.0))
                                                    .bg(rgb(p.accent)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(knob_x))
                                            .w(px(12.0))
                                            .h(px(12.0))
                                            .rounded(px(999.0))
                                            .bg(rgb(p.text))
                                            .border_2()
                                            .border_color(rgb(p.accent))
                                            .shadow_sm(),
                                    ),
                            )
                            // Vista previa en vivo del grosor y color
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(7.0))
                                    .bg(rgb(p.bar))
                                    .border_1()
                                    .border_color(rgb(p.border))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .w(px(dot_d))
                                            .h(px(dot_d))
                                            .rounded(px(999.0))
                                            .bg(rgb(self.draw_color)),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(32.0))
                                    .text_xs()
                                    .text_color(rgb(p.muted))
                                    .child(format!("{:.0}px", self.draw_thickness)),
                            ),
                    )
                    .child(div().w(px(1.0)).h(px(22.0)).bg(rgb(p.border)))
                    .child(
                        icon_btn("dr-undo", "icons/undo.svg", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))),
                    )
                    .child(
                        icon_btn("dr-redo", "icons/redo.svg", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.redo_last(cx))),
                    )
                    .child(
                        icon_btn("dr-clear", "icons/trash.svg", p, false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.draw_strokes.clear();
                                this.draw_redo.clear();
                                this.save_current_strokes();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        pill_choice("dr-copy", "Copiar", p, true)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_current_image(cx))),
                    )
                    .child(
                        pill_choice("dr-save", "Guardar", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.save_current_as(cx))),
                    )
                    .child(
                        pill_choice("dr-close", "Cerrar", p, false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.draw_mode = false;
                                this.draw_active = false;
                                this.save_current_strokes();
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    fn render_eyedropper_badge(&self, p: Palette) -> impl IntoElement {
        let Some((r, g, b, pos)) = self.hovered_color else {
            return div().into_any_element();
        };
        let hex_num = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        let hex_str = format!("#{r:02X}{g:02X}{b:02X}");
        let rgb_str = format!("rgb({r}, {g}, {b})");
        div()
            .absolute()
            .left(pos.x + px(18.0))
            .top(pos.y + px(18.0))
            .p_2()
            .rounded(px(10.0))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.border))
            .shadow_lg()
            .flex()
            .flex_row()
            .items_center()
            .gap_2p5()
            .child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(6.0))
                    .bg(rgb(hex_num))
                    .border_1()
                    .border_color(rgb(p.border)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(p.text))
                            .child(hex_str),
                    )
                    .child(div().text_xs().text_color(rgb(p.muted)).child(rgb_str)),
            )
            .into_any_element()
    }

    fn render_compare_bar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let b_name = self
            .compare_path
            .as_ref()
            .map(|pb| file_name_str(pb))
            .unwrap_or_else(|| "Sin elegir".to_string());

        div()
            .absolute()
            .top(px(62.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(12.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(rgb(p.accent)).child(format!("B: {b_name}")))
                    .child(
                        pill_choice(
                            "cmp-sync",
                            if self.compare_sync { "Sincr.: Sí" } else { "Sincr.: No" },
                            p,
                            self.compare_sync,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.compare_sync = !this.compare_sync;
                            cx.notify();
                        })),
                    )
                    .child(
                        pill_choice("cmp-pick", "Elegir B...", p, true)
                            .on_click(cx.listener(|this, _, _, cx| this.start_compare_picker(cx))),
                    )
                    .child(
                        pill_choice("cmp-exit", "Salir", p, false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.compare_mode = false;
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    fn render_info_card(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(path) = self.files.get(self.current) else {
            return div().into_any_element();
        };
        let size_txt = self
            .current_file_size
            .map(format_bytes)
            .unwrap_or_else(|| "—".to_string());
        let folder_txt = path
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("—")
            .to_string();
        let dims_txt = if self.current_img_dims.0 > 1 || self.current_img_dims.1 > 1 {
            format!("{} × {} px", self.current_img_dims.0, self.current_img_dims.1)
        } else {
            "—".to_string()
        };

        div()
            .id("info-card")
            .absolute()
            .left(px(self.info_pos.0))
            .top(px(self.info_pos.1))
            .w(px(self.info_size.0))
            .h(px(self.info_size.1))
            .p_4()
            .rounded(px(14.0))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.border))
            .shadow_lg()
            .cursor_grab()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.panel_drag = Some((PanelDrag::InfoMove, ev.position, this.info_pos));
                }),
            )
            .child(
                div()
                    .id("info-drag-hdr")
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .truncate()
                            .child(file_name_str(path)),
                    )
                    .child(
                        div()
                            .id("close-info")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(p.btn_hover)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.show_info = false;
                                this.save_cfg();
                                cx.notify();
                            }))
                            .child(svg_icon("icons/x.svg", 13.0, p.muted)),
                    ),
            )
            .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_xs()
                    .child(Self::info_row("Índice", format!("{} / {}", self.current + 1, self.files.len()), p))
                    .child(Self::info_row("Resolución", dims_txt, p))
                    .child(Self::info_row("Formato", ext_upper(path), p))
                    .child(Self::info_row("Tamaño", size_txt, p))
                    .child(Self::info_row("Carpeta", folder_txt, p))
                    .child(Self::info_row("Rotación", format!("{}°", (self.adj.rotation as u16) * 90), p))
                    .child(Self::info_row("Zoom", format!("{:.0}%", self.zoom_scale * 100.0), p)),
            )
            .when(self.config.show_metadata, |d| {
                d.child(div().w_full().h(px(1.0)).my_1().bg(rgb(p.border)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.accent))
                                    .child("Metadatos"),
                            )
                            .when(!self.meta_entries.is_empty(), |hd| {
                                hd.child(
                                    div()
                                        .id("copy-meta")
                                        .w(px(24.0))
                                        .h(px(24.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(p.btn_hover)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let txt = this
                                                .meta_entries
                                                .iter()
                                                .map(|(k, v)| format!("{k}: {v}"))
                                                .collect::<Vec<_>>()
                                                .join("\n");
                                            cx.write_to_clipboard(ClipboardItem::new_string(txt));
                                            this.set_toast("Metadatos copiados", cx);
                                        }))
                                        .child(svg_icon("icons/copy.svg", 13.0, p.muted)),
                                )
                            }),
                    )
                    .child(if self.meta_entries.is_empty() {
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child("Sin metadatos ni comentarios ocultos")
                            .into_any_element()
                    } else {
                        div()
                            .id("meta-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(self.meta_entries.iter().map(|(k, v)| {
                                div()
                                    .text_xs()
                                    .flex()
                                    .flex_row()
                                    .gap_2()
                                    .child(div().text_color(rgb(p.muted)).child(format!("{k}:")))
                                    .child(div().text_color(rgb(p.text)).truncate().child(v.clone()))
                            }))
                            .into_any_element()
                    })
            })
            .child(
                div()
                    .id("info-resize-grip")
                    .absolute()
                    .right(px(2.0))
                    .bottom(px(2.0))
                    .w(px(16.0))
                    .h(px(16.0))
                    .cursor_nwse_resize()
                    .flex()
                    .items_end()
                    .justify_end()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.panel_drag = Some((PanelDrag::InfoResize, ev.position, this.info_size));
                        }),
                    )
                    .child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .border_r_2()
                            .border_b_2()
                            .border_color(rgb(p.muted)),
                    ),
            )
            .into_any_element()
    }

    fn info_row(key: &'static str, val: String, p: Palette) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .justify_between()
            .child(div().text_color(rgb(p.muted)).child(key))
            .child(div().text_color(rgb(p.text)).font_weight(FontWeight::MEDIUM).child(val))
    }

    fn render_empty(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .bg(rgb(self.canvas_bg_hex(p)))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(460.0))
                    .p_8()
                    .rounded(px(18.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .child(img(p.app_icon).w(px(64.0)).h(px(64.0)).rounded(px(16.0)).shadow_md())
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("RocaView"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(p.muted))
                            .child("Visor nativo GPU · Direct3D 11 · Rápido y limpio"),
                    )
                    .child(
                        div()
                            .pt_2()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(
                                icon_label_btn("empty-open", "icons/image.svg", "Abrir foto", p, true)
                                    .on_click(cx.listener(|this, _, _, cx| this.open_file(cx))),
                            )
                            .child(
                                icon_label_btn("empty-folder", "icons/folder.svg", "Abrir carpeta", p, false)
                                    .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))),
                            )
                            .child(
                                icon_label_btn("empty-paste", "icons/copy.svg", "Pegar", p, false)
                                    .on_click(cx.listener(|this, _, _, cx| this.paste_image(cx))),
                            ),
                    ),
            )
    }

    fn render_gallery(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let filtered = self.filtered_indices();
        let search_display = if self.search_query.is_empty() {
            "Clic y escribe para buscar...".to_string()
        } else {
            self.search_query.clone()
        };

        div()
            .flex_1()
            .w_full()
            .min_h_0()
            .bg(rgb(self.canvas_bg_hex(p)))
            .flex()
            .flex_col()
            // Barra de búsqueda, OCR, IA y ordenación
            .child(
                div()
                    .w_full()
                    .px_5()
                    .py_3()
                    .bg(rgb(p.bar))
                    .border_b_1()
                    .border_color(rgb(p.border))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("gal-search")
                            .w(px(280.0))
                            .h(px(32.0))
                            .px_3()
                            .rounded(px(8.0))
                            .bg(rgb(p.panel))
                            .border_1()
                            .border_color(rgb(if self.search_focused { p.accent } else { p.border }))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search_focused = true;
                                cx.notify();
                            }))
                            .child(svg_icon("icons/search.svg", 14.0, p.muted))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(if self.search_query.is_empty() { p.muted } else { p.text }))
                                    .truncate()
                                    .child(search_display),
                            ),
                    )
                    .when(!self.search_query.is_empty() || self.ai_filter.is_some(), |d| {
                        d.child(
                            pill_choice("gal-clear", "Limpiar", p, false).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.search_query.clear();
                                    this.ai_filter = None;
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .child(div().flex_1())
                    .children([SortMode::Name, SortMode::Date, SortMode::Size].into_iter().enumerate().map(|(si, m)| {
                        let active = self.sort_mode == m;
                        pill_choice(("sort", si), m.label(), p, active).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let asc = if active { !this.sort_asc } else { true };
                                this.apply_sort(m, asc, cx);
                            }),
                        )
                    }))
                    .child(
                        pill_choice("sort-dir", if self.sort_asc { "↑" } else { "↓" }, p, false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let m = this.sort_mode;
                                this.apply_sort(m, !this.sort_asc, cx);
                            })),
                    ),
            )
            // Cuadrícula desplazable de tarjetas Contain sin recortar
            .child(
                div()
                    .id("gallery-scroll")
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_4()
                            .children(filtered.into_iter().map(|idx| {
                                let path = &self.files[idx];
                                let is_active = idx == self.current;
                                let border = if is_active { p.accent } else { p.border };
                                let name = file_name_str(path);
                                let thumb = self.bg_cache.get_thumb(path);

                                div()
                                    .id(("gal", idx))
                                    .w(px(176.0))
                                    .h(px(176.0))
                                    .p_2()
                                    .rounded(px(12.0))
                                    .bg(rgb(p.panel))
                                    .border_1()
                                    .border_color(rgb(border))
                                    .shadow_sm()
                                    .cursor_pointer()
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .gap_1p5()
                                    .hover(|s| s.bg(rgb(p.btn_hover)).border_color(rgb(p.accent)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.current = idx;
                                        this.grid_mode = false;
                                        this.reset_image_state();
                                        this.sync_metadata();
                                        this.schedule_preload(cx);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex_1()
                                            .min_h_0()
                                            .p_2()
                                            .rounded(px(8.0))
                                            .overflow_hidden()
                                            .bg(rgb(p.bar))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when_some(thumb, |d, t| {
                                                d.child(
                                                    img(ImageSource::Render(t))
                                                        .max_w_full()
                                                        .max_h_full()
                                                        .object_fit(ObjectFit::Contain),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(if is_active { p.accent } else { p.text }))
                                            .truncate()
                                            .px_1()
                                            .child(name),
                                    )
                            })),
                    ),
            )
    }

    fn render_stage(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let current_src: Option<ImageSource> = self
            .preview_image
            .clone()
            .map(ImageSource::Render)
            .or_else(|| {
                self.files.get(self.current).and_then(|cp| {
                    self.bg_cache
                        .get_full(cp)
                        .map(|(img, _)| ImageSource::Render(img))
                        .or_else(|| Some(ImageSource::from(cp.clone())))
                })
            });
        let z = self.zoom_scale;
        let pan_a = self.pan_a;
        let pan_b = if self.compare_sync { self.pan_a } else { self.pan_b };

        let strokes_snapshot = if self.draw_mode {
            self.draw_strokes.clone()
        } else {
            Vec::new()
        };
        let crop_snapshot = if self.crop_mode { self.crop_rect } else { None };
        let img_dims = self.effective_img_dims();
        let accent_col = p.accent;
        let show_overlay = (self.crop_mode || self.draw_mode) && !self.compare_mode;

        let active_cursor = if self.eyedropper_mode || self.draw_mode || self.eraser_mode {
            CursorStyle::Crosshair
        } else if self.crop_mode {
            match self.crop_drag_mode.or(self.crop_hover_mode) {
                Some(CropDragMode::Left | CropDragMode::Right) => CursorStyle::ResizeLeftRight,
                Some(CropDragMode::Top | CropDragMode::Bottom) => CursorStyle::ResizeUpDown,
                Some(CropDragMode::TopLeft | CropDragMode::BottomRight) => {
                    CursorStyle::ResizeUpLeftDownRight
                }
                Some(CropDragMode::TopRight | CropDragMode::BottomLeft) => {
                    CursorStyle::ResizeUpRightDownLeft
                }
                Some(CropDragMode::Move) => {
                    if self.crop_drag_mode.is_some() {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    }
                }
                _ => CursorStyle::Crosshair,
            }
        } else if self.pan_drag_start.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        };

        div()
            .id("stage-canvas")
            .relative()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(self.canvas_bg_hex(p)))
            .cursor(active_cursor)
            .overflow_hidden()
            .p_8()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                this.cancel_stage_drags();
                this.context_menu_pos = Some(ev.position);
                this.settings_open = false;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                if this.eyedropper_mode {
                    this.ensure_eyedropper_cache();
                    let (raw_u, raw_v, _, _) = this.pos_to_uv_raw(ev.position);
                    if raw_u >= 0.0 && raw_u <= 1.0 && raw_v >= 0.0 && raw_v <= 1.0 {
                        if let Some(rgba) = this.eyedropper_cache.as_ref() {
                            let (r, g, b) = sample_cached_pixel(rgba, raw_u, raw_v);
                            let hex = format!("#{r:02X}{g:02X}{b:02X}");
                            this.draw_color = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                            cx.write_to_clipboard(ClipboardItem::new_string(hex.clone()));
                            this.set_toast(format!("Color copiado: {hex}"), cx);
                            this.eyedropper_mode = false;
                            this.hovered_color = None;
                        }
                    }
                    return;
                }
                if this.crop_mode {
                    let (raw_u, raw_v, zw, zh) = this.pos_to_uv_raw(ev.position);
                    let uv = (raw_u.clamp(0.0, 1.0), raw_v.clamp(0.0, 1.0));
                    let tol_u = (10.0 / zw.max(1.0)).clamp(0.008, 0.08);
                    let tol_v = (10.0 / zh.max(1.0)).clamp(0.008, 0.08);
                    let mode = if let Some(cr) = this.crop_rect {
                        Self::hit_test_crop_handle(cr, (raw_u, raw_v), tol_u, tol_v)
                    } else {
                        CropDragMode::New
                    };
                    if mode == CropDragMode::New
                        && (raw_u < -tol_u || raw_u > 1.0 + tol_u || raw_v < -tol_v || raw_v > 1.0 + tol_v)
                    {
                        return;
                    }
                    if mode != CropDragMode::New || this.crop_rect.is_some() {
                        this.crop_undo.push(this.crop_rect);
                    }
                    this.crop_drag_mode = Some(mode);
                    this.crop_drag_start = Some(uv);
                    this.crop_drag_orig = this.crop_rect;
                    if mode == CropDragMode::New {
                        this.crop_rect = Some((uv.0, uv.1, uv.0, uv.1));
                    }
                    cx.notify();
                } else if this.draw_mode && this.eraser_mode {
                    let (raw_u, raw_v, zw, zh) = this.pos_to_uv_raw(ev.position);
                    if raw_u >= 0.0 && raw_u <= 1.0 && raw_v >= 0.0 && raw_v <= 1.0 {
                        let uv = (raw_u, raw_v);
                        this.draw_active = true;
                        let tol = (this.draw_thickness * 0.004).max(10.0 / zw.min(zh).max(1.0));
                        if let Some(pos) = this.draw_strokes.iter().rposition(|st| {
                            st.points.iter().any(|p| {
                                let dx = p.0 - uv.0;
                                let dy = p.1 - uv.1;
                                (dx * dx + dy * dy).sqrt() <= tol
                            })
                        }) {
                            let removed = this.draw_strokes.remove(pos);
                            this.draw_redo.push(removed);
                            this.save_current_strokes();
                            cx.notify();
                        }
                    }
                } else if this.draw_mode {
                    let (raw_u, raw_v, _, _) = this.pos_to_uv_raw(ev.position);
                    if raw_u >= 0.0 && raw_u <= 1.0 && raw_v >= 0.0 && raw_v <= 1.0 {
                        let uv = (raw_u, raw_v);
                        this.draw_active = true;
                        this.draw_redo.clear();
                        let pts = if this.draw_tool == DrawTool::Freehand {
                            vec![uv]
                        } else {
                            vec![uv, uv]
                        };
                        this.draw_strokes.push(DrawStroke {
                            kind: this.draw_tool,
                            color: this.draw_color,
                            thickness: this.draw_thickness,
                            points: pts,
                        });
                        cx.notify();
                    }
                } else if !this.files.is_empty() && !this.eyedropper_mode {
                    let half_x = f32::from(this.last_stage_origin.x)
                        + f32::from(this.last_stage_size.width) * 0.5;
                    let is_b = this.compare_mode && !this.compare_sync && f32::from(ev.position.x) >= half_x;
                    let orig = if is_b { this.pan_b } else { this.pan_a };
                    this.pan_drag_start = Some((ev.position, orig, is_b));
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                // Si se soltó el botón fuera de la ventana (o en otro diálogo), cancelar arrastres
                if !ev.dragging()
                    && (this.pan_drag_start.is_some()
                        || this.crop_drag_mode.is_some()
                        || this.draw_active)
                {
                    if this.cancel_stage_drags() {
                        cx.notify();
                    }
                }
                if this.eyedropper_mode {
                    this.ensure_eyedropper_cache();
                    let (raw_u, raw_v, _, _) = this.pos_to_uv_raw(ev.position);
                    if raw_u >= 0.0 && raw_u <= 1.0 && raw_v >= 0.0 && raw_v <= 1.0 {
                        if let Some(rgba) = this.eyedropper_cache.as_ref() {
                            let (r, g, b) = sample_cached_pixel(rgba, raw_u, raw_v);
                            this.hovered_color = Some((r, g, b, ev.position));
                            cx.notify();
                        }
                    } else if this.hovered_color.take().is_some() {
                        cx.notify();
                    }
                    return;
                }
                if let (Some(mode), Some(start)) = (this.crop_drag_mode, this.crop_drag_start) {
                    if let Some(uv) = this.pos_to_uv(ev.position) {
                        let edims = this.effective_img_dims();
                        match mode {
                            CropDragMode::New => {
                                this.crop_rect = Some(normalize_crop(
                                    start,
                                    uv,
                                    this.crop_aspect,
                                    edims.0 as f32,
                                    edims.1 as f32,
                                ));
                            }
                            CropDragMode::Move => {
                                if let Some((u0, v0, u1, v1)) = this.crop_drag_orig {
                                    let w = u1 - u0;
                                    let h = v1 - v0;
                                    let nu0 = (u0 + (uv.0 - start.0)).clamp(0.0, (1.0 - w).max(0.0));
                                    let nv0 = (v0 + (uv.1 - start.1)).clamp(0.0, (1.0 - h).max(0.0));
                                    this.crop_rect = Some((nu0, nv0, nu0 + w, nv0 + h));
                                }
                            }
                            other => {
                                if let Some((mut u0, mut v0, mut u1, mut v1)) = this.crop_drag_orig {
                                    let min_sz = 0.02;
                                    match other {
                                        CropDragMode::Left => u0 = uv.0.clamp(0.0, u1 - min_sz),
                                        CropDragMode::Right => u1 = uv.0.clamp(u0 + min_sz, 1.0),
                                        CropDragMode::Top => v0 = uv.1.clamp(0.0, v1 - min_sz),
                                        CropDragMode::Bottom => v1 = uv.1.clamp(v0 + min_sz, 1.0),
                                        CropDragMode::TopLeft => {
                                            u0 = uv.0.clamp(0.0, u1 - min_sz);
                                            v0 = uv.1.clamp(0.0, v1 - min_sz);
                                        }
                                        CropDragMode::TopRight => {
                                            u1 = uv.0.clamp(u0 + min_sz, 1.0);
                                            v0 = uv.1.clamp(0.0, v1 - min_sz);
                                        }
                                        CropDragMode::BottomLeft => {
                                            u0 = uv.0.clamp(0.0, u1 - min_sz);
                                            v1 = uv.1.clamp(v0 + min_sz, 1.0);
                                        }
                                        CropDragMode::BottomRight => {
                                            u1 = uv.0.clamp(u0 + min_sz, 1.0);
                                            v1 = uv.1.clamp(v0 + min_sz, 1.0);
                                        }
                                        _ => {}
                                    }
                                    this.crop_rect = Some((u0, v0, u1, v1));
                                }
                            }
                        }
                        cx.notify();
                    }
                } else if this.crop_mode && this.crop_drag_mode.is_none() {
                    if let Some(cr) = this.crop_rect {
                        let (raw_u, raw_v, zw, zh) = this.pos_to_uv_raw(ev.position);
                        let tol_u = (10.0 / zw.max(1.0)).clamp(0.008, 0.08);
                        let tol_v = (10.0 / zh.max(1.0)).clamp(0.008, 0.08);
                        let hm = Self::hit_test_crop_handle(cr, (raw_u, raw_v), tol_u, tol_v);
                        if this.crop_hover_mode != Some(hm) {
                            this.crop_hover_mode = Some(hm);
                            cx.notify();
                        }
                    } else if this.crop_hover_mode.is_some() {
                        this.crop_hover_mode = None;
                        cx.notify();
                    }
                } else if this.draw_active && this.eraser_mode {
                    let (raw_u, raw_v, zw, zh) = this.pos_to_uv_raw(ev.position);
                    let uv = (raw_u.clamp(0.0, 1.0), raw_v.clamp(0.0, 1.0));
                    let tol = (this.draw_thickness * 0.004).max(10.0 / zw.min(zh).max(1.0));
                    if let Some(pos) = this.draw_strokes.iter().rposition(|st| {
                        st.points.iter().any(|p| {
                            let dx = p.0 - uv.0;
                            let dy = p.1 - uv.1;
                            (dx * dx + dy * dy).sqrt() <= tol
                        })
                    }) {
                        let removed = this.draw_strokes.remove(pos);
                        this.draw_redo.push(removed);
                        this.save_current_strokes();
                        cx.notify();
                    }
                } else if this.draw_active {
                    if let (Some(uv), Some(last)) = (this.pos_to_uv(ev.position), this.draw_strokes.last_mut()) {
                        if last.kind == DrawTool::Freehand {
                            last.points.push(uv);
                        } else if last.points.len() >= 2 {
                            let idx = last.points.len() - 1;
                            last.points[idx] = uv;
                        }
                        cx.notify();
                    }
                } else if let Some((origin, orig_pan, is_b)) = this.pan_drag_start {
                    let dx = f32::from(ev.position.x) - f32::from(origin.x);
                    let dy = f32::from(ev.position.y) - f32::from(origin.y);
                    let np = (orig_pan.0 + dx, orig_pan.1 + dy);
                    if is_b {
                        this.pan_b = np;
                    } else {
                        this.pan_a = np;
                    }
                    cx.notify();
                } else if this.files.len() > 1
                    && !this.crop_mode
                    && !this.draw_mode
                    && !this.compare_mode
                    && !this.eyedropper_mode
                {
                    let rx = f32::from(ev.position.x) - f32::from(this.last_stage_origin.x);
                    let rw = f32::from(this.last_stage_size.width);
                    let edge = if rx >= 0.0 && rx <= 72.0 {
                        -1
                    } else if rx <= rw && rx >= rw - 72.0 {
                        1
                    } else {
                        0
                    };
                    if edge != this.stage_hover_edge {
                        this.stage_hover_edge = edge;
                        cx.notify();
                    }
                } else if this.stage_hover_edge != 0 {
                    this.stage_hover_edge = 0;
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.cancel_stage_drags() {
                    cx.notify();
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.cancel_stage_drags() {
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(l) => l.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 30.0,
                };
                if dy.abs() < 0.01 {
                    return;
                }
                let zoom_action = match this.config.wheel_mode {
                    WheelMode::Zoom => !ev.modifiers.control,
                    WheelMode::Navigate => ev.modifiers.control,
                };
                if zoom_action {
                    let factor = if dy > 0.0 { 1.18 } else { 1.0 / 1.18 };
                    let stage_cx = f32::from(this.last_stage_origin.x)
                        + f32::from(this.last_stage_size.width) * 0.5;
                    let stage_cy = f32::from(this.last_stage_origin.y)
                        + f32::from(this.last_stage_size.height) * 0.5;
                    let anchor_y = f32::from(ev.position.y) - stage_cy;

                    if this.compare_mode && !this.compare_sync {
                        let half_w = f32::from(this.last_stage_size.width) * 0.5;
                        if f32::from(ev.position.x) >= stage_cx {
                            let old_z = this.compare_zoom_b;
                            let new_z = (old_z * factor).clamp(0.25, 16.0);
                            let ratio = new_z / old_z.max(0.001);
                            let anchor_x = f32::from(ev.position.x) - (stage_cx + half_w * 0.5);
                            this.pan_b.0 = anchor_x - (anchor_x - this.pan_b.0) * ratio;
                            this.pan_b.1 = anchor_y - (anchor_y - this.pan_b.1) * ratio;
                            this.compare_zoom_b = new_z;
                        } else {
                            let old_z = this.zoom_scale;
                            let new_z = (old_z * factor).clamp(0.25, 16.0);
                            let ratio = new_z / old_z.max(0.001);
                            let anchor_x = f32::from(ev.position.x) - (stage_cx - half_w * 0.5);
                            this.pan_a.0 = anchor_x - (anchor_x - this.pan_a.0) * ratio;
                            this.pan_a.1 = anchor_y - (anchor_y - this.pan_a.1) * ratio;
                            this.zoom_scale = new_z;
                        }
                    } else {
                        let old_z = this.zoom_scale;
                        let new_z = (old_z * factor).clamp(0.25, 16.0);
                        let ratio = new_z / old_z.max(0.001);
                        let anchor_x = f32::from(ev.position.x) - stage_cx;
                        this.pan_a.0 = anchor_x - (anchor_x - this.pan_a.0) * ratio;
                        this.pan_a.1 = anchor_y - (anchor_y - this.pan_a.1) * ratio;
                        this.zoom_scale = new_z;
                    }
                    cx.notify();
                } else {
                    this.nav(if dy > 0.0 { -1 } else { 1 }, cx);
                }
            }))
            .when(self.compare_mode, |d| {
                let b_src = self
                    .compare_image
                    .clone()
                    .map(ImageSource::Render)
                    .or_else(|| self.compare_path.clone().map(ImageSource::from));
                let zb = if self.compare_sync { z } else { self.compare_zoom_b };
                let pad = 32.0_f32;
                let half_w = ((f32::from(self.last_stage_size.width) - pad * 2.0 - 14.0) * 0.5).max(1.0);
                let full_h = (f32::from(self.last_stage_size.height) - pad * 2.0).max(1.0);
                let (rax, ray, raw, rah) =
                    contain_rect(half_w, full_h, img_dims.0 as f32, img_dims.1 as f32);
                let zaw = raw * z;
                let zah = rah * z;
                let la = rax + pan_a.0 - (zaw - raw) * 0.5;
                let ta = ray + pan_a.1 - (zah - rah) * 0.5;
                let b_dims = if self.compare_dims.0 > 1 || self.compare_dims.1 > 1 {
                    self.compare_dims
                } else {
                    img_dims
                };
                let (rbx, rby, rbw, rbh) =
                    contain_rect(half_w, full_h, b_dims.0 as f32, b_dims.1 as f32);
                let zbw = rbw * zb;
                let zbh = rbh * zb;
                let lb = rbx + pan_b.0 - (zbw - rbw) * 0.5;
                let tb = rby + pan_b.1 - (zbh - rbh) * 0.5;

                d.child(
                    div()
                        .size_full()
                        .flex()
                        .flex_row()
                        .gap_3()
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .h_full()
                                .overflow_hidden()
                                .when_some(current_src.clone(), |sd, pa| {
                                    sd.child(
                                        img(pa)
                                            .absolute()
                                            .left(px(la))
                                            .top(px(ta))
                                            .w(px(zaw))
                                            .h(px(zah)),
                                    )
                                }),
                        )
                        .child(div().w(px(2.0)).h_full().bg(rgb(p.accent)))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .h_full()
                                .overflow_hidden()
                                .when_some(b_src, |sd, pb| {
                                    sd.child(
                                        img(pb)
                                            .absolute()
                                            .left(px(lb))
                                            .top(px(tb))
                                            .w(px(zbw))
                                            .h(px(zbh)),
                                    )
                                }),
                        ),
                )
            })
            .when(!self.compare_mode, |d| {
                let (left, top, zw, zh) = image_rect_local(
                    f32::from(self.last_stage_size.width),
                    f32::from(self.last_stage_size.height),
                    img_dims.0 as f32,
                    img_dims.1 as f32,
                    z,
                    pan_a,
                );
                let anim_src = if !self.gif_frames.is_empty() && self.adj.is_identity() {
                    Some(ImageSource::Render(
                        self.gif_frames[self.gif_idx % self.gif_frames.len()].0.clone(),
                    ))
                } else {
                    current_src.clone()
                };
                let is_checker = self.config.canvas_bg == CanvasBg::Checker;
                d.when(is_checker, |d| {
                    d.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _| {
                                let cell = 12.0_f32;
                                let x0 = f32::from(bounds.origin.x);
                                let y0 = f32::from(bounds.origin.y);
                                let w = f32::from(bounds.size.width);
                                let h = f32::from(bounds.size.height);
                                window.paint_quad(fill(bounds, rgb(0xcccccc)));
                                let cols = (w / cell).ceil() as i32;
                                let rows = (h / cell).ceil() as i32;
                                for r in 0..rows {
                                    for c in 0..cols {
                                        if (r + c) % 2 == 1 {
                                            let tx = x0 + c as f32 * cell;
                                            let ty = y0 + r as f32 * cell;
                                            let tw = cell.min(x0 + w - tx);
                                            let th = cell.min(y0 + h - ty);
                                            if tw > 0.0 && th > 0.0 {
                                                window.paint_quad(fill(
                                                    Bounds::new(
                                                        point(px(tx), px(ty)),
                                                        size(px(tw), px(th)),
                                                    ),
                                                    rgb(0x9a9a9a),
                                                ));
                                            }
                                        }
                                    }
                                }
                            },
                        )
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(zw))
                        .h(px(zh)),
                    )
                })
                .when_some(anim_src, |d, src| {
                    d.child(
                        img(src)
                            .absolute()
                            .left(px(left))
                            .top(px(top))
                            .w(px(zw))
                            .h(px(zh)),
                    )
                })
            })
            // Flechas laterales discretas en los bordes al acercar el ratón
            .when(self.stage_hover_edge == -1 && self.files.len() > 1, |d| {
                d.child(
                    div()
                        .id("edge-prev")
                        .absolute()
                        .left(px(14.0))
                        .top_1_2()
                        .mt(px(-24.0))
                        .w(px(40.0))
                        .h(px(48.0))
                        .rounded(px(10.0))
                        .bg(rgba((p.panel << 8) | 0xdd))
                        .border_1()
                        .border_color(rgb(p.accent))
                        .shadow_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(p.btn_hover)))
                        .child(svg_icon("icons/chevron-left.svg", 20.0, p.accent))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| this.nav(-1, cx))),
                )
            })
            .when(self.stage_hover_edge == 1 && self.files.len() > 1, |d| {
                d.child(
                    div()
                        .id("edge-next")
                        .absolute()
                        .right(px(14.0))
                        .top_1_2()
                        .mt(px(-24.0))
                        .w(px(40.0))
                        .h(px(48.0))
                        .rounded(px(10.0))
                        .bg(rgba((p.panel << 8) | 0xdd))
                        .border_1()
                        .border_color(rgb(p.accent))
                        .shadow_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(p.btn_hover)))
                        .child(svg_icon("icons/chevron-right.svg", 20.0, p.accent))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| this.nav(1, cx))),
                )
            })
            // Minimapa en esquina inferior derecha cuando hay zoom (> 105%)
            .when(z > 1.05 && !self.compare_mode && current_src.is_some(), |d| {
                let mm_w = 136.0_f32;
                let mm_h = 92.0_f32;
                let (left, top, zw, zh) = image_rect_local(
                    f32::from(self.last_stage_size.width),
                    f32::from(self.last_stage_size.height),
                    img_dims.0 as f32,
                    img_dims.1 as f32,
                    z,
                    pan_a,
                );

                let (mx, my, mw, mh) =
                    contain_rect(mm_w - 8.0, mm_h - 8.0, img_dims.0 as f32, img_dims.1 as f32);
                let vx0 = ((-left) / zw).clamp(0.0, 1.0);
                let vy0 = ((-top) / zh).clamp(0.0, 1.0);
                let vx1 = ((f32::from(self.last_stage_size.width) - left) / zw).clamp(0.0, 1.0);
                let vy1 = ((f32::from(self.last_stage_size.height) - top) / zh).clamp(0.0, 1.0);
                let vr_x = 4.0 + mx + vx0 * mw;
                let vr_y = 4.0 + my + vy0 * mh;
                let vr_w = ((vx1 - vx0) * mw).max(6.0);
                let vr_h = ((vy1 - vy0) * mh).max(6.0);

                d.child(
                    div()
                        .absolute()
                        .right(px(14.0))
                        .bottom(px(14.0))
                        .w(px(mm_w))
                        .h(px(mm_h))
                        .rounded(px(8.0))
                        .bg(rgba(0x0c0c10dd))
                        .border_1()
                        .border_color(rgb(p.border))
                        .overflow_hidden()
                        .when_some(current_src.clone(), |md, src| {
                            md.child(
                                img(src)
                                    .absolute()
                                    .left(px(4.0 + mx))
                                    .top(px(4.0 + my))
                                    .w(px(mw))
                                    .h(px(mh)),
                            )
                        })
                        .child(
                            div()
                                .absolute()
                                .left(px(vr_x))
                                .top(px(vr_y))
                                .w(px(vr_w))
                                .h(px(vr_h))
                                .border_2()
                                .border_color(rgb(p.accent)),
                        ),
                )
            })
            // Capa de recorte y trazos SIEMPRE encima de la imagen
            .child(
                canvas(
                    {
                        let view = cx.entity().clone();
                        move |bounds, _window, cx| {
                            let _ = view.update(cx, |this, _| {
                                this.last_stage_origin = bounds.origin;
                                this.last_stage_size = bounds.size;
                            });
                            bounds
                        }
                    },
                    move |bounds, _, window, _cx| {
                        if !show_overlay {
                            return;
                        }
                        let (left, top, rw, rh) = image_rect_local(
                            f32::from(bounds.size.width),
                            f32::from(bounds.size.height),
                            img_dims.0 as f32,
                            img_dims.1 as f32,
                            z,
                            pan_a,
                        );
                        let ix = f32::from(bounds.origin.x) + left;
                        let iy = f32::from(bounds.origin.y) + top;
                        let to_pt = |uv: (f32, f32)| point(px(ix + uv.0 * rw), px(iy + uv.1 * rh));

                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            for st in &strokes_snapshot {
                                let col = rgb(st.color);
                                let sw = px((st.thickness * z).max(1.5));
                                match st.kind {
                                    DrawTool::Freehand => {
                                        if st.points.len() >= 2 {
                                            let mut pb = PathBuilder::stroke(sw);
                                            pb.move_to(to_pt(st.points[0]));
                                            for pt in &st.points[1..] {
                                                pb.line_to(to_pt(*pt));
                                            }
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, col);
                                            }
                                        }
                                    }
                                    DrawTool::Line => {
                                        if st.points.len() >= 2 {
                                            let mut pb = PathBuilder::stroke(sw);
                                            pb.move_to(to_pt(st.points[0]));
                                            pb.line_to(to_pt(*st.points.last().unwrap()));
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, col);
                                            }
                                        }
                                    }
                                    DrawTool::Arrow => {
                                        if st.points.len() >= 2 {
                                            let a = to_pt(st.points[0]);
                                            let b = to_pt(*st.points.last().unwrap());
                                            let mut pb = PathBuilder::stroke(sw);
                                            pb.move_to(a);
                                            pb.line_to(b);
                                            let dx = f32::from(b.x) - f32::from(a.x);
                                            let dy = f32::from(b.y) - f32::from(a.y);
                                            let len = (dx * dx + dy * dy).sqrt();
                                            if len > 4.0 {
                                                let ux = dx / len;
                                                let uy = dy / len;
                                                let nx = -uy;
                                                let ny = ux;
                                                let hl = (st.thickness * z * 3.5).max(12.0 * z).min(len * 0.5);
                                                let hw = hl * 0.5;
                                                let lx = f32::from(b.x) - ux * hl + nx * hw;
                                                let ly = f32::from(b.y) - uy * hl + ny * hw;
                                                let rrx = f32::from(b.x) - ux * hl - nx * hw;
                                                let rry = f32::from(b.y) - uy * hl - ny * hw;
                                                pb.move_to(b);
                                                pb.line_to(point(px(lx), px(ly)));
                                                pb.move_to(b);
                                                pb.line_to(point(px(rrx), px(rry)));
                                            }
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, col);
                                            }
                                        }
                                    }
                                    DrawTool::Rect => {
                                        if st.points.len() >= 2 {
                                            let a = to_pt(st.points[0]);
                                            let b = to_pt(*st.points.last().unwrap());
                                            let tl = point(a.x.min(b.x), a.y.min(b.y));
                                            let br = point(a.x.max(b.x), a.y.max(b.y));
                                            let mut pb = PathBuilder::stroke(sw);
                                            pb.move_to(tl);
                                            pb.line_to(point(br.x, tl.y));
                                            pb.line_to(br);
                                            pb.line_to(point(tl.x, br.y));
                                            pb.line_to(tl);
                                            if let Ok(path) = pb.build() {
                                                window.paint_path(path, col);
                                            }
                                        }
                                    }
                                }
                            }

                            if let Some((u0, v0, u1, v1)) = crop_snapshot {
                                let x0 = ix + u0 * rw;
                                let y0 = iy + v0 * rh;
                                let x1 = ix + u1 * rw;
                                let y1 = iy + v1 * rh;
                                let dim = rgba(0x00000099);
                                window.paint_quad(fill(Bounds::new(point(px(ix), px(iy)), size(px(rw), px((y0 - iy).max(0.0)))), dim));
                                window.paint_quad(fill(Bounds::new(point(px(ix), px(y1)), size(px(rw), px((iy + rh - y1).max(0.0)))), dim));
                                window.paint_quad(fill(Bounds::new(point(px(ix), px(y0)), size(px((x0 - ix).max(0.0)), px((y1 - y0).max(0.0)))), dim));
                                window.paint_quad(fill(Bounds::new(point(px(x1), px(y0)), size(px((ix + rw - x1).max(0.0)), px((y1 - y0).max(0.0)))), dim));
                                let mut pb = PathBuilder::stroke(px(2.0));
                                pb.move_to(point(px(x0), px(y0)));
                                pb.line_to(point(px(x1), px(y0)));
                                pb.line_to(point(px(x1), px(y1)));
                                pb.line_to(point(px(x0), px(y1)));
                                pb.line_to(point(px(x0), px(y0)));
                                if let Ok(path) = pb.build() {
                                    window.paint_path(path, rgb(accent_col));
                                }
                                // 8 tiradores visibles (4 esquinas + 4 lados) para redimensionar
                                let mx = (x0 + x1) * 0.5;
                                let my = (y0 + y1) * 0.5;
                                let hs = 8.0_f32;
                                for (hx, hy) in [
                                    (x0, y0), (x1, y0), (x0, y1), (x1, y1),
                                    (mx, y0), (mx, y1), (x0, my), (x1, my),
                                ] {
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            point(px(hx - hs * 0.5), px(hy - hs * 0.5)),
                                            size(px(hs), px(hs)),
                                        ),
                                        rgb(0xffffff),
                                    ));
                                }
                            }
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    fn render_strip(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let start = self.current.saturating_sub(14);
        let end = (self.current + 15).min(self.files.len());
        let slice: Vec<(usize, PathBuf)> = (start..end)
            .map(|i| (i, self.files[i].clone()))
            .collect();

        div()
            .id("filmstrip")
            .w_full()
            .h(px(86.0))
            .bg(rgb(p.bar))
            .border_t_1()
            .border_color(rgb(p.border))
            .px_4()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap_3()
            .overflow_hidden()
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(l) => l.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 30.0,
                };
                if dy.abs() > 0.01 {
                    this.nav(if dy > 0.0 { -1 } else { 1 }, cx);
                }
            }))
            .children(slice.into_iter().map(|(idx, path)| {
                let is_active = idx == self.current;
                let border = if is_active { p.accent } else { p.border };
                let thumb = self.bg_cache.get_thumb(&path);
                div()
                    .id(("thumb", idx))
                    .w(px(72.0))
                    .h(px(62.0))
                    .rounded(px(10.0))
                    .border_2()
                    .border_color(rgb(border))
                    .overflow_hidden()
                    .bg(rgb(p.panel))
                    .cursor_pointer()
                    .when(is_active, |d| d.shadow_md())
                    .hover(|s| s.border_color(rgb(p.accent)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.current = idx;
                        this.reset_image_state();
                        this.sync_metadata();
                        this.schedule_preload(cx);
                        cx.notify();
                    }))
                    .when_some(thumb, |d, t| {
                        d.child(
                            img(ImageSource::Render(t))
                                .w_full()
                                .h_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
            }))
    }

    fn render_bottombar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.files.len();
        let count_label = if total > 0 {
            format!("{} de {}", self.current + 1, total)
        } else {
            "Sin imágenes".to_string()
        };
        let progress = if total > 1 {
            self.current as f32 / (total - 1) as f32
        } else {
            0.0
        };
        let bar_w = 220.0_f32;
        let fill_w = (bar_w * progress).clamp(0.0, bar_w);

        let right_info = self
            .files
            .get(self.current)
            .map(|pb| {
                let sz = std::fs::metadata(pb)
                    .map(|m| format_bytes(m.len()))
                    .unwrap_or_default();
                format!("{}  ·  {}  ·  {:.0}%", ext_upper(pb), sz, self.zoom_scale * 100.0)
            })
            .unwrap_or_else(|| "GPUI · Direct3D 11".to_string());

        div()
            .w_full()
            .h(px(50.0))
            .bg(rgb(p.bar))
            .border_t_1()
            .border_color(rgb(p.border))
            .px_4()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        icon_btn("nav-prev", "icons/chevron-left.svg", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.nav(-1, cx))),
                    )
                    .child(
                        div()
                            .w(px(80.0))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .flex()
                            .justify_center()
                            .child(count_label),
                    )
                    .child(
                        icon_btn("nav-next", "icons/chevron-right.svg", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.nav(1, cx))),
                    )
                    .when(total > 1, |d| {
                        d.child(
                            div()
                                .ml_2()
                                .w(px(bar_w))
                                .h(px(14.0))
                                .flex()
                                .items_center()
                                .relative()
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(5.0))
                                        .rounded(px(999.0))
                                        .bg(rgb(p.border))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .w(px(fill_w))
                                                .h_full()
                                                .rounded(px(999.0))
                                                .bg(rgb(p.accent)),
                                        ),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .left(px((fill_w - 6.0).clamp(0.0, bar_w - 12.0)))
                                        .w(px(12.0))
                                        .h(px(12.0))
                                        .rounded(px(999.0))
                                        .bg(rgb(p.text))
                                        .border_2()
                                        .border_color(rgb(p.accent))
                                        .shadow_sm(),
                                ),
                        )
                    }),
            )
            .child(div().text_sm().text_color(rgb(p.muted)).child(right_info))
    }

    fn render_delete_dialog(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self
            .files
            .get(self.current)
            .map(|pb| file_name_str(pb))
            .unwrap_or_default();
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .bg(rgba(0x00000088))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(380.0))
                    .p_6()
                    .rounded(px(14.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("¿Enviar a la papelera?"),
                    )
                    .child(div().text_sm().text_color(rgb(p.muted)).child(name))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap_2()
                            .child(
                                pill_choice("del-cancel", "Cancelar", p, false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.delete_confirm_open = false;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                pill_choice("del-ok", "Enviar a papelera", p, true)
                                    .bg(rgb(p.danger))
                                    .border_color(rgb(p.danger))
                                    .text_color(rgb(0xffffff))
                                    .on_click(cx.listener(|this, _, _, cx| this.execute_delete(cx))),
                            ),
                    ),
            )
    }

    fn render_rename_dialog(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .bg(rgba(0x00000088))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(400.0))
                    .p_6()
                    .rounded(px(14.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("Renombrar archivo"),
                    )
                    .child(
                        div()
                            .h(px(36.0))
                            .px_3()
                            .rounded(px(8.0))
                            .bg(rgb(p.bar))
                            .border_1()
                            .border_color(rgb(p.accent))
                            .flex()
                            .items_center()
                            .text_sm()
                            .text_color(rgb(p.text))
                            .child(self.rename_text.clone()),
                    )
                    .child(div().text_xs().text_color(rgb(p.muted)).child("Escribe el nombre nuevo y pulsa Enter"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap_2()
                            .child(
                                pill_choice("ren-cancel", "Cancelar", p, false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.rename_open = false;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                pill_choice("ren-ok", "Renombrar", p, true)
                                    .on_click(cx.listener(|this, _, _, cx| this.execute_rename(cx))),
                            ),
                    ),
            )
    }

    fn render_toast(&self, p: Palette) -> impl IntoElement {
        let Some((msg, _)) = &self.toast else {
            return div().into_any_element();
        };
        div()
            .absolute()
            .bottom(px(if self.config.show_filmstrip && !self.grid_mode { 150.0 } else { 64.0 }))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded(px(999.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.accent))
                    .shadow_lg()
                    .text_sm()
                    .text_color(rgb(p.text))
                    .child(msg.clone()),
            )
            .into_any_element()
    }
}

impl Render for RocaVisorGpui {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_theme(self.config.ui_theme);

        div()
            .id("root")
            .track_focus(&self.focus_handle)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if !ev.dragging() {
                    if this.finish_all_drags(cx) {
                        cx.notify();
                    }
                    return;
                }
                if let Some((drag, start_pos, orig)) = this.panel_drag {
                    let dx = f32::from(ev.position.x) - f32::from(start_pos.x);
                    let dy = f32::from(ev.position.y) - f32::from(start_pos.y);
                    match drag {
                        PanelDrag::InfoMove => {
                            this.info_pos = ((orig.0 + dx).max(0.0), (orig.1 + dy).max(52.0));
                        }
                        PanelDrag::InfoResize => {
                            this.info_size = ((orig.0 + dx).max(220.0), (orig.1 + dy).max(160.0));
                        }
                        PanelDrag::EditorMove => {
                            this.editor_pos = ((orig.0 + dx).max(0.0), (orig.1 + dy).max(52.0));
                        }
                        PanelDrag::ThicknessSlide => {
                            if this.thickness_bar_width > 1.0 {
                                let t = ((f32::from(ev.position.x) - this.thickness_bar_origin_x)
                                    / this.thickness_bar_width)
                                    .clamp(0.0, 1.0);
                                this.draw_thickness = (1.0 + t * 39.0).round();
                            }
                        }
                        PanelDrag::EditorSlide(ch) => {
                            if this.adj_bar_width > 1.0 {
                                let t = ((f32::from(ev.position.x) - this.adj_bar_origin_x)
                                    / this.adj_bar_width)
                                    .clamp(0.0, 1.0);
                                let nv = (-100.0 + t * 200.0).round();
                                match ch {
                                    'b' => this.adj.brightness = nv,
                                    'c' => this.adj.contrast = nv,
                                    _ => this.adj.saturation = nv,
                                }
                                // Throttle a ~30 FPS (33ms) + buffer 640px = instantáneo y sin saturar GPU
                                if this.last_preview_at.elapsed() >= Duration::from_millis(33) {
                                    this.rebuild_preview(cx);
                                    return;
                                }
                            }
                        }
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.finish_all_drags(cx) {
                    cx.notify();
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.finish_all_drags(cx) {
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let key = ev.keystroke.key.as_str();
                // Si está abierto el diálogo de renombrar, captura escritura
                if this.rename_open {
                    match key {
                        "enter" => this.execute_rename(cx),
                        "escape" => {
                            this.rename_open = false;
                            cx.notify();
                        }
                        "backspace" => {
                            this.rename_text.pop();
                            cx.notify();
                        }
                        _ => {
                            if let Some(ch) = &ev.keystroke.key_char {
                                if !ev.keystroke.modifiers.control && ch.len() == 1 {
                                    this.rename_text.push_str(ch);
                                    cx.notify();
                                }
                            }
                        }
                    }
                    return;
                }
                // Si el buscador de galería está enfocado, captura escritura
                if this.grid_mode && this.search_focused {
                    match key {
                        "escape" => {
                            this.search_focused = false;
                            cx.notify();
                        }
                        "enter" => {
                            this.search_focused = false;
                            cx.notify();
                        }
                        "backspace" => {
                            this.search_query.pop();
                            cx.notify();
                        }
                        _ => {
                            if let Some(ch) = &ev.keystroke.key_char {
                                if !ev.keystroke.modifiers.control {
                                    this.search_query.push_str(ch);
                                    cx.notify();
                                }
                            }
                        }
                    }
                    return;
                }

                let ctrl = ev.keystroke.modifiers.control;
                let shift = ev.keystroke.modifiers.shift;
                if ctrl && key == "v" {
                    this.paste_image(cx);
                    return;
                }
                if ctrl && shift && key == "c" {
                    this.copy_current_image(cx);
                    return;
                }
                if ctrl && key == "c" {
                    if let Some(pb) = this.files.get(this.current) {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            pb.to_string_lossy().into_owned(),
                        ));
                        this.set_toast("Ruta copiada", cx);
                    }
                    return;
                }
                if ctrl && key == "z" {
                    this.undo_last(cx);
                    return;
                }
                if ctrl && key == "y" {
                    this.redo_last(cx);
                    return;
                }
                if ctrl && key == "s" {
                    this.save_current_as(cx);
                    return;
                }

                match key {
                    "right" | "space" | "pagedown" | "d" => this.nav(1, cx),
                    "left" | "pageup" | "a" => this.nav(-1, cx),
                    "h" => {
                        this.config.show_hud = !this.config.show_hud;
                        this.save_cfg();
                        cx.notify();
                    }
                    "home" => {
                        if !this.files.is_empty() {
                            this.current = 0;
                            this.reset_image_state();
                            this.sync_metadata();
                            this.schedule_preload(cx);
                            cx.notify();
                        }
                    }
                    "end" => {
                        if !this.files.is_empty() {
                            this.current = this.files.len() - 1;
                            this.reset_image_state();
                            this.sync_metadata();
                            this.schedule_preload(cx);
                            cx.notify();
                        }
                    }
                    "escape" => {
                        this.cancel_stage_drags();
                        this.settings_open = false;
                        this.shortcuts_open = false;
                        this.context_menu_pos = None;
                        this.compare_mode = false;
                        this.crop_mode = false;
                        this.draw_mode = false;
                        this.eyedropper_mode = false;
                        this.hovered_color = None;
                        this.delete_confirm_open = false;
                        cx.notify();
                    }
                    "k" => {
                        this.cancel_stage_drags();
                        this.crop_mode = !this.crop_mode;
                        if this.crop_mode {
                            this.draw_mode = false;
                            this.eyedropper_mode = false;
                        }
                        cx.notify();
                    }
                    "q" => {
                        this.cancel_stage_drags();
                        this.eyedropper_mode = !this.eyedropper_mode;
                        if this.eyedropper_mode {
                            this.crop_mode = false;
                        }
                        cx.notify();
                    }
                    "o" => this.open_file(cx),
                    "t" => {
                        this.config.show_filmstrip = !this.config.show_filmstrip;
                        this.save_cfg();
                        cx.notify();
                    }
                    "g" => {
                        this.cancel_stage_drags();
                        this.grid_mode = !this.grid_mode;
                        if this.grid_mode {
                            this.request_gallery_thumbs(cx);
                        }
                        cx.notify();
                    }
                    "i" => {
                        this.config.show_info = !this.config.show_info;
                        this.sync_metadata();
                        this.save_cfg();
                        cx.notify();
                    }
                    "s" => {
                        this.settings_open = !this.settings_open;
                        cx.notify();
                    }
                    "e" => {
                        this.editor_open = !this.editor_open;
                        cx.notify();
                    }
                    "v" => this.start_compare_picker(cx),
                    "r" => this.rotate_by(1, cx),
                    "l" => this.rotate_by(3, cx),
                    "p" | "f5" => this.toggle_slideshow(cx),
                    "f1" => {
                        this.shortcuts_open = !this.shortcuts_open;
                        this.settings_open = false;
                        cx.notify();
                    }
                    "f11" => {
                        window.toggle_fullscreen();
                        this.fullscreen = !this.fullscreen;
                        cx.notify();
                    }
                    "f2" => {
                        if let Some(pb) = this.files.get(this.current) {
                            this.rename_text = file_name_str(pb);
                            this.rename_open = true;
                            cx.notify();
                        }
                    }
                    "delete" => this.request_delete(cx),
                    "m" => {
                        this.cancel_stage_drags();
                        this.draw_mode = !this.draw_mode;
                        if this.draw_mode {
                            this.crop_mode = false;
                            this.eyedropper_mode = false;
                        }
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.bg))
            .text_color(rgb(p.text))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Some(first) = paths.paths().first().cloned() {
                    this.load_path(first, cx);
                }
            }))
            .when(self.config.show_hud, |d| {
                d.child(self.render_titlebar(p, window, cx))
            })
            .child(if self.files.is_empty() && !self.scanning {
                self.render_empty(p, cx).into_any_element()
            } else if self.files.is_empty() && self.scanning {
                div()
                    .flex_1()
                    .w_full()
                    .bg(rgb(self.canvas_bg_hex(p)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(36.0))
                            .h(px(36.0))
                            .rounded(px(999.0))
                            .border_4()
                            .border_color(rgb(p.accent))
                            .shadow_md(),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .child("Cargando carpeta..."),
                    )
                    .into_any_element()
            } else if self.grid_mode {
                self.render_gallery(p, cx).into_any_element()
            } else {
                self.render_stage(p, cx).into_any_element()
            })
            .when(self.config.show_filmstrip && !self.files.is_empty() && !self.grid_mode && self.config.show_hud, |d| {
                d.child(self.render_strip(p, cx))
            })
            .when(self.config.show_hud, |d| d.child(self.render_bottombar(p, cx)))
            .when(self.crop_mode && !self.grid_mode, |d| {
                d.child(self.render_crop_bar(p, cx))
            })
            .when(self.draw_mode && !self.grid_mode, |d| {
                d.child(self.render_draw_bar(p, cx))
            })
            .when(self.eyedropper_mode && !self.grid_mode, |d| {
                d.child(self.render_eyedropper_badge(p))
            })
            .when(self.compare_mode && !self.grid_mode, |d| {
                d.child(self.render_compare_bar(p, cx))
            })
            .when(self.config.show_info && !self.files.is_empty() && !self.grid_mode, |d| {
                d.child(self.render_info_card(p, cx))
            })
            .when(self.editor_open && !self.files.is_empty() && !self.grid_mode, |d| {
                d.child(self.render_editor_panel(p, window, cx))
            })
            .when(self.settings_open, |d| {
                d.child(self.render_settings_popover(p, cx))
            })
            .when(self.shortcuts_open, |d| {
                d.child(self.render_shortcuts_dialog(p, cx))
            })
            .when_some(self.context_menu_pos, |d, pos| {
                d.child(self.render_context_menu(pos, p, cx))
            })
            .when(self.delete_confirm_open, |d| {
                d.child(self.render_delete_dialog(p, cx))
            })
            .when(self.rename_open, |d| {
                d.child(self.render_rename_dialog(p, cx))
            })
            .when(self.toast.is_some(), |d| d.child(self.render_toast(p)))
    }
}

fn main() {
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    let cfg = AppConfig::load();
    Application::with_platform(gpui_platform::current_platform(false))
        .with_assets(EmbeddedAssets)
        .run(move |cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Maximized(Bounds::centered(
                    None,
                    size(px(cfg.window_width.max(640.0)), px(cfg.window_height.max(420.0))),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("RocaView".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(640.0), px(420.0))),
                ..Default::default()
            };
            let initial_clone = initial.clone();
            let cfg_clone = cfg.clone();
            cx.open_window(options, move |window, cx| {
                theme::apply_window_icon(window, cfg_clone.ui_theme);
                cx.new(|cx| RocaVisorGpui::new(cx, initial_clone, cfg_clone))
            })
            .detach();
            cx.activate(true);
        });
}
