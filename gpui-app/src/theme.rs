use gpui::prelude::FluentBuilder;
use gpui::*;

use crate::config::UiTheme;

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_editorial: bool,
    pub app_icon: &'static str,
    pub bg: u32,
    pub stage_bg: u32,
    pub bar: u32,
    pub panel: u32,
    pub border: u32,
    pub btn_bg: u32,
    pub btn_hover: u32,
    pub accent: u32,
    pub accent_end: Option<u32>,
    pub accent_fg: u32,
    pub text: u32,
    pub muted: u32,
    pub danger: u32,
}

impl Palette {
    pub fn for_theme(t: UiTheme) -> Self {
        match t {
            UiTheme::EmeraldRock => Self {
                is_editorial: false,
                app_icon: "app-icon.png",
                bg: 0x141311,
                stage_bg: 0x1b1917,
                bar: 0x141311,
                panel: 0x1b1917,
                border: 0x332f2b,
                btn_bg: 0x24211e,
                btn_hover: 0x2e2a26,
                accent: 0x1ef09a,
                accent_end: Some(0x9ae622),
                accent_fg: 0x0d1510,
                text: 0xf2f0ec,
                muted: 0xa19b93,
                danger: 0xf87171,
            },
            UiTheme::WarmEditorial => Self {
                is_editorial: true,
                app_icon: "app-icon-warm.png",
                bg: 0x15110e,
                stage_bg: 0x1a1511,
                bar: 0x110e0b,
                panel: 0x1d1713,
                border: 0x382e26,
                btn_bg: 0x261f1a,
                btn_hover: 0x332a23,
                accent: 0xd97706,
                accent_end: None,
                accent_fg: 0x14110f,
                text: 0xf5f0e8,
                muted: 0xb8ada2,
                danger: 0xef4444,
            },
            UiTheme::CyberNeon => Self {
                is_editorial: false,
                app_icon: "app-icon-neon.png",
                bg: 0x0b152a,
                stage_bg: 0x0f1d38,
                bar: 0x091124,
                panel: 0x11203d,
                border: 0x284775,
                btn_bg: 0x16294d,
                btn_hover: 0x203969,
                accent: 0x22d3ee,
                accent_end: None,
                accent_fg: 0x04131d,
                text: 0xeaf8ff,
                muted: 0x8cc8e8,
                danger: 0xf87171,
            },
            UiTheme::CrimsonVelvet => Self {
                is_editorial: false,
                app_icon: "app-icon-crimson.png",
                bg: 0x141012,
                stage_bg: 0x1a1316,
                bar: 0x110d0f,
                panel: 0x20171b,
                border: 0x3b2730,
                btn_bg: 0x281c22,
                btn_hover: 0x35242c,
                accent: 0xf43f5e,
                accent_end: Some(0xfb7185),
                accent_fg: 0x19070c,
                text: 0xf7eef2,
                muted: 0xb59aa5,
                danger: 0xfca5a5,
            },
            UiTheme::RoyalAmethyst => Self {
                is_editorial: false,
                app_icon: "app-icon-amethyst.png",
                bg: 0x12101a,
                stage_bg: 0x171423,
                bar: 0x0f0d16,
                panel: 0x1d192b,
                border: 0x352d4f,
                btn_bg: 0x252038,
                btn_hover: 0x312a4a,
                accent: 0x8b5cf6,
                accent_end: Some(0xd946ef),
                accent_fg: 0x120924,
                text: 0xf2effa,
                muted: 0xa69cc4,
                danger: 0xf87171,
            },
            UiTheme::SolarGold => Self {
                is_editorial: false,
                app_icon: "app-icon-gold.png",
                bg: 0x12110e,
                stage_bg: 0x181611,
                bar: 0x0f0e0b,
                panel: 0x1f1c15,
                border: 0x3b3423,
                btn_bg: 0x282319,
                btn_hover: 0x362f21,
                accent: 0xf59e0b,
                accent_end: Some(0xfde047),
                accent_fg: 0x171204,
                text: 0xf7f4eb,
                muted: 0xb5ab92,
                danger: 0xf87171,
            },
        }
    }
}

fn accent_fill(p: Palette) -> Background {
    if let Some(end) = p.accent_end {
        linear_gradient(
            135.0,
            linear_color_stop(rgb(p.accent), 0.0),
            linear_color_stop(rgb(end), 1.0),
        )
    } else {
        rgb(p.accent).into()
    }
}

pub fn svg_icon(path: &'static str, size_px: f32, color: u32) -> impl IntoElement {
    svg()
        .path(path)
        .w(px(size_px))
        .h(px(size_px))
        .text_color(rgb(color))
}

pub fn icon_label_btn(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: impl Into<SharedString>,
    p: Palette,
    active: bool,
) -> Stateful<Div> {
    let bg: Background = if active {
        accent_fill(p)
    } else {
        rgb(p.btn_bg).into()
    };
    let fg = if active { p.accent_fg } else { p.text };
    let border = if active { p.accent } else { p.border };
    let radius = if p.is_editorial { px(9.0) } else { px(7.0) };

    div()
        .id(id)
        .h(px(32.0))
        .px_3()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .rounded(radius)
        .border_1()
        .border_color(rgb(border))
        .bg(bg)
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
        .child(svg_icon(icon, 15.0, fg))
        .child(label.into())
}

pub fn icon_btn(
    id: impl Into<ElementId>,
    icon: &'static str,
    p: Palette,
    active: bool,
) -> Stateful<Div> {
    let bg: Background = if active {
        accent_fill(p)
    } else {
        rgb(p.btn_bg).into()
    };
    let fg = if active { p.accent_fg } else { p.text };
    let border = if active { p.accent } else { p.border };
    let radius = if p.is_editorial { px(9.0) } else { px(7.0) };

    div()
        .id(id)
        .w(px(32.0))
        .h(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius)
        .border_1()
        .border_color(rgb(border))
        .bg(bg)
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.opacity(0.92)
            } else {
                s.bg(rgb(p.btn_hover))
            }
        })
        .child(svg_icon(icon, 15.0, fg))
}

pub fn pill_choice(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    p: Palette,
    active: bool,
) -> Stateful<Div> {
    let bg: Background = if active {
        accent_fill(p)
    } else {
        rgb(p.btn_bg).into()
    };
    let fg = if active { p.accent_fg } else { p.text };
    let border = if active { p.accent } else { p.border };

    div()
        .id(id)
        .h(px(28.0))
        .px_2p5()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .border_1()
        .border_color(rgb(border))
        .bg(bg)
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

pub fn theme_card_btn(
    id: impl Into<ElementId>,
    icon_asset: &'static str,
    label: impl Into<SharedString>,
    p: Palette,
    active: bool,
) -> Stateful<Div> {
    let bg: Background = if active {
        accent_fill(p)
    } else {
        rgb(p.btn_bg).into()
    };
    let fg = if active { p.accent_fg } else { p.text };
    let border = if active { p.accent } else { p.border };

    div()
        .id(id)
        .w_0()
        .flex_1()
        .h(px(34.0))
        .px_2()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_1p5()
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(border))
        .bg(bg)
        .text_color(rgb(fg))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s.opacity(0.92)
            } else {
                s.bg(rgb(p.btn_hover))
            }
        })
        .child(img(icon_asset).w(px(16.0)).h(px(16.0)).rounded(px(4.0)))
        .child(label.into())
}

pub fn toggle_row(
    id: impl Into<ElementId>,
    label: &'static str,
    value: bool,
    p: Palette,
) -> Stateful<Div> {
    let track_bg: Background = if value {
        accent_fill(p)
    } else {
        rgb(p.border).into()
    };
    let knob_bg = if value { p.accent_fg } else { p.text };

    div()
        .id(id)
        .w_full()
        .h(px(30.0))
        .px_2()
        .rounded(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(p.btn_hover)))
        .child(div().text_xs().text_color(rgb(p.text)).child(label))
        .child(
            div()
                .w(px(34.0))
                .h(px(19.0))
                .rounded(px(999.0))
                .bg(track_bg)
                .p(px(2.5))
                .flex()
                .flex_row()
                .items_center()
                .when(value, |d| d.justify_end())
                .when(!value, |d| d.justify_start())
                .child(
                    div()
                        .w(px(14.0))
                        .h(px(14.0))
                        .rounded(px(999.0))
                        .bg(rgb(knob_bg))
                        .shadow_sm(),
                ),
        )
}

pub fn menu_row(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: impl Into<SharedString>,
    shortcut: &'static str,
    p: Palette,
    danger: bool,
) -> Stateful<Div> {
    let text_col = if danger { p.danger } else { p.text };
    div()
        .id(id)
        .w_full()
        .h(px(32.0))
        .px_2p5()
        .rounded(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(p.btn_hover)))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2p5()
                .child(svg_icon(icon, 14.0, text_col))
                .child(div().text_sm().text_color(rgb(text_col)).child(label.into())),
        )
        .when(!shortcut.is_empty(), |d| {
            d.child(div().text_xs().text_color(rgb(p.muted)).child(shortcut))
        })
}

#[cfg(windows)]
pub fn apply_window_icon(window: &Window, theme: UiTheme) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{HWND, LPARAM, TRUE, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, SendMessageW, ICONINFO, ICON_BIG, ICON_SMALL, WM_SETICON,
    };

    #[derive(Clone, Copy)]
    struct CachedIcons {
        small: isize,
        big: isize,
    }

    fn build_icon(bytes: &[u8], size: u32) -> isize {
        let Ok(img) = image::load_from_memory(bytes) else {
            return 0;
        };
        let rgba = img
            .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        let mut bgra = rgba.into_raw();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        unsafe {
            let color_bmp = CreateBitmap(
                size as i32,
                size as i32,
                1,
                32,
                Some(bgra.as_ptr().cast()),
            );
            let mask_bytes = vec![0u8; ((size * size) / 8).max(1) as usize];
            let mask_bmp = CreateBitmap(
                size as i32,
                size as i32,
                1,
                1,
                Some(mask_bytes.as_ptr().cast()),
            );
            let info = ICONINFO {
                fIcon: TRUE,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask_bmp,
                hbmColor: color_bmp,
            };
            let hicon = CreateIconIndirect(&info).ok();
            let _ = DeleteObject(color_bmp);
            let _ = DeleteObject(mask_bmp);
            hicon.map(|h| h.0 as isize).unwrap_or(0)
        }
    }

    fn get_icons(theme: UiTheme) -> CachedIcons {
        static EMERALD: OnceLock<CachedIcons> = OnceLock::new();
        static WARM: OnceLock<CachedIcons> = OnceLock::new();
        static NEON: OnceLock<CachedIcons> = OnceLock::new();
        static CRIMSON: OnceLock<CachedIcons> = OnceLock::new();
        static AMETHYST: OnceLock<CachedIcons> = OnceLock::new();
        static GOLD: OnceLock<CachedIcons> = OnceLock::new();

        let (slot, bytes): (&OnceLock<CachedIcons>, &[u8]) = match theme {
            UiTheme::EmeraldRock => (&EMERALD, include_bytes!("../../assets/rocavisor.png")),
            UiTheme::WarmEditorial => (&WARM, include_bytes!("../../assets/rocavisor-warm.png")),
            UiTheme::CyberNeon => (&NEON, include_bytes!("../../assets/rocavisor-neon.png")),
            UiTheme::CrimsonVelvet => (&CRIMSON, include_bytes!("../../assets/rocavisor-crimson.png")),
            UiTheme::RoyalAmethyst => (&AMETHYST, include_bytes!("../../assets/rocavisor-amethyst.png")),
            UiTheme::SolarGold => (&GOLD, include_bytes!("../../assets/rocavisor-gold.png")),
        };
        *slot.get_or_init(|| CachedIcons {
            small: build_icon(bytes, 32),
            big: build_icon(bytes, 64),
        })
    }

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut _);
    let icons = get_icons(theme);
    unsafe {
        if icons.small != 0 {
            let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(icons.small));
        }
        if icons.big != 0 {
            let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(icons.big));
        }
    }
}

#[cfg(not(windows))]
pub fn apply_window_icon(_window: &Window, _theme: UiTheme) {}
