use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align2, Color32, ColorImage, FontId, Key, Mesh, PointerButton, Pos2, Rect, RichText, Rounding,
    Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
use image::{DynamicImage, ImageFormat, RgbaImage};

use crate::ai::{spawn_visual_index, spawn_visual_search, AiEvent};
use crate::config::{AppConfig, CanvasBg, EditorialBorder, UiTheme, WheelMode};
use crate::image_ops::{sort_files, transfer_file_to_dir, ImageAdjustments, SortMode};
use crate::loader::{CacheEntry, ImageData, ImageLoader, LoadedImage, PRELOAD_RADIUS};
use crate::metadata::extract_metadata;
use crate::ocr::{spawn_ocr_index, OcrEvent, OcrIndex};
use crate::scanner::{spawn_folder_scan, ScanResult};
use crate::thumbnails::ThumbnailManager;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrawTool {
    Freehand,
    Line,
    Arrow,
    Rect,
}

#[derive(Clone, Debug)]
struct DrawStroke {
    kind: DrawTool,
    color: Color32,
    thickness: f32,
    points: Vec<Pos2>, // Coordenadas en píxeles de la imagen rotada
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CropAspect {
    Free,
    R1x1,
    R16x9,
    R4x3,
    R9x16,
}

impl CropAspect {
    fn label(self) -> &'static str {
        match self {
            Self::Free => "Libre",
            Self::R1x1 => "1:1",
            Self::R16x9 => "16:9",
            Self::R4x3 => "4:3",
            Self::R9x16 => "9:16",
        }
    }

    fn ratio(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::R1x1 => Some(1.0),
            Self::R16x9 => Some(16.0 / 9.0),
            Self::R4x3 => Some(4.0 / 3.0),
            Self::R9x16 => Some(9.0 / 16.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CropDrag {
    NewSelection,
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

#[derive(Clone, Copy)]
struct ThemePalette {
    is_editorial: bool,
    bar_bg: Color32,
    panel_bg: Color32,
    accent: Color32,
    accent_text: Color32,
    bar_top_border: Color32,
    bar_bottom_border: Color32,
    btn_bg: Color32,
    btn_border: Color32,
    btn_text: Color32,
    btn_rounding: f32,
    title_color: Color32,
    stat_color: Color32,
    scrubber_track: Color32,
    scrubber_knob: Color32,
    frame_mat: Option<Color32>,
    frame_border: Color32,
    top_bar_h: f32,
    bottom_bar_h: f32,
    canvas_bg_flat: Color32,
}

impl ThemePalette {
    fn from_theme(theme: UiTheme) -> Self {
        match theme {
            UiTheme::EmeraldRock => Self {
                is_editorial: false,
                bar_bg: Color32::from_rgb(20, 19, 17),         // #141311
                panel_bg: Color32::from_rgb(27, 25, 23),       // #1b1917
                accent: Color32::from_rgb(30, 240, 154),       // #1ef09a
                accent_text: Color32::from_rgb(13, 21, 16),    // #0d1510
                bar_top_border: Color32::from_rgb(51, 47, 43), // #332f2b
                bar_bottom_border: Color32::from_rgb(51, 47, 43),
                btn_bg: Color32::from_rgb(36, 33, 30),         // #24211e
                btn_border: Color32::from_rgb(51, 47, 43),     // #332f2b
                btn_text: Color32::from_rgb(242, 240, 236),    // #f2f0ec
                btn_rounding: 7.0,
                title_color: Color32::from_rgb(242, 240, 236), // #f2f0ec
                stat_color: Color32::from_rgb(161, 155, 147),  // #a19b93
                scrubber_track: Color32::from_rgb(51, 47, 43), // #332f2b
                scrubber_knob: Color32::from_rgb(30, 240, 154),
                frame_mat: None,
                frame_border: Color32::from_rgb(51, 47, 43),
                top_bar_h: 56.0,
                bottom_bar_h: 46.0,
                canvas_bg_flat: Color32::from_rgb(27, 25, 23), // #1b1917
            },
            UiTheme::WarmEditorial => Self {
                is_editorial: true,
                bar_bg: Color32::from_rgb(23, 20, 18),       // #171412
                panel_bg: Color32::from_rgb(28, 25, 23),     // #1c1917
                accent: Color32::from_rgb(217, 119, 6),      // #d97706
                accent_text: Color32::from_rgb(28, 25, 23),  // #1c1917
                bar_top_border: Color32::from_rgb(46, 41, 37),    // #2e2925
                bar_bottom_border: Color32::from_rgb(46, 41, 37), // #2e2925
                btn_bg: Color32::TRANSPARENT,
                btn_border: Color32::from_rgb(60, 52, 46),   // #3c342e
                btn_text: Color32::from_rgb(214, 207, 194),  // #d6cfc2
                btn_rounding: 999.0,
                title_color: Color32::from_rgb(245, 240, 232), // #f5f0e8
                stat_color: Color32::from_rgb(168, 162, 158),  // #a8a29e
                scrubber_track: Color32::from_rgb(60, 52, 46), // #3c342e
                scrubber_knob: Color32::from_rgb(245, 240, 232), // #f5f0e8
                frame_mat: Some(Color32::from_rgb(245, 240, 232)), // #f5f0e8 galeria
                frame_border: Color32::from_rgb(214, 207, 194),
                top_bar_h: 58.0,
                bottom_bar_h: 48.0,
                canvas_bg_flat: Color32::from_rgb(28, 25, 23), // #1c1917
            },
            UiTheme::CyberNeon => Self {
                is_editorial: false,
                bar_bg: Color32::from_rgba_unmultiplied(7, 10, 22, 236),
                panel_bg: Color32::from_rgba_unmultiplied(10, 14, 28, 252),
                accent: Color32::from_rgb(34, 211, 238),
                accent_text: Color32::from_rgb(4, 16, 24),
                bar_top_border: Color32::from_rgba_unmultiplied(168, 85, 247, 72),
                bar_bottom_border: Color32::from_rgba_unmultiplied(34, 211, 238, 72),
                btn_bg: Color32::from_rgba_unmultiplied(34, 211, 238, 18),
                btn_border: Color32::from_rgba_unmultiplied(34, 211, 238, 78),
                btn_text: Color32::from_rgb(165, 243, 252),
                btn_rounding: 5.0,
                title_color: Color32::from_rgb(216, 180, 254),
                stat_color: Color32::from_rgb(125, 211, 252),
                scrubber_track: Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                scrubber_knob: Color32::WHITE,
                frame_mat: None,
                frame_border: Color32::from_rgba_unmultiplied(168, 85, 247, 68),
                top_bar_h: 56.0,
                bottom_bar_h: 46.0,
                canvas_bg_flat: Color32::from_rgb(7, 7, 18),
            },
            UiTheme::CrimsonVelvet => Self {
                is_editorial: false,
                bar_bg: Color32::from_rgb(17, 13, 15),
                panel_bg: Color32::from_rgb(32, 23, 27),
                accent: Color32::from_rgb(244, 63, 94),
                accent_text: Color32::from_rgb(25, 7, 12),
                bar_top_border: Color32::from_rgb(59, 39, 48),
                bar_bottom_border: Color32::from_rgb(59, 39, 48),
                btn_bg: Color32::from_rgb(40, 28, 34),
                btn_border: Color32::from_rgb(59, 39, 48),
                btn_text: Color32::from_rgb(247, 238, 242),
                btn_rounding: 7.0,
                title_color: Color32::from_rgb(247, 238, 242),
                stat_color: Color32::from_rgb(181, 154, 165),
                scrubber_track: Color32::from_rgb(59, 39, 48),
                scrubber_knob: Color32::from_rgb(244, 63, 94),
                frame_mat: None,
                frame_border: Color32::from_rgb(59, 39, 48),
                top_bar_h: 56.0,
                bottom_bar_h: 46.0,
                canvas_bg_flat: Color32::from_rgb(26, 19, 22),
            },
            UiTheme::RoyalAmethyst => Self {
                is_editorial: false,
                bar_bg: Color32::from_rgb(15, 13, 22),
                panel_bg: Color32::from_rgb(29, 25, 43),
                accent: Color32::from_rgb(139, 92, 246),
                accent_text: Color32::from_rgb(18, 9, 36),
                bar_top_border: Color32::from_rgb(53, 45, 79),
                bar_bottom_border: Color32::from_rgb(53, 45, 79),
                btn_bg: Color32::from_rgb(37, 32, 56),
                btn_border: Color32::from_rgb(53, 45, 79),
                btn_text: Color32::from_rgb(242, 239, 250),
                btn_rounding: 7.0,
                title_color: Color32::from_rgb(242, 239, 250),
                stat_color: Color32::from_rgb(166, 156, 196),
                scrubber_track: Color32::from_rgb(53, 45, 79),
                scrubber_knob: Color32::from_rgb(139, 92, 246),
                frame_mat: None,
                frame_border: Color32::from_rgb(53, 45, 79),
                top_bar_h: 56.0,
                bottom_bar_h: 46.0,
                canvas_bg_flat: Color32::from_rgb(23, 20, 35),
            },
            UiTheme::SolarGold => Self {
                is_editorial: false,
                bar_bg: Color32::from_rgb(15, 14, 11),
                panel_bg: Color32::from_rgb(31, 28, 21),
                accent: Color32::from_rgb(245, 158, 11),
                accent_text: Color32::from_rgb(23, 18, 4),
                bar_top_border: Color32::from_rgb(59, 52, 35),
                bar_bottom_border: Color32::from_rgb(59, 52, 35),
                btn_bg: Color32::from_rgb(40, 35, 25),
                btn_border: Color32::from_rgb(59, 52, 35),
                btn_text: Color32::from_rgb(247, 244, 235),
                btn_rounding: 7.0,
                title_color: Color32::from_rgb(247, 244, 235),
                stat_color: Color32::from_rgb(181, 171, 146),
                scrubber_track: Color32::from_rgb(59, 52, 35),
                scrubber_knob: Color32::from_rgb(245, 158, 11),
                frame_mat: None,
                frame_border: Color32::from_rgb(59, 52, 35),
                top_bar_h: 56.0,
                bottom_bar_h: 46.0,
                canvas_bg_flat: Color32::from_rgb(24, 22, 17),
            },
        }
    }
}

// Paleta Cyber Neon (03-cyber-neon.html)
const CYBER_CYAN: Color32 = Color32::from_rgb(34, 211, 238);
const CYBER_VIOLET: Color32 = Color32::from_rgb(168, 85, 247);
const DANGER_COLOR: Color32 = Color32::from_rgb(248, 113, 113);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(236, 239, 244);
const TEXT_MUTED: Color32 = Color32::from_rgb(156, 163, 175);
const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 24.0;
const FILMSTRIP_HEIGHT: f32 = 82.0;

pub struct RocaVisorApp {
    config: AppConfig,
    config_dirty: bool,
    loader: ImageLoader,
    thumbs: ThumbnailManager,
    scan_rx: Option<Receiver<ScanResult>>,
    scan_id_counter: u64,
    scanning: bool,

    current_folder: Option<PathBuf>,
    files: Vec<PathBuf>,
    current_index: usize,

    displayed_path: Option<PathBuf>,
    displayed_image: Option<Arc<LoadedImage>>,
    displayed_error: Option<String>,
    texture: Option<TextureHandle>,
    ambient_texture: Option<TextureHandle>,
    gif_frame_idx: usize,
    gif_next_frame_at: Option<Instant>,

    // Estado de vista
    zoom: f32,
    pan: Vec2,
    fit_mode: bool,
    rotation_steps: u8, // 0, 1 (90°), 2 (180°), 3 (270°)
    grid_mode: bool,

    // Presentación automática
    slideshow_active: bool,
    slideshow_next_at: Option<Instant>,

    // Recorte interactivo
    crop_mode: bool,
    crop_rect_img: Option<Rect>,
    crop_drag_start_img: Option<Pos2>,
    crop_drag_mode: Option<CropDrag>,
    crop_drag_orig_rect: Option<Rect>,
    crop_aspect: CropAspect,
    crop_undo: Vec<Option<Rect>>,
    rot_undo: Vec<u8>,

    // Renombrar rápido (F2)
    rename_dialog_open: bool,
    rename_input: String,
    rename_focus_needed: bool,

    // Ordenar y buscar en galería
    gallery_search: String,
    sort_mode: SortMode,
    sort_asc: bool,

    // Comparador lado a lado (V)
    compare_mode: bool,
    compare_index: Option<usize>,
    compare_path: Option<PathBuf>,
    compare_image: Option<Arc<LoadedImage>>,
    compare_texture: Option<TextureHandle>,
    compare_sync: bool,
    compare_pan_b: Vec2,
    compare_zoom_b: f32,
    compare_fit_b: bool,

    // Editor rápido (E)
    editor_open: bool,
    adjustments: ImageAdjustments,
    editor_dirty: bool,
    editor_texture: Option<TextureHandle>,

    // Metadatos (EXIF / PNG tEXt / comentarios)
    metadata_path: Option<PathBuf>,
    metadata_entries: Vec<(String, String)>,

    // Modo pincel / dibujar sobre la foto
    draw_mode: bool,
    draw_tool: DrawTool,
    draw_color: Color32,
    draw_thickness: f32,
    draw_strokes: Vec<DrawStroke>,
    draw_redo_stack: Vec<DrawStroke>,
    draw_active: bool,
    saved_drawings: std::collections::HashMap<PathBuf, Vec<DrawStroke>>,

    // Cuentagotas de color (#HEX / RGB)
    eyedropper_mode: bool,

    // Salto rápido por número en la barra inferior
    jump_input_open: bool,
    jump_input_text: String,
    jump_input_focus: bool,

    // Confirmación de borrado a papelera
    delete_confirm_open: bool,
    dont_ask_delete_again: bool,

    // Modal de atajos de teclado (F1)
    shortcuts_open: bool,

    // Índice OCR local (0 MB de modelos; proceso aparte de Windows)
    ocr_index: OcrIndex,
    ocr_rx: Option<Receiver<OcrEvent>>,
    ocr_status: Option<String>,

    // Búsqueda visual IA opcional (CLIP ONNX en proceso Python aparte)
    ai_rx: Option<Receiver<AiEvent>>,
    ai_status: Option<String>,
    ai_filter_paths: Option<std::collections::HashSet<String>>,

    // Estado de UI
    fullscreen: bool,
    toast: Option<(String, Instant)>,
    last_window_title: String,
    pointer_last_moved: Instant,
    last_canvas_rect: Rect,
}

impl RocaVisorApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial_path: Option<PathBuf>,
        config: AppConfig,
    ) -> Self {
        configure_visuals(&cc.egui_ctx, config.ui_theme);

        let mut app = Self {
            config,
            config_dirty: false,
            loader: ImageLoader::new(cc.egui_ctx.clone()),
            thumbs: ThumbnailManager::new(cc.egui_ctx.clone()),
            scan_rx: None,
            scan_id_counter: 0,
            scanning: false,
            current_folder: None,
            files: Vec::new(),
            current_index: 0,
            displayed_path: None,
            displayed_image: None,
            displayed_error: None,
            texture: None,
            ambient_texture: None,
            gif_frame_idx: 0,
            gif_next_frame_at: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_mode: true,
            rotation_steps: 0,
            grid_mode: false,
            slideshow_active: false,
            slideshow_next_at: None,
            crop_mode: false,
            crop_rect_img: None,
            crop_drag_start_img: None,
            crop_drag_mode: None,
            crop_drag_orig_rect: None,
            crop_aspect: CropAspect::Free,
            crop_undo: Vec::new(),
            rot_undo: Vec::new(),
            rename_dialog_open: false,
            rename_input: String::new(),
            rename_focus_needed: false,
            gallery_search: String::new(),
            sort_mode: SortMode::Name,
            sort_asc: true,
            compare_mode: false,
            compare_index: None,
            compare_path: None,
            compare_image: None,
            compare_texture: None,
            compare_sync: false,
            compare_pan_b: Vec2::ZERO,
            compare_zoom_b: 1.0,
            compare_fit_b: true,
            editor_open: false,
            adjustments: ImageAdjustments::default(),
            editor_dirty: false,
            editor_texture: None,
            metadata_path: None,
            metadata_entries: Vec::new(),
            draw_mode: false,
            draw_tool: DrawTool::Freehand,
            draw_color: Color32::from_rgb(248, 72, 72),
            draw_thickness: 5.0,
            draw_strokes: Vec::new(),
            draw_redo_stack: Vec::new(),
            draw_active: false,
            saved_drawings: std::collections::HashMap::new(),
            eyedropper_mode: false,
            jump_input_open: false,
            jump_input_text: String::new(),
            jump_input_focus: false,
            delete_confirm_open: false,
            dont_ask_delete_again: false,
            shortcuts_open: false,
            ocr_index: OcrIndex::load(),
            ocr_rx: None,
            ocr_status: None,
            ai_rx: None,
            ai_status: None,
            ai_filter_paths: None,
            fullscreen: false,
            toast: None,
            last_window_title: String::new(),
            pointer_last_moved: Instant::now(),
            last_canvas_rect: Rect::NOTHING,
        };

        if let Some(path) = initial_path {
            app.open_path(path);
        }

        app
    }

    fn save_config_snapshot(&mut self, ctx: &egui::Context) {
        let info = ctx.input(|i| i.viewport().clone());
        if let Some(inner) = info.inner_rect {
            if inner.width() >= 480.0 && inner.height() >= 320.0 {
                self.config.window_width = inner.width();
                self.config.window_height = inner.height();
            }
        }
        if let Some(outer) = info.outer_rect {
            if outer.min.x > -10000.0 && outer.min.y > -10000.0 {
                self.config.window_x = Some(outer.min.x);
                self.config.window_y = Some(outer.min.y);
            }
        }
        self.config.save();
        self.config_dirty = false;
    }

    fn open_path(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.start_scan(path, None);
        } else if path.is_file() {
            let folder = path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            self.start_scan(folder, Some(path));
        } else {
            self.set_toast("La ruta seleccionada no existe");
        }
    }

    fn start_scan(&mut self, folder: PathBuf, target_file: Option<PathBuf>) {
        self.scan_id_counter = self.scan_id_counter.wrapping_add(1);
        let id = self.scan_id_counter;
        self.scan_rx = Some(spawn_folder_scan(folder, target_file, id));
        self.scanning = true;
    }

    #[allow(dead_code)]
    fn start_ocr_indexing(&mut self) {
        if self.ocr_rx.is_some() {
            self.set_toast("El indexado OCR ya está en marcha");
            return;
        }
        let Some(folder) = self.current_folder.clone() else {
            self.set_toast("Abre primero una carpeta de imágenes");
            return;
        };
        self.ocr_rx = Some(spawn_ocr_index(folder));
        self.ocr_status = Some("OCR iniciando...".to_string());
        self.set_toast("Indexando texto en segundo plano (proceso aparte)...");
    }

    #[allow(dead_code)]
    fn start_ai_indexing(&mut self) {
        if self.ai_rx.is_some() {
            self.set_toast("La IA visual ya está trabajando");
            return;
        }
        let Some(folder) = self.current_folder.clone() else {
            self.set_toast("Abre primero una carpeta de imágenes");
            return;
        };
        self.ai_rx = Some(spawn_visual_index(folder));
        self.ai_status = Some("IA iniciando...".to_string());
        self.set_toast("Indexando fotos con CLIP (1ª vez descarga ~150 MB)...");
    }

    #[allow(dead_code)]
    fn start_ai_search(&mut self) {
        let q = self.gallery_search.trim().to_string();
        if q.is_empty() {
            self.set_toast("Escribe primero qué quieres buscar");
            return;
        }
        if self.ai_rx.is_some() {
            self.set_toast("La IA visual ya está trabajando");
            return;
        }
        self.ai_rx = Some(spawn_visual_search(q));
        self.ai_status = Some("IA buscando...".to_string());
    }

    fn poll_ai(&mut self, ctx: &egui::Context) {
        let events: Vec<AiEvent> = {
            let Some(ref rx) = self.ai_rx else {
                return;
            };
            let mut buf = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                buf.push(ev);
            }
            buf
        };
        let mut finished = false;
        for ev in events {
            match ev {
                AiEvent::IndexProgress(done, total) => {
                    if total > 0 {
                        self.ai_status = Some(format!("IA {done}/{total}"));
                    } else {
                        self.ai_status = Some("IA preparando modelo...".to_string());
                    }
                }
                AiEvent::IndexDone(summary) => {
                    self.ai_status = None;
                    self.set_toast(summary);
                    finished = true;
                }
                AiEvent::SearchDone(hits) => {
                    let count = hits.len();
                    self.ai_filter_paths = Some(hits);
                    self.ai_status = None;
                    self.set_toast(format!("Búsqueda IA: {count} coincidencia(s)"));
                    finished = true;
                }
                AiEvent::Error(err) => {
                    self.ai_status = None;
                    self.set_toast(err);
                    finished = true;
                }
            }
        }
        if finished {
            self.ai_rx = None;
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn poll_ocr(&mut self, ctx: &egui::Context) {
        let events: Vec<OcrEvent> = {
            let Some(ref rx) = self.ocr_rx else {
                return;
            };
            let mut buf = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                buf.push(ev);
            }
            buf
        };
        let mut finished = false;
        for ev in events {
            match ev {
                OcrEvent::Progress(done, total) => {
                    self.ocr_status = Some(format!("OCR {done}/{total}"));
                }
                OcrEvent::Done(summary) => {
                    self.ocr_index = OcrIndex::load();
                    self.ocr_status = None;
                    self.set_toast(format!("{summary} ({} con texto)", self.ocr_index.count()));
                    finished = true;
                }
                OcrEvent::Error(err) => {
                    self.ocr_status = None;
                    self.set_toast(err);
                    finished = true;
                }
            }
        }
        if finished {
            self.ocr_rx = None;
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn poll_scan(&mut self, ctx: &egui::Context) {
        let Some(ref rx) = self.scan_rx else {
            return;
        };

        if let Ok(result) = rx.try_recv() {
            self.scan_rx = None;
            self.scanning = false;
            if result.scan_id != self.scan_id_counter {
                return;
            }

            self.current_folder = Some(result.folder);
            self.files = result.files;
            self.current_index = result.initial_index.min(self.files.len().saturating_sub(1));
            self.thumbs.clear();
            self.crop_mode = false;
            self.crop_rect_img = None;
            self.crop_drag_start_img = None;
            self.reset_view_transform();
            self.clear_displayed_image();

            if !self.files.is_empty() {
                self.loader
                    .set_files(self.files.clone(), self.current_index);
                self.sync_displayed_from_cache(ctx);
            } else {
                self.loader.set_files(Vec::new(), 0);
                self.set_toast("No se encontraron imágenes compatibles en la carpeta");
            }
            ctx.request_repaint();
        } else {
            // Seguir redibujando mientras escanea para que no se quede parado hasta mover el ratón
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn clear_displayed_image(&mut self) {
        self.displayed_path = None;
        self.displayed_image = None;
        self.displayed_error = None;
        self.texture = None;
        self.ambient_texture = None;
        self.gif_frame_idx = 0;
        self.gif_next_frame_at = None;
    }

    fn reset_view_transform(&mut self) {
        self.fit_mode = true;
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.rotation_steps = 0;
        self.rot_undo.clear();
        self.crop_undo.clear();
        self.adjustments = ImageAdjustments::default();
        self.editor_texture = None;
        self.editor_dirty = false;
        self.draw_strokes.clear();
        self.draw_redo_stack.clear();
        self.draw_active = false;
    }

    fn navigate_to(&mut self, new_index: usize) {
        if self.files.is_empty() {
            return;
        }
        let clamped = new_index.min(self.files.len() - 1);
        if clamped == self.current_index {
            return;
        }
        // Guardar automáticamente los trazos de la foto que dejamos
        if let Some(old_path) = self.files.get(self.current_index).cloned() {
            if self.draw_strokes.is_empty() {
                self.saved_drawings.remove(&old_path);
            } else {
                self.saved_drawings
                    .insert(old_path, self.draw_strokes.clone());
            }
        }
        self.current_index = clamped;
        // Restaurar automáticamente los trazos si volvemos a una foto pintada
        let restored = self
            .files
            .get(self.current_index)
            .and_then(|p| self.saved_drawings.get(p).cloned())
            .unwrap_or_default();
        self.crop_mode = false;
        self.crop_rect_img = None;
        self.crop_drag_start_img = None;

        if !self.config.lock_zoom_across_images {
            self.reset_view_transform();
        }
        self.draw_strokes = restored;
        self.draw_redo_stack.clear();
        self.draw_active = false;
        if self.slideshow_active {
            self.slideshow_next_at =
                Some(Instant::now() + Duration::from_secs(self.config.slideshow_secs.max(1)));
        }
        self.loader.focus(self.current_index);
    }

    fn navigate_by(&mut self, delta: isize) {
        if self.files.is_empty() {
            return;
        }
        let len = self.files.len() as isize;
        let current = self.current_index as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        self.navigate_to(next);
    }

    fn sync_displayed_from_cache(&mut self, ctx: &egui::Context) {
        let Some(target_path) = self.files.get(self.current_index).cloned() else {
            return;
        };

        if self.displayed_path.as_ref() == Some(&target_path)
            && (self.displayed_image.is_some() || self.displayed_error.is_some())
        {
            return;
        }

        match self.loader.get(&target_path) {
            Some(CacheEntry::Ready(img)) => {
                let first_color_image = match &img.data {
                    ImageData::Static(ci) => ci.clone(),
                    ImageData::Animated(frames) => frames[0].image.clone(),
                };
                let ambient = build_ambient_blur_image(&first_color_image);
                let ambient_tex =
                    ctx.load_texture("rocavisor_ambient", ambient, TextureOptions::LINEAR);
                let tex = ctx.load_texture(
                    "rocavisor_active",
                    first_color_image,
                    TextureOptions::LINEAR,
                );
                self.gif_frame_idx = 0;
                self.gif_next_frame_at = match &img.data {
                    ImageData::Animated(frames) => Some(Instant::now() + frames[0].delay),
                    ImageData::Static(_) => None,
                };
                self.texture = Some(tex);
                self.ambient_texture = Some(ambient_tex);
                self.displayed_image = Some(img);
                self.displayed_error = None;
                self.displayed_path = Some(target_path);
            }
            Some(CacheEntry::Error(err)) => {
                self.texture = None;
                self.ambient_texture = None;
                self.displayed_image = None;
                self.displayed_error = Some(err);
                self.displayed_path = Some(target_path);
                self.gif_next_frame_at = None;
            }
            None => {
                self.loader.focus(self.current_index);
            }
        }
    }

    fn update_gif_animation(&mut self, ctx: &egui::Context) {
        let (Some(ref img), Some(next_at)) = (&self.displayed_image, self.gif_next_frame_at) else {
            return;
        };
        let ImageData::Animated(frames) = &img.data else {
            return;
        };
        if frames.len() <= 1 {
            return;
        }

        let now = Instant::now();
        if now >= next_at {
            self.gif_frame_idx = (self.gif_frame_idx + 1) % frames.len();
            let frame = &frames[self.gif_frame_idx];
            if let Some(ref mut tex) = self.texture {
                tex.set(frame.image.clone(), TextureOptions::LINEAR);
            }
            self.gif_next_frame_at = Some(now + frame.delay);
            ctx.request_repaint_after(frame.delay);
        } else {
            ctx.request_repaint_after(next_at.duration_since(now));
        }
    }

    fn update_slideshow(&mut self, ctx: &egui::Context) {
        if !self.slideshow_active || self.files.len() <= 1 || self.grid_mode || self.crop_mode {
            return;
        }
        let now = Instant::now();
        let next_at = self
            .slideshow_next_at
            .get_or_insert_with(|| now + Duration::from_secs(self.config.slideshow_secs.max(1)));
        if now >= *next_at {
            self.navigate_by(1);
            let next = now + Duration::from_secs(self.config.slideshow_secs.max(1));
            self.slideshow_next_at = Some(next);
            ctx.request_repaint_after(next.duration_since(now));
        } else {
            ctx.request_repaint_after(next_at.duration_since(now));
        }
    }

    fn toggle_slideshow(&mut self) {
        if self.files.len() <= 1 {
            return;
        }
        self.slideshow_active = !self.slideshow_active;
        if self.slideshow_active {
            self.grid_mode = false;
            self.crop_mode = false;
            self.slideshow_next_at =
                Some(Instant::now() + Duration::from_secs(self.config.slideshow_secs.max(1)));
            self.set_toast(format!(
                "Presentación iniciada ({} s)",
                self.config.slideshow_secs
            ));
        } else {
            self.slideshow_next_at = None;
            self.set_toast("Presentación pausada");
        }
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let title = if let Some(path) = self.files.get(self.current_index) {
            let name = file_name_str(path);
            let slide = if self.slideshow_active { " ▶" } else { "" };
            format!(
                "{name}  [{}/{}]{slide} — RocaView",
                self.current_index + 1,
                self.files.len()
            )
        } else {
            "RocaView Lite".to_string()
        };

        if title != self.last_window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_window_title = title;
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(2)));
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }

    fn open_file_dialog(&mut self) {
        if let Some(file) = rfd::FileDialog::new()
            .add_filter(
                "Imágenes",
                &[
                    "png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "tif", "tiff", "tga", "qoi",
                    "svg", "heic", "heif", "avif",
                ],
            )
            .pick_file()
        {
            self.open_path(file);
        }
    }

    fn open_folder_dialog(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.open_path(folder);
        }
    }

    fn request_delete_current(&mut self) {
        if self.files.is_empty() {
            return;
        }
        if self.config.confirm_delete {
            self.dont_ask_delete_again = false;
            self.delete_confirm_open = true;
        } else {
            self.execute_delete_current();
        }
    }

    fn execute_delete_current(&mut self) {
        let Some(path) = self.files.get(self.current_index).cloned() else {
            return;
        };
        match trash::delete(&path) {
            Ok(()) => {
                self.thumbs.remove_path(&path);
                self.files.remove(self.current_index);
                if self.current_index >= self.files.len() && !self.files.is_empty() {
                    self.current_index = self.files.len() - 1;
                }
                self.clear_displayed_image();
                self.crop_mode = false;
                self.crop_rect_img = None;
                self.loader.remove_path(&path, self.current_index);
                self.set_toast("Imagen enviada a la papelera");
            }
            Err(e) => {
                self.set_toast(format!("Error al borrar: {e}"));
            }
        }
    }

    fn build_rotated_rgba(&self) -> Option<RgbaImage> {
        let img = self.displayed_image.as_ref()?;
        let ci = match &img.data {
            ImageData::Static(ci) => ci,
            ImageData::Animated(frames) => &frames[self.gif_frame_idx % frames.len()].image,
        };
        let raw: Vec<u8> = ci
            .pixels
            .iter()
            .flat_map(|c| [c.r(), c.g(), c.b(), c.a()])
            .collect();
        let base = RgbaImage::from_raw(ci.width() as u32, ci.height() as u32, raw)?;
        let dyn_img = DynamicImage::ImageRgba8(base);
        let rotated = match self.rotation_steps % 4 {
            1 => dyn_img.rotate90(),
            2 => dyn_img.rotate180(),
            3 => dyn_img.rotate270(),
            _ => dyn_img,
        };
        Some(rotated.into_rgba8())
    }

    fn sync_metadata_if_needed(&mut self) {
        if !self.config.show_info || !self.config.show_metadata {
            return;
        }
        let Some(path) = self.files.get(self.current_index).cloned() else {
            self.metadata_path = None;
            self.metadata_entries.clear();
            return;
        };
        if self.metadata_path.as_ref() != Some(&path) {
            self.metadata_entries = extract_metadata(&path);
            self.metadata_path = Some(path);
        }
    }

    fn build_cropped_or_rotated_rgba(&self, crop: Option<Rect>) -> Option<RgbaImage> {
        let mut rgba = self.build_rotated_rgba()?;
        if !self.adjustments.is_identity() {
            rgba = self.adjustments.apply_to_rgba(rgba);
        }
        if self.draw_mode && !self.draw_strokes.is_empty() {
            rasterize_strokes_onto_rgba(&mut rgba, &self.draw_strokes);
        }
        if let Some(cr) = crop {
            let x = cr.min.x.max(0.0).floor() as u32;
            let y = cr.min.y.max(0.0).floor() as u32;
            let w = cr.width().round().max(1.0) as u32;
            let h = cr.height().round().max(1.0) as u32;
            let cw = w.min(rgba.width().saturating_sub(x));
            let ch = h.min(rgba.height().saturating_sub(y));
            if cw >= 1 && ch >= 1 {
                rgba = image::imageops::crop_imm(&rgba, x, y, cw, ch).to_image();
            }
        }
        Some(rgba)
    }

    fn apply_editor_preview_if_needed(&mut self, ctx: &egui::Context) {
        if !self.editor_dirty {
            return;
        }
        self.editor_dirty = false;
        if self.adjustments.is_identity() {
            self.editor_texture = None;
            return;
        }
        let Some(ref img) = self.displayed_image else {
            return;
        };
        let src = match &img.data {
            ImageData::Static(ci) => ci,
            ImageData::Animated(frames) => &frames[self.gif_frame_idx % frames.len()].image,
        };
        let adjusted = self.adjustments.apply_to_color_image(src);
        self.editor_texture = Some(ctx.load_texture(
            "rocavisor_editor_preview",
            adjusted,
            TextureOptions::LINEAR,
        ));
    }

    fn rotate_by(&mut self, steps: u8) {
        self.rot_undo.push(self.rotation_steps);
        if self.rot_undo.len() > 32 {
            self.rot_undo.remove(0);
        }
        self.rotation_steps = (self.rotation_steps + steps) % 4;
    }

    fn undo_last(&mut self) {
        if self.draw_mode {
            if let Some(st) = self.draw_strokes.pop() {
                self.draw_redo_stack.push(st);
                self.set_toast("Trazo deshecho");
            }
        } else if self.crop_mode {
            if let Some(prev) = self.crop_undo.pop() {
                self.crop_rect_img = prev;
                self.set_toast("Recorte deshecho");
            }
        } else if let Some(prev_rot) = self.rot_undo.pop() {
            self.rotation_steps = prev_rot;
            self.set_toast("Rotación deshecha");
        }
    }

    fn redo_last(&mut self) {
        if self.draw_mode {
            if let Some(st) = self.draw_redo_stack.pop() {
                self.draw_strokes.push(st);
                self.set_toast("Trazo rehecho");
            }
        }
    }

    fn open_rename_dialog(&mut self) {
        if let Some(path) = self.files.get(self.current_index) {
            self.rename_input = file_name_str(path);
            self.rename_dialog_open = true;
            self.rename_focus_needed = true;
        }
    }

    fn execute_rename(&mut self) {
        let new_name = self.rename_input.trim().to_string();
        if new_name.is_empty()
            || new_name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        {
            self.set_toast("Nombre de archivo no válido");
            return;
        }
        let Some(old_path) = self.files.get(self.current_index).cloned() else {
            return;
        };
        let Some(parent) = old_path.parent() else {
            return;
        };
        let new_path = parent.join(&new_name);
        if new_path == old_path {
            self.rename_dialog_open = false;
            return;
        }
        if new_path.exists() {
            self.set_toast("Ya existe un archivo con ese nombre");
            return;
        }
        match std::fs::rename(&old_path, &new_path) {
            Ok(()) => {
                self.thumbs.remove_path(&old_path);
                self.files[self.current_index] = new_path.clone();
                self.displayed_path = Some(new_path);
                self.loader.set_files(self.files.clone(), self.current_index);
                self.rename_dialog_open = false;
                self.set_toast(format!("Renombrado a {new_name}"));
            }
            Err(e) => {
                self.set_toast(format!("Error al renombrar: {e}"));
            }
        }
    }

    fn transfer_current_to_folder(&mut self, is_move: bool) {
        let Some(src) = self.files.get(self.current_index).cloned() else {
            return;
        };
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        match transfer_file_to_dir(&src, &dir, is_move) {
            Ok(dst) => {
                if is_move {
                    self.thumbs.remove_path(&src);
                    self.files.remove(self.current_index);
                    if self.current_index >= self.files.len() && !self.files.is_empty() {
                        self.current_index = self.files.len() - 1;
                    }
                    self.clear_displayed_image();
                    self.loader.remove_path(&src, self.current_index);
                    self.set_toast(format!("Movido a {}", file_name_str(&dir)));
                } else {
                    self.set_toast(format!("Copiado: {}", file_name_str(&dst)));
                }
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn apply_gallery_sort(&mut self, mode: SortMode, asc: bool) {
        if self.files.is_empty() {
            self.sort_mode = mode;
            self.sort_asc = asc;
            return;
        }
        let current = self.files.get(self.current_index).cloned();
        self.sort_mode = mode;
        self.sort_asc = asc;
        sort_files(&mut self.files, mode, asc);
        if let Some(cur) = current {
            if let Some(pos) = self.files.iter().position(|p| p == &cur) {
                self.current_index = pos;
            }
        }
        self.loader.set_files(self.files.clone(), self.current_index);
    }

    fn start_compare_picker(&mut self, ctx: &egui::Context) {
        let mut dlg = rfd::FileDialog::new().set_title("Elegir segunda foto para comparar (B)").add_filter(
            "Imágenes",
            &[
                "png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "tif", "tiff", "tga", "qoi",
                "svg", "heic", "heif", "avif",
            ],
        );
        if let Some(cur) = self.files.get(self.current_index) {
            if let Some(parent) = cur.parent() {
                dlg = dlg.set_directory(parent);
            }
        }
        let Some(chosen) = dlg.pick_file() else {
            return;
        };
        self.set_compare_target(ctx, chosen);
        self.compare_mode = true;
        self.crop_mode = false;
        self.draw_mode = false;
    }

    fn set_compare_target(&mut self, ctx: &egui::Context, target: PathBuf) {
        if let Some(pos) = self.files.iter().position(|p| p == &target) {
            self.compare_index = Some(pos);
        } else {
            self.compare_index = None;
        }
        self.compare_path = Some(target.clone());
        self.compare_texture = None;
        self.compare_image = None;
        self.compare_pan_b = Vec2::ZERO;
        self.compare_zoom_b = 1.0;
        self.compare_fit_b = true;

        if let Some(CacheEntry::Ready(img)) = self.loader.get(&target) {
            let ci = match &img.data {
                ImageData::Static(ci) => ci.clone(),
                ImageData::Animated(frames) => frames[0].image.clone(),
            };
            self.compare_texture = Some(ctx.load_texture(
                "rocavisor_compare_b",
                ci,
                TextureOptions::LINEAR,
            ));
            self.compare_image = Some(img);
        } else if self.compare_index.is_some() {
            if let Some(idx) = self.compare_index {
                self.loader.focus(idx);
            }
        } else {
            // Archivo de otra carpeta: decodificar directamente
            match crate::loader::decode_image(&target) {
                Ok(img) => {
                    let ci = match &img.data {
                        ImageData::Static(ci) => ci.clone(),
                        ImageData::Animated(frames) => frames[0].image.clone(),
                    };
                    self.compare_texture = Some(ctx.load_texture(
                        "rocavisor_compare_b",
                        ci,
                        TextureOptions::LINEAR,
                    ));
                    self.compare_image = Some(Arc::new(img));
                }
                Err(e) => {
                    self.set_toast(format!("No se pudo cargar B: {e}"));
                }
            }
        }
    }

    fn sync_compare_image(&mut self, ctx: &egui::Context) {
        if !self.compare_mode {
            return;
        }
        let Some(ref target) = self.compare_path.clone() else {
            if self.files.len() >= 2 {
                let idx = (self.current_index + 1) % self.files.len();
                let next = self.files[idx].clone();
                self.set_compare_target(ctx, next);
            }
            return;
        };
        if self.compare_texture.is_some() {
            return;
        }
        if let Some(CacheEntry::Ready(img)) = self.loader.get(target) {
            let ci = match &img.data {
                ImageData::Static(ci) => ci.clone(),
                ImageData::Animated(frames) => frames[0].image.clone(),
            };
            self.compare_texture = Some(ctx.load_texture(
                "rocavisor_compare_b",
                ci,
                TextureOptions::LINEAR,
            ));
            self.compare_image = Some(img);
        } else if let Some(idx) = self.compare_index {
            self.loader.focus(idx);
        }
    }

    fn paste_image_from_clipboard(&mut self) {
        let img = match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
            Ok(img) => img,
            Err(_) => {
                self.set_toast("No hay ninguna imagen en el portapapeles");
                return;
            }
        };
        let Some(rgba) = RgbaImage::from_raw(
            img.width as u32,
            img.height as u32,
            img.bytes.into_owned(),
        ) else {
            self.set_toast("No se pudo leer la imagen del portapapeles");
            return;
        };
        let dir = std::env::temp_dir().join("RocaVisor");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.set_toast(format!("Error al crear carpeta temporal: {e}"));
            return;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("portapapeles_{stamp}.png"));
        if let Err(e) = rgba.save(&path) {
            self.set_toast(format!("Error al guardar captura: {e}"));
            return;
        }
        self.open_path(path);
        self.set_toast("Imagen pegada desde el portapapeles");
    }

    fn sample_displayed_pixel(&self, rot_pos: Pos2) -> Option<Color32> {
        let img = self.displayed_image.as_ref()?;
        let src = match &img.data {
            ImageData::Static(ci) => ci,
            ImageData::Animated(frames) => &frames[self.gif_frame_idx % frames.len()].image,
        };
        let sw = src.width() as i32;
        let sh = src.height() as i32;
        if sw <= 0 || sh <= 0 {
            return None;
        }
        let base = self.rotated_image_size(img);
        let rx = (rot_pos.x.floor() as i32).clamp(0, base.x as i32 - 1);
        let ry = (rot_pos.y.floor() as i32).clamp(0, base.y as i32 - 1);

        // Deshacer rotación (y espejos del editor rápido) para obtener píxel fuente
        let (mut ux, mut uy) = match self.rotation_steps % 4 {
            0 => (rx, ry),
            1 => (ry, sh - 1 - rx),
            2 => (sw - 1 - rx, sh - 1 - ry),
            _ => (sw - 1 - ry, rx),
        };
        if self.adjustments.flip_h {
            ux = sw - 1 - ux;
        }
        if self.adjustments.flip_v {
            uy = sh - 1 - uy;
        }
        let ux = ux.clamp(0, sw - 1) as usize;
        let uy = uy.clamp(0, sh - 1) as usize;
        let px = src.pixels.get(uy * src.width() + ux)?;
        Some(*px)
    }

    fn copy_rgba_to_clipboard(&mut self, crop: Option<Rect>, toast_ok: &str) {
        let Some(rgba) = self.build_cropped_or_rotated_rgba(crop) else {
            return;
        };
        let data = arboard::ImageData {
            width: rgba.width() as usize,
            height: rgba.height() as usize,
            bytes: Cow::Owned(rgba.into_raw()),
        };
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_image(data)) {
            Ok(()) => {
                if crop.is_some() {
                    self.crop_mode = false;
                    self.crop_rect_img = None;
                    self.crop_drag_start_img = None;
                }
                self.set_toast(toast_ok);
            }
            Err(e) => self.set_toast(format!("No se pudo copiar la imagen: {e}")),
        }
    }

    fn copy_current_image_to_clipboard(&mut self) {
        self.copy_rgba_to_clipboard(None, "Imagen copiada al portapapeles");
    }

    fn reveal_in_explorer(&mut self) {
        let Some(path) = self.files.get(self.current_index) else {
            return;
        };
        #[cfg(windows)]
        {
            let mut cmd = Command::new("explorer.exe");
            let arg = format!("/select,{}", path.display());
            cmd.arg(arg);
            match cmd.spawn() {
                Ok(_) => self.set_toast("Abierto en el Explorador"),
                Err(e) => self.set_toast(format!("No se pudo abrir Explorador: {e}")),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            self.set_toast("Disponible solo en Windows");
        }
    }

    fn export_image_dialog(&mut self, crop: Option<Rect>) {
        let Some(rgba) = self.build_cropped_or_rotated_rgba(crop) else {
            return;
        };

        let default_name = self
            .files
            .get(self.current_index)
            .and_then(|p| p.file_stem())
            .map(|s| {
                if crop.is_some() {
                    format!("{}_recorte.png", s.to_string_lossy())
                } else {
                    format!("{}_export.png", s.to_string_lossy())
                }
            })
            .unwrap_or_else(|| "imagen.png".to_string());

        let Some(save_path) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .add_filter("WebP", &["webp"])
            .add_filter("BMP", &["bmp"])
            .save_file()
        else {
            return;
        };

        let ext = save_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "png".to_string());

        let result = match ext.as_str() {
            "jpg" | "jpeg" => DynamicImage::ImageRgba8(rgba)
                .to_rgb8()
                .save_with_format(&save_path, ImageFormat::Jpeg),
            "webp" => rgba.save_with_format(&save_path, ImageFormat::WebP),
            "bmp" => rgba.save_with_format(&save_path, ImageFormat::Bmp),
            _ => rgba.save_with_format(&save_path, ImageFormat::Png),
        };

        match result {
            Ok(()) => {
                self.crop_mode = false;
                self.crop_rect_img = None;
                self.crop_drag_start_img = None;
                self.set_toast(format!("Guardado en {}", file_name_str(&save_path)));
            }
            Err(e) => {
                self.set_toast(format!("Error al guardar: {e}"));
            }
        }
    }

    fn rotated_image_size(&self, img: &LoadedImage) -> Vec2 {
        if self.rotation_steps % 2 == 1 {
            Vec2::new(img.height as f32, img.width as f32)
        } else {
            Vec2::new(img.width as f32, img.height as f32)
        }
    }

    fn fit_zoom_for(&self, img: &LoadedImage, available: Vec2) -> f32 {
        let size = self.rotated_image_size(img);
        if size.x <= 0.0 || size.y <= 0.0 || available.x <= 0.0 || available.y <= 0.0 {
            return 1.0;
        }
        let top_reserve = 28.0;
        let bottom_reserve = if self.config.show_hud && self.config.show_filmstrip && !self.grid_mode {
            FILMSTRIP_HEIGHT + 28.0
        } else {
            28.0
        };
        let pad_w = (available.x - 44.0).max(80.0);
        let pad_h = (available.y - top_reserve - bottom_reserve).max(80.0);
        let scale_x = pad_w / size.x;
        let scale_y = pad_h / size.y;
        scale_x.min(scale_y).min(1.0)
    }

    fn image_center_offset(&self) -> Vec2 {
        if !self.config.show_hud || self.fullscreen || self.grid_mode || !self.config.show_filmstrip {
            return Vec2::ZERO;
        }
        Vec2::new(0.0, -(FILMSTRIP_HEIGHT + 12.0) * 0.5)
    }

    fn current_effective_zoom(&self, available: Vec2) -> f32 {
        if self.fit_mode {
            if let Some(ref img) = self.displayed_image {
                return self.fit_zoom_for(img, available);
            }
        }
        self.zoom
    }

    fn zoom_at_point(&mut self, available: Vec2, canvas_center: Pos2, anchor: Pos2, factor: f32) {
        let Some(ref img) = self.displayed_image else {
            return;
        };
        let old_zoom = if self.fit_mode {
            self.fit_zoom_for(img, available)
        } else {
            self.zoom
        };
        let new_zoom = (old_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let ratio = new_zoom / old_zoom.max(0.0001);

        let anchor_offset = anchor - canvas_center;
        self.pan = anchor_offset - (anchor_offset - self.pan) * ratio;
        self.zoom = new_zoom;
        self.fit_mode = false;
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.into_iter().next() {
            self.open_path(first);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, canvas_rect: Rect) {
        if self.delete_confirm_open || self.rename_dialog_open {
            let confirm = ctx.input(|i| i.key_pressed(Key::Enter));
            let cancel = ctx.input(|i| i.key_pressed(Key::Escape));
            if confirm {
                if self.dont_ask_delete_again {
                    self.config.confirm_delete = false;
                    self.config_dirty = true;
                }
                self.delete_confirm_open = false;
                self.execute_delete_current();
            } else if cancel {
                self.delete_confirm_open = false;
            }
            return;
        }

        let mut toggle_fs = false;
        let mut open_file = false;
        let mut copy_path = false;
        let mut copy_img = false;
        let mut reveal_exp = false;
        let mut save_as = false;
        let mut delete_req = false;
        let mut apply_crop = false;
        let mut toggle_slide = false;
        let mut undo_req = false;
        let mut redo_req = false;
        let mut paste_img = false;
        let mut rename_req = false;

        ctx.input(|i| {
            if !self.crop_mode && !self.rename_dialog_open {
                if i.key_pressed(Key::ArrowRight)
                    || i.key_pressed(Key::D)
                    || i.key_pressed(Key::Space)
                    || i.key_pressed(Key::PageDown)
                {
                    self.navigate_by(1);
                }
                if i.key_pressed(Key::ArrowLeft)
                    || i.key_pressed(Key::A)
                    || i.key_pressed(Key::PageUp)
                {
                    self.navigate_by(-1);
                }
                if i.key_pressed(Key::Home) {
                    self.navigate_to(0);
                }
                if i.key_pressed(Key::End) && !self.files.is_empty() {
                    let last = self.files.len() - 1;
                    self.navigate_to(last);
                }
            } else if i.key_pressed(Key::Enter) && self.crop_rect_img.is_some() {
                apply_crop = true;
            }

            if i.key_pressed(Key::F1) {
                self.shortcuts_open = !self.shortcuts_open;
            }
            if i.key_pressed(Key::F11) {
                toggle_fs = true;
            }
            if i.key_pressed(Key::Escape) {
                if self.shortcuts_open {
                    self.shortcuts_open = false;
                } else if self.eyedropper_mode {
                    self.eyedropper_mode = false;
                } else if self.jump_input_open {
                    self.jump_input_open = false;
                } else if self.draw_mode {
                    self.draw_mode = false;
                    self.draw_active = false;
                } else if self.crop_mode {
                    self.crop_mode = false;
                    self.crop_rect_img = None;
                    self.crop_drag_start_img = None;
                } else if self.compare_mode {
                    self.compare_mode = false;
                } else if self.grid_mode {
                    self.grid_mode = false;
                } else if self.fullscreen {
                    toggle_fs = true;
                }
            }
            if i.key_pressed(Key::M) && self.displayed_image.is_some() && !self.grid_mode {
                self.draw_mode = !self.draw_mode;
                if self.draw_mode {
                    self.crop_mode = false;
                }
            }
            if i.key_pressed(Key::F) || i.key_pressed(Key::Num0) {
                self.fit_mode = true;
                self.pan = Vec2::ZERO;
            }
            if i.key_pressed(Key::Num1) {
                self.fit_mode = false;
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
            }
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                self.zoom_at_point(
                    canvas_rect.size(),
                    canvas_rect.center(),
                    canvas_rect.center(),
                    1.25,
                );
            }
            if i.key_pressed(Key::Minus) {
                self.zoom_at_point(
                    canvas_rect.size(),
                    canvas_rect.center(),
                    canvas_rect.center(),
                    1.0 / 1.25,
                );
            }
            if i.key_pressed(Key::R) && !i.modifiers.ctrl {
                self.rotate_by(1);
            }
            if i.key_pressed(Key::L) {
                self.rotate_by(3);
            }
            if i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(Key::Z) {
                redo_req = true;
            } else if i.modifiers.ctrl && i.key_pressed(Key::Z) {
                undo_req = true;
            } else if i.modifiers.ctrl && i.key_pressed(Key::Y) {
                redo_req = true;
            }
            if i.key_pressed(Key::F2) && !self.files.is_empty() {
                rename_req = true;
            }
            if i.key_pressed(Key::Q) && self.displayed_image.is_some() && !self.grid_mode {
                self.eyedropper_mode = !self.eyedropper_mode;
                if self.eyedropper_mode {
                    self.crop_mode = false;
                }
            }
            if i.key_pressed(Key::V) && i.modifiers.ctrl {
                paste_img = true;
            } else if i.key_pressed(Key::V) && self.displayed_image.is_some() && !self.grid_mode {
                if self.compare_mode {
                    self.compare_mode = false;
                } else {
                    self.start_compare_picker(ctx);
                }
            }
            if i.key_pressed(Key::E) && !i.modifiers.ctrl && self.displayed_image.is_some() && !self.grid_mode {
                self.editor_open = !self.editor_open;
            }
            if i.key_pressed(Key::I) {
                self.config.show_info = !self.config.show_info;
                self.config_dirty = true;
            }
            if i.key_pressed(Key::H) {
                self.config.show_hud = !self.config.show_hud;
                self.config_dirty = true;
            }
            if i.key_pressed(Key::T) {
                self.config.show_filmstrip = !self.config.show_filmstrip;
                self.config_dirty = true;
            }
            if i.key_pressed(Key::G) && !self.files.is_empty() {
                self.grid_mode = !self.grid_mode;
                self.crop_mode = false;
            }
            if i.key_pressed(Key::B) {
                self.config.canvas_bg = self.config.canvas_bg.next();
                self.config_dirty = true;
            }
            if i.key_pressed(Key::Z) {
                self.config.lock_zoom_across_images = !self.config.lock_zoom_across_images;
                self.config_dirty = true;
            }
            if i.key_pressed(Key::K) && self.displayed_image.is_some() && !self.grid_mode {
                self.crop_mode = !self.crop_mode;
                self.crop_rect_img = None;
                self.crop_drag_start_img = None;
            }
            if i.key_pressed(Key::P) || i.key_pressed(Key::F5) {
                toggle_slide = true;
            }
            if i.key_pressed(Key::O) {
                open_file = true;
            }
            if i.key_pressed(Key::Delete) {
                delete_req = true;
            }
            if i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(Key::C) {
                copy_img = true;
            } else if i.modifiers.ctrl && i.key_pressed(Key::C) {
                copy_path = true;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::E) {
                reveal_exp = true;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::S) {
                save_as = true;
            }

            // Botones laterales del ratón (atrás / adelante)
            if i.pointer.button_pressed(PointerButton::Extra1) {
                self.navigate_by(-1);
            }
            if i.pointer.button_pressed(PointerButton::Extra2) {
                self.navigate_by(1);
            }
        });

        if toggle_fs {
            self.toggle_fullscreen(ctx);
        }
        if open_file {
            self.open_file_dialog();
        }
        if copy_img {
            self.copy_current_image_to_clipboard();
        } else if copy_path {
            if let Some(path) = self.files.get(self.current_index) {
                ctx.copy_text(path.to_string_lossy().into_owned());
                self.set_toast("Ruta copiada al portapapeles");
            }
        }
        if reveal_exp {
            self.reveal_in_explorer();
        }
        if save_as {
            self.export_image_dialog(None);
        }
        if apply_crop {
            self.export_image_dialog(self.crop_rect_img);
        }
        if delete_req {
            self.request_delete_current();
        }
        if toggle_slide {
            self.toggle_slideshow();
        }
        if undo_req {
            self.undo_last();
        }
        if redo_req {
            self.redo_last();
        }
        if paste_img {
            self.paste_image_from_clipboard();
        }
        if rename_req {
            self.open_rename_dialog();
        }
    }

    fn hud_visible(&self, ctx: &egui::Context) -> bool {
        if !self.config.show_hud {
            return false;
        }
        if !self.fullscreen {
            return true;
        }
        if let Some(pos) = ctx.pointer_hover_pos() {
            let screen = ctx.screen_rect();
            let bottom_guard = if self.config.show_filmstrip {
                72.0 + FILMSTRIP_HEIGHT
            } else {
                72.0
            };
            if pos.y < 72.0 || pos.y > screen.bottom() - bottom_guard {
                return true;
            }
        }
        self.pointer_last_moved.elapsed() < Duration::from_millis(1600)
    }

    fn register_windows_open_with(&mut self) {
        #[cfg(windows)]
        {
            if let Ok(exe) = std::env::current_exe() {
                let script = PathBuf::from("scripts").join("register_windows.ps1");
                let script_path = if script.exists() {
                    script
                } else {
                    exe.parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join("scripts")
                        .join("register_windows.ps1")
                };
                if script_path.exists() {
                    let res = Command::new("powershell")
                        .args([
                            "-NoProfile",
                            "-ExecutionPolicy",
                            "Bypass",
                            "-File",
                            &script_path.to_string_lossy(),
                            "-ExePath",
                            &exe.to_string_lossy(),
                        ])
                        .spawn();
                    match res {
                        Ok(_) => self.set_toast("Registrando RocaVisor en 'Abrir con...'"),
                        Err(e) => self.set_toast(format!("Error al registrar: {e}")),
                    }
                } else {
                    self.set_toast("No se encontró scripts/register_windows.ps1");
                }
            }
        }
    }

    fn palette(&self) -> ThemePalette {
        ThemePalette::from_theme(self.config.ui_theme)
    }

    fn set_theme(&mut self, ctx: &egui::Context, theme: UiTheme) {
        self.config.ui_theme = theme;
        self.config_dirty = true;
        configure_visuals(ctx, theme);
    }

    fn theme_icon_label_btn(
        ui: &mut egui::Ui,
        p: ThemePalette,
        icon: &str,
        label: &str,
        tooltip: &str,
        active: bool,
        enabled: bool,
    ) -> egui::Response {
        let font = if p.is_editorial {
            FontId::proportional(13.5)
        } else {
            FontId::monospace(12.5)
        };
        let galley = ui.painter().layout_no_wrap(
            label.to_string(),
            font.clone(),
            Color32::WHITE,
        );
        let pad_x = 12.0;
        let icon_w = 18.0;
        let gap = 7.0;
        let width = pad_x + icon_w + gap + galley.size().x + pad_x;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
        let hovered = enabled && resp.hovered();
        let fill = if active {
            p.accent
        } else if hovered {
            if p.is_editorial {
                Color32::from_rgba_unmultiplied(245, 240, 232, 26)
            } else {
                Color32::from_rgba_unmultiplied(34, 211, 238, 42)
            }
        } else {
            p.btn_bg
        };
        let stroke = Stroke::new(
            1.0_f32,
            if active || hovered {
                p.accent
            } else if enabled {
                p.btn_border
            } else {
                Color32::from_rgba_unmultiplied(120, 120, 120, 44)
            },
        );
        let fg = if !enabled {
            Color32::from_rgb(100, 96, 92)
        } else if active {
            p.accent_text
        } else if hovered {
            Color32::WHITE
        } else {
            p.btn_text
        };

        ui.painter().rect_filled(rect, p.btn_rounding, fill);
        ui.painter().rect_stroke(rect, p.btn_rounding, stroke);
        Self::draw_menu_icon(
            ui.painter(),
            icon,
            Pos2::new(rect.left() + pad_x + icon_w * 0.5, rect.center().y),
            fg,
        );
        ui.painter().text(
            Pos2::new(rect.left() + pad_x + icon_w + gap, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
        resp.on_hover_text(tooltip)
    }

    fn theme_icon_btn(
        ui: &mut egui::Ui,
        p: ThemePalette,
        icon: &str,
        tooltip: &str,
        active: bool,
        enabled: bool,
    ) -> egui::Response {
        let size = Vec2::new(40.0, 34.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let hovered = enabled && resp.hovered();
        let fill = if active {
            p.accent
        } else if hovered {
            if p.is_editorial {
                Color32::from_rgba_unmultiplied(245, 240, 232, 26)
            } else {
                Color32::from_rgba_unmultiplied(34, 211, 238, 42)
            }
        } else {
            p.btn_bg
        };
        let stroke = Stroke::new(
            1.0_f32,
            if active || hovered {
                p.accent
            } else if enabled {
                p.btn_border
            } else {
                Color32::from_rgba_unmultiplied(120, 120, 120, 44)
            },
        );
        let icon_color = if !enabled {
            Color32::from_rgb(100, 96, 92)
        } else if active {
            p.accent_text
        } else if hovered {
            Color32::WHITE
        } else {
            p.btn_text
        };

        ui.painter().rect_filled(rect, p.btn_rounding, fill);
        ui.painter().rect_stroke(rect, p.btn_rounding, stroke);
        Self::draw_menu_icon(ui.painter(), icon, rect.center(), icon_color);
        let resp = resp.on_hover_text(tooltip);
        if enabled {
            resp
        } else {
            resp.on_disabled_hover_text(tooltip)
        }
    }

    fn theme_toggle_row(
        ui: &mut egui::Ui,
        p: ThemePalette,
        label: &str,
        value: &mut bool,
    ) -> bool {
        let h = 24.0_f32;
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width().max(240.0), h),
            Sense::click(),
        );
        if resp.hovered() {
            ui.painter().rect_filled(
                rect.expand2(Vec2::new(4.0, 1.0)),
                6.0,
                Color32::from_white_alpha(14),
            );
        }
        let text_color = if *value { TEXT_PRIMARY } else { p.btn_text };
        ui.painter().text(
            Pos2::new(rect.left() + 2.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            text_color,
        );
        // Interruptor tipo cápsula moderna (adiós checkboxes circulares raros)
        let sw_size = Vec2::new(34.0, 19.0);
        let sw_rect = Rect::from_min_size(
            Pos2::new(rect.right() - sw_size.x - 2.0, rect.center().y - sw_size.y * 0.5),
            sw_size,
        );
        let track_color = if *value { p.accent } else { p.scrubber_track };
        ui.painter().rect_filled(sw_rect, sw_size.y * 0.5, track_color);
        if !*value {
            ui.painter().rect_stroke(
                sw_rect,
                sw_size.y * 0.5,
                Stroke::new(1.0_f32, p.btn_border),
            );
        }
        let knob_r = 6.8_f32;
        let knob_x = if *value {
            sw_rect.right() - sw_size.y * 0.5
        } else {
            sw_rect.left() + sw_size.y * 0.5
        };
        let knob_color = if *value { p.accent_text } else { p.scrubber_knob };
        ui.painter().circle_filled(Pos2::new(knob_x, sw_rect.center().y), knob_r, knob_color);
        if resp.clicked() {
            *value = !*value;
            true
        } else {
            false
        }
    }

    fn theme_btn(
        ui: &mut egui::Ui,
        p: ThemePalette,
        label: &str,
        active: bool,
        enabled: bool,
    ) -> egui::Response {
        let fill = if active { p.accent } else { p.btn_bg };
        let text_color = if !enabled {
            Color32::from_rgb(100, 96, 92)
        } else if active {
            p.accent_text
        } else {
            p.btn_text
        };
        let stroke = Stroke::new(
            1.0_f32,
            if active {
                p.accent
            } else if enabled {
                p.btn_border
            } else {
                Color32::from_rgba_unmultiplied(120, 120, 120, 48)
            },
        );
        let mut rt = RichText::new(label)
            .size(if p.is_editorial { 13.5 } else { 13.0 })
            .color(text_color);
        if !p.is_editorial {
            rt = rt.monospace();
        }
        if active {
            rt = rt.strong();
        }
        ui.add_enabled(
            enabled,
            egui::Button::new(rt)
                .fill(fill)
                .stroke(stroke)
                .rounding(Rounding::same(p.btn_rounding))
                .min_size(Vec2::new(40.0, 34.0)),
        )
    }

    fn glass_pill_frame(&self) -> egui::Frame {
        let p = self.palette();
        egui::Frame::none()
            .fill(p.panel_bg)
            .rounding(Rounding::same(if p.is_editorial { 999.0 } else { 6.0 }))
            .stroke(Stroke::new(1.0_f32, p.bar_top_border))
            .shadow(egui::epaint::Shadow {
                offset: Vec2::new(0.0, 6.0),
                blur: 20.0,
                spread: 0.0,
                color: Color32::from_rgba_premultiplied(0, 0, 0, 110),
            })
            .inner_margin(egui::Margin::symmetric(14.0, 8.0))
    }

    fn glass_card_frame(&self, rounding: f32) -> egui::Frame {
        let p = self.palette();
        egui::Frame::none()
            .fill(p.panel_bg)
            .rounding(Rounding::same(rounding.min(if p.is_editorial { 10.0 } else { 6.0 })))
            .stroke(Stroke::new(1.0_f32, p.bar_top_border))
            .shadow(egui::epaint::Shadow {
                offset: Vec2::new(0.0, 8.0),
                blur: 24.0,
                spread: 0.0,
                color: Color32::from_rgba_premultiplied(0, 0, 0, 120),
            })
            .inner_margin(egui::Margin::same(10.0))
    }

    fn render_ambient_background(&self, painter: &egui::Painter, rect: Rect) {
        match self.config.canvas_bg {
            CanvasBg::Ambient => {
                let p = self.palette();
                if p.is_editorial {
                    painter.rect_filled(rect, 0.0, p.canvas_bg_flat);
                } else {
                    // Fondo Cyber Neon profundo (#161438 -> #070712 -> #04040a)
                    let mut mesh = Mesh::default();
                    let c_tl = Color32::from_rgb(22, 20, 56);
                    let c_tr = Color32::from_rgb(10, 12, 30);
                    let c_br = Color32::from_rgb(4, 4, 10);
                    let c_bl = Color32::from_rgb(7, 7, 18);
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: rect.left_top(),
                        uv: Pos2::ZERO,
                        color: c_tl,
                    });
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: rect.right_top(),
                        uv: Pos2::ZERO,
                        color: c_tr,
                    });
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: rect.right_bottom(),
                        uv: Pos2::ZERO,
                        color: c_br,
                    });
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: rect.left_bottom(),
                        uv: Pos2::ZERO,
                        color: c_bl,
                    });
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    painter.add(egui::Shape::mesh(mesh));

                    if let Some(ref amb) = self.ambient_texture {
                        painter.image(
                            amb.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 32),
                        );
                    }
                }
            }
            CanvasBg::Dark => {
                painter.rect_filled(rect, 0.0, Color32::from_rgb(16, 17, 20));
            }
            CanvasBg::Black => {
                painter.rect_filled(rect, 0.0, Color32::BLACK);
            }
            CanvasBg::Gray => {
                painter.rect_filled(rect, 0.0, Color32::from_rgb(44, 47, 54));
            }
            CanvasBg::Checker => {
                painter.rect_filled(rect, 0.0, Color32::from_rgb(24, 26, 30));
            }
        }
    }

    fn draw_menu_icon(painter: &egui::Painter, kind: &str, center: Pos2, color: Color32) {
        let s = Stroke::new(1.4_f32, color);
        match kind {
            "copy" => {
                painter.rect_stroke(Rect::from_center_size(center + Vec2::new(2.0, -2.0), Vec2::splat(9.0)), 1.5, s);
                painter.rect_stroke(Rect::from_center_size(center + Vec2::new(-2.0, 2.0), Vec2::splat(9.0)), 1.5, s);
            }
            "path" => {
                painter.line_segment([center + Vec2::new(-5.0, 0.0), center + Vec2::new(5.0, 0.0)], s);
                painter.circle_stroke(center + Vec2::new(-4.0, 0.0), 2.8, s);
                painter.circle_stroke(center + Vec2::new(4.0, 0.0), 2.8, s);
            }
            "crop" => {
                painter.line_segment([center + Vec2::new(-5.0, -2.0), center + Vec2::new(3.0, -2.0)], s);
                painter.line_segment([center + Vec2::new(-2.0, -5.0), center + Vec2::new(-2.0, 3.0)], s);
                painter.line_segment([center + Vec2::new(-2.0, 3.0), center + Vec2::new(5.0, 3.0)], s);
                painter.line_segment([center + Vec2::new(3.0, -2.0), center + Vec2::new(3.0, 5.0)], s);
            }
            "save" => {
                let r = Rect::from_center_size(center, Vec2::splat(11.0));
                painter.rect_stroke(r, 1.5, s);
                painter.rect_stroke(Rect::from_min_size(r.min + Vec2::new(2.5, 0.0), Vec2::new(6.0, 4.0)), 0.0, s);
            }
            "folder" => {
                let r = Rect::from_center_size(center + Vec2::new(0.0, 1.0), Vec2::new(12.0, 8.0));
                painter.rect_stroke(r, 1.5, s);
                painter.line_segment([r.min, r.min + Vec2::new(4.5, -2.5)], s);
                painter.line_segment([r.min + Vec2::new(4.5, -2.5), r.min + Vec2::new(6.0, 0.0)], s);
            }
            "fit" => {
                let r = Rect::from_center_size(center, Vec2::splat(11.0));
                painter.line_segment([r.left_top(), r.left_top() + Vec2::new(3.5, 0.0)], s);
                painter.line_segment([r.left_top(), r.left_top() + Vec2::new(0.0, 3.5)], s);
                painter.line_segment([r.right_top(), r.right_top() + Vec2::new(-3.5, 0.0)], s);
                painter.line_segment([r.right_top(), r.right_top() + Vec2::new(0.0, 3.5)], s);
                painter.line_segment([r.left_bottom(), r.left_bottom() + Vec2::new(3.5, 0.0)], s);
                painter.line_segment([r.left_bottom(), r.left_bottom() + Vec2::new(0.0, -3.5)], s);
                painter.line_segment([r.right_bottom(), r.right_bottom() + Vec2::new(-3.5, 0.0)], s);
                painter.line_segment([r.right_bottom(), r.right_bottom() + Vec2::new(0.0, -3.5)], s);
            }
            "one" => {
                painter.rect_stroke(Rect::from_center_size(center, Vec2::splat(10.0)), 1.5, s);
                painter.circle_filled(center, 1.6, color);
            }
            "image" => {
                let r = Rect::from_center_size(center, Vec2::new(14.0, 11.0));
                painter.rect_stroke(r, 2.0, s);
                painter.circle_filled(r.min + Vec2::new(4.0, 3.5), 1.4, color);
                painter.line_segment([r.left_bottom() + Vec2::new(2.0, -2.0), r.center() + Vec2::new(-1.0, 0.5)], s);
                painter.line_segment([r.center() + Vec2::new(-1.0, 0.5), r.right_bottom() + Vec2::new(-2.0, -3.5)], s);
            }
            "grid" => {
                for dy in [-3.5_f32, 3.5_f32] {
                    for dx in [-3.5_f32, 3.5_f32] {
                        painter.rect_stroke(
                            Rect::from_center_size(center + Vec2::new(dx, dy), Vec2::splat(5.2)),
                            1.0,
                            s,
                        );
                    }
                }
            }
            "strip" => {
                let r = Rect::from_center_size(center, Vec2::new(15.0, 9.0));
                painter.rect_stroke(r, 1.5, s);
                painter.line_segment([Pos2::new(r.left() + 5.0, r.top()), Pos2::new(r.left() + 5.0, r.bottom())], s);
                painter.line_segment([Pos2::new(r.left() + 10.0, r.top()), Pos2::new(r.left() + 10.0, r.bottom())], s);
            }
            "play" => {
                let pts = vec![
                    center + Vec2::new(-3.5, -5.5),
                    center + Vec2::new(5.5, 0.0),
                    center + Vec2::new(-3.5, 5.5),
                ];
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            }
            "pause" => {
                painter.rect_filled(Rect::from_center_size(center + Vec2::new(-3.0, 0.0), Vec2::new(2.8, 10.0)), 1.0, color);
                painter.rect_filled(Rect::from_center_size(center + Vec2::new(3.0, 0.0), Vec2::new(2.8, 10.0)), 1.0, color);
            }
            "info" => {
                painter.circle_stroke(center, 6.5, s);
                painter.circle_filled(center + Vec2::new(0.0, -3.0), 1.0, color);
                painter.line_segment([center + Vec2::new(0.0, -0.5), center + Vec2::new(0.0, 3.8)], s);
            }
            "fullscreen" => {
                // 4 esquinas hacia afuera (entrar a pantalla completa)
                let r = Rect::from_center_size(center, Vec2::splat(13.0));
                let l = 4.0;
                painter.line_segment([r.left_top(), r.left_top() + Vec2::new(l, 0.0)], s);
                painter.line_segment([r.left_top(), r.left_top() + Vec2::new(0.0, l)], s);
                painter.line_segment([r.right_top(), r.right_top() + Vec2::new(-l, 0.0)], s);
                painter.line_segment([r.right_top(), r.right_top() + Vec2::new(0.0, l)], s);
                painter.line_segment([r.left_bottom(), r.left_bottom() + Vec2::new(l, 0.0)], s);
                painter.line_segment([r.left_bottom(), r.left_bottom() + Vec2::new(0.0, -l)], s);
                painter.line_segment([r.right_bottom(), r.right_bottom() + Vec2::new(-l, 0.0)], s);
                painter.line_segment([r.right_bottom(), r.right_bottom() + Vec2::new(0.0, -l)], s);
            }
            "fullscreen_exit" => {
                // 4 esquinas hacia adentro (salir de pantalla completa)
                let r = Rect::from_center_size(center, Vec2::splat(7.0));
                let l = 3.8;
                painter.line_segment([r.left_top() + Vec2::new(-l, 0.0), r.left_top()], s);
                painter.line_segment([r.left_top() + Vec2::new(0.0, -l), r.left_top()], s);
                painter.line_segment([r.right_top() + Vec2::new(l, 0.0), r.right_top()], s);
                painter.line_segment([r.right_top() + Vec2::new(0.0, -l), r.right_top()], s);
                painter.line_segment([r.left_bottom() + Vec2::new(-l, 0.0), r.left_bottom()], s);
                painter.line_segment([r.left_bottom() + Vec2::new(0.0, l), r.left_bottom()], s);
                painter.line_segment([r.right_bottom() + Vec2::new(l, 0.0), r.right_bottom()], s);
                painter.line_segment([r.right_bottom() + Vec2::new(0.0, l), r.right_bottom()], s);
            }
            "gear" => {
                painter.circle_stroke(center, 4.0, s);
                for k in 0..8 {
                    let a = (k as f32) * std::f32::consts::FRAC_PI_4;
                    let d = Vec2::new(a.cos(), a.sin());
                    painter.line_segment([center + d * 4.5, center + d * 6.8], Stroke::new(1.8_f32, color));
                }
            }
            "minus" => {
                painter.line_segment([center + Vec2::new(-5.0, 0.0), center + Vec2::new(5.0, 0.0)], Stroke::new(1.8_f32, color));
            }
            "prev" => {
                painter.line_segment([center + Vec2::new(2.5, -5.0), center + Vec2::new(-3.0, 0.0)], Stroke::new(1.8_f32, color));
                painter.line_segment([center + Vec2::new(-3.0, 0.0), center + Vec2::new(2.5, 5.0)], Stroke::new(1.8_f32, color));
            }
            "next" => {
                painter.line_segment([center + Vec2::new(-2.5, -5.0), center + Vec2::new(3.0, 0.0)], Stroke::new(1.8_f32, color));
                painter.line_segment([center + Vec2::new(3.0, 0.0), center + Vec2::new(-2.5, 5.0)], Stroke::new(1.8_f32, color));
            }
            "rot_right" => {
                // Arco limpio en sentido horario desde las 12h (menos un hueco arriba-izq)
                // con punta triangular sólida apuntando en sentido horario
                let r = 6.0;
                let mut pts = Vec::new();
                let start = -std::f32::consts::FRAC_PI_2 - 0.15;
                let sweep = std::f32::consts::PI * 1.45;
                for i in 0..=20 {
                    let a = start + (i as f32 / 20.0) * sweep;
                    pts.push(center + Vec2::new(a.cos() * r, a.sin() * r));
                }
                painter.add(egui::Shape::line(pts, Stroke::new(1.7_f32, color)));
                // Punta triangular en el extremo superior apuntando a la derecha (horario)
                let tip = center + Vec2::new(1.8, -r);
                let head = vec![
                    tip + Vec2::new(3.2, 0.4),
                    tip + Vec2::new(-1.8, -3.2),
                    tip + Vec2::new(-1.8, 3.2),
                ];
                painter.add(egui::Shape::convex_polygon(head, color, Stroke::NONE));
            }
            "undo" => {
                // Flecha curva de deshacer simétrica (apunta a la izquierda)
                let c = center + Vec2::new(0.0, 0.8);
                let r = 5.0_f32;
                let a_start = std::f32::consts::PI * 0.25;
                let a_end = -std::f32::consts::PI * 0.85;
                let steps = 18;
                let pts: Vec<Pos2> = (0..=steps)
                    .map(|i| {
                        let a = a_start + (a_end - a_start) * (i as f32 / steps as f32);
                        c + Vec2::new(a.cos() * r, a.sin() * r)
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, Stroke::new(1.6_f32, color)));
                let tip = c + Vec2::new(a_end.cos() * r, a_end.sin() * r);
                let t = Vec2::new(a_end.sin(), -a_end.cos());
                let n = Vec2::new(-t.y, t.x);
                let head = vec![
                    tip + t * 2.2,
                    tip - t * 2.8 + n * 2.8,
                    tip - t * 2.8 - n * 2.8,
                ];
                painter.add(egui::Shape::convex_polygon(head, color, Stroke::NONE));
            }
            "redo" => {
                // Flecha curva de rehacer simétrica (espejo exacto de undo)
                let c = center + Vec2::new(0.0, 0.8);
                let r = 5.0_f32;
                let a_start = std::f32::consts::PI * 0.25;
                let a_end = -std::f32::consts::PI * 0.85;
                let steps = 18;
                let pts: Vec<Pos2> = (0..=steps)
                    .map(|i| {
                        let a = a_start + (a_end - a_start) * (i as f32 / steps as f32);
                        c + Vec2::new(-a.cos() * r, a.sin() * r)
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, Stroke::new(1.6_f32, color)));
                let tip = c + Vec2::new(-a_end.cos() * r, a_end.sin() * r);
                let t = Vec2::new(-a_end.sin(), -a_end.cos());
                let n = Vec2::new(-t.y, t.x);
                let head = vec![
                    tip + t * 2.2,
                    tip - t * 2.8 + n * 2.8,
                    tip - t * 2.8 - n * 2.8,
                ];
                painter.add(egui::Shape::convex_polygon(head, color, Stroke::NONE));
            }
            "eyedropper" => {
                // Cuentagotas diagonal nítido
                let s = Stroke::new(1.5_f32, color);
                painter.line_segment(
                    [center + Vec2::new(-5.2, 5.2), center + Vec2::new(2.2, -2.2)],
                    s,
                );
                painter.line_segment(
                    [center + Vec2::new(0.2, -4.2), center + Vec2::new(4.2, -0.2)],
                    Stroke::new(1.6_f32, color),
                );
                painter.circle_filled(center + Vec2::new(4.2, -4.2), 2.5, color);
                painter.circle_filled(center + Vec2::new(-5.6, 5.6), 1.3, color);
            }
            "compare" => {
                // Dos imágenes lado a lado con línea divisoria
                let s = Stroke::new(1.5_f32, color);
                let r = Rect::from_center_size(center, Vec2::new(13.0, 10.0));
                painter.rect_stroke(r, 1.5, s);
                painter.line_segment(
                    [Pos2::new(center.x, r.top() - 1.5), Pos2::new(center.x, r.bottom() + 1.5)],
                    Stroke::new(1.6_f32, color),
                );
            }
            "brush" => {
                // Lápiz diagonal nítido con punta triangular, cuerpo y goma
                let s = Stroke::new(1.4_f32, color);
                let d = Vec2::new(0.7071, -0.7071); // hacia arriba-derecha
                let p = Vec2::new(0.7071, 0.7071);  // perpendicular
                let hw = 2.4_f32;
                let tip = center - d * 6.4;
                let cone = center - d * 3.0;
                let ferrule = center + d * 3.4;
                let end = center + d * 5.6;
                let outline = vec![
                    tip,
                    cone + p * hw,
                    end + p * hw,
                    end - p * hw,
                    cone - p * hw,
                    tip,
                ];
                painter.add(egui::Shape::line(outline, s));
                painter.line_segment([ferrule + p * hw, ferrule - p * hw], Stroke::new(1.2_f32, color));
                painter.line_segment([cone + p * hw, cone - p * hw], Stroke::new(1.1_f32, color));
                let lead = center - d * 4.8;
                let lw = 1.1_f32;
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, lead + p * lw, lead - p * lw],
                    color,
                    Stroke::NONE,
                ));
            }
            "flip_h" => {
                painter.line_segment([center + Vec2::new(0.0, -6.5), center + Vec2::new(0.0, 6.5)], Stroke::new(1.3_f32, color));
                let left = vec![
                    center + Vec2::new(-2.2, -4.5),
                    center + Vec2::new(-6.8, 0.0),
                    center + Vec2::new(-2.2, 4.5),
                ];
                let right = vec![
                    center + Vec2::new(2.2, -4.5),
                    center + Vec2::new(6.8, 0.0),
                    center + Vec2::new(2.2, 4.5),
                ];
                painter.add(egui::Shape::convex_polygon(left, color, Stroke::NONE));
                painter.add(egui::Shape::convex_polygon(right, Color32::TRANSPARENT, Stroke::new(1.3_f32, color)));
            }
            "plus" => {
                painter.line_segment([center + Vec2::new(-5.0, 0.0), center + Vec2::new(5.0, 0.0)], Stroke::new(1.8_f32, color));
                painter.line_segment([center + Vec2::new(0.0, -5.0), center + Vec2::new(0.0, 5.0)], Stroke::new(1.8_f32, color));
            }
            "trash" => {
                painter.line_segment([center + Vec2::new(-5.0, -3.5), center + Vec2::new(5.0, -3.5)], s);
                painter.rect_stroke(Rect::from_center_size(center + Vec2::new(0.0, 1.5), Vec2::new(8.0, 8.5)), 1.0, s);
                painter.line_segment([center + Vec2::new(-1.5, -1.0), center + Vec2::new(-1.5, 4.0)], s);
                painter.line_segment([center + Vec2::new(1.5, -1.0), center + Vec2::new(1.5, 4.0)], s);
            }
            _ => {}
        }
    }

    fn menu_row_icon(
        ui: &mut egui::Ui,
        icon: &str,
        label: &str,
        shortcut: &str,
        enabled: bool,
    ) -> bool {
        let row_w = ui.available_width().max(256.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::click());
        let hovered = enabled && resp.hovered();
        if hovered {
            ui.painter().rect_filled(
                rect,
                6.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            );
        }
        let text_color = if enabled {
            TEXT_PRIMARY
        } else {
            Color32::from_rgb(120, 128, 144)
        };
        if !icon.is_empty() {
            Self::draw_menu_icon(
                ui.painter(),
                icon,
                Pos2::new(rect.left() + 16.0, rect.center().y),
                text_color,
            );
        }
        let text_x = if icon.is_empty() {
            rect.left() + 10.0
        } else {
            rect.left() + 34.0
        };
        ui.painter().text(
            Pos2::new(text_x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            text_color,
        );
        if !shortcut.is_empty() {
            ui.painter().text(
                Pos2::new(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                shortcut,
                FontId::proportional(12.0),
                TEXT_MUTED,
            );
        }
        enabled && resp.clicked()
    }

    fn menu_row(ui: &mut egui::Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
        Self::menu_row_icon(ui, "", label, shortcut, enabled)
    }

    fn menu_row_colored(ui: &mut egui::Ui, label: &str, shortcut: &str, color: Color32, enabled: bool) -> bool {
        let row_w = ui.available_width().max(256.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::click());
        if enabled && resp.hovered() {
            ui.painter().rect_filled(
                rect,
                6.0,
                Color32::from_rgba_unmultiplied(232, 96, 96, 44),
            );
        }
        let c = if enabled {
            color
        } else {
            Color32::from_rgb(120, 128, 144)
        };
        Self::draw_menu_icon(ui.painter(), "trash", Pos2::new(rect.left() + 16.0, rect.center().y), c);
        ui.painter().text(
            Pos2::new(rect.left() + 34.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            c,
        );
        if !shortcut.is_empty() {
            ui.painter().text(
                Pos2::new(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                shortcut,
                FontId::proportional(12.0),
                TEXT_MUTED,
            );
        }
        enabled && resp.clicked()
    }

    fn render_context_menu_items(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let has_files = !self.files.is_empty();
        let has_img = self.displayed_image.is_some();

        ui.set_min_width(256.0);
        ui.spacing_mut().item_spacing.y = 2.0;

        if self.crop_mode && self.crop_rect_img.is_some() {
            let cr = self.crop_rect_img;
            if Self::menu_row(ui, "Copiar recorte", "Ctrl+Shift+C", true) {
                self.copy_rgba_to_clipboard(cr, "Recorte copiado al portapapeles");
                ui.close_menu();
            }
            if Self::menu_row(ui, "Guardar recorte...", "Enter", true) {
                self.export_image_dialog(cr);
                ui.close_menu();
            }
            if Self::menu_row(ui, "Cancelar recorte", "Esc", true) {
                self.crop_mode = false;
                self.crop_rect_img = None;
                self.crop_drag_start_img = None;
                ui.close_menu();
            }
            ui.separator();
        }

        if Self::menu_row_icon(ui, "copy", "Copiar imagen", "Ctrl+Shift+C", has_img) {
            self.copy_current_image_to_clipboard();
            ui.close_menu();
        }
        if Self::menu_row_icon(ui, "copy", "Pegar imagen", "Ctrl+V", true) {
            self.paste_image_from_clipboard();
            ui.close_menu();
        }
        if Self::menu_row_icon(ui, "path", "Copiar ruta", "Ctrl+C", has_files) {
            if let Some(path) = self.files.get(self.current_index) {
                ctx.copy_text(path.to_string_lossy().into_owned());
                self.set_toast("Ruta copiada al portapapeles");
            }
            ui.close_menu();
        }
        if Self::menu_row_icon(ui, "copy", "Copiar nombre", "", has_files) {
            if let Some(path) = self.files.get(self.current_index) {
                ctx.copy_text(file_name_str(path));
                self.set_toast("Nombre copiado al portapapeles");
            }
            ui.close_menu();
        }
        if Self::menu_row_icon(
            ui,
            "eyedropper",
            if self.eyedropper_mode {
                "Salir del cuentagotas"
            } else {
                "Cuentagotas de color"
            },
            "Q",
            has_img,
        ) {
            self.eyedropper_mode = !self.eyedropper_mode;
            if self.eyedropper_mode {
                self.crop_mode = false;
            }
            ui.close_menu();
        }
        if Self::menu_row_icon(ui, "crop", "Recortar imagen", "K", has_img) {
            self.crop_mode = !self.crop_mode;
            self.crop_rect_img = None;
            self.crop_drag_start_img = None;
            ui.close_menu();
        }
        if Self::menu_row_icon(ui, "save", "Exportar como...", "Ctrl+S", has_img) {
            self.export_image_dialog(None);
            ui.close_menu();
        }
        if Self::menu_row_icon(ui, "folder", "Abrir en Explorador", "Ctrl+E", has_files) {
            self.reveal_in_explorer();
            ui.close_menu();
        }
        if Self::menu_row(ui, "Renombrar", "F2", has_files) {
            self.open_rename_dialog();
            ui.close_menu();
        }
        if Self::menu_row(ui, "Mover a carpeta...", "", has_files) {
            self.transfer_current_to_folder(true);
            ui.close_menu();
        }
        if Self::menu_row(ui, "Copiar a carpeta...", "", has_files) {
            self.transfer_current_to_folder(false);
            ui.close_menu();
        }
        if Self::menu_row(
            ui,
            if self.compare_mode {
                "Salir de comparador"
            } else {
                "Comparar con otra foto..."
            },
            "V",
            has_img,
        ) {
            if self.compare_mode {
                self.compare_mode = false;
            } else {
                self.start_compare_picker(ui.ctx());
            }
            ui.close_menu();
        }
        if Self::menu_row(
            ui,
            if self.editor_open {
                "Cerrar editor rápido"
            } else {
                "Editor rápido"
            },
            "E",
            has_img,
        ) {
            self.editor_open = !self.editor_open;
            ui.close_menu();
        }

        ui.separator();

        if Self::menu_row_icon(ui, "fit", "Ajustar a ventana", "F", has_img) {
            self.fit_mode = true;
            self.pan = Vec2::ZERO;
            ui.close_menu();
        }
        if Self::menu_row_icon(ui, "one", "Tamaño real 100%", "1", has_img) {
            self.fit_mode = false;
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
            ui.close_menu();
        }

        ui.separator();

        if Self::menu_row_icon(
            ui,
            "grid",
            if self.grid_mode {
                "Volver a visor"
            } else {
                "Vista galería"
            },
            "G",
            has_files,
        ) {
            self.grid_mode = !self.grid_mode;
            self.crop_mode = false;
            ui.close_menu();
        }
        if Self::menu_row_icon(
            ui,
            "fullscreen",
            if self.fullscreen {
                "Salir pantalla completa"
            } else {
                "Pantalla completa"
            },
            "F11",
            true,
        ) {
            self.toggle_fullscreen(ctx);
            ui.close_menu();
        }

        ui.separator();

        if Self::menu_row_colored(ui, "Enviar a papelera", "Supr", DANGER_COLOR, has_files) {
            self.request_delete_current();
            ui.close_menu();
        }
    }

    fn handle_frameless_resize(&self, ctx: &egui::Context) {
        if self.fullscreen {
            return;
        }
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if is_max {
            return;
        }
        let rect = ctx.screen_rect();
        let Some(pos) = ctx.pointer_hover_pos() else {
            return;
        };
        let m = 5.0_f32;
        let left = pos.x - rect.left() <= m;
        let right = rect.right() - pos.x <= m;
        let top = pos.y - rect.top() <= m;
        let bottom = rect.bottom() - pos.y <= m;
        let dir = match (left, right, top, bottom) {
            (true, _, true, _) => Some(egui::ResizeDirection::NorthWest),
            (_, true, true, _) => Some(egui::ResizeDirection::NorthEast),
            (true, _, _, true) => Some(egui::ResizeDirection::SouthWest),
            (_, true, _, true) => Some(egui::ResizeDirection::SouthEast),
            (true, _, _, _) => Some(egui::ResizeDirection::West),
            (_, true, _, _) => Some(egui::ResizeDirection::East),
            (_, _, true, _) => Some(egui::ResizeDirection::North),
            (_, _, _, true) => Some(egui::ResizeDirection::South),
            _ => None,
        };
        if let Some(d) = dir {
            let icon = match d {
                egui::ResizeDirection::North | egui::ResizeDirection::South => {
                    egui::CursorIcon::ResizeVertical
                }
                egui::ResizeDirection::East | egui::ResizeDirection::West => {
                    egui::CursorIcon::ResizeHorizontal
                }
                egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast => {
                    egui::CursorIcon::ResizeNwSe
                }
                egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest => {
                    egui::CursorIcon::ResizeNeSw
                }
            };
            ctx.set_cursor_icon(icon);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
            }
        }
    }

    fn render_floating_header(&mut self, ctx: &egui::Context, canvas_size: Vec2) {
        let has_files = !self.files.is_empty();
        let has_img = self.displayed_image.is_some();
        let p = self.palette();
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        egui::TopBottomPanel::top("rocavisor_topbar")
            .exact_height(p.top_bar_h)
            .frame(
                egui::Frame::none()
                    .fill(p.bar_bg)
                    .inner_margin(egui::Margin {
                        left: 14.0,
                        right: 0.0,
                        top: 0.0,
                        bottom: 0.0,
                    }),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();
                let drag_resp = ui.interact(
                    bar_rect,
                    egui::Id::new("rocavisor_titlebar_drag"),
                    Sense::click_and_drag(),
                );
                if drag_resp.drag_started_by(PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked_by(PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                }
                ui.painter().line_segment(
                    [
                        Pos2::new(bar_rect.left() - 14.0, bar_rect.bottom()),
                        Pos2::new(bar_rect.right(), bar_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, p.bar_bottom_border),
                );

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    if Self::theme_icon_label_btn(
                        ui,
                        p,
                        "image",
                        "Abrir",
                        "Abrir imagen (O)",
                        false,
                        true,
                    )
                    .clicked()
                    {
                        self.open_file_dialog();
                    }
                    if Self::theme_icon_label_btn(
                        ui,
                        p,
                        "folder",
                        "Carpeta",
                        "Abrir carpeta",
                        false,
                        true,
                    )
                    .clicked()
                    {
                        self.open_folder_dialog();
                    }
                    if Self::theme_icon_label_btn(
                        ui,
                        p,
                        "grid",
                        if self.grid_mode { "Visor" } else { "Galería" },
                        if self.grid_mode {
                            "Volver al visor (G)"
                        } else {
                            "Vista galería / cuadrícula (G)"
                        },
                        self.grid_mode,
                        has_files,
                    )
                    .clicked()
                    {
                        self.grid_mode = !self.grid_mode;
                        self.crop_mode = false;
                    }
                    if Self::theme_icon_label_btn(
                        ui,
                        p,
                        "strip",
                        "Miniaturas",
                        "Tira de miniaturas (T)",
                        self.config.show_filmstrip,
                        true,
                    )
                    .clicked()
                    {
                        self.config.show_filmstrip = !self.config.show_filmstrip;
                        self.config_dirty = true;
                    }

                    ui.add_space(10.0);
                    if let Some(path) = self.files.get(self.current_index) {
                        let label = truncate_label(&file_name_str(path), 38);
                        let mut rt = RichText::new(label)
                            .size(if p.is_editorial { 15.5 } else { 13.5 })
                            .color(p.title_color);
                        if !p.is_editorial {
                            rt = rt.monospace();
                        }
                        ui.label(rt);
                    } else if self.scanning {
                        ui.label(
                            RichText::new("Escaneando...")
                                .size(13.5)
                                .color(p.accent),
                        );
                    } else {
                        let mut rt = RichText::new("RocaView")
                            .size(if p.is_editorial { 16.0 } else { 13.5 })
                            .color(p.title_color)
                            .strong();
                        if !p.is_editorial {
                            rt = rt.monospace();
                        }
                        ui.label(rt);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Controles de ventana integrados en la misma barra (estilo moderno sin doble barra)
                        let win_h = p.top_bar_h;
                        let win_w = 42.0_f32;
                        let old_gap = ui.spacing().item_spacing.x;
                        ui.spacing_mut().item_spacing.x = 0.0;

                        // Botón Cerrar (×)
                        let (close_r, close_resp) =
                            ui.allocate_exact_size(Vec2::new(win_w, win_h), Sense::click());
                        if close_resp.hovered() {
                            ui.painter().rect_filled(
                                close_r,
                                0.0,
                                Color32::from_rgb(232, 17, 35),
                            );
                        }
                        let cc = close_r.center();
                        let close_col = if close_resp.hovered() {
                            Color32::WHITE
                        } else {
                            p.btn_text
                        };
                        let cs = 4.6_f32;
                        ui.painter().line_segment(
                            [cc + Vec2::new(-cs, -cs), cc + Vec2::new(cs, cs)],
                            Stroke::new(1.3_f32, close_col),
                        );
                        ui.painter().line_segment(
                            [cc + Vec2::new(-cs, cs), cc + Vec2::new(cs, -cs)],
                            Stroke::new(1.3_f32, close_col),
                        );
                        if close_resp.on_hover_text("Cerrar").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }

                        // Botón Maximizar / Restaurar (□ / ❐)
                        let (max_r, max_resp) =
                            ui.allocate_exact_size(Vec2::new(win_w, win_h), Sense::click());
                        if max_resp.hovered() {
                            ui.painter()
                                .rect_filled(max_r, 0.0, Color32::from_white_alpha(20));
                        }
                        let mc = max_r.center();
                        let max_col = if max_resp.hovered() {
                            Color32::WHITE
                        } else {
                            p.btn_text
                        };
                        if is_max {
                            let r_back = Rect::from_center_size(
                                mc + Vec2::new(1.5, -1.5),
                                Vec2::splat(7.5),
                            );
                            let r_front = Rect::from_center_size(
                                mc + Vec2::new(-1.5, 1.5),
                                Vec2::splat(7.5),
                            );
                            ui.painter()
                                .rect_stroke(r_back, 0.5, Stroke::new(1.2_f32, max_col));
                            ui.painter().rect_filled(r_front, 0.5, p.bar_bg);
                            ui.painter()
                                .rect_stroke(r_front, 0.5, Stroke::new(1.2_f32, max_col));
                        } else {
                            ui.painter().rect_stroke(
                                Rect::from_center_size(mc, Vec2::splat(9.0)),
                                0.5,
                                Stroke::new(1.2_f32, max_col),
                            );
                        }
                        if max_resp
                            .on_hover_text(if is_max { "Restaurar" } else { "Maximizar" })
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                        }

                        // Botón Minimizar (—)
                        let (min_r, min_resp) =
                            ui.allocate_exact_size(Vec2::new(win_w, win_h), Sense::click());
                        if min_resp.hovered() {
                            ui.painter()
                                .rect_filled(min_r, 0.0, Color32::from_white_alpha(20));
                        }
                        let nc = min_r.center();
                        let min_col = if min_resp.hovered() {
                            Color32::WHITE
                        } else {
                            p.btn_text
                        };
                        ui.painter().line_segment(
                            [nc + Vec2::new(-5.0, 0.5), nc + Vec2::new(5.0, 0.5)],
                            Stroke::new(1.3_f32, min_col),
                        );
                        if min_resp.on_hover_text("Minimizar").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }

                        // Separador sutil entre controles de ventana y botones de la app
                        let (sep_r, _) =
                            ui.allocate_exact_size(Vec2::new(13.0, win_h), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(sep_r.center().x, sep_r.top() + 14.0),
                                Pos2::new(sep_r.center().x, sep_r.bottom() - 14.0),
                            ],
                            Stroke::new(1.0_f32, p.bar_bottom_border),
                        );

                        ui.spacing_mut().item_spacing.x = old_gap.max(8.0);

                        // Botón de Ajustes con icono de engranaje
                        let gear_id = ui.make_persistent_id("settings_popup");
                        let gear_resp =
                            Self::theme_icon_btn(ui, p, "gear", "Ajustes y opciones", false, true);
                        if gear_resp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(gear_id));
                        }
                        egui::popup_below_widget(
                            ui,
                            gear_id,
                            &gear_resp,
                            egui::PopupCloseBehavior::CloseOnClickOutside,
                            |ui| {
                                ui.set_min_width(278.0);
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.label(
                                    RichText::new("Tema de interfaz")
                                        .size(13.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        "Emerald Rock",
                                        self.config.ui_theme == UiTheme::EmeraldRock,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.set_theme(ctx, UiTheme::EmeraldRock);
                                    }
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        "Warm Editorial",
                                        self.config.ui_theme == UiTheme::WarmEditorial,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.set_theme(ctx, UiTheme::WarmEditorial);
                                    }
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        "Cyber Neon",
                                        self.config.ui_theme == UiTheme::CyberNeon,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.set_theme(ctx, UiTheme::CyberNeon);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        "Carmesí",
                                        self.config.ui_theme == UiTheme::CrimsonVelvet,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.set_theme(ctx, UiTheme::CrimsonVelvet);
                                    }
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        "Amatista",
                                        self.config.ui_theme == UiTheme::RoyalAmethyst,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.set_theme(ctx, UiTheme::RoyalAmethyst);
                                    }
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        "Oro",
                                        self.config.ui_theme == UiTheme::SolarGold,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.set_theme(ctx, UiTheme::SolarGold);
                                    }
                                });
                                if self.config.ui_theme == UiTheme::WarmEditorial {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new("Borde de foto")
                                            .size(12.0)
                                            .color(TEXT_MUTED),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        for (label, opt) in [
                                            ("Blanco", EditorialBorder::White),
                                            ("Negro", EditorialBorder::Black),
                                            ("Sin borde", EditorialBorder::None),
                                        ] {
                                            if Self::theme_btn(
                                                ui,
                                                p,
                                                label,
                                                self.config.editorial_border == opt,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                self.config.editorial_border = opt;
                                                self.config_dirty = true;
                                            }
                                        }
                                    });
                                }
                                ui.separator();
                                if Self::theme_toggle_row(
                                    ui,
                                    p,
                                    "Tira de miniaturas (T)",
                                    &mut self.config.show_filmstrip,
                                ) {
                                    self.config_dirty = true;
                                }
                                if Self::theme_toggle_row(
                                    ui,
                                    p,
                                    "Mostrar información (I)",
                                    &mut self.config.show_info,
                                ) {
                                    self.config_dirty = true;
                                }
                                if Self::theme_toggle_row(
                                    ui,
                                    p,
                                    "Metadatos ocultos en Info",
                                    &mut self.config.show_metadata,
                                ) {
                                    self.config_dirty = true;
                                }
                                if Self::theme_toggle_row(
                                    ui,
                                    p,
                                    "Mini-mapa al hacer zoom",
                                    &mut self.config.show_minimap,
                                ) {
                                    self.config_dirty = true;
                                }
                                if Self::theme_toggle_row(
                                    ui,
                                    p,
                                    "Fijar zoom al cambiar (Z)",
                                    &mut self.config.lock_zoom_across_images,
                                ) {
                                    self.config_dirty = true;
                                }
                                if Self::theme_toggle_row(
                                    ui,
                                    p,
                                    "Confirmar al borrar a papelera",
                                    &mut self.config.confirm_delete,
                                ) {
                                    self.config_dirty = true;
                                }
                                ui.add_space(4.0);
                                if Self::theme_btn(
                                    ui,
                                    p,
                                    if self.editor_open {
                                        "Cerrar editor rápido (E)"
                                    } else {
                                        "Editor rápido (E)"
                                    },
                                    self.editor_open,
                                    self.displayed_image.is_some(),
                                )
                                .on_hover_text("Brillo, contraste, saturación y espejo")
                                .clicked()
                                {
                                    self.editor_open = !self.editor_open;
                                    ui.close_menu();
                                }
                                if Self::theme_btn(
                                    ui,
                                    p,
                                    "Atajos de teclado (F1)",
                                    self.shortcuts_open,
                                    true,
                                )
                                .on_hover_text("Ver todos los atajos de teclado y ratón")
                                .clicked()
                                {
                                    self.shortcuts_open = true;
                                    ui.close_menu();
                                }
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        &format!("Fondo: {}", self.config.canvas_bg.label()),
                                        false,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.config.canvas_bg = self.config.canvas_bg.next();
                                        self.config_dirty = true;
                                    }
                                    if Self::theme_btn(
                                        ui,
                                        p,
                                        self.config.wheel_mode.label(),
                                        false,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.config.wheel_mode = self.config.wheel_mode.toggle();
                                        self.config_dirty = true;
                                    }
                                });
                                ui.separator();
                                ui.label(
                                    RichText::new("Intervalo de presentación automática:")
                                        .size(13.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for sec in [1u64, 2, 3, 5, 10] {
                                        if Self::theme_btn(
                                            ui,
                                            p,
                                            &format!("{sec}s"),
                                            self.config.slideshow_secs == sec,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            self.config.slideshow_secs = sec;
                                            self.config_dirty = true;
                                        }
                                    }
                                });
                                ui.separator();
                                if Self::theme_btn(
                                    ui,
                                    p,
                                    "Registrar en 'Abrir con...' (Windows)",
                                    false,
                                    true,
                                )
                                .on_hover_text(
                                    "Añade RocaVisor al menú 'Abrir con...' del Explorador de Windows",
                                )
                                .clicked()
                                {
                                    self.register_windows_open_with();
                                }
                            },
                        );

                        if Self::theme_icon_btn(
                            ui,
                            p,
                            if self.fullscreen {
                                "fullscreen_exit"
                            } else {
                                "fullscreen"
                            },
                            if self.fullscreen {
                                "Salir de pantalla completa (F11 / Doble clic)"
                            } else {
                                "Pantalla completa (F11 / Doble clic)"
                            },
                            self.fullscreen,
                            true,
                        )
                        .clicked()
                        {
                            self.toggle_fullscreen(ctx);
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "info",
                            "Mostrar información (I)",
                            self.config.show_info,
                            true,
                        )
                        .clicked()
                        {
                            self.config.show_info = !self.config.show_info;
                            self.config_dirty = true;
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            if self.slideshow_active { "pause" } else { "play" },
                            if self.slideshow_active {
                                "Pausar presentación (P / F5)"
                            } else {
                                "Iniciar presentación (P / F5)"
                            },
                            self.slideshow_active,
                            self.files.len() > 1,
                        )
                        .clicked()
                        {
                            self.toggle_slideshow();
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "brush",
                            "Pincel / dibujar sobre la foto (M)",
                            self.draw_mode,
                            has_img && !self.grid_mode,
                        )
                        .clicked()
                        {
                            self.draw_mode = !self.draw_mode;
                            if self.draw_mode {
                                self.crop_mode = false;
                            }
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "crop",
                            "Recortar imagen (K)",
                            self.crop_mode,
                            has_img && !self.grid_mode,
                        )
                        .clicked()
                        {
                            self.crop_mode = !self.crop_mode;
                            self.crop_rect_img = None;
                            self.crop_drag_start_img = None;
                        }
                        if Self::theme_btn(
                            ui,
                            p,
                            "1:1",
                            !self.fit_mode && (self.zoom - 1.0).abs() < 0.01,
                            has_img,
                        )
                        .on_hover_text("Tamaño real 100% (1)")
                        .clicked()
                        {
                            self.fit_mode = false;
                            self.zoom = 1.0;
                            self.pan = Vec2::ZERO;
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "flip_h",
                            "Espejo horizontal",
                            self.adjustments.flip_h,
                            has_img && !self.grid_mode,
                        )
                        .clicked()
                        {
                            self.adjustments.flip_h = !self.adjustments.flip_h;
                            self.editor_dirty = true;
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "rot_right",
                            "Rotar 90° derecha (R)",
                            false,
                            has_img && !self.grid_mode,
                        )
                        .clicked()
                        {
                            self.rotate_by(1);
                        }
                        if Self::theme_icon_btn(ui, p, "plus", "Acercar (+)", false, has_img)
                            .clicked()
                        {
                            let c = Pos2::new(canvas_size.x * 0.5, canvas_size.y * 0.5);
                            self.zoom_at_point(canvas_size, c, c, 1.25);
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "fit",
                            "Ajustar a ventana (F / 0)",
                            self.fit_mode,
                            has_img,
                        )
                        .clicked()
                        {
                            self.fit_mode = true;
                            self.pan = Vec2::ZERO;
                        }
                        if Self::theme_icon_btn(ui, p, "minus", "Alejar (-)", false, has_img)
                            .clicked()
                        {
                            let c = Pos2::new(canvas_size.x * 0.5, canvas_size.y * 0.5);
                            self.zoom_at_point(canvas_size, c, c, 1.0 / 1.25);
                        }
                    });
                });
            });
    }

    fn render_floating_footer(&mut self, ctx: &egui::Context, canvas_size: Vec2) {
        if self.files.is_empty() && !self.scanning {
            return;
        }
        let p = self.palette();

        egui::TopBottomPanel::bottom("rocavisor_bottombar")
            .exact_height(p.bottom_bar_h)
            .frame(
                egui::Frame::none()
                    .fill(p.bar_bg)
                    .inner_margin(egui::Margin::symmetric(20.0, 0.0)),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(bar_rect.left() - 20.0, bar_rect.top()),
                        Pos2::new(bar_rect.right() + 20.0, bar_rect.top()),
                    ],
                    Stroke::new(1.0_f32, p.bar_top_border),
                );

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    if Self::theme_icon_btn(ui, p, "prev", "Anterior (←)", false, self.files.len() > 1)
                        .clicked()
                    {
                        self.navigate_by(-1);
                    }

                    let total = self.files.len();
                    if total > 0 {
                        // Ancho fijo para que la barra deslizante NO se mueva al pasar de 1 a 100
                        let digits = total.to_string().len().max(3);
                        let fixed_w = (digits * 2 + 5) as f32 * 8.2;
                        if self.jump_input_open {
                            let resp = ui.add_sized(
                                Vec2::new(fixed_w, 24.0),
                                egui::TextEdit::singleline(&mut self.jump_input_text)
                                    .horizontal_align(egui::Align::Center)
                                    .font(FontId::monospace(12.5))
                                    .hint_text(format!("1-{total}")),
                            );
                            if self.jump_input_focus {
                                resp.request_focus();
                                self.jump_input_focus = false;
                            }
                            let enter = resp.lost_focus()
                                && ui.input(|i| i.key_pressed(Key::Enter));
                            if enter {
                                if let Ok(n) = self.jump_input_text.trim().parse::<usize>() {
                                    let idx = n.clamp(1, total) - 1;
                                    self.navigate_to(idx);
                                }
                                self.jump_input_open = false;
                            } else if ui.input(|i| i.key_pressed(Key::Escape))
                                || (resp.lost_focus() && !enter)
                            {
                                self.jump_input_open = false;
                            }
                        } else {
                            let (cnt_rect, cnt_resp) = ui.allocate_exact_size(
                                Vec2::new(fixed_w, 28.0),
                                Sense::click(),
                            );
                            if cnt_resp.hovered() {
                                ui.painter().rect_filled(
                                    cnt_rect.shrink2(Vec2::new(2.0, 2.0)),
                                    5.0,
                                    Color32::from_white_alpha(20),
                                );
                            }
                            let count_text = if p.is_editorial {
                                format!("{} de {total}", self.current_index + 1)
                            } else {
                                format!("{:0digits$} / {total:0digits$}", self.current_index + 1)
                            };
                            ui.painter().text(
                                cnt_rect.center(),
                                Align2::CENTER_CENTER,
                                count_text,
                                if p.is_editorial {
                                    FontId::proportional(13.0)
                                } else {
                                    FontId::monospace(12.5)
                                },
                                p.stat_color,
                            );
                            if cnt_resp
                                .on_hover_text("Clic para ir a un número de foto")
                                .clicked()
                            {
                                self.jump_input_open = true;
                                self.jump_input_text = (self.current_index + 1).to_string();
                                self.jump_input_focus = true;
                            }
                        }
                    }

                    if Self::theme_icon_btn(ui, p, "next", "Siguiente (→)", false, self.files.len() > 1)
                        .clicked()
                    {
                        self.navigate_by(1);
                    }

                    if total > 1 {
                        let (sc_rect, sc_resp) = ui.allocate_exact_size(
                            Vec2::new(200.0, 18.0),
                            Sense::click_and_drag(),
                        );
                        let track_h = 4.0;
                        let track_rect = Rect::from_center_size(
                            sc_rect.center(),
                            Vec2::new(sc_rect.width(), track_h),
                        );
                        let frac = self.current_index as f32 / (total - 1) as f32;
                        let knob_x = track_rect.left() + frac * track_rect.width();

                        ui.painter().rect_filled(
                            track_rect,
                            if p.is_editorial { 99.0 } else { 2.0 },
                            p.scrubber_track,
                        );
                        if knob_x > track_rect.left() + 0.5 {
                            if p.is_editorial {
                                let fill_rect = Rect::from_min_max(
                                    track_rect.min,
                                    Pos2::new(knob_x, track_rect.bottom()),
                                );
                                ui.painter().rect_filled(fill_rect, 99.0, p.accent);
                            } else {
                                let mut grad = Mesh::default();
                                grad.vertices.push(egui::epaint::Vertex {
                                    pos: track_rect.left_top(),
                                    uv: Pos2::ZERO,
                                    color: CYBER_CYAN,
                                });
                                grad.vertices.push(egui::epaint::Vertex {
                                    pos: Pos2::new(knob_x, track_rect.top()),
                                    uv: Pos2::ZERO,
                                    color: CYBER_VIOLET,
                                });
                                grad.vertices.push(egui::epaint::Vertex {
                                    pos: Pos2::new(knob_x, track_rect.bottom()),
                                    uv: Pos2::ZERO,
                                    color: CYBER_VIOLET,
                                });
                                grad.vertices.push(egui::epaint::Vertex {
                                    pos: track_rect.left_bottom(),
                                    uv: Pos2::ZERO,
                                    color: CYBER_CYAN,
                                });
                                grad.add_triangle(0, 1, 2);
                                grad.add_triangle(0, 2, 3);
                                ui.painter().add(egui::Shape::mesh(grad));
                            }
                        }

                        if p.is_editorial {
                            let r = if sc_resp.hovered() || sc_resp.dragged() {
                                6.5
                            } else {
                                5.5
                            };
                            ui.painter().circle_filled(
                                Pos2::new(knob_x, track_rect.center().y),
                                r,
                                p.scrubber_knob,
                            );
                        } else {
                            let ks = if sc_resp.hovered() || sc_resp.dragged() {
                                12.0
                            } else {
                                10.0
                            };
                            let knob_rect = Rect::from_center_size(
                                Pos2::new(knob_x, track_rect.center().y),
                                Vec2::splat(ks),
                            );
                            ui.painter().rect_filled(
                                knob_rect.expand(2.0),
                                2.0,
                                Color32::from_rgba_unmultiplied(34, 211, 238, 90),
                            );
                            ui.painter().rect_filled(knob_rect, 1.0, p.scrubber_knob);
                        }

                        if sc_resp.clicked() || sc_resp.dragged() {
                            if let Some(pos) = sc_resp.interact_pointer_pos() {
                                let t = ((pos.x - track_rect.left()) / track_rect.width())
                                    .clamp(0.0, 1.0);
                                let target = (t * (total - 1) as f32).round() as usize;
                                self.navigate_to(target);
                            }
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let zoom_pct = (self.current_effective_zoom(canvas_size) * 100.0).round();
                        let cached = self.loader.cache_count();
                        let max_window = 1 + PRELOAD_RADIUS * 2;
                        let info = if p.is_editorial {
                            if let Some(ref img) = self.displayed_image {
                                format!(
                                    "{} × {} · {} · {} · {zoom_pct:.0}%",
                                    img.width,
                                    img.height,
                                    img.format_label,
                                    format_bytes(img.file_size)
                                )
                            } else {
                                format!("{zoom_pct:.0}%")
                            }
                        } else if let Some(ref img) = self.displayed_image {
                            format!(
                                "ZOOM {zoom_pct:.0}% | {}x{} | {} | {} | CACHE {cached}/{max_window}",
                                img.width,
                                img.height,
                                img.format_label,
                                format_bytes(img.file_size)
                            )
                        } else {
                            format!("ZOOM {zoom_pct:.0}% | CACHE {cached}/{max_window}")
                        };
                        let mut rt = RichText::new(info).size(12.5).color(p.stat_color);
                        if !p.is_editorial {
                            rt = rt.monospace();
                        }
                        ui.label(rt);
                        if self.slideshow_active {
                            ui.label(
                                RichText::new(format!("Play {}s ·", self.config.slideshow_secs))
                                    .size(12.0)
                                    .color(p.accent),
                            );
                        }
                    });
                });
            });
    }

    fn render_floating_filmstrip(&mut self, ctx: &egui::Context) {
        if !self.config.show_filmstrip || self.files.is_empty() || self.grid_mode {
            return;
        }

        let p = self.palette();
        let max_w = (ctx.screen_rect().width() - 48.0).clamp(240.0, 960.0);
        let strip_resp = egui::Area::new(egui::Id::new("glass_filmstrip"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -(p.bottom_bar_h + 10.0)))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                self.glass_card_frame(10.0).show(ui, |ui| {
                    ui.set_max_width(max_w);
                    let tile_w = 72.0;
                    let tile_h = 62.0;
                    let spacing = 6.0;
                    let visible_count = ((max_w / (tile_w + spacing)).floor() as usize).max(3) | 1;
                    let half = visible_count / 2;
                    let len = self.files.len();

                    let start = self.current_index.saturating_sub(half);
                    let end = (start + visible_count).min(len);
                    let start = end.saturating_sub(visible_count);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        let mut clicked_idx = None;
                        for i in start..end {
                            let path = self.files[i].clone();
                            let selected = i == self.current_index;
                            let thumb_id = self.thumbs.get_or_request(&path);

                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                            let bg = if selected {
                                if p.is_editorial {
                                    Color32::from_rgb(56, 44, 30)
                                } else {
                                    Color32::from_rgba_unmultiplied(34, 211, 238, 45)
                                }
                            } else if resp.hovered() {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 26)
                            } else {
                                Color32::from_black_alpha(95)
                            };
                            ui.painter().rect_filled(rect, 8.0, bg);

                            if let Some((tid, tex_size)) = thumb_id {
                                let inner = rect.shrink(3.0);
                                let uv = cover_uv(tex_size, inner.size());
                                ui.painter().image(tid, inner, uv, Color32::WHITE);
                            } else if self.thumbs.is_failed(&path) {
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    "✕",
                                    FontId::proportional(14.0),
                                    DANGER_COLOR,
                                );
                            } else {
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    "…",
                                    FontId::proportional(14.0),
                                    TEXT_MUTED,
                                );
                            }

                            if selected {
                                ui.painter().rect_stroke(
                                    rect,
                                    6.0,
                                    Stroke::new(2.0_f32, self.palette().accent),
                                );
                            }

                            if resp.on_hover_text(file_name_str(&path)).clicked() {
                                clicked_idx = Some(i);
                            }
                        }
                        if let Some(idx) = clicked_idx {
                            self.navigate_to(idx);
                        }
                    });
                });
            });

        // Rueda del ratón sobre la tira de miniaturas SIEMPRE cambia de foto
        if let Some(pos) = ctx.pointer_hover_pos() {
            if strip_resp.response.rect.contains(pos) {
                let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
                if scroll_y.abs() > 0.0 {
                    self.navigate_by(if scroll_y > 0.0 { -1 } else { 1 });
                }
            }
        }
    }

    fn render_grid_view(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        ui.add_space(10.0);

        // Barra de búsqueda y ordenación de la galería
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new("Buscar:").size(13.0).color(TEXT_MUTED));
            let search = egui::TextEdit::singleline(&mut self.gallery_search)
                .desired_width(240.0)
                .hint_text("Buscar por nombre...");
            ui.add(search);
            if !self.gallery_search.is_empty() && Self::theme_btn(ui, p, "Limpiar", false, true).clicked() {
                self.gallery_search.clear();
                self.ai_filter_paths = None;
            }

            ui.add_space(14.0);
            ui.label(RichText::new("Ordenar:").size(13.0).color(TEXT_MUTED));
            for mode in [SortMode::Name, SortMode::Date, SortMode::Size] {
                let active = self.sort_mode == mode;
                if Self::theme_btn(ui, p, mode.label(), active, true).clicked() {
                    let next_asc = if active { !self.sort_asc } else { true };
                    self.apply_gallery_sort(mode, next_asc);
                }
            }
            let arrow = if self.sort_asc { "↑" } else { "↓" };
            if Self::theme_btn(ui, p, arrow, false, true)
                .on_hover_text("Invertir orden")
                .clicked()
            {
                let cur_mode = self.sort_mode;
                self.apply_gallery_sort(cur_mode, !self.sort_asc);
            }
        });
        ui.add_space(10.0);

        let query = self.gallery_search.trim().to_lowercase();
        let filtered: Vec<usize> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, path)| {
                if query.is_empty() {
                    true
                } else {
                    let ai_match = self
                        .ai_filter_paths
                        .as_ref()
                        .map(|set| set.contains(&path.to_string_lossy().to_lowercase()))
                        .unwrap_or(false);
                    file_name_str(path).to_lowercase().contains(&query)
                        || self.ocr_index.matches(path, &query)
                        || ai_match
                }
            })
            .map(|(i, _)| i)
            .collect();

        if !query.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(format!("{} de {} resultados", filtered.len(), self.files.len()))
                        .size(12.5)
                        .color(p.stat_color),
                );
            });
            ui.add_space(6.0);
        }

        let avail_w = (ui.available_width() - 32.0).max(200.0);
        let tile_w = 156.0;
        let tile_h = 148.0;
        let spacing = 12.0;
        let cols = ((avail_w / (tile_w + spacing)).floor() as usize).max(2);
        let total = filtered.len();
        let rows = total.div_ceil(cols);

        let mut clicked_idx = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, tile_h + spacing, rows, |ui, row_range| {
                for row in row_range {
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.spacing_mut().item_spacing.x = spacing;
                        for col in 0..cols {
                            let pos = row * cols + col;
                            if pos >= total {
                                break;
                            }
                            let idx = filtered[pos];
                            let path = self.files[idx].clone();
                            let selected = idx == self.current_index;
                            let thumb_id = self.thumbs.get_or_request(&path);

                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                            let bg = if selected {
                                if p.is_editorial {
                                    Color32::from_rgb(56, 44, 30)
                                } else {
                                    Color32::from_rgba_unmultiplied(34, 211, 238, 42)
                                }
                            } else if resp.hovered() {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 24)
                            } else {
                                p.bar_bg
                            };
                            ui.painter().rect_filled(rect, 8.0, bg);
                            ui.painter().rect_stroke(
                                rect,
                                8.0,
                                Stroke::new(
                                    if selected { 2.0_f32 } else { 1.0_f32 },
                                    if selected { p.accent } else { p.bar_top_border },
                                ),
                            );

                            let img_rect = Rect::from_min_max(
                                rect.min + Vec2::new(7.0, 7.0),
                                Pos2::new(rect.right() - 7.0, rect.bottom() - 28.0),
                            );
                            if let Some((tid, tex_size)) = thumb_id {
                                let uv = cover_uv(tex_size, img_rect.size());
                                ui.painter().image(tid, img_rect, uv, Color32::WHITE);
                            } else if self.thumbs.is_failed(&path) {
                                ui.painter().text(
                                    img_rect.center(),
                                    Align2::CENTER_CENTER,
                                    "✕",
                                    FontId::proportional(20.0),
                                    DANGER_COLOR,
                                );
                            } else {
                                ui.painter().text(
                                    img_rect.center(),
                                    Align2::CENTER_CENTER,
                                    "…",
                                    FontId::proportional(18.0),
                                    TEXT_MUTED,
                                );
                            }

                            let name = truncate_label(&file_name_str(&path), 20);
                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.bottom() - 14.0),
                                Align2::CENTER_CENTER,
                                name,
                                FontId::proportional(11.5),
                                if selected { Color32::WHITE } else { TEXT_MUTED },
                            );

                            if resp.on_hover_text(file_name_str(&path)).clicked() {
                                clicked_idx = Some(idx);
                            }
                        }
                    });
                    ui.add_space(spacing);
                }
            });

        if let Some(idx) = clicked_idx {
            self.navigate_to(idx);
            self.grid_mode = false;
        }
    }

    fn render_crop_bar(&mut self, ctx: &egui::Context) {
        if !self.crop_mode || self.grid_mode {
            return;
        }
        let p = self.palette();
        egui::Area::new(egui::Id::new("crop_toolbar"))
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, p.top_bar_h + 10.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                self.glass_pill_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new("Proporción:").size(12.5).color(TEXT_MUTED));
                        for asp in [
                            CropAspect::Free,
                            CropAspect::R1x1,
                            CropAspect::R16x9,
                            CropAspect::R4x3,
                            CropAspect::R9x16,
                        ] {
                            if Self::theme_btn(ui, p, asp.label(), self.crop_aspect == asp, true)
                                .clicked()
                            {
                                self.crop_aspect = asp;
                                if let (Some(ratio), Some(cr), Some(ref img)) = (
                                    asp.ratio(),
                                    self.crop_rect_img,
                                    &self.displayed_image,
                                ) {
                                    self.crop_undo.push(Some(cr));
                                    let bsz = self.rotated_image_size(img);
                                    let cx = cr.center().x;
                                    let cy = cr.center().y;
                                    let mut w = cr.width();
                                    let mut h = w / ratio;
                                    if h > bsz.y {
                                        h = bsz.y;
                                        w = h * ratio;
                                    }
                                    if w > bsz.x {
                                        w = bsz.x;
                                        h = w / ratio;
                                    }
                                    let x = (cx - w * 0.5).clamp(0.0, (bsz.x - w).max(0.0));
                                    let y = (cy - h * 0.5).clamp(0.0, (bsz.y - h).max(0.0));
                                    self.crop_rect_img = Some(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)));
                                }
                            }
                        }

                        if !self.crop_undo.is_empty()
                            && Self::theme_btn(ui, p, "Deshacer", false, true)
                                .on_hover_text("Deshacer último cambio (Ctrl+Z)")
                                .clicked()
                        {
                            self.undo_last();
                        }

                        if let Some(cr) = self.crop_rect_img {
                            ui.label(
                                RichText::new(format!(
                                    "{:.0}×{:.0}",
                                    cr.width(),
                                    cr.height()
                                ))
                                .color(p.accent)
                                .monospace(),
                            );
                            if Self::theme_btn(ui, p, "Copiar", true, true)
                                .on_hover_text("Copiar recorte al portapapeles")
                                .clicked()
                            {
                                self.copy_rgba_to_clipboard(
                                    Some(cr),
                                    "Recorte copiado al portapapeles",
                                );
                            }
                            if Self::theme_btn(ui, p, "Guardar", false, true)
                                .on_hover_text("Guardar recorte en archivo (Enter)")
                                .clicked()
                            {
                                self.export_image_dialog(Some(cr));
                            }
                        }
                        if Self::theme_btn(ui, p, "Cancelar", false, true).clicked() {
                            self.crop_mode = false;
                            self.crop_rect_img = None;
                            self.crop_drag_start_img = None;
                            self.crop_drag_mode = None;
                            self.crop_drag_orig_rect = None;
                        }
                    });
                });
            });
    }

    fn render_rename_dialog(&mut self, ctx: &egui::Context) {
        if !self.rename_dialog_open {
            return;
        }
        let p = self.palette();
        egui::Window::new("Renombrar archivo")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(self.glass_card_frame(10.0))
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.label(RichText::new("Nuevo nombre:").color(TEXT_MUTED));
                let te = egui::TextEdit::singleline(&mut self.rename_input).desired_width(320.0);
                let resp = ui.add(te);
                if self.rename_focus_needed {
                    resp.request_focus();
                    self.rename_focus_needed = false;
                }
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let esc = ui.input(|i| i.key_pressed(Key::Escape));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if Self::theme_btn(ui, p, "Guardar nombre", true, true).clicked() || enter {
                        self.execute_rename();
                    }
                    if Self::theme_btn(ui, p, "Cancelar", false, true).clicked() || esc {
                        self.rename_dialog_open = false;
                    }
                });
            });
    }

    fn draw_editor_slider(
        ui: &mut egui::Ui,
        p: ThemePalette,
        label: &str,
        value: &mut f32,
    ) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(78.0, 20.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(RichText::new(label).size(13.0).color(p.title_color));
                },
            );
            let (bar_rect, bar_resp) =
                ui.allocate_exact_size(Vec2::new(136.0, 20.0), Sense::click_and_drag());
            let track_h = 5.0;
            let track_rect = Rect::from_center_size(
                bar_rect.center(),
                Vec2::new(bar_rect.width(), track_h),
            );
            let mid_x = track_rect.center().x;
            let frac = (*value + 100.0) / 200.0;
            let knob_x = track_rect.left() + frac.clamp(0.0, 1.0) * track_rect.width();

            // Carril visible (nunca transparente)
            ui.painter()
                .rect_filled(track_rect, 2.5, p.scrubber_track);
            // Relleno desde el centro (0) hasta el valor actual
            let fill_min_x = mid_x.min(knob_x);
            let fill_max_x = mid_x.max(knob_x);
            if fill_max_x - fill_min_x > 0.5 {
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(fill_min_x, track_rect.top()),
                        Pos2::new(fill_max_x, track_rect.bottom()),
                    ),
                    2.5,
                    p.accent,
                );
            }
            // Pomo circular
            let r = if bar_resp.hovered() || bar_resp.dragged() {
                7.0
            } else {
                6.0
            };
            ui.painter()
                .circle_filled(Pos2::new(knob_x, track_rect.center().y), r, p.scrubber_knob);

            if bar_resp.clicked() || bar_resp.dragged() {
                if let Some(pos) = bar_resp.interact_pointer_pos() {
                    let t = ((pos.x - track_rect.left()) / track_rect.width()).clamp(0.0, 1.0);
                    *value = (t * 200.0 - 100.0).round();
                    changed = true;
                }
            }

            ui.label(
                RichText::new(format!("{:+.0}", *value))
                    .size(12.0)
                    .monospace()
                    .color(p.stat_color),
            );
        });
        changed
    }

    fn render_editor_panel(&mut self, ctx: &egui::Context) {
        if !self.editor_open || self.displayed_image.is_none() || self.grid_mode {
            return;
        }
        let p = self.palette();
        egui::Window::new("Editor rápido")
            .anchor(Align2::RIGHT_TOP, Vec2::new(-16.0, p.top_bar_h + 14.0))
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(self.glass_card_frame(10.0))
            .show(ctx, |ui| {
                ui.set_width(278.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Editor rápido").strong().color(p.title_color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Self::theme_btn(ui, p, "Cerrar", false, true).clicked() {
                            self.editor_open = false;
                        }
                    });
                });
                ui.separator();
                ui.spacing_mut().item_spacing.y = 6.0;

                if Self::draw_editor_slider(ui, p, "Brillo", &mut self.adjustments.brightness) {
                    self.editor_dirty = true;
                }
                if Self::draw_editor_slider(ui, p, "Contraste", &mut self.adjustments.contrast) {
                    self.editor_dirty = true;
                }
                if Self::draw_editor_slider(ui, p, "Saturación", &mut self.adjustments.saturation) {
                    self.editor_dirty = true;
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if Self::theme_btn(ui, p, "Espejo H", self.adjustments.flip_h, true).clicked() {
                        self.adjustments.flip_h = !self.adjustments.flip_h;
                        self.editor_dirty = true;
                    }
                    if Self::theme_btn(ui, p, "Espejo V", self.adjustments.flip_v, true).clicked() {
                        self.adjustments.flip_v = !self.adjustments.flip_v;
                        self.editor_dirty = true;
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if Self::theme_btn(ui, p, "Restablecer", false, true).clicked() {
                        self.adjustments = ImageAdjustments::default();
                        self.editor_dirty = true;
                    }
                    if Self::theme_btn(ui, p, "Copiar", false, true).clicked() {
                        self.copy_current_image_to_clipboard();
                    }
                    if Self::theme_btn(ui, p, "Guardar", true, true).clicked() {
                        self.export_image_dialog(None);
                    }
                });
            });
    }

    fn render_shortcuts_dialog(&mut self, ctx: &egui::Context) {
        if !self.shortcuts_open {
            return;
        }
        let p = self.palette();
        let mut close = false;
        egui::Window::new("Atajos de teclado")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(self.glass_card_frame(14.0))
            .show(ctx, |ui| {
                ui.set_min_width(520.0);
                let section = |ui: &mut egui::Ui, title: &str, rows: &[(&str, &str)]| {
                    ui.label(
                        RichText::new(title)
                            .size(11.5)
                            .strong()
                            .color(p.accent),
                    );
                    ui.add_space(3.0);
                    egui::Grid::new(format!("sc_{title}"))
                        .num_columns(2)
                        .spacing([18.0, 4.0])
                        .show(ui, |ui| {
                            for (key, desc) in rows {
                                ui.label(
                                    RichText::new(*key)
                                        .size(11.5)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.label(RichText::new(*desc).size(11.5).color(TEXT_MUTED));
                                ui.end_row();
                            }
                        });
                    ui.add_space(8.0);
                };

                ui.columns(2, |cols| {
                    section(
                        &mut cols[0],
                        "Navegación y vistas",
                        &[
                            ("← / →  o  A / D", "Anterior / siguiente"),
                            ("Espacio / AvPág", "Siguiente imagen"),
                            ("Inicio / Fin", "Primera / última"),
                            ("G", "Abrir / cerrar galería"),
                            ("F11 / Doble clic", "Pantalla completa"),
                            ("0 / F", "Ajustar a ventana"),
                            ("+ / -", "Acercar / alejar"),
                            ("Q", "Comparar dos imágenes"),
                        ],
                    );
                    section(
                        &mut cols[0],
                        "Archivo y portapapeles",
                        &[
                            ("Ctrl + O", "Abrir archivo"),
                            ("Ctrl + C", "Copiar imagen"),
                            ("Ctrl + Shift + C", "Copiar ruta"),
                            ("Ctrl + V", "Pegar imagen"),
                            ("Ctrl + S", "Guardar como..."),
                            ("F2", "Renombrar archivo"),
                            ("Supr", "Enviar a papelera"),
                        ],
                    );
                    section(
                        &mut cols[1],
                        "Herramientas y edición",
                        &[
                            ("K", "Recortar imagen"),
                            ("Enter (recorte)", "Aplicar recorte"),
                            ("M", "Pincel / anotar"),
                            ("Ctrl + Z / Y", "Deshacer / rehacer trazo"),
                            ("E", "Editor rápido"),
                            ("R / Shift + R", "Rotar 90°"),
                            ("H", "Voltear horizontal"),
                            ("C", "Cuentagotas de color"),
                        ],
                    );
                    section(
                        &mut cols[1],
                        "Paneles y ratón",
                        &[
                            ("F1", "Ver esta ayuda de atajos"),
                            ("I", "Información y EXIF"),
                            ("P / Presentación", "Pase de diapositivas"),
                            ("Rueda", "Zoom (o cambiar foto)"),
                            ("Arrastrar", "Mover imagen"),
                            ("Esc", "Cerrar modo / ventana"),
                        ],
                    );
                });

                ui.add_space(4.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Self::theme_btn(ui, p, "Cerrar (Esc)", false, true).clicked() {
                        close = true;
                    }
                });
            });
        if close {
            self.shortcuts_open = false;
        }
    }

    fn render_delete_dialog(&mut self, ctx: &egui::Context) {
        if !self.delete_confirm_open {
            return;
        }
        let name = self
            .files
            .get(self.current_index)
            .map(|p| file_name_str(p))
            .unwrap_or_default();

        egui::Window::new("Enviar a la papelera")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(self.glass_card_frame(10.0))
            .show(ctx, |ui| {
                ui.label(format!("¿Enviar \"{name}\" a la Papelera de reciclaje?"));
                ui.add_space(6.0);
                ui.checkbox(&mut self.dont_ask_delete_again, "No volver a preguntar");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new("🗑 Enviar a papelera")
                                .fill(Color32::from_rgb(138, 48, 48)),
                        )
                        .clicked()
                    {
                        if self.dont_ask_delete_again {
                            self.config.confirm_delete = false;
                            self.config_dirty = true;
                        }
                        self.delete_confirm_open = false;
                        self.execute_delete_current();
                    }
                    if ui.button("Cancelar").clicked() {
                        self.delete_confirm_open = false;
                    }
                });
            });
    }

    fn render_draw_toolbar(&mut self, ctx: &egui::Context) {
        if !self.draw_mode || self.grid_mode || self.displayed_image.is_none() {
            return;
        }
        let p = self.palette();
        egui::Area::new(egui::Id::new("draw_toolbar"))
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, p.top_bar_h + 10.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                self.glass_pill_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;

                        // Selector de herramienta: Lápiz libre, Línea, Flecha, Rectángulo + Cuentagotas
                        for (label, tool) in [
                            ("Lápiz", DrawTool::Freehand),
                            ("Línea", DrawTool::Line),
                            ("Flecha", DrawTool::Arrow),
                            ("Rect.", DrawTool::Rect),
                        ] {
                            if Self::theme_btn(
                                ui,
                                p,
                                label,
                                !self.eyedropper_mode && self.draw_tool == tool,
                                true,
                            )
                            .clicked()
                            {
                                self.draw_tool = tool;
                                self.eyedropper_mode = false;
                            }
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "eyedropper",
                            "Cuentagotas de color (Q) — copia #HEX",
                            self.eyedropper_mode,
                            true,
                        )
                        .clicked()
                        {
                            self.eyedropper_mode = !self.eyedropper_mode;
                        }

                        ui.separator();

                        // Colores básicos circulares + círculo de paleta completa
                        let basic_colors = [
                            ("Rojo", Color32::from_rgb(248, 72, 72)),
                            ("Naranja", Color32::from_rgb(251, 146, 60)),
                            ("Amarillo", Color32::from_rgb(250, 204, 21)),
                            ("Verde", Color32::from_rgb(74, 222, 128)),
                            ("Azul", Color32::from_rgb(56, 189, 248)),
                            ("Morado", Color32::from_rgb(192, 132, 252)),
                            ("Blanco", Color32::from_rgb(248, 250, 252)),
                            ("Negro", Color32::from_rgb(18, 18, 22)),
                        ];
                        for (name, c) in basic_colors {
                            let (cr, resp) =
                                ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            let selected = self.draw_color == c;
                            ui.painter().circle_filled(
                                cr.center(),
                                if selected { 8.5 } else { 7.5 },
                                c,
                            );
                            if selected {
                                ui.painter().circle_stroke(
                                    cr.center(),
                                    10.0,
                                    Stroke::new(2.0_f32, p.accent),
                                );
                            } else if resp.hovered() {
                                ui.painter().circle_stroke(
                                    cr.center(),
                                    9.5,
                                    Stroke::new(1.4_f32, Color32::from_white_alpha(180)),
                                );
                            } else if c == Color32::from_rgb(18, 18, 22) {
                                ui.painter().circle_stroke(
                                    cr.center(),
                                    7.5,
                                    Stroke::new(1.0_f32, Color32::from_white_alpha(90)),
                                );
                            }
                            if resp.on_hover_text(name).clicked() {
                                self.draw_color = c;
                            }
                        }

                        // Círculo para abrir la paleta completa de colores
                        let pal_id = ui.make_persistent_id("draw_color_palette_popup");
                        let (pr, presp) =
                            ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        let center = pr.center();
                        // Anillo multicolor suave alrededor del color actual
                        let segs = 12;
                        for i in 0..segs {
                            let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                            let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                            let hue = i as f32 / segs as f32;
                            let rc = egui::epaint::Hsva::new(hue, 0.9, 1.0, 1.0);
                            let p0 = center + Vec2::new(a0.cos() * 9.5, a0.sin() * 9.5);
                            let p1 = center + Vec2::new(a1.cos() * 9.5, a1.sin() * 9.5);
                            ui.painter().line_segment([p0, p1], Stroke::new(2.8_f32, rc));
                        }
                        ui.painter().circle_filled(center, 6.2, self.draw_color);
                        let presp = presp.on_hover_text("Más colores (paleta completa)");
                        if presp.clicked() {
                            ui.memory_mut(|mem| mem.toggle_popup(pal_id));
                        }
                        egui::popup_below_widget(
                            ui,
                            pal_id,
                            &presp,
                            egui::PopupCloseBehavior::CloseOnClickOutside,
                            |ui| {
                                ui.set_min_width(220.0);
                                let mut srgba = self.draw_color;
                                if egui::color_picker::color_picker_color32(
                                    ui,
                                    &mut srgba,
                                    egui::color_picker::Alpha::Opaque,
                                ) {
                                    self.draw_color = srgba;
                                }
                            },
                        );

                        ui.separator();

                        // Deslizador de grosor (1..=40 px) con carril visible
                        ui.label(RichText::new("Grosor").size(12.5).color(TEXT_MUTED));
                        let (bar_rect, bar_resp) =
                            ui.allocate_exact_size(Vec2::new(120.0, 22.0), Sense::click_and_drag());
                        let track_rect = Rect::from_center_size(
                            bar_rect.center(),
                            Vec2::new(bar_rect.width(), 5.0),
                        );
                        let frac = ((self.draw_thickness - 1.0) / 39.0).clamp(0.0, 1.0);
                        let knob_x = track_rect.left() + frac * track_rect.width();
                        ui.painter()
                            .rect_filled(track_rect, 2.5, p.scrubber_track);
                        if knob_x > track_rect.left() + 0.5 {
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    track_rect.min,
                                    Pos2::new(knob_x, track_rect.bottom()),
                                ),
                                2.5,
                                p.accent,
                            );
                        }
                        ui.painter().circle_filled(
                            Pos2::new(knob_x, track_rect.center().y),
                            if bar_resp.hovered() || bar_resp.dragged() { 7.0 } else { 6.0 },
                            p.scrubber_knob,
                        );
                        if bar_resp.clicked() || bar_resp.dragged() {
                            if let Some(pos) = bar_resp.interact_pointer_pos() {
                                let t = ((pos.x - track_rect.left()) / track_rect.width())
                                    .clamp(0.0, 1.0);
                                self.draw_thickness = (1.0 + t * 39.0).round();
                            }
                        }

                        // Vista previa en vivo del grosor y color del pincel
                        let (prev_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                        ui.painter().rect_filled(
                            prev_rect,
                            6.0,
                            Color32::from_black_alpha(110),
                        );
                        ui.painter().rect_stroke(
                            prev_rect,
                            6.0,
                            Stroke::new(1.0_f32, p.bar_top_border),
                        );
                        let dot_r = (self.draw_thickness * 0.45).clamp(2.0, 12.0);
                        ui.painter().circle_filled(prev_rect.center(), dot_r, self.draw_color);
                        ui.label(
                            RichText::new(format!("{:.0}px", self.draw_thickness))
                                .size(12.0)
                                .monospace()
                                .color(p.stat_color),
                        );

                        ui.separator();

                        // Botones de icono: Deshacer, Rehacer y Limpiar
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "undo",
                            "Deshacer último trazo (Ctrl+Z)",
                            false,
                            !self.draw_strokes.is_empty(),
                        )
                        .clicked()
                        {
                            self.undo_last();
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "redo",
                            "Rehacer trazo (Ctrl+Y / Ctrl+Shift+Z)",
                            false,
                            !self.draw_redo_stack.is_empty(),
                        )
                        .clicked()
                        {
                            self.redo_last();
                        }
                        if Self::theme_icon_btn(
                            ui,
                            p,
                            "trash",
                            "Limpiar todo el dibujo",
                            false,
                            !self.draw_strokes.is_empty(),
                        )
                        .clicked()
                        {
                            self.draw_strokes.clear();
                            self.draw_redo_stack.clear();
                            if let Some(cur) = self.files.get(self.current_index) {
                                self.saved_drawings.remove(cur);
                            }
                        }

                        if Self::theme_btn(ui, p, "Copiar", true, true)
                            .on_hover_text("Copiar foto anotada al portapapeles")
                            .clicked()
                        {
                            self.copy_current_image_to_clipboard();
                        }
                        if Self::theme_btn(ui, p, "Guardar", false, true)
                            .on_hover_text("Guardar foto anotada")
                            .clicked()
                        {
                            self.export_image_dialog(None);
                        }
                        if Self::theme_btn(ui, p, "Cerrar", false, true).clicked() {
                            self.draw_mode = false;
                            self.draw_active = false;
                        }
                    });
                });
            });
    }

    fn render_compare_toolbar(&mut self, ctx: &egui::Context) {
        if !self.compare_mode || self.grid_mode || self.displayed_image.is_none() {
            return;
        }
        let p = self.palette();
        let b_name = self
            .compare_path
            .as_ref()
            .map(|pb| file_name_str(pb))
            .unwrap_or_else(|| "Sin elegir".to_string());
        let mut pick_b = false;
        let mut step_b: isize = 0;
        let mut exit_cmp = false;

        egui::Area::new(egui::Id::new("compare_toolbar"))
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, p.top_bar_h + 10.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                self.glass_pill_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new(format!("B: {b_name}"))
                                .size(12.5)
                                .color(p.accent),
                        );
                        if self.files.len() > 1 {
                            if Self::theme_icon_btn(
                                ui,
                                p,
                                "prev",
                                "Foto B anterior",
                                false,
                                true,
                            )
                            .clicked()
                            {
                                step_b = -1;
                            }
                            if Self::theme_icon_btn(
                                ui,
                                p,
                                "next",
                                "Foto B siguiente",
                                false,
                                true,
                            )
                            .clicked()
                            {
                                step_b = 1;
                            }
                        }
                        if Self::theme_btn(
                            ui,
                            p,
                            if self.compare_sync {
                                "Sincr.: Sí"
                            } else {
                                "Sincr.: No"
                            },
                            self.compare_sync,
                            true,
                        )
                        .on_hover_text("Sincronizar zoom y movimiento entre las dos fotos")
                        .clicked()
                        {
                            self.compare_sync = !self.compare_sync;
                        }
                        if Self::theme_btn(ui, p, "Elegir B...", true, true)
                            .on_hover_text("Elegir otra foto para comparar")
                            .clicked()
                        {
                            pick_b = true;
                        }
                        if Self::theme_btn(ui, p, "Salir", false, true).clicked() {
                            exit_cmp = true;
                        }
                    });
                });
            });

        if step_b != 0 && !self.files.is_empty() {
            let cur_b = self.compare_index.unwrap_or(self.current_index);
            let next_b = (cur_b as isize + step_b).rem_euclid(self.files.len() as isize) as usize;
            let next_path = self.files[next_b].clone();
            self.set_compare_target(ctx, next_path);
        }
        if pick_b {
            self.start_compare_picker(ctx);
        }
        if exit_cmp {
            self.compare_mode = false;
        }
    }

    fn render_info_overlay(&mut self, ctx: &egui::Context) {
        if !self.config.show_info {
            return;
        }
        let Some(ref img) = self.displayed_image else {
            return;
        };
        let p = self.palette();
        let meta_snapshot = self.metadata_entries.clone();
        let show_meta = self.config.show_metadata;
        let mut copy_meta = false;

        let mut close_info = false;
        egui::Window::new("Información")
            .id(egui::Id::new("rocavisor_info_window"))
            .default_pos(Pos2::new(16.0, p.top_bar_h + 14.0))
            .default_size(Vec2::new(340.0, 280.0))
            .min_width(220.0)
            .min_height(130.0)
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .title_bar(false)
            .frame(self.glass_card_frame(10.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Información")
                            .size(11.5)
                            .color(TEXT_MUTED),
                    )
                    .on_hover_text("Arrastra para mover o tira de los bordes para cambiar tamaño");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(14.0).color(TEXT_MUTED))
                                    .frame(false),
                            )
                            .on_hover_text("Cerrar información (I)")
                            .clicked()
                        {
                            close_info = true;
                        }
                    });
                });
                ui.separator();
                ui.label(
                    RichText::new(file_name_str(&img.path))
                        .color(p.title_color)
                        .strong(),
                );
                ui.add_space(4.0);
                egui::Grid::new("info_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Índice:").color(TEXT_MUTED));
                        ui.label(format!("{} / {}", self.current_index + 1, self.files.len()));
                        ui.end_row();

                        ui.label(RichText::new("Resolución:").color(TEXT_MUTED));
                        ui.label(format!("{} × {} px", img.width, img.height));
                        ui.end_row();

                        ui.label(RichText::new("Formato:").color(TEXT_MUTED));
                        ui.label(&img.format_label);
                        ui.end_row();

                        ui.label(RichText::new("Tamaño:").color(TEXT_MUTED));
                        ui.label(format_bytes(img.file_size));
                        ui.end_row();

                        ui.label(RichText::new("Rotación:").color(TEXT_MUTED));
                        ui.label(format!("{}°", (self.rotation_steps as u16) * 90));
                        ui.end_row();

                        ui.label(RichText::new("Precarga:").color(TEXT_MUTED));
                        ui.label(format!(
                            "{} en RAM (±{PRELOAD_RADIUS})",
                            self.loader.cache_count()
                        ));
                        ui.end_row();
                    });

                if show_meta {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Metadatos")
                                .color(p.accent)
                                .strong()
                                .size(13.0),
                        );
                        if !meta_snapshot.is_empty() {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(rect, 5.0, Color32::from_white_alpha(24));
                                }
                                Self::draw_menu_icon(
                                    ui.painter(),
                                    "copy",
                                    rect.center(),
                                    if resp.hovered() { p.accent } else { TEXT_MUTED },
                                );
                                if resp
                                    .on_hover_text("Copiar metadatos al portapapeles")
                                    .clicked()
                                {
                                    copy_meta = true;
                                }
                            });
                        }
                    });
                    if meta_snapshot.is_empty() {
                        ui.label(
                            RichText::new("Sin metadatos ni comentarios ocultos")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Grid::new("meta_grid")
                                    .num_columns(2)
                                    .spacing([10.0, 4.0])
                                    .show(ui, |ui| {
                                        for (k, v) in &meta_snapshot {
                                            ui.label(
                                                RichText::new(format!("{k}:"))
                                                    .size(12.0)
                                                    .color(TEXT_MUTED),
                                            );
                                            ui.label(
                                                RichText::new(v)
                                                    .size(12.0)
                                                    .color(TEXT_PRIMARY),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                }
            });

        if close_info {
            self.config.show_info = false;
            self.config_dirty = true;
        }
        if copy_meta {
            let text = meta_snapshot
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("\n");
            ctx.copy_text(text);
            self.set_toast("Metadatos copiados al portapapeles");
        }
    }

    fn render_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, until)) = self.toast.clone() else {
            return;
        };
        if Instant::now() >= until {
            self.toast = None;
            return;
        }
        let bottom_offset = if self.config.show_filmstrip && !self.grid_mode {
            -(64.0 + FILMSTRIP_HEIGHT)
        } else {
            -64.0
        };
        egui::Area::new(egui::Id::new("toast_area"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, bottom_offset))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                self.glass_pill_frame().show(ui, |ui| {
                    ui.label(RichText::new(msg).color(TEXT_PRIMARY));
                });
            });
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    fn draw_checkerboard(painter: &egui::Painter, rect: Rect) {
        let cell = 12.0;
        let c1 = Color32::from_rgb(204, 204, 204);
        let c2 = Color32::from_rgb(154, 154, 154);
        painter.rect_filled(rect, 0.0, c1);

        let cols = (rect.width() / cell).ceil() as i32;
        let rows = (rect.height() / cell).ceil() as i32;
        for r in 0..rows {
            for c in 0..cols {
                if (r + c) % 2 == 1 {
                    let x0 = rect.left() + c as f32 * cell;
                    let y0 = rect.top() + r as f32 * cell;
                    let tile = Rect::from_min_max(
                        Pos2::new(x0, y0),
                        Pos2::new((x0 + cell).min(rect.right()), (y0 + cell).min(rect.bottom())),
                    );
                    painter.rect_filled(tile, 0.0, c2);
                }
            }
        }
    }

    fn draw_rotated_texture(
        &self,
        painter: &egui::Painter,
        tex_id: egui::TextureId,
        center: Pos2,
        base_size: Vec2,
        zoom: f32,
    ) -> Rect {
        let drawn = base_size * zoom;
        let img_rect = Rect::from_center_size(center, drawn);
        let p = self.palette();

        let mat_color_opt = if p.is_editorial {
            match self.config.editorial_border {
                EditorialBorder::White => p.frame_mat,
                EditorialBorder::Black => Some(Color32::from_rgb(14, 13, 12)),
                EditorialBorder::None => None,
            }
        } else {
            p.frame_mat
        };
        if let Some(mat_color) = mat_color_opt {
            // Marco crema de galería de arte (#f5f0e8) con sombra profunda (04-warm-editorial.html)
            let mat_rect = img_rect.expand(10.0);
            painter.rect_filled(
                mat_rect.translate(Vec2::new(0.0, 18.0)).expand(14.0),
                4.0,
                Color32::from_black_alpha(110),
            );
            painter.rect_filled(mat_rect, 3.0, mat_color);
        } else {
            // Sombra suave y borde fino semitransparente para Cyber Neon
            painter.rect_filled(
                img_rect.translate(Vec2::new(0.0, 10.0)).expand(10.0),
                6.0,
                Color32::from_black_alpha(95),
            );
        }

        if self.config.canvas_bg == CanvasBg::Checker {
            Self::draw_checkerboard(painter, img_rect);
        }

        let p0 = img_rect.left_top();
        let p1 = img_rect.right_top();
        let p2 = img_rect.right_bottom();
        let p3 = img_rect.left_bottom();

        let uvs = [
            Pos2::new(0.0, 0.0),
            Pos2::new(1.0, 0.0),
            Pos2::new(1.0, 1.0),
            Pos2::new(0.0, 1.0),
        ];

        let r = self.rotation_steps as usize % 4;
        let uv = |i: usize| uvs[(i + 4 - r) % 4];

        let mut mesh = Mesh::with_texture(tex_id);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p0,
            uv: uv(0),
            color: Color32::WHITE,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p1,
            uv: uv(1),
            color: Color32::WHITE,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p2,
            uv: uv(2),
            color: Color32::WHITE,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: p3,
            uv: uv(3),
            color: Color32::WHITE,
        });
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(mesh));

        if p.frame_mat.is_none() {
            painter.rect_stroke(img_rect.expand(0.5), 1.0, Stroke::new(1.0_f32, p.frame_border));
        }

        img_rect
    }

    fn render_empty_state(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = self.palette();
        let card_size = Vec2::new(560.0, 290.0);
        let card_rect = Rect::from_center_size(rect.center(), card_size);

        // Sombra suave bajo la tarjeta de bienvenida
        ui.painter().rect_filled(
            card_rect.translate(Vec2::new(0.0, 14.0)).expand(12.0),
            16.0,
            Color32::from_black_alpha(95),
        );
        ui.painter().rect_filled(card_rect, 14.0, p.panel_bg);
        ui.painter()
            .rect_stroke(card_rect, 14.0, Stroke::new(1.0_f32, p.bar_top_border));

        let center = rect.center();
        // Medallón con icono vectorial de RocaVisor
        let badge_center = center + Vec2::new(0.0, -90.0);
        ui.painter().circle_filled(
            badge_center,
            28.0,
            if p.is_editorial {
                Color32::from_rgb(46, 38, 30)
            } else {
                Color32::from_rgba_unmultiplied(34, 211, 238, 28)
            },
        );
        ui.painter()
            .circle_stroke(badge_center, 28.0, Stroke::new(1.2_f32, p.accent));
        Self::draw_menu_icon(ui.painter(), "image", badge_center, p.accent);

        ui.painter().text(
            center + Vec2::new(0.0, -34.0),
            Align2::CENTER_CENTER,
            "RocaView",
            FontId::proportional(32.0),
            p.title_color,
        );
        ui.painter().text(
            center + Vec2::new(0.0, 2.0),
            Align2::CENTER_CENTER,
            "Arrastra una foto o una carpeta aquí para empezar",
            FontId::proportional(14.5),
            TEXT_MUTED,
        );

        // Dos botones grandes y claros: Abrir foto / Abrir carpeta
        let btn_area = Rect::from_center_size(center + Vec2::new(0.0, 52.0), Vec2::new(340.0, 38.0));
        let mut open_img = false;
        let mut open_dir = false;
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(btn_area), |ui| {
            ui.centered_and_justified(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    if Self::theme_icon_label_btn(
                        ui,
                        p,
                        "image",
                        "Abrir foto",
                        "Elegir una imagen (O)",
                        true,
                        true,
                    )
                    .clicked()
                    {
                        open_img = true;
                    }
                    if Self::theme_icon_label_btn(
                        ui,
                        p,
                        "folder",
                        "Abrir carpeta",
                        "Abrir una carpeta completa de imágenes",
                        false,
                        true,
                    )
                    .clicked()
                    {
                        open_dir = true;
                    }
                });
            });
        });
        if open_img {
            self.open_file_dialog();
        }
        if open_dir {
            self.open_folder_dialog();
        }

        ui.painter().text(
            center + Vec2::new(0.0, 100.0),
            Align2::CENTER_CENTER,
            "PNG · JPG · WEBP · GIF · BMP · ICO · TIFF · SVG · HEIC · AVIF",
            FontId::proportional(11.5),
            p.accent,
        );
        ui.painter().text(
            center + Vec2::new(0.0, 122.0),
            Align2::CENTER_CENTER,
            "Clic derecho en cualquier foto para copiar, recortar o exportar",
            FontId::proportional(11.5),
            TEXT_MUTED,
        );
    }
}

impl eframe::App for RocaVisorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let moved = ctx.input(|i| i.pointer.delta().length_sq() > 0.0);
        if moved {
            self.pointer_last_moved = Instant::now();
        }

        self.handle_dropped_files(ctx);
        self.poll_scan(ctx);
        self.poll_ocr(ctx);
        self.poll_ai(ctx);
        self.handle_frameless_resize(ctx);
        self.thumbs.poll_ready();
        self.sync_displayed_from_cache(ctx);
        self.sync_metadata_if_needed();
        self.apply_editor_preview_if_needed(ctx);
        self.sync_compare_image(ctx);
        self.update_gif_animation(ctx);
        self.update_slideshow(ctx);
        self.update_window_title(ctx);

        let hud = self.hud_visible(ctx);
        let canvas_size = if self.last_canvas_rect.is_positive() {
            self.last_canvas_rect.size()
        } else {
            ctx.screen_rect().size()
        };

        if hud {
            self.render_floating_header(ctx, canvas_size);
            self.render_floating_footer(ctx, canvas_size);
        }

        let mut canvas_rect = ctx.screen_rect();
        let mut picked_color: Option<(Color32, String)> = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let full_rect = ui.available_rect_before_wrap();
                self.render_ambient_background(ui.painter(), full_rect);

                if self.grid_mode && !self.files.is_empty() {
                    canvas_rect = full_rect;
                    self.render_grid_view(ui);
                    return;
                }

                let (rect, response) =
                    ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
                canvas_rect = rect;

                // Menú contextual completo al hacer clic derecho sobre la imagen / lienzo
                response.context_menu(|ui| {
                    self.render_context_menu_items(ui, ctx);
                });

                // Rueda del ratón: Zoom o Navegar según preferencia (Ctrl invierte)
                let (scroll_y, ctrl_down) =
                    ctx.input(|i| (i.raw_scroll_delta.y, i.modifiers.ctrl));
                if scroll_y.abs() > 0.0 && response.hovered() && !self.files.is_empty() {
                    let zoom_action = match self.config.wheel_mode {
                        WheelMode::Zoom => !ctrl_down,
                        WheelMode::Navigate => ctrl_down,
                    };
                    if zoom_action && self.displayed_image.is_some() {
                        let factor = if scroll_y > 0.0 { 1.15 } else { 1.0 / 1.15 };
                        let anchor = ctx.pointer_hover_pos().unwrap_or_else(|| rect.center());
                        if self.compare_mode && !self.compare_sync {
                            let half_x = rect.left() + rect.width() * 0.5;
                            if anchor.x >= half_x {
                                // Zoom solo en imagen B
                                if let Some(ref img_b) = self.compare_image {
                                    let right_size = Vec2::new(rect.width() * 0.5, rect.height());
                                    let base_b = self.rotated_image_size(img_b);
                                    let cur_zoom = if self.compare_fit_b {
                                        let sx = right_size.x / base_b.x.max(1.0);
                                        let sy = right_size.y / base_b.y.max(1.0);
                                        sx.min(sy).min(1.0).max(0.05)
                                    } else {
                                        self.compare_zoom_b
                                    };
                                    self.compare_fit_b = false;
                                    self.compare_zoom_b = (cur_zoom * factor).clamp(0.05, 32.0);
                                }
                            } else {
                                // Zoom solo en imagen A
                                let left_rect = Rect::from_min_max(
                                    rect.min,
                                    Pos2::new(half_x, rect.bottom()),
                                );
                                self.zoom_at_point(left_rect.size(), left_rect.center(), anchor, factor);
                            }
                        } else {
                            self.zoom_at_point(rect.size(), rect.center(), anchor, factor);
                        }
                    } else if !self.crop_mode {
                        self.navigate_by(if scroll_y > 0.0 { -1 } else { 1 });
                    }
                }

                // Paneo arrastrando (cuando NO estamos en modo recorte, pincel ni cuentagotas)
                if !self.crop_mode
                    && !self.draw_mode
                    && !self.eyedropper_mode
                    && response.dragged_by(PointerButton::Primary)
                    && self.displayed_image.is_some()
                {
                    let delta = response.drag_delta();
                    if self.compare_mode && !self.compare_sync {
                        let origin = ctx
                            .input(|i| i.pointer.press_origin())
                            .or_else(|| response.interact_pointer_pos())
                            .unwrap_or_else(|| rect.center());
                        let half_x = rect.left() + rect.width() * 0.5;
                        if origin.x >= half_x {
                            self.compare_pan_b += delta;
                            self.compare_fit_b = false;
                        } else {
                            self.pan += delta;
                            self.fit_mode = false;
                        }
                    } else {
                        self.pan += delta;
                        self.fit_mode = false;
                    }
                }

                // Doble clic desactivado para evitar activar pantalla completa / overlay de NVIDIA por accidente.

                if self.files.is_empty() && !self.scanning {
                    self.render_empty_state(ui, rect);
                } else if self.scanning || (self.displayed_image.is_none() && self.displayed_error.is_none()) {
                    // Indicador animado mientras escanea la carpeta o decodifica la foto
                    let p = self.palette();
                    let t = ctx.input(|i| i.time) as f32;
                    let c = rect.center() + Vec2::new(0.0, -10.0);
                    let r = 18.0_f32;
                    let bg_ring = Color32::from_white_alpha(28);
                    ui.painter().circle_stroke(c, r, Stroke::new(3.0_f32, bg_ring));
                    let start = t * 5.0;
                    let sweep = std::f32::consts::PI * 1.15;
                    let segs = 20;
                    let pts: Vec<Pos2> = (0..=segs)
                        .map(|i| {
                            let a = start + (i as f32 / segs as f32) * sweep;
                            c + Vec2::new(a.cos() * r, a.sin() * r)
                        })
                        .collect();
                    ui.painter().add(egui::Shape::line(pts, Stroke::new(3.2_f32, p.accent)));
                    let label = if self.scanning {
                        "Cargando carpeta..."
                    } else {
                        "Cargando imagen..."
                    };
                    ui.painter().text(
                        rect.center() + Vec2::new(0.0, 24.0),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(14.0),
                        p.stat_color,
                    );
                    ctx.request_repaint_after(Duration::from_millis(16));
                } else if let Some(ref err) = self.displayed_error {
                    ui.painter().text(
                        rect.center() + Vec2::new(0.0, -10.0),
                        Align2::CENTER_CENTER,
                        "No se pudo mostrar esta imagen",
                        FontId::proportional(18.0),
                        DANGER_COLOR,
                    );
                    ui.painter().text(
                        rect.center() + Vec2::new(0.0, 18.0),
                        Align2::CENTER_CENTER,
                        err,
                        FontId::proportional(13.0),
                        TEXT_MUTED,
                    );
                } else if self.compare_mode && self.displayed_image.is_some() {
                    let half_w = rect.width() * 0.5;
                    let left_rect = Rect::from_min_max(rect.min, Pos2::new(rect.left() + half_w, rect.bottom()));
                    let right_rect = Rect::from_min_max(Pos2::new(rect.left() + half_w, rect.top()), rect.max);

                    let p = self.palette();
                    if let (Some(ref tex_a), Some(ref img_a)) = (&self.texture, &self.displayed_image) {
                        let active_tex_a = self.editor_texture.as_ref().unwrap_or(tex_a);
                        let zoom = self.current_effective_zoom(left_rect.size());
                        let base_a = self.rotated_image_size(img_a);
                        let mut lp = ui.painter().clone();
                        lp.set_clip_rect(left_rect);
                        self.draw_rotated_texture(&lp, active_tex_a.id(), left_rect.center() + self.pan, base_a, zoom);
                        lp.text(
                            left_rect.left_top() + Vec2::new(14.0, 14.0),
                            Align2::LEFT_TOP,
                            format!("A: {}", file_name_str(&img_a.path)),
                            FontId::proportional(13.0),
                            p.title_color,
                        );
                    }
                    if let (Some(ref tex_b), Some(ref img_b)) = (&self.compare_texture, &self.compare_image) {
                        let base_b = self.rotated_image_size(img_b);
                        let (zoom_b, pan_b) = if self.compare_sync {
                            (self.current_effective_zoom(right_rect.size()), self.pan)
                        } else {
                            let zb = if self.compare_fit_b {
                                let sx = right_rect.width() / base_b.x.max(1.0);
                                let sy = right_rect.height() / base_b.y.max(1.0);
                                sx.min(sy).min(1.0).max(0.05)
                            } else {
                                self.compare_zoom_b
                            };
                            (zb, self.compare_pan_b)
                        };
                        let mut rp = ui.painter().clone();
                        rp.set_clip_rect(right_rect);
                        self.draw_rotated_texture(&rp, tex_b.id(), right_rect.center() + pan_b, base_b, zoom_b);
                        rp.text(
                            right_rect.left_top() + Vec2::new(14.0, 14.0),
                            Align2::LEFT_TOP,
                            format!("B: {}", file_name_str(&img_b.path)),
                            FontId::proportional(13.0),
                            p.accent,
                        );
                    } else {
                        ui.painter().text(
                            right_rect.center(),
                            Align2::CENTER_CENTER,
                            "Cargando imagen B...",
                            FontId::proportional(14.0),
                            TEXT_MUTED,
                        );
                    }
                    ui.painter().line_segment(
                        [Pos2::new(rect.left() + half_w, rect.top()), Pos2::new(rect.left() + half_w, rect.bottom())],
                        Stroke::new(2.0_f32, p.accent),
                    );
                } else if let (Some(ref tex), Some(ref img)) = (&self.texture, &self.displayed_image)
                {
                    let display_tex = self.editor_texture.as_ref().unwrap_or(tex);
                    let zoom = self.current_effective_zoom(rect.size());
                    let base_size = self.rotated_image_size(img);
                    let center = rect.center() + self.pan + if self.fit_mode {
                        self.image_center_offset()
                    } else {
                        Vec2::ZERO
                    };
                    let img_rect =
                        self.draw_rotated_texture(ui.painter(), display_tex.id(), center, base_size, zoom);

                    // Renderizado en vivo de los trazos del pincel y formas (solo mientras el modo pincel está activo)
                    if self.draw_mode && !self.draw_strokes.is_empty() {
                        let to_screen_s = |pt: Pos2| -> Pos2 {
                            Pos2::new(
                                img_rect.left() + pt.x * zoom,
                                img_rect.top() + pt.y * zoom,
                            )
                        };
                        let mut stroke_painter = ui.painter().clone();
                        stroke_painter.set_clip_rect(img_rect);
                        for st in &self.draw_strokes {
                            let sw = (st.thickness * zoom).max(1.0);
                            match st.kind {
                                DrawTool::Freehand => {
                                    if st.points.len() == 1 {
                                        stroke_painter.circle_filled(
                                            to_screen_s(st.points[0]),
                                            sw * 0.5,
                                            st.color,
                                        );
                                    } else if st.points.len() > 1 {
                                        let screen_pts: Vec<Pos2> =
                                            st.points.iter().map(|&p| to_screen_s(p)).collect();
                                        stroke_painter.add(egui::Shape::line(
                                            screen_pts,
                                            Stroke::new(sw, st.color),
                                        ));
                                    }
                                }
                                DrawTool::Line => {
                                    if st.points.len() >= 2 {
                                        let a = to_screen_s(st.points[0]);
                                        let b = to_screen_s(st.points[st.points.len() - 1]);
                                        stroke_painter.line_segment([a, b], Stroke::new(sw, st.color));
                                    }
                                }
                                DrawTool::Arrow => {
                                    if st.points.len() >= 2 {
                                        let a = to_screen_s(st.points[0]);
                                        let b = to_screen_s(st.points[st.points.len() - 1]);
                                        stroke_painter.line_segment([a, b], Stroke::new(sw, st.color));
                                        let d = b - a;
                                        let len = d.length();
                                        if len > 2.0 {
                                            let u = d / len;
                                            let n = Vec2::new(-u.y, u.x);
                                            let head_len = (sw * 3.8).max(12.0).min(len * 0.6);
                                            let head_w = head_len * 0.55;
                                            let tip = b;
                                            let left = b - u * head_len + n * head_w;
                                            let right = b - u * head_len - n * head_w;
                                            stroke_painter.add(egui::Shape::convex_polygon(
                                                vec![tip, left, right],
                                                st.color,
                                                Stroke::NONE,
                                            ));
                                        }
                                    }
                                }
                                DrawTool::Rect => {
                                    if st.points.len() >= 2 {
                                        let a = to_screen_s(st.points[0]);
                                        let b = to_screen_s(st.points[st.points.len() - 1]);
                                        let r = Rect::from_two_pos(a, b);
                                        stroke_painter.rect_stroke(r, 0.0, Stroke::new(sw, st.color));
                                    }
                                }
                            }
                        }
                    }

                    // Cuentagotas de color (#HEX / RGB) en vivo sobre la imagen
                    if self.eyedropper_mode {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                        if let Some(pos) = ctx.pointer_hover_pos() {
                            if img_rect.contains(pos) {
                                let img_pt = Pos2::new(
                                    ((pos.x - img_rect.left()) / zoom).clamp(0.0, base_size.x - 1.0),
                                    ((pos.y - img_rect.top()) / zoom).clamp(0.0, base_size.y - 1.0),
                                );
                                if let Some(col) = self.sample_displayed_pixel(img_pt) {
                                    let hex = format!("#{:02X}{:02X}{:02X}", col.r(), col.g(), col.b());
                                    let rgb_txt = format!("rgb({}, {}, {})", col.r(), col.g(), col.b());
                                    let tip_pos = pos + Vec2::new(18.0, 18.0);
                                    let box_size = Vec2::new(146.0, 46.0);
                                    let mut box_rect = Rect::from_min_size(tip_pos, box_size);
                                    if box_rect.right() > rect.right() - 8.0 {
                                        box_rect = box_rect.translate(Vec2::new(-box_size.x - 32.0, 0.0));
                                    }
                                    if box_rect.bottom() > rect.bottom() - 8.0 {
                                        box_rect = box_rect.translate(Vec2::new(0.0, -box_size.y - 32.0));
                                    }
                                    let fg = ui.painter();
                                    fg.rect_filled(box_rect, 8.0, Color32::from_rgba_unmultiplied(16, 16, 20, 238));
                                    fg.rect_stroke(box_rect, 8.0, Stroke::new(1.0_f32, Color32::from_white_alpha(70)));
                                    let sw_rect = Rect::from_min_size(
                                        box_rect.left_top() + Vec2::new(8.0, 9.0),
                                        Vec2::splat(28.0),
                                    );
                                    fg.rect_filled(sw_rect, 5.0, col);
                                    fg.rect_stroke(sw_rect, 5.0, Stroke::new(1.0_f32, Color32::from_white_alpha(120)));
                                    fg.text(
                                        sw_rect.right_top() + Vec2::new(9.0, 1.0),
                                        Align2::LEFT_TOP,
                                        &hex,
                                        FontId::monospace(13.5),
                                        Color32::WHITE,
                                    );
                                    fg.text(
                                        sw_rect.right_top() + Vec2::new(9.0, 17.0),
                                        Align2::LEFT_TOP,
                                        rgb_txt,
                                        FontId::proportional(10.5),
                                        TEXT_MUTED,
                                    );
                                    if response.clicked_by(PointerButton::Primary) {
                                        ctx.copy_text(hex.clone());
                                        picked_color = Some((col, hex));
                                    }
                                }
                            }
                        }
                    } else if self.draw_mode {
                        // Interacción de dibujo libre y formas rápidas (Línea, Flecha, Rect.)
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                        let to_img_d = |pos: Pos2| -> Pos2 {
                            let x = ((pos.x - img_rect.left()) / zoom).clamp(0.0, base_size.x);
                            let y = ((pos.y - img_rect.top()) / zoom).clamp(0.0, base_size.y);
                            Pos2::new(x, y)
                        };
                        if response.drag_started_by(PointerButton::Primary) {
                            if let Some(pos) = response.interact_pointer_pos() {
                                let pt = to_img_d(pos);
                                self.draw_active = true;
                                self.draw_redo_stack.clear();
                                let pts = if self.draw_tool == DrawTool::Freehand {
                                    vec![pt]
                                } else {
                                    vec![pt, pt]
                                };
                                self.draw_strokes.push(DrawStroke {
                                    kind: self.draw_tool,
                                    color: self.draw_color,
                                    thickness: self.draw_thickness,
                                    points: pts,
                                });
                            }
                        } else if self.draw_active && response.dragged_by(PointerButton::Primary) {
                            if let (Some(pos), Some(last)) =
                                (response.interact_pointer_pos(), self.draw_strokes.last_mut())
                            {
                                let pt = to_img_d(pos);
                                if last.kind == DrawTool::Freehand {
                                    if last
                                        .points
                                        .last()
                                        .map(|p| p.distance(pt) >= 1.5)
                                        .unwrap_or(true)
                                    {
                                        last.points.push(pt);
                                    }
                                } else if last.points.len() >= 2 {
                                    let idx = last.points.len() - 1;
                                    last.points[idx] = pt;
                                } else {
                                    last.points.push(pt);
                                }
                            }
                        } else if response.drag_stopped() {
                            self.draw_active = false;
                        }
                    }

                    // Mini-mapa de navegación cuando la imagen está ampliada
                    if self.config.show_minimap
                        && !self.grid_mode
                        && (img_rect.width() > rect.width() + 2.0
                            || img_rect.height() > rect.height() + 2.0)
                    {
                        let p = self.palette();
                        let max_mm = Vec2::new(160.0, 110.0);
                        let aspect = (img_rect.width() / img_rect.height().max(1.0)).max(0.1);
                        let mm_size = if aspect >= max_mm.x / max_mm.y {
                            Vec2::new(max_mm.x, (max_mm.x / aspect).max(24.0))
                        } else {
                            Vec2::new((max_mm.y * aspect).max(24.0), max_mm.y)
                        };
                        let mm_rect = Rect::from_min_size(
                            Pos2::new(rect.right() - mm_size.x - 16.0, rect.bottom() - mm_size.y - 16.0),
                            mm_size,
                        );
                        let mm_bg = mm_rect.expand(4.0);
                        ui.painter().rect_filled(mm_bg, 7.0, Color32::from_rgba_unmultiplied(12, 12, 16, 220));
                        ui.painter().rect_stroke(mm_bg, 7.0, Stroke::new(1.0_f32, p.bar_top_border));
                        ui.painter().image(
                            display_tex.id(),
                            mm_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        // Calcular rectángulo visible dentro del mini-mapa
                        let u0 = ((rect.left() - img_rect.left()) / img_rect.width()).clamp(0.0, 1.0);
                        let u1 = ((rect.right() - img_rect.left()) / img_rect.width()).clamp(0.0, 1.0);
                        let v0 = ((rect.top() - img_rect.top()) / img_rect.height()).clamp(0.0, 1.0);
                        let v1 = ((rect.bottom() - img_rect.top()) / img_rect.height()).clamp(0.0, 1.0);
                        let view_rect = Rect::from_min_max(
                            Pos2::new(mm_rect.left() + u0 * mm_rect.width(), mm_rect.top() + v0 * mm_rect.height()),
                            Pos2::new(mm_rect.left() + u1 * mm_rect.width(), mm_rect.top() + v1 * mm_rect.height()),
                        );
                        ui.painter().rect_stroke(view_rect, 1.5, Stroke::new(1.8_f32, p.accent));
                        let mm_resp = ui.interact(
                            mm_rect,
                            egui::Id::new("rocavisor_minimap_nav"),
                            Sense::click_and_drag(),
                        );
                        if (mm_resp.clicked() || mm_resp.dragged()) && mm_resp.interact_pointer_pos().is_some() {
                            let pos = mm_resp.interact_pointer_pos().unwrap();
                            let fx = ((pos.x - mm_rect.left()) / mm_rect.width()).clamp(0.0, 1.0);
                            let fy = ((pos.y - mm_rect.top()) / mm_rect.height()).clamp(0.0, 1.0);
                            self.fit_mode = false;
                            self.pan = Vec2::new(
                                (0.5 - fx) * img_rect.width(),
                                (0.5 - fy) * img_rect.height(),
                            );
                        }
                    }

                    // Interacción y dibujo del recorte
                    if self.crop_mode {
                        let to_img = |pos: Pos2| -> Pos2 {
                            let x = ((pos.x - img_rect.left()) / zoom).clamp(0.0, base_size.x);
                            let y = ((pos.y - img_rect.top()) / zoom).clamp(0.0, base_size.y);
                            Pos2::new(x, y)
                        };
                        let to_screen = |pt: Pos2| -> Pos2 {
                            Pos2::new(
                                img_rect.left() + pt.x * zoom,
                                img_rect.top() + pt.y * zoom,
                            )
                        };

                        let hit_crop = |screen_pos: Pos2, cr: Rect| -> Option<CropDrag> {
                            let sr = Rect::from_two_pos(to_screen(cr.min), to_screen(cr.max));
                            let grab = 10.0;
                            let near_l = (screen_pos.x - sr.left()).abs() <= grab;
                            let near_r = (screen_pos.x - sr.right()).abs() <= grab;
                            let near_t = (screen_pos.y - sr.top()).abs() <= grab;
                            let near_b = (screen_pos.y - sr.bottom()).abs() <= grab;
                            let in_x = screen_pos.x >= sr.left() - grab && screen_pos.x <= sr.right() + grab;
                            let in_y = screen_pos.y >= sr.top() - grab && screen_pos.y <= sr.bottom() + grab;

                            if near_l && near_t {
                                Some(CropDrag::TopLeft)
                            } else if near_r && near_t {
                                Some(CropDrag::TopRight)
                            } else if near_l && near_b {
                                Some(CropDrag::BottomLeft)
                            } else if near_r && near_b {
                                Some(CropDrag::BottomRight)
                            } else if near_l && in_y {
                                Some(CropDrag::Left)
                            } else if near_r && in_y {
                                Some(CropDrag::Right)
                            } else if near_t && in_x {
                                Some(CropDrag::Top)
                            } else if near_b && in_x {
                                Some(CropDrag::Bottom)
                            } else if sr.contains(screen_pos) {
                                Some(CropDrag::Move)
                            } else {
                                None
                            }
                        };

                        // Cursor contextual al pasar por esquinas, bordes o interior del recorte
                        if let Some(hover_pos) = response.hover_pos() {
                            let active_drag = self.crop_drag_mode.or_else(|| {
                                self.crop_rect_img.and_then(|cr| hit_crop(hover_pos, cr))
                            });
                            let icon = match active_drag {
                                Some(CropDrag::Left | CropDrag::Right) => egui::CursorIcon::ResizeHorizontal,
                                Some(CropDrag::Top | CropDrag::Bottom) => egui::CursorIcon::ResizeVertical,
                                Some(CropDrag::TopLeft | CropDrag::BottomRight) => egui::CursorIcon::ResizeNwSe,
                                Some(CropDrag::TopRight | CropDrag::BottomLeft) => egui::CursorIcon::ResizeNeSw,
                                Some(CropDrag::Move) => {
                                    if response.dragged() {
                                        egui::CursorIcon::Grabbing
                                    } else {
                                        egui::CursorIcon::Grab
                                    }
                                }
                                Some(CropDrag::NewSelection) | None => egui::CursorIcon::Crosshair,
                            };
                            ctx.set_cursor_icon(icon);
                        }

                        if response.drag_started_by(PointerButton::Primary) {
                            if let Some(pos) = response.interact_pointer_pos() {
                                let start_img = to_img(pos);
                                let mode = self
                                    .crop_rect_img
                                    .and_then(|cr| hit_crop(pos, cr))
                                    .unwrap_or(CropDrag::NewSelection);
                                self.crop_drag_mode = Some(mode);
                                self.crop_drag_start_img = Some(start_img);
                                self.crop_drag_orig_rect = self.crop_rect_img;
                                self.crop_undo.push(self.crop_rect_img);
                                if self.crop_undo.len() > 24 {
                                    self.crop_undo.remove(0);
                                }
                                if mode == CropDrag::NewSelection {
                                    self.crop_rect_img = Some(Rect::from_two_pos(start_img, start_img));
                                }
                            }
                        } else if response.dragged_by(PointerButton::Primary) {
                            if let (Some(mode), Some(start), Some(pos)) = (
                                self.crop_drag_mode,
                                self.crop_drag_start_img,
                                response.interact_pointer_pos(),
                            ) {
                                let cur = to_img(pos);
                                match mode {
                                    CropDrag::NewSelection => {
                                        let mut r = Rect::from_two_pos(start, cur);
                                        if let Some(ratio) = self.crop_aspect.ratio() {
                                            let w = r.width().max(2.0);
                                            let h = (w / ratio).max(2.0);
                                            let end_x = if cur.x >= start.x {
                                                (start.x + w).min(base_size.x)
                                            } else {
                                                (start.x - w).max(0.0)
                                            };
                                            let end_y = if cur.y >= start.y {
                                                (start.y + h).min(base_size.y)
                                            } else {
                                                (start.y - h).max(0.0)
                                            };
                                            r = Rect::from_two_pos(start, Pos2::new(end_x, end_y));
                                        }
                                        self.crop_rect_img = Some(r);
                                    }
                                    CropDrag::Move => {
                                        if let Some(orig) = self.crop_drag_orig_rect {
                                            let w = orig.width();
                                            let h = orig.height();
                                            let delta = cur - start;
                                            let x = (orig.min.x + delta.x).clamp(0.0, (base_size.x - w).max(0.0));
                                            let y = (orig.min.y + delta.y).clamp(0.0, (base_size.y - h).max(0.0));
                                            self.crop_rect_img = Some(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)));
                                        }
                                    }
                                    other => {
                                        if let Some(orig) = self.crop_drag_orig_rect {
                                            let mut min_x = orig.min.x;
                                            let mut max_x = orig.max.x;
                                            let mut min_y = orig.min.y;
                                            let mut max_y = orig.max.y;
                                            let min_sz = 2.0;

                                            match other {
                                                CropDrag::Left => min_x = cur.x.clamp(0.0, max_x - min_sz),
                                                CropDrag::Right => max_x = cur.x.clamp(min_x + min_sz, base_size.x),
                                                CropDrag::Top => min_y = cur.y.clamp(0.0, max_y - min_sz),
                                                CropDrag::Bottom => max_y = cur.y.clamp(min_y + min_sz, base_size.y),
                                                CropDrag::TopLeft => {
                                                    min_x = cur.x.clamp(0.0, max_x - min_sz);
                                                    min_y = cur.y.clamp(0.0, max_y - min_sz);
                                                }
                                                CropDrag::TopRight => {
                                                    max_x = cur.x.clamp(min_x + min_sz, base_size.x);
                                                    min_y = cur.y.clamp(0.0, max_y - min_sz);
                                                }
                                                CropDrag::BottomLeft => {
                                                    min_x = cur.x.clamp(0.0, max_x - min_sz);
                                                    max_y = cur.y.clamp(min_y + min_sz, base_size.y);
                                                }
                                                CropDrag::BottomRight => {
                                                    max_x = cur.x.clamp(min_x + min_sz, base_size.x);
                                                    max_y = cur.y.clamp(min_y + min_sz, base_size.y);
                                                }
                                                _ => {}
                                            }
                                            self.crop_rect_img = Some(Rect::from_min_max(
                                                Pos2::new(min_x, min_y),
                                                Pos2::new(max_x, max_y),
                                            ));
                                        }
                                    }
                                }
                            }
                        } else if response.drag_stopped() {
                            self.crop_drag_mode = None;
                            self.crop_drag_start_img = None;
                            self.crop_drag_orig_rect = None;
                            if let Some(cr) = self.crop_rect_img {
                                if cr.width() < 2.0 || cr.height() < 2.0 {
                                    self.crop_rect_img = None;
                                }
                            }
                        }

                        if let Some(cr) = self.crop_rect_img {
                            let sr = Rect::from_two_pos(to_screen(cr.min), to_screen(cr.max));
                            let dim = Color32::from_rgba_premultiplied(0, 0, 0, 145);
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    img_rect.min,
                                    Pos2::new(img_rect.right(), sr.top()),
                                ),
                                0.0,
                                dim,
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    Pos2::new(img_rect.left(), sr.bottom()),
                                    img_rect.max,
                                ),
                                0.0,
                                dim,
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    Pos2::new(img_rect.left(), sr.top()),
                                    Pos2::new(sr.left(), sr.bottom()),
                                ),
                                0.0,
                                dim,
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    Pos2::new(sr.right(), sr.top()),
                                    Pos2::new(img_rect.right(), sr.bottom()),
                                ),
                                0.0,
                                dim,
                            );
                            let accent = self.palette().accent;
                            ui.painter().rect_stroke(
                                sr,
                                0.0,
                                Stroke::new(2.0_f32, accent),
                            );
                            // Tiradores visuales en las 4 esquinas y 4 lados
                            let handles = [
                                sr.left_top(),
                                sr.right_top(),
                                sr.left_bottom(),
                                sr.right_bottom(),
                                Pos2::new(sr.center().x, sr.top()),
                                Pos2::new(sr.center().x, sr.bottom()),
                                Pos2::new(sr.left(), sr.center().y),
                                Pos2::new(sr.right(), sr.center().y),
                            ];
                            for h in handles {
                                let hr = Rect::from_center_size(h, Vec2::splat(8.0));
                                ui.painter().rect_filled(hr, 1.5, Color32::WHITE);
                                ui.painter().rect_stroke(hr, 1.5, Stroke::new(1.5_f32, accent));
                            }
                        }
                    }
                } else {
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "Cargando...",
                        FontId::proportional(16.0),
                        TEXT_MUTED,
                    );
                }

                // Flechas laterales translúcidas al pasar el ratón por los bordes
                if self.files.len() > 1 && !self.crop_mode {
                    if let Some(pos) = ctx.pointer_hover_pos() {
                        let edge_w = 96.0;
                        if pos.x >= rect.left() && pos.x <= rect.left() + edge_w {
                            let btn_r = Rect::from_center_size(
                                Pos2::new(rect.left() + 34.0, rect.center().y),
                                Vec2::new(42.0, 58.0),
                            );
                            if ui
                                .put(btn_r, egui::Button::new(RichText::new("◀").size(20.0)))
                                .clicked()
                            {
                                self.navigate_by(-1);
                            }
                        }
                        if pos.x <= rect.right() && pos.x >= rect.right() - edge_w {
                            let btn_r = Rect::from_center_size(
                                Pos2::new(rect.right() - 34.0, rect.center().y),
                                Vec2::new(42.0, 58.0),
                            );
                            if ui
                                .put(btn_r, egui::Button::new(RichText::new("▶").size(20.0)))
                                .clicked()
                            {
                                self.navigate_by(1);
                            }
                        }
                    }
                }

                let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
                if hovering_files {
                    ui.painter().rect_filled(
                        rect,
                        0.0,
                        Color32::from_rgba_premultiplied(40, 80, 180, 90),
                    );
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "Suelta para abrir en RocaVisor",
                        FontId::proportional(24.0),
                        Color32::WHITE,
                    );
                }
            });

        self.last_canvas_rect = canvas_rect;

        if let Some((col, hex)) = picked_color {
            self.draw_color = col;
            self.set_toast(format!("Color copiado: {hex}"));
            self.eyedropper_mode = false;
        }

        if hud {
            self.render_floating_filmstrip(ctx);
        }

        self.handle_shortcuts(ctx, canvas_rect);
        self.render_crop_bar(ctx);
        self.render_compare_toolbar(ctx);
        self.render_draw_toolbar(ctx);
        self.render_editor_panel(ctx);
        self.render_info_overlay(ctx);
        self.render_rename_dialog(ctx);
        self.render_delete_dialog(ctx);
        self.render_shortcuts_dialog(ctx);
        self.render_toast(ctx);

        if self.config_dirty {
            self.save_config_snapshot(ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.config.save();
    }
}

/// Genera una textura ambiental pequeña (24x24) con blur de dos pasadas a partir de los colores
/// dominantes de la imagen. Al escalarla con filtrado lineal en GPU, produce un fondo difuminado
/// tipo visionOS prácticamente gratis en CPU/GPU.
fn build_ambient_blur_image(src: &ColorImage) -> ColorImage {
    const GW: usize = 24;
    const GH: usize = 24;
    let sw = src.width().max(1);
    let sh = src.height().max(1);

    let mut grid = vec![[0f32; 3]; GW * GH];
    for gy in 0..GH {
        let sy = (gy * sh) / GH;
        for gx in 0..GW {
            let sx = (gx * sw) / GW;
            let p = src.pixels[sy * sw + sx];
            grid[gy * GW + gx] = [p.r() as f32, p.g() as f32, p.b() as f32];
        }
    }

    // 3 pasadas suaves de box blur 3x3
    for _ in 0..3 {
        let prev = grid.clone();
        for y in 0..GH {
            for x in 0..GW {
                let mut sum = [0f32; 3];
                let mut cnt = 0f32;
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let ny = y as isize + dy;
                        let nx = x as isize + dx;
                        if nx >= 0 && ny >= 0 && (nx as usize) < GW && (ny as usize) < GH {
                            let c = prev[ny as usize * GW + nx as usize];
                            sum[0] += c[0];
                            sum[1] += c[1];
                            sum[2] += c[2];
                            cnt += 1.0;
                        }
                    }
                }
                grid[y * GW + x] = [sum[0] / cnt, sum[1] / cnt, sum[2] / cnt];
            }
        }
    }

    let pixels = grid
        .into_iter()
        .map(|[r, g, b]| {
            // Ambiente suave y ligeramente desaturado para que no se vea rosado/chillón
            let avg = (r + g + b) / 3.0;
            let sat = 0.72;
            let nr = (avg + (r - avg) * sat).clamp(0.0, 255.0) as u8;
            let ng = (avg + (g - avg) * sat).clamp(0.0, 255.0) as u8;
            let nb = (avg + (b - avg) * sat).clamp(0.0, 255.0) as u8;
            Color32::from_rgb(nr, ng, nb)
        })
        .collect();

    ColorImage {
        size: [GW, GH],
        pixels,
    }
}

fn configure_visuals(ctx: &egui::Context, theme: UiTheme) {
    let p = ThemePalette::from_theme(theme);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = p.canvas_bg_flat;
    visuals.window_fill = p.panel_bg;
    visuals.window_stroke = Stroke::new(1.0_f32, p.bar_top_border);
    visuals.window_rounding = Rounding::same(if p.is_editorial { 8.0 } else { 6.0 });
    visuals.menu_rounding = Rounding::same(if p.is_editorial { 8.0 } else { 6.0 });
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent_text);
    visuals.widgets.inactive.bg_fill = p.btn_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.btn_border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.btn_text);
    visuals.widgets.inactive.rounding = Rounding::same(p.btn_rounding);
    visuals.widgets.hovered.bg_fill = if p.is_editorial {
        Color32::from_rgba_unmultiplied(245, 240, 232, 26)
    } else {
        Color32::from_rgba_unmultiplied(34, 211, 238, 42)
    };
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(p.btn_rounding);
    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.accent_text);
    visuals.widgets.active.rounding = Rounding::same(p.btn_rounding);
    visuals.override_text_color = Some(p.title_color);
    ctx.set_visuals(visuals);
    ctx.style_mut(|s| {
        s.spacing.button_padding = Vec2::new(13.0, 6.0);
        s.spacing.item_spacing = Vec2::new(9.0, 6.0);
    });
}

/// Calcula el rectángulo UV centrado para recortar una miniatura con estilo `object-fit: cover`
/// (nunca estira ni aplasta imágenes panorámicas o verticales).
fn cover_uv(src_size: Vec2, dst_size: Vec2) -> Rect {
    if src_size.x <= 0.0 || src_size.y <= 0.0 || dst_size.x <= 0.0 || dst_size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let src_aspect = src_size.x / src_size.y;
    let dst_aspect = dst_size.x / dst_size.y;
    if src_aspect > dst_aspect {
        let keep = (dst_aspect / src_aspect).clamp(0.01, 1.0);
        let pad = (1.0 - keep) * 0.5;
        Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
    } else {
        let keep = (src_aspect / dst_aspect).clamp(0.01, 1.0);
        let pad = (1.0 - keep) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
    }
}

fn file_name_str(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Rasteriza los trazos del pincel directamente sobre un `RgbaImage` para copiar o guardar.
fn rasterize_strokes_onto_rgba(img: &mut RgbaImage, strokes: &[DrawStroke]) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let stamp = |img: &mut RgbaImage, cx: i32, cy: i32, radius: i32, c: Color32| {
        let r2 = radius * radius;
        let a = c.a() as f32 / 255.0;
        let inv_a = 1.0 - a;
        let y0 = (cy - radius).max(0);
        let y1 = (cy + radius).min(h - 1);
        let x0 = (cx - radius).max(0);
        let x1 = (cx + radius).min(w - 1);
        for y in y0..=y1 {
            let dy = y - cy;
            for x in x0..=x1 {
                let dx = x - cx;
                if dx * dx + dy * dy <= r2 {
                    let px = img.get_pixel_mut(x as u32, y as u32);
                    px[0] = (c.r() as f32 * a + px[0] as f32 * inv_a).round().clamp(0.0, 255.0) as u8;
                    px[1] = (c.g() as f32 * a + px[1] as f32 * inv_a).round().clamp(0.0, 255.0) as u8;
                    px[2] = (c.b() as f32 * a + px[2] as f32 * inv_a).round().clamp(0.0, 255.0) as u8;
                    px[3] = 255;
                }
            }
        }
    };

    let draw_seg = |img: &mut RgbaImage, a: Pos2, b: Pos2, radius: i32, c: Color32| {
        let dist = a.distance(b);
        let steps = (dist / 1.0).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = (a.x + (b.x - a.x) * t).round() as i32;
            let y = (a.y + (b.y - a.y) * t).round() as i32;
            stamp(img, x, y, radius, c);
        }
    };

    for st in strokes {
        let radius = (st.thickness * 0.5).round().max(1.0) as i32;
        match st.kind {
            DrawTool::Freehand => {
                if st.points.len() == 1 {
                    let p = st.points[0];
                    stamp(img, p.x.round() as i32, p.y.round() as i32, radius, st.color);
                } else {
                    for pair in st.points.windows(2) {
                        draw_seg(img, pair[0], pair[1], radius, st.color);
                    }
                }
            }
            DrawTool::Line => {
                if st.points.len() >= 2 {
                    draw_seg(img, st.points[0], st.points[st.points.len() - 1], radius, st.color);
                }
            }
            DrawTool::Arrow => {
                if st.points.len() >= 2 {
                    let a = st.points[0];
                    let b = st.points[st.points.len() - 1];
                    draw_seg(img, a, b, radius, st.color);
                    let d = b - a;
                    let len = d.length();
                    if len > 2.0 {
                        let u = d / len;
                        let n = Vec2::new(-u.y, u.x);
                        let head_len = (st.thickness * 3.8).max(12.0).min(len * 0.6);
                        let head_w = head_len * 0.55;
                        let left = b - u * head_len + n * head_w;
                        let right = b - u * head_len - n * head_w;
                        draw_seg(img, b, left, radius, st.color);
                        draw_seg(img, b, right, radius, st.color);
                    }
                }
            }
            DrawTool::Rect => {
                if st.points.len() >= 2 {
                    let a = st.points[0];
                    let b = st.points[st.points.len() - 1];
                    let tl = Pos2::new(a.x.min(b.x), a.y.min(b.y));
                    let tr = Pos2::new(a.x.max(b.x), a.y.min(b.y));
                    let br = Pos2::new(a.x.max(b.x), a.y.max(b.y));
                    let bl = Pos2::new(a.x.min(b.x), a.y.max(b.y));
                    draw_seg(img, tl, tr, radius, st.color);
                    draw_seg(img, tr, br, radius, st.color);
                    draw_seg(img, br, bl, radius, st.color);
                    draw_seg(img, bl, tl, radius, st.color);
                }
            }
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
