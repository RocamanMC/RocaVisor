use gpui::prelude::FluentBuilder;
use gpui::*;

use crate::config::UiTheme;

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_editorial: bool,
    pub bg: u32,
    pub stage_bg: u32,
    pub bar: u32,
    pub panel: u32,
    pub border: u32,
    pub btn_bg: u32,
    pub btn_hover: u32,
    pub accent: u32,
    pub accent_fg: u32,
    pub text: u32,
    pub muted: u32,
    pub danger: u32,
}

impl Palette {
    pub fn for_theme(t: UiTheme) -> Self {
        match t {
            UiTheme::WarmEditorial => Self {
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
                danger: 0xef4444,
            },
            UiTheme::CyberNeon => Self {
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
                danger: 0xf87171,
            },
        }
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
    let bg = if active { p.accent } else { p.btn_bg };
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
        .child(svg_icon(icon, 15.0, fg))
        .child(label.into())
}

pub fn icon_btn(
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
        .w(px(32.0))
        .h(px(32.0))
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
        .child(svg_icon(icon, 15.0, fg))
}

pub fn pill_choice(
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
        .h(px(28.0))
        .px_2p5()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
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

pub fn toggle_row(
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
                .bg(rgb(track_bg))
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
