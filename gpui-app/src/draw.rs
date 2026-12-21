use image::{imageops, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawTool {
    Freehand,
    Line,
    Arrow,
    Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropAspect {
    Free,
    R1x1,
    R16x9,
    R4x3,
    R9x16,
}

impl CropAspect {
    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Libre",
            Self::R1x1 => "1:1",
            Self::R16x9 => "16:9",
            Self::R4x3 => "4:3",
            Self::R9x16 => "9:16",
        }
    }

    pub fn ratio(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::R1x1 => Some(1.0),
            Self::R16x9 => Some(16.0 / 9.0),
            Self::R4x3 => Some(4.0 / 3.0),
            Self::R9x16 => Some(9.0 / 16.0),
        }
    }
}

/// Trazo almacenado en coordenadas normalizadas [0..1] relativas a la imagen mostrada.
/// Nunca se desalinea al redimensionar la ventana o cambiar de DPI.
#[derive(Clone, Debug)]
pub struct DrawStroke {
    pub kind: DrawTool,
    pub color: u32, // 0xRRGGBB
    pub thickness: f32,
    pub points: Vec<(f32, f32)>,
}

/// Calcula el rectángulo (x, y, w, h) exacto donde se dibuja una imagen con `ObjectFit::Contain`
/// dentro de un contenedor de tamaño `(cw, ch)`.
pub fn contain_rect(cw: f32, ch: f32, iw: f32, ih: f32) -> (f32, f32, f32, f32) {
    if cw <= 0.0 || ch <= 0.0 || iw <= 0.0 || ih <= 0.0 {
        return (0.0, 0.0, cw.max(1.0), ch.max(1.0));
    }
    let scale = (cw / iw).min(ch / ih);
    let rw = iw * scale;
    let rh = ih * scale;
    let rx = (cw - rw) * 0.5;
    let ry = (ch - rh) * 0.5;
    (rx, ry, rw, rh)
}

/// Ajusta un rectángulo normalizado `(x0, y0, x1, y1)` respetando una proporción fija opcional.
pub fn normalize_crop(
    start: (f32, f32),
    end: (f32, f32),
    aspect: CropAspect,
    img_w: f32,
    img_h: f32,
) -> (f32, f32, f32, f32) {
    let sx = start.0.clamp(0.0, 1.0);
    let sy = start.1.clamp(0.0, 1.0);
    let mut ex = end.0.clamp(0.0, 1.0);
    let mut ey = end.1.clamp(0.0, 1.0);

    if let Some(target_ratio) = aspect.ratio() {
        let dx = (ex - sx) * img_w;
        let dy = (ey - sy) * img_h;
        let sign_x = if dx >= 0.0 { 1.0 } else { -1.0 };
        let sign_y = if dy >= 0.0 { 1.0 } else { -1.0 };
        let adx = dx.abs();
        let ady = dy.abs();
        let (nw, nh) = if adx / target_ratio >= ady {
            (adx, adx / target_ratio)
        } else {
            (ady * target_ratio, ady)
        };
        ex = (sx + sign_x * (nw / img_w.max(1.0))).clamp(0.0, 1.0);
        ey = (sy + sign_y * (nh / img_h.max(1.0))).clamp(0.0, 1.0);
    }

    (sx.min(ex), sy.min(ey), sx.max(ex), sy.max(ey))
}

pub fn crop_rgba(img: &RgbaImage, rect: (f32, f32, f32, f32)) -> RgbaImage {
    let (u0, v0, u1, v1) = rect;
    let w = img.width();
    let h = img.height();
    let x = ((u0.clamp(0.0, 1.0) * w as f32).floor() as u32).min(w.saturating_sub(1));
    let y = ((v0.clamp(0.0, 1.0) * h as f32).floor() as u32).min(h.saturating_sub(1));
    let cw = (((u1 - u0).max(0.01) * w as f32).round() as u32)
        .max(1)
        .min(w.saturating_sub(x));
    let ch = (((v1 - v0).max(0.01) * h as f32).round() as u32)
        .max(1)
        .min(h.saturating_sub(y));
    imageops::crop_imm(img, x, y, cw, ch).to_image()
}

pub fn rasterize_strokes_onto_rgba(img: &mut RgbaImage, strokes: &[DrawStroke]) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let stamp = |img: &mut RgbaImage, cx: i32, cy: i32, radius: i32, rgb: u32| {
        let cr = ((rgb >> 16) & 0xff) as u8;
        let cg = ((rgb >> 8) & 0xff) as u8;
        let cb = (rgb & 0xff) as u8;
        let r2 = radius * radius;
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
                    px[0] = cr;
                    px[1] = cg;
                    px[2] = cb;
                    px[3] = 255;
                }
            }
        }
    };
    let draw_seg = |img: &mut RgbaImage, a: (f32, f32), b: (f32, f32), radius: i32, rgb: u32| {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let dist = (dx * dx + dy * dy).sqrt();
        let steps = dist.ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = (a.0 + dx * t).round() as i32;
            let y = (a.1 + dy * t).round() as i32;
            stamp(img, x, y, radius, rgb);
        }
    };

    for st in strokes {
        let scale = (w.max(h) as f32 / 900.0).max(1.0);
        let radius = ((st.thickness * 0.5) * scale).round().max(1.0) as i32;
        let to_px = |p: (f32, f32)| (p.0 * (w as f32), p.1 * (h as f32));
        match st.kind {
            DrawTool::Freehand => {
                if st.points.len() == 1 {
                    let p = to_px(st.points[0]);
                    stamp(img, p.0.round() as i32, p.1.round() as i32, radius, st.color);
                } else {
                    for pair in st.points.windows(2) {
                        draw_seg(img, to_px(pair[0]), to_px(pair[1]), radius, st.color);
                    }
                }
            }
            DrawTool::Line => {
                if st.points.len() >= 2 {
                    draw_seg(img, to_px(st.points[0]), to_px(*st.points.last().unwrap()), radius, st.color);
                }
            }
            DrawTool::Arrow => {
                if st.points.len() >= 2 {
                    let a = to_px(st.points[0]);
                    let b = to_px(*st.points.last().unwrap());
                    draw_seg(img, a, b, radius, st.color);
                    let dx = b.0 - a.0;
                    let dy = b.1 - a.1;
                    let len = (dx * dx + dy * dy).sqrt();
                    if len > 2.0 {
                        let ux = dx / len;
                        let uy = dy / len;
                        let nx = -uy;
                        let ny = ux;
                        let hl = ((st.thickness * 3.8 * scale).max(14.0)).min(len * 0.55);
                        let hw = hl * 0.55;
                        let left = (b.0 - ux * hl + nx * hw, b.1 - uy * hl + ny * hw);
                        let right = (b.0 - ux * hl - nx * hw, b.1 - uy * hl - ny * hw);
                        draw_seg(img, b, left, radius, st.color);
                        draw_seg(img, b, right, radius, st.color);
                    }
                }
            }
            DrawTool::Rect => {
                if st.points.len() >= 2 {
                    let a = to_px(st.points[0]);
                    let b = to_px(*st.points.last().unwrap());
                    let tl = (a.0.min(b.0), a.1.min(b.1));
                    let tr = (a.0.max(b.0), a.1.min(b.1));
                    let br = (a.0.max(b.0), a.1.max(b.1));
                    let bl = (a.0.min(b.0), a.1.max(b.1));
                    draw_seg(img, tl, tr, radius, st.color);
                    draw_seg(img, tr, br, radius, st.color);
                    draw_seg(img, br, bl, radius, st.color);
                    draw_seg(img, bl, tl, radius, st.color);
                }
            }
        }
    }
}
