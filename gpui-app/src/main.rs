#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/natural_sort.rs"]
mod natural_sort;
#[path = "../../src/scanner.rs"]
mod scanner;

use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder;
use gpui::*;
use scanner::is_supported_image;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemeKind {
    WarmEditorial,
    CyberNeon,
}

#[derive(Clone, Copy)]
struct Palette {
    is_editorial: bool,
    bg: u32,
    bar: u32,
    panel: u32,
    border: u32,
    btn_bg: u32,
    btn_hover: u32,
    accent: u32,
    accent_fg: u32,
    text: u32,
    muted: u32,
    mat_bg: Option<u32>,
}

impl Palette {
    fn for_theme(t: ThemeKind) -> Self {
        match t {
            ThemeKind::WarmEditorial => Self {
                is_editorial: true,
                bg: 0x1c1917,
                bar: 0x151210,
                panel: 0x211d1a,
                border: 0x332c27,
                btn_bg: 0x24201d,
                btn_hover: 0x302924,
                accent: 0xd97706,
                accent_fg: 0x14110f,
                text: 0xf5f0e8,
                muted: 0xa8a29e,
                mat_bg: Some(0xf5f0e8),
            },
            ThemeKind::CyberNeon => Self {
                is_editorial: false,
                bg: 0x070712,
                bar: 0x0b0f21,
                panel: 0x10162e,
                border: 0x1f3652,
                btn_bg: 0x101f36,
                btn_hover: 0x183052,
                accent: 0x22d3ee,
                accent_fg: 0x04121c,
                text: 0xe6f8ff,
                muted: 0x7dd3fc,
                mat_bg: None,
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

struct RocaVisorGpui {
    focus_handle: FocusHandle,
    theme: ThemeKind,
    folder: Option<PathBuf>,
    files: Vec<PathBuf>,
    current: usize,
    show_strip: bool,
    show_mat: bool,
}

impl RocaVisorGpui {
    fn new(cx: &mut Context<Self>, initial: Option<PathBuf>) -> Self {
        let mut app = Self {
            focus_handle: cx.focus_handle(),
            theme: ThemeKind::WarmEditorial,
            folder: None,
            files: Vec::new(),
            current: 0,
            show_strip: true,
            show_mat: true,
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
            cx.notify();
        }
    }

    fn open_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.load_path(dir);
            cx.notify();
        }
    }

    fn nav(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.files.is_empty() {
            return;
        }
        let len = self.files.len() as isize;
        self.current = (self.current as isize + delta).rem_euclid(len) as usize;
        cx.notify();
    }

    fn pill_btn(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        p: Palette,
        active: bool,
    ) -> Stateful<Div> {
        let bg = if active { p.accent } else { p.btn_bg };
        let fg = if active { p.accent_fg } else { p.text };
        let border = if active { p.accent } else { p.border };
        let radius = if p.is_editorial { px(999.0) } else { px(6.0) };

        div()
            .id(id)
            .px_3()
            .h(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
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

    fn render_titlebar(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_max = window.is_maximized();
        let current_name = self
            .files
            .get(self.current)
            .map(|pb| file_name_str(pb))
            .unwrap_or_else(|| "RocaVisor GPUI".to_string());

        let theme_label = if p.is_editorial { "Warm" } else { "Neon" };

        div()
            .w_full()
            .h(px(46.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(rgb(p.bar))
            .border_b_1()
            .border_color(rgb(p.border))
            .pl_3()
            // Izquierda: logo + acciones principales
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(6.0))
                            .bg(rgb(p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(p.accent_fg))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child("R"),
                    )
                    .child(
                        Self::pill_btn("btn-open", "Abrir", p, false).on_click(
                            cx.listener(|this, _, _, cx| this.open_file(cx)),
                        ),
                    )
                    .child(
                        Self::pill_btn("btn-folder", "Carpeta", p, false).on_click(
                            cx.listener(|this, _, _, cx| this.open_folder(cx)),
                        ),
                    )
                    .child(
                        Self::pill_btn("btn-strip", "Miniaturas", p, self.show_strip).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.show_strip = !this.show_strip;
                                cx.notify();
                            }),
                        ),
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
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .truncate()
                            .child(current_name),
                    ),
            )
            // Derecha: tema + borde + controles nativos de ventana integrados
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h_full()
                    .gap_2()
                    .when(p.is_editorial, |d| {
                        d.child(
                            Self::pill_btn(
                                "btn-mat",
                                if self.show_mat { "Marco" } else { "Sin marco" },
                                p,
                                self.show_mat,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_mat = !this.show_mat;
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        Self::pill_btn("btn-theme", theme_label, p, false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.theme = match this.theme {
                                    ThemeKind::WarmEditorial => ThemeKind::CyberNeon,
                                    ThemeKind::CyberNeon => ThemeKind::WarmEditorial,
                                };
                                cx.notify();
                            },
                        )),
                    )
                    .child(div().w(px(1.0)).h(px(20.0)).mx_1().bg(rgb(p.border)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .h_full()
                            .child(
                                div()
                                    .id("win-min")
                                    .w(px(42.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(p.muted))
                                    .text_sm()
                                    .cursor_pointer()
                                    .window_control_area(WindowControlArea::Min)
                                    .hover(|s| s.bg(rgb(p.btn_hover)).text_color(rgb(p.text)))
                                    .child("—"),
                            )
                            .child(
                                div()
                                    .id("win-max")
                                    .w(px(42.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(p.muted))
                                    .text_sm()
                                    .cursor_pointer()
                                    .window_control_area(WindowControlArea::Max)
                                    .hover(|s| s.bg(rgb(p.btn_hover)).text_color(rgb(p.text)))
                                    .child(if is_max { "❐" } else { "□" }),
                            )
                            .child(
                                div()
                                    .id("win-close")
                                    .w(px(44.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(p.muted))
                                    .text_sm()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0xe81123)).text_color(rgb(0xffffff)))
                                    .on_click(cx.listener(|_, _, window, _| {
                                        window.remove_window();
                                    }))
                                    .child("×"),
                            ),
                    ),
            )
    }

    fn render_empty(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(440.0))
                    .p_8()
                    .rounded(px(16.0))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .w(px(52.0))
                            .h(px(52.0))
                            .rounded(px(14.0))
                            .bg(rgb(p.accent))
                            .shadow_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(p.accent_fg))
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child("R"),
                    )
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("RocaVisor GPUI"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(p.muted))
                            .child("Motor gráfico Direct3D 11 nativo en Rust"),
                    )
                    .child(
                        div()
                            .pt_2()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(
                                Self::pill_btn("empty-open", "Abrir foto", p, true).on_click(
                                    cx.listener(|this, _, _, cx| this.open_file(cx)),
                                ),
                            )
                            .child(
                                Self::pill_btn("empty-folder", "Abrir carpeta", p, false).on_click(
                                    cx.listener(|this, _, _, cx| this.open_folder(cx)),
                                ),
                            ),
                    ),
            )
    }

    fn render_stage(&self, p: Palette) -> impl IntoElement {
        let current_path = self.files.get(self.current).cloned();
        let mat_color = if self.show_mat { p.mat_bg } else { None };

        div()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .p_6()
            .flex()
            .items_center()
            .justify_center()
            .when_some(current_path, |d, path| {
                let frame = if let Some(mat) = mat_color {
                    div()
                        .max_w_full()
                        .max_h_full()
                        .p(px(10.0))
                        .rounded(px(4.0))
                        .bg(rgb(mat))
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(path)
                                .max_w_full()
                                .max_h_full()
                                .object_fit(ObjectFit::Contain),
                        )
                } else {
                    div()
                        .max_w_full()
                        .max_h_full()
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(rgb(p.border))
                        .overflow_hidden()
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(path)
                                .max_w_full()
                                .max_h_full()
                                .object_fit(ObjectFit::Contain),
                        )
                };
                d.child(frame)
            })
    }

    fn render_strip(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let start = self.current.saturating_sub(12);
        let end = (self.current + 13).min(self.files.len());
        let slice: Vec<(usize, PathBuf)> = (start..end)
            .map(|i| (i, self.files[i].clone()))
            .collect();

        div()
            .w_full()
            .h(px(82.0))
            .bg(rgb(p.bar))
            .border_t_1()
            .border_color(rgb(p.border))
            .px_4()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap_2()
            .overflow_hidden()
            .children(slice.into_iter().map(|(idx, path)| {
                let is_active = idx == self.current;
                let border = if is_active { p.accent } else { p.border };
                div()
                    .id(("thumb", idx))
                    .w(px(64.0))
                    .h(px(58.0))
                    .rounded(px(8.0))
                    .border_2()
                    .border_color(rgb(border))
                    .overflow_hidden()
                    .bg(rgb(p.panel))
                    .cursor_pointer()
                    .when(is_active, |d| d.shadow_md())
                    .hover(|s| s.opacity(0.92))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.current = idx;
                        cx.notify();
                    }))
                    .child(
                        img(path)
                            .w_full()
                            .h_full()
                            .object_fit(ObjectFit::Cover),
                    )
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
        let bar_w = 200.0_f32;
        let fill_w = (bar_w * progress).clamp(0.0, bar_w);

        div()
            .w_full()
            .h(px(44.0))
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
                    .gap_2()
                    .child(
                        Self::pill_btn("nav-prev", "‹", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.nav(-1, cx))),
                    )
                    .child(
                        div()
                            .w(px(82.0))
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .flex()
                            .justify_center()
                            .child(count_label),
                    )
                    .child(
                        Self::pill_btn("nav-next", "›", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.nav(1, cx))),
                    )
                    .when(total > 1, |d| {
                        d.child(
                            div()
                                .ml_2()
                                .w(px(bar_w))
                                .h(px(4.0))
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
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child("← → Navegar  ·  O Abrir  ·  T Miniaturas  ·  GPUI D3D11"),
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
                    "o" => this.open_file(cx),
                    "t" => {
                        this.show_strip = !this.show_strip;
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.bg))
            .text_color(rgb(p.text))
            .child(self.render_titlebar(p, window, cx))
            .child(if self.files.is_empty() {
                self.render_empty(p, cx).into_any_element()
            } else {
                self.render_stage(p).into_any_element()
            })
            .when(self.show_strip && !self.files.is_empty(), |d| {
                d.child(self.render_strip(p, cx))
            })
            .child(self.render_bottombar(p, cx))
    }
}

fn main() {
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    Application::with_platform(gpui_platform::current_platform(false)).run(move |cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1240.0), px(800.0)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("RocaVisor GPUI".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_min_size: Some(size(px(560.0), px(380.0))),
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
