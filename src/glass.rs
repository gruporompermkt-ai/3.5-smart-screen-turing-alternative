//! Vidro no estilo "Liquid Glass": desfoca o fundo, entorta a imagem perto das bordas e reflete a
//! luz do sol ou da lua no contorno.

use crate::draw::Area;
use crate::img::{mix, saturate, scale, screen, smoothstep, Img, Rgb, WHITE};
use crate::sky::brightness;

pub struct Glass<'a> {
    pub sharp: &'a Img,
    pub soft: &'a Img,
    /// Direção de onde vem a luz, com tamanho 1.
    pub light: (f32, f32),
}

struct Look {
    /// Largura da borda curva, em pontos.
    bevel: f32,
    /// Quanto a borda desloca a imagem de trás, em pontos.
    bend: f32,
    tint: Rgb,
    tint_amount: f32,
    shine: f32,
}

/// Distância até o contorno (positiva do lado de dentro) e a direção que aponta para fora.
fn edge(a: Area, radius: f32, x: f32, y: f32) -> (f32, (f32, f32)) {
    let (dx, dy) = (x - a.x - a.w / 2.0, y - a.y - a.h / 2.0);
    let (qx, qy) = (dx.abs() - a.w / 2.0 + radius, dy.abs() - a.h / 2.0 + radius);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    let depth = radius - outside - qx.max(qy).min(0.0);
    let normal = if qx > 0.0 && qy > 0.0 {
        (qx / outside * dx.signum(), qy / outside * dy.signum())
    } else if qx > qy {
        (dx.signum(), 0.0)
    } else {
        (0.0, dy.signum())
    };
    (depth, normal)
}

impl Glass<'_> {
    fn shade(&self, x: f32, y: f32, depth: f32, (nx, ny): (f32, f32), look: &Look) -> Rgb {
        let border = 1.0 - (depth / look.bevel).clamp(0.0, 1.0);
        let curve = border * border;
        let (sx, sy) = (x - nx * curve * look.bend, y - ny * curve * look.bend);
        let mut c = mix(self.soft.at(sx, sy), self.sharp.at(sx, sy), curve * 0.75);
        c = mix(saturate(c, 1.3), look.tint, look.tint_amount);
        let facing = nx * self.light.0 + ny * self.light.1;
        c = screen(c, WHITE, curve * (0.10 + 0.16 * facing.max(0.0)) * look.shine);
        // O contorno brilha mais do lado da luz e um pouco no lado oposto, como em vidro grosso.
        let side = if facing > 0.0 { 0.72 } else { 0.42 };
        let rim = smoothstep(2.1, 0.7, depth) * (0.15 + side * facing.abs().powf(1.7));
        screen(c, WHITE, rim * look.shine)
    }

    /// Cartão de vidro com cantos redondos. Quanto mais claro o fundo, mais escuro o vidro, para o
    /// texto branco continuar legível.
    pub fn card(&self, out: &mut Img, a: Area, radius: f32) {
        const SHADOW: f32 = 18.0;
        let radius = radius.min(a.w / 2.0).min(a.h / 2.0);
        let behind = brightness(self.soft, a.x as usize, a.y as usize, a.w as usize, a.h as usize);
        let look = Look {
            bevel: 15.0,
            bend: 26.0,
            tint: [9.0, 14.0, 26.0],
            tint_amount: (1.0 - 74.0 / behind.max(1.0)).clamp(0.20, 0.62),
            shine: 1.0,
        };
        let (x0, x1) = ((a.x - SHADOW).max(0.0) as usize, (a.x + a.w + SHADOW) as usize);
        let (y0, y1) = ((a.y - SHADOW).max(0.0) as usize, (a.y + a.h + SHADOW) as usize);
        for y in y0..y1.min(out.h) {
            for x in x0..x1.min(out.w) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let (depth, normal) = edge(a, radius, px, py);
                let c = &mut out.px[y * self.sharp.w + x];
                if depth < 0.5 {
                    let below = edge(a, radius, px, py - 4.0).0;
                    *c = scale(*c, 1.0 - 0.30 * (below.min(0.0) / 7.0).exp());
                }
                if depth > -0.5 {
                    let glass = self.shade(px, py, depth, normal, &look);
                    *c = mix(*c, glass, (depth + 0.5).min(1.0));
                }
            }
        }
    }

    /// Cartão escuro e liso, para quem prefere mais contraste.
    pub fn dark(&self, out: &mut Img, a: Area, radius: f32) {
        for y in (a.y.max(0.0) as usize)..(a.bottom() as usize).min(out.h) {
            for x in (a.x.max(0.0) as usize)..(a.right() as usize).min(out.w) {
                let depth = edge(a, radius, x as f32 + 0.5, y as f32 + 0.5).0;
                let i = y * self.sharp.w + x;
                let dark = mix(self.soft.px[i], [10.0, 12.0, 18.0], 0.74);
                out.px[i] = mix(out.px[i], dark, (depth + 0.5).clamp(0.0, 1.0));
            }
        }
    }

    /// Letras de vidro. `mask` tem a cobertura de cada ponto, de 0 a 1, a partir de (`left`, `top`).
    pub fn letters(&self, out: &mut Img, mask: &[f32], width: usize, left: i32, top: i32) {
        let height = mask.len() / width.max(1);
        let depth = Img { w: width, h: height, px: inner_distance(mask, width).map(|d| [d; 3]).collect() };
        let smooth = depth.blurred(1);
        // Em fundo escuro as letras precisam de mais branco para continuar claras.
        let behind = brightness(self.soft, left.max(0) as usize, top.max(0) as usize, width, height);
        let tint_amount = (0.84 - behind / 900.0).clamp(0.62, 0.84);
        let look = Look { bevel: 5.0, bend: 12.0, tint: WHITE, tint_amount, shine: 1.0 };
        let at = |x: usize, y: usize| smooth.px[y * width + x][0];
        for y in 0..height {
            for x in 0..width {
                let (px, py) = (left + x as i32, top + y as i32);
                if px < 0 || py < 0 || px as usize >= out.w || py as usize >= out.h {
                    continue;
                }
                let i = py as usize * out.w + px as usize;
                // Sombra suave, para a letra se destacar do céu claro.
                let shade = |dx: usize, dy: usize| match (x.checked_sub(dx), y.checked_sub(dy)) {
                    (Some(x), Some(y)) => mask[y * width + x],
                    _ => 0.0,
                };
                let shadow = (shade(0, 1) + shade(1, 2) + shade(0, 3) + shade(2, 2)) / 4.0;
                out.px[i] = scale(out.px[i], 1.0 - 0.34 * shadow);
                let cover = mask[y * width + x];
                if cover <= 0.0 {
                    continue;
                }
                let gx = at(x.saturating_sub(1), y) - at((x + 1).min(width - 1), y);
                let gy = at(x, y.saturating_sub(1)) - at(x, (y + 1).min(height - 1));
                let size = gx.hypot(gy).max(0.001);
                let normal = if size > 0.05 { (gx / size, gy / size) } else { (0.0, 0.0) };
                let glass = self.shade(px as f32, py as f32, depth.px[y * width + x][0], normal, &look);
                out.px[i] = mix(out.px[i], glass, cover);
            }
        }
    }
}

/// Distância aproximada de cada ponto coberto até o contorno, em duas passadas.
fn inner_distance(mask: &[f32], w: usize) -> impl Iterator<Item = f32> {
    let h = mask.len() / w.max(1);
    let mut d: Vec<f32> = mask.iter().map(|&m| if m >= 0.99 { 1e6 } else { m }).collect();
    let near = |d: &[f32], x: isize, y: isize, step: f32| {
        let inside = x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h;
        if inside { d[y as usize * w + x as usize] + step } else { step }
    };
    let diagonal = std::f32::consts::SQRT_2;
    for forward in [true, false] {
        let s = if forward { -1 } else { 1 };
        for i in 0..mask.len() {
            let i = if forward { i } else { mask.len() - 1 - i };
            if d[i] < 1.0 {
                continue;
            }
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            d[i] = d[i]
                .min(near(&d, x + s, y, 1.0))
                .min(near(&d, x, y + s, 1.0))
                .min(near(&d, x + s, y + s, diagonal))
                .min(near(&d, x - s, y + s, diagonal));
        }
    }
    d.into_iter()
}
