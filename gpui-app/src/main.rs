#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/natural_sort.rs"]
mod natural_sort;
#[path = "../../src/scanner.rs"]
#[allow(dead_code)]
mod scanner;

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder;
use gpui::*;
use scanner::is_supported_image;

// ---- Assets SVG y PNG embebidos directamente en el binario ----
struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/image.svg" => Some(include_bytes!("../assets/icons/image.svg")),
            "icons/folder.svg" => Some(include_bytes!("../assets/icons/folder.svg")),
            "icons/grid.svg" => Some(include_bytes!("../assets/icons/grid.svg")),
            "icons/strip.svg" => Some(include_bytes!("../assets/icons/strip.svg")),
            "icons/zoom-in.svg" => Some(include_bytes!("../assets/icons/zoom-in.svg")),
            "icons/zoom-out.svg" => Some(include_bytes!("../assets/icons/zoom-out.svg")),
            "icons/fit.svg" => Some(include_bytes!("../assets/icons/fit.svg")),
            "icons/info.svg" => Some(include_bytes!("../assets/icons/info.svg")),
            "icons/settings.svg" => Some(include_bytes!("../assets/icons/settings.svg")),
            "icons/chevron-left.svg" => Some(include_bytes!("../assets/icons/chevron-left.svg")),
            "icons/chevron-right.svg" => Some(include_bytes!("../assets/icons/chevron-right.svg")),
            "icons/win-min.svg" => Some(include_bytes!("../assets/icons/win-min.svg")),
            "icons/win-max.svg" => Some(include_bytes!("../assets/icons/win-max.svg")),
            "icons/win-restore.svg" => Some(include_bytes!("../assets/icons/win-restore.svg")),
            "icons/win-close.svg" => Some(include_bytes!("../assets/icons/win-close.svg")),
            "icons/x.svg" => Some(include_bytes!("../assets/icons/x.svg")),
            "app-icon.png" => Some(include_bytes!("../../assets/rocavisor.png")),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemeKind {
    WarmEditorial,
    CyberNeon,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatKind {
    None,
    White,
    Black,
}

#[derive(Clone, Copy)]
struct Palette {
    is_editorial: bool,
    bg: u32,
    stage_bg: u32,
    bar: u32,
    panel: u32,
    border: u32,
    btn_bg: u32,
    btn_hover: u32,
    accent: u32,
    accent_fg: u32,
    text: u32,
    muted: u32,
}

impl Palette {
    fn for_theme(t: ThemeKind) -> Self {
        match t {
            ThemeKind::WarmEditorial => Self {
                is_editorial: true,
                bg: 0x201c19,
                stage_bg: 0x24201c,
                bar: 0x171412,
                panel: 0x231f1b,
                border: 0x3b332d,
                btn_bg: 0x2b2521,
                btn_hover: 0x38302a,
                accent: 0xd97706,
                accent_fg: 0x14110f,
                text: 0xf5f0e8,
                muted: 0xb0a79d,
            },
            ThemeKind::CyberNeon => Self {
                is_editorial: false,
                bg: 0x0b1020,
                stage_bg: 0x0d1328,
                bar: 0x090d1b,
                panel: 0x101830,
                border: 0x243b61,
                btn_bg: 0x14213d,
                btn_hover: 0x1e3259,
                accent: 0x22d3ee,
                accent_fg: 0x04131d,
                text: 0xeaf8ff,
                muted: 0x8cc8e8,
            },
        }
    }
}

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

struct RocaVisorGpui {
    focus_handle: FocusHandle,
    theme: ThemeKind,
    mat: MatKind,
    folder: Option<PathBuf>,
    files: Vec<PathBuf>,
    current: usize,
    show_strip: bool,
    show_info: bool,
    settings_open: bool,
    grid_mode: bool,
    zoom_scale: f32,
}

impl RocaVisorGpui {
    fn new(cx: &mut Context<Self>, initial: Option<PathBuf>) -> Self {
        let mut app = Self {
            focus_handle: cx.focus_handle(),
            theme: ThemeKind::WarmEditorial,
            mat: MatKind::None,
            folder: None,
            files: Vec::new(),
            current: 0,
            show_strip: true,
            show_info: false,
            settings_open: false,
            grid_mode: false,
            zoom_scale: 1.0,
        };
        if let Some(p) = initial {
            app.load_path(p);
        }
        app
    }

    fn load_path(&mut self, path: PathBuf) {
        let (folder, target) = if path.is_dir() {
            (path, None)
        } else if let Some(parent) = path.parent() {
            (parent.to_path_buf(), Some(path))
        } else {
            return;
        };

        let mut entries: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&folder) {
            for e in rd.flatten() {
                let p = e.path();
                if is_supported_image(&p)
                    && e.file_type().map(|t| t.is_file()).unwrap_or(false)
                {
                    let name = e.file_name().to_string_lossy().into_owned();
                    entries.push((name, p));
                }
            }
        }
        entries.sort_by(|a, b| natural_sort::natural_cmp(&a.0, &b.0));
        let files: Vec<PathBuf> = entries.into_iter().map(|(_, p)| p).collect();
        let initial_idx = target
            .and_then(|t| {
                let tl = t.to_string_lossy().to_lowercase();
                files
                    .iter()
                    .position(|p| p.to_string_lossy().to_lowercase() == tl)
            })
            .unwrap_or(0);

        self.folder = Some(folder);
        self.files = files;
        self.current = initial_idx;
        self.zoom_scale = 1.0;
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
            self.load_path(file);
            self.settings_open = false;
            cx.notify();
        }
    }

    fn open_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.load_path(dir);
            self.settings_open = false;
            cx.notify();
        }
    }

    fn nav(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.files.is_empty() {
            return;
        }
        let len = self.files.len() as isize;
        self.current = (self.current as isize + delta).rem_euclid(len) as usize;
        self.zoom_scale = 1.0;
        cx.notify();
    }

    fn svg_icon(path: &'static str, size_px: f32, color: u32) -> impl IntoElement {
        svg()
            .path(path)
            .w(px(size_px))
            .h(px(size_px))
            .text_color(rgb(color))
    }

    fn icon_label_btn(
        id: impl Into<ElementId>,
        icon: &'static str,
        label: impl Into<SharedString>,
        p: Palette,
        active: bool,
    ) -> Stateful<Div> {
        let bg = if active { p.accent } else { p.btn_bg };
        let fg = if active { p.accent_fg } else { p.text };
        let border = if active { p.accent } else { p.border };
        let radius = if p.is_editorial { px(9.0) } else { px(7.0) };

        div()
            .id(id)
            .h(px(34.0))
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .rounded(radius)
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(move |s| {
                if active {
                    s.opacity(0.92)
                } else {
                    s.bg(rgb(p.btn_hover))
                }
            })
            .child(Self::svg_icon(icon, 16.0, fg))
            .child(label.into())
    }

    fn icon_btn(
        id: impl Into<ElementId>,
        icon: &'static str,
        p: Palette,
        active: bool,
    ) -> Stateful<Div> {
        let bg = if active { p.accent } else { p.btn_bg };
        let fg = if active { p.accent_fg } else { p.text };
        let border = if active { p.accent } else { p.border };
        let radius = if p.is_editorial { px(9.0) } else { px(7.0) };

        div()
            .id(id)
            .w(px(34.0))
            .h(px(34.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(bg))
            .cursor_pointer()
            .hover(move |s| {
                if active {
                    s.opacity(0.92)
                } else {
                    s.bg(rgb(p.btn_hover))
                }
            })
            .child(Self::svg_icon(icon, 16.0, fg))
    }

    fn pill_choice(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        p: Palette,
        active: bool,
    ) -> Stateful<Div> {
        let bg = if active { p.accent } else { p.btn_bg };
        let fg = if active { p.accent_fg } else { p.text };
        let border = if active { p.accent } else { p.border };

        div()
            .id(id)
            .h(px(30.0))
            .px_3()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(move |s| {
                if active {
                    s.opacity(0.92)
                } else {
                    s.bg(rgb(p.btn_hover))
                }
            })
            .child(label.into())
    }

    fn toggle_row(
        id: impl Into<ElementId>,
        label: &'static str,
        value: bool,
        p: Palette,
    ) -> Stateful<Div> {
        let track_bg = if value { p.accent } else { p.border };
        let knob_bg = if value { p.accent_fg } else { p.text };

        div()
            .id(id)
            .w_full()
            .h(px(34.0))
            .px_2()
            .rounded(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(p.btn_hover)))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.text))
                    .child(label),
            )
            .child(
                div()
                    .w(px(38.0))
                    .h(px(22.0))
                    .rounded(px(999.0))
                    .bg(rgb(track_bg))
                    .p(px(3.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .when(value, |d| d.justify_end())
                    .when(!value, |d| d.justify_start())
                    .child(
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(999.0))
                            .bg(rgb(knob_bg))
                            .shadow_sm(),
                    ),
            )
    }

    fn render_titlebar(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_max = window.is_maximized();
        let current_name = self
            .files
            .get(self.current)
            .map(|pb| file_name_str(pb))
            .unwrap_or_else(|| "RocaVisor".to_string());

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
            // Izquierda: icono real + botones con icono y texto
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        img("app-icon.png")
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(7.0))
                            .mr_1(),
                    )
                    .child(
                        Self::icon_label_btn("btn-open", "icons/image.svg", "Abrir", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.open_file(cx))),
                    )
                    .child(
                        Self::icon_label_btn("btn-folder", "icons/folder.svg", "Carpeta", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))),
                    )
                    .child(
                        Self::icon_label_btn(
                            "btn-grid",
                            "icons/grid.svg",
                            if self.grid_mode { "Visor" } else { "Galería" },
                            p,
                            self.grid_mode,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.grid_mode = !this.grid_mode;
                            cx.notify();
                        })),
                    )
                    .child(
                        Self::icon_label_btn(
                            "btn-strip",
                            "icons/strip.svg",
                            "Miniaturas",
                            p,
                            self.show_strip,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_strip = !this.show_strip;
                            cx.notify();
                        })),
                    ),
            )
            // Centro: zona arrastrable con nombre del archivo actual
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_4()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .truncate()
                            .child(current_name),
                    ),
            )
            // Derecha: zoom + info + ajustes + controles de ventana SVG
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .gap_2()
                    .child(
                        Self::icon_btn("btn-zout", "icons/zoom-out.svg", p, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.zoom_scale = (this.zoom_scale / 1.2).max(0.25);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        Self::icon_btn(
                            "btn-fit",
                            "icons/fit.svg",
                            p,
                            (self.zoom_scale - 1.0).abs() >= 0.01,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.zoom_scale = 1.0;
                            cx.notify();
                        })),
                    )
                    .child(
                        Self::icon_btn("btn-zin", "icons/zoom-in.svg", p, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.zoom_scale = (this.zoom_scale * 1.2).min(4.0);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        Self::icon_btn("btn-info", "icons/info.svg", p, self.show_info).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.show_info = !this.show_info;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        Self::icon_btn(
                            "btn-settings",
                            "icons/settings.svg",
                            p,
                            self.settings_open,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings_open = !this.settings_open;
                            cx.notify();
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(22.0)).mx_1().bg(rgb(p.border)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .h_full()
                            .child(
                                div()
                                    .id("win-min")
                                    .w(px(46.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .window_control_area(WindowControlArea::Min)
                                    .hover(|s| s.bg(rgb(p.btn_hover)))
                                    .child(Self::svg_icon("icons/win-min.svg", 15.0, p.text)),
                            )
                            .child(
                                div()
                                    .id("win-max")
                                    .w(px(46.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .window_control_area(WindowControlArea::Max)
                                    .hover(|s| s.bg(rgb(p.btn_hover)))
                                    .child(Self::svg_icon(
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
                                    .w(px(46.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0xe81123)))
                                    .on_click(cx.listener(|_, _, window, _| {
                                        window.remove_window();
                                    }))
                                    .child(Self::svg_icon("icons/win-close.svg", 15.0, p.text)),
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
                    .w(px(300.0))
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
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
                            .child(Self::svg_icon("icons/x.svg", 14.0, p.muted)),
                    ),
            )
            .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(rgb(p.muted)).child("Tema"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .child(
                                Self::pill_choice(
                                    "t-warm",
                                    "Warm Editorial",
                                    p,
                                    self.theme == ThemeKind::WarmEditorial,
                                )
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.theme = ThemeKind::WarmEditorial;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::pill_choice(
                                    "t-neon",
                                    "Cyber Neon",
                                    p,
                                    self.theme == ThemeKind::CyberNeon,
                                )
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.theme = ThemeKind::CyberNeon;
                                    cx.notify();
                                })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(rgb(p.muted)).child("Borde de foto"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .child(
                                Self::pill_choice(
                                    "m-none",
                                    "Sin borde",
                                    p,
                                    self.mat == MatKind::None,
                                )
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.mat = MatKind::None;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::pill_choice(
                                    "m-white",
                                    "Blanco",
                                    p,
                                    self.mat == MatKind::White,
                                )
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.mat = MatKind::White;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::pill_choice(
                                    "m-black",
                                    "Negro",
                                    p,
                                    self.mat == MatKind::Black,
                                )
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.mat = MatKind::Black;
                                    cx.notify();
                                })),
                            ),
                    ),
            )
            .child(div().w_full().h(px(1.0)).bg(rgb(p.border)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Self::toggle_row("sw-strip", "Tira de miniaturas", self.show_strip, p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_strip = !this.show_strip;
                                cx.notify();
                            })),
                    )
                    .child(
                        Self::toggle_row("sw-info", "Panel de información", self.show_info, p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_info = !this.show_info;
                                cx.notify();
                            })),
                    ),
            )
            )
    }

    fn render_info_card(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(path) = self.files.get(self.current) else {
            return div().into_any_element();
        };
        let meta = std::fs::metadata(path).ok();
        let size_txt = meta
            .as_ref()
            .map(|m| format_bytes(m.len()))
            .unwrap_or_else(|| "—".to_string());
        let folder_txt = path
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("—")
            .to_string();

        let dims_txt = image::image_dimensions(path)
            .map(|(w, h)| format!("{w} × {h} px"))
            .unwrap_or_else(|_| "—".to_string());

        div()
            .absolute()
            .top(px(62.0))
            .left(px(16.0))
            .w(px(290.0))
            .p_4()
            .rounded(px(14.0))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.border))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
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
                                this.show_info = false;
                                cx.notify();
                            }))
                            .child(Self::svg_icon("icons/x.svg", 13.0, p.muted)),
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
                    .child(Self::info_row("Zoom", format!("{:.0}%", self.zoom_scale * 100.0), p)),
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
            .bg(rgb(p.stage_bg))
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
                    .child(
                        img("app-icon.png")
                            .w(px(64.0))
                            .h(px(64.0))
                            .rounded(px(16.0))
                            .shadow_md(),
                    )
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("RocaVisor"),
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
                                Self::icon_label_btn("empty-open", "icons/image.svg", "Abrir foto", p, true)
                                    .on_click(cx.listener(|this, _, _, cx| this.open_file(cx))),
                            )
                            .child(
                                Self::icon_label_btn("empty-folder", "icons/folder.svg", "Abrir carpeta", p, false)
                                    .on_click(cx.listener(|this, _, _, cx| this.open_folder(cx))),
                            ),
                    ),
            )
    }

    fn render_gallery(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("gallery-scroll")
            .flex_1()
            .w_full()
            .bg(rgb(p.stage_bg))
            .overflow_y_scroll()
            .p_6()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_4()
                    .children(self.files.iter().enumerate().map(|(idx, path)| {
                        let is_active = idx == self.current;
                        let border = if is_active { p.accent } else { p.border };
                        let name = file_name_str(path);
                        let pb = path.clone();

                        div()
                            .id(("gal", idx))
                            .w(px(190.0))
                            .p_2()
                            .rounded(px(12.0))
                            .bg(rgb(p.panel))
                            .border_1()
                            .border_color(rgb(border))
                            .shadow_sm()
                            .cursor_pointer()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .hover(|s| s.bg(rgb(p.btn_hover)).border_color(rgb(p.accent)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.current = idx;
                                this.grid_mode = false;
                                this.zoom_scale = 1.0;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .w_full()
                                    .h(px(130.0))
                                    .p_2()
                                    .rounded(px(8.0))
                                    .overflow_hidden()
                                    .bg(rgb(p.bar))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        img(pb)
                                            .max_w_full()
                                            .max_h_full()
                                            .object_fit(ObjectFit::Contain),
                                    ),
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
            )
    }

    fn render_stage(&self, p: Palette) -> impl IntoElement {
        let current_path = self.files.get(self.current).cloned();
        let mat_color = match self.mat {
            MatKind::None => None,
            MatKind::White => Some(0xf5f0e8),
            MatKind::Black => Some(0x0f0e0d),
        };
        let z = self.zoom_scale;

        div()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(p.stage_bg))
            .overflow_hidden()
            .p_8()
            .flex()
            .items_center()
            .justify_center()
            .when_some(current_path, |d, path| {
                let image_el = if (z - 1.0).abs() < 0.01 {
                    img(path)
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .object_fit(ObjectFit::Contain)
                } else {
                    img(path)
                        .w(relative(z))
                        .h(relative(z))
                        .object_fit(ObjectFit::Contain)
                };

                let frame = if let Some(mc) = mat_color {
                    div()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(rgb(mc))
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(image_el)
                } else {
                    // Sin borde: solo la imagen limpia centrada con aire en los 4 lados
                    div()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(image_el)
                };
                d.child(frame)
            })
    }

    fn render_strip(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let start = self.current.saturating_sub(14);
        let end = (self.current + 15).min(self.files.len());
        let slice: Vec<(usize, PathBuf)> = (start..end)
            .map(|i| (i, self.files[i].clone()))
            .collect();

        div()
            .w_full()
            .h(px(88.0))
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
            .children(slice.into_iter().map(|(idx, path)| {
                let is_active = idx == self.current;
                let border = if is_active { p.accent } else { p.border };
                div()
                    .id(("thumb", idx))
                    .w(px(72.0))
                    .h(px(64.0))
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
                        this.zoom_scale = 1.0;
                        cx.notify();
                    }))
                    .child(img(path).w_full().h_full().object_fit(ObjectFit::Cover))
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
                        Self::icon_btn("nav-prev", "icons/chevron-left.svg", p, false)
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
                        Self::icon_btn("nav-next", "icons/chevron-right.svg", p, false)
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
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(right_info),
            )
    }
}

impl Render for RocaVisorGpui {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_theme(self.theme);

        div()
            .id("root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                match ev.keystroke.key.as_str() {
                    "right" | "space" | "pagedown" => this.nav(1, cx),
                    "left" | "pageup" => this.nav(-1, cx),
                    "home" => {
                        if !this.files.is_empty() {
                            this.current = 0;
                            cx.notify();
                        }
                    }
                    "end" => {
                        if !this.files.is_empty() {
                            this.current = this.files.len() - 1;
                            cx.notify();
                        }
                    }
                    "escape" => {
                        this.settings_open = false;
                        cx.notify();
                    }
                    "o" => this.open_file(cx),
                    "t" => {
                        this.show_strip = !this.show_strip;
                        cx.notify();
                    }
                    "g" => {
                        this.grid_mode = !this.grid_mode;
                        cx.notify();
                    }
                    "i" => {
                        this.show_info = !this.show_info;
                        cx.notify();
                    }
                    "m" => {
                        this.theme = match this.theme {
                            ThemeKind::WarmEditorial => ThemeKind::CyberNeon,
                            ThemeKind::CyberNeon => ThemeKind::WarmEditorial,
                        };
                        cx.notify();
                    }
                    "s" => {
                        this.settings_open = !this.settings_open;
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
            .child(self.render_titlebar(p, window, cx))
            .child(if self.files.is_empty() {
                self.render_empty(p, cx).into_any_element()
            } else if self.grid_mode {
                self.render_gallery(p, cx).into_any_element()
            } else {
                self.render_stage(p).into_any_element()
            })
            .when(self.show_strip && !self.files.is_empty() && !self.grid_mode, |d| {
                d.child(self.render_strip(p, cx))
            })
            .child(self.render_bottombar(p, cx))
            .when(self.show_info && !self.files.is_empty() && !self.grid_mode, |d| {
                d.child(self.render_info_card(p, cx))
            })
            .when(self.settings_open, |d| {
                d.child(self.render_settings_popover(p, cx))
            })
    }
}

fn main() {
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    Application::with_platform(gpui_platform::current_platform(false))
        .with_assets(EmbeddedAssets)
        .run(move |cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1240.0), px(800.0)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("RocaVisor".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(640.0), px(420.0))),
                ..Default::default()
            };
            let initial_clone = initial.clone();
            cx.open_window(options, move |_window, cx| {
                cx.new(|cx| RocaVisorGpui::new(cx, initial_clone))
            })
            .detach();
            cx.activate(true);
        });
}
