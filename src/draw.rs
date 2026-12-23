//! Formas, textos e gráficos desenhados em memória antes de irem para a telinha.

use crate::config::{Aparencia, Cor};
use fontdue::{Font, FontSettings};
use std::collections::VecDeque;
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Stroke, Transform,
};

#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}

#[derive(Clone, Copy)]
pub struct Style {
    pub size: f32,
    pub bold: bool,
    pub color: Cor,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Canvas {
    pub pix: Pixmap,
    regular: Font,
    bold: Font,
}

fn paint(c: Cor, alpha: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(c.0, c.1, c.2, (alpha * 255.0).round() as u8);
    paint
}

/// Mistura duas cores. `amount` 0 dá `a`, 1 dá `b`.
pub fn mix(a: Cor, b: Cor, amount: f32) -> Cor {
    let f = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * amount).round() as u8;
    Cor(f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

fn round_rect(a: Area, radius: f32) -> Option<Path> {
    let r = radius.min(a.w / 2.0).min(a.h / 2.0);
    let k = r * 0.4477; // recuo que faz a curva se aproximar de um quarto de círculo
    let (x0, y0, x1, y1) = (a.x, a.y, a.x + a.w, a.y + a.h);
    let mut p = PathBuilder::new();
    p.move_to(x0 + r, y0);
    p.line_to(x1 - r, y0);
    p.cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + r);
    p.line_to(x1, y1 - r);
    p.cubic_to(x1, y1 - k, x1 - k, y1, x1 - r, y1);
    p.line_to(x0 + r, y1);
    p.cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - r);
    p.line_to(x0, y0 + r);
    p.cubic_to(x0, y0 + k, x0 + k, y0, x0 + r, y0);
    p.close();
    p.finish()
}

fn load_font(path: &str) -> Result<Font, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Não consegui ler a fonte {path}: {e}"))?;
    Font::from_bytes(bytes, FontSettings::default())
        .map_err(|e| format!("A fonte {path} não pôde ser usada: {e}"))
}

/// Carrega um PNG e recorta para preencher a tela inteira sem distorcer.
pub fn load_background(path: &str, w: u32, h: u32) -> Result<Pixmap, String> {
    let error = |e: String| format!("Não consegui usar a imagem {path}: {e}");
    let mut image = Pixmap::load_png(path).map_err(|e| error(e.to_string()))?;
    let resize = |src: &Pixmap, w: u32, h: u32, scale: f32| {
        let mut out = Pixmap::new(w, h)?;
        let quality = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        let (dx, dy) = (
            (w as f32 - src.width() as f32 * scale) / 2.0,
            (h as f32 - src.height() as f32 * scale) / 2.0,
        );
        let transform = Transform::from_scale(scale, scale).post_translate(dx, dy);
        out.draw_pixmap(0, 0, src.as_ref(), &quality, transform, None);
        Some(out)
    };
    // Reduz pela metade várias vezes: de uma vez só, imagens grandes ficariam serrilhadas.
    while image.width() >= w * 2 && image.height() >= h * 2 {
        image = resize(&image, image.width() / 2, image.height() / 2, 0.5)
            .ok_or_else(|| error("tamanho inválido".into()))?;
    }
    let scale = (w as f32 / image.width() as f32).max(h as f32 / image.height() as f32);
    resize(&image, w, h, scale).ok_or_else(|| error("tamanho inválido".into()))
}

/// Ícone do programa: três barras, como as do painel.
pub fn icon_png() -> Vec<u8> {
    let mut pix = Pixmap::new(32, 32).expect("tamanho fixo e válido");
    let bars = [
        (area(0.0, 0.0, 32.0, 32.0), 7.0, Cor(0x19, 0x19, 0x19)),
        (area(6.0, 7.0, 20.0, 4.0), 2.0, Cor(0x33, 0x8C, 0xED)),
        (area(6.0, 14.0, 13.0, 4.0), 2.0, Cor(0x00, 0xA8, 0x88)),
        (area(6.0, 21.0, 17.0, 4.0), 2.0, Cor(0xEF, 0xEF, 0xEF)),
    ];
    for (place, radius, color) in bars {
        if let Some(path) = round_rect(place, radius) {
            let paint = paint(color, 1.0);
            pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    pix.encode_png().unwrap_or_default()
}

impl Canvas {
    pub fn new(w: u32, h: u32, look: &Aparencia) -> Result<Self, String> {
        Ok(Canvas {
            pix: Pixmap::new(w, h).ok_or("tamanho de tela inválido")?,
            regular: load_font(&look.fonte)?,
            bold: load_font(&look.fonte_negrito)?,
        })
    }

    pub fn round_rect(&mut self, a: Area, radius: f32, color: Cor, alpha: f32) {
        if let Some(path) = round_rect(a, radius) {
            let paint = paint(color, alpha);
            self.pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], color: Cor, alpha: f32) {
        let mut p = PathBuilder::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) }
        }
        p.close();
        if let Some(path) = p.finish() {
            let paint = paint(color, alpha);
            self.pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Barra de 0 a 100%. O trilho é um tom apagado da própria cor.
    pub fn meter(&mut self, a: Area, percent: f32, color: Cor, surface: Cor) {
        self.round_rect(a, a.h, mix(surface, color, 0.25), 1.0);
        let filled = a.w * (percent / 100.0).clamp(0.0, 1.0);
        if filled >= 1.0 {
            self.round_rect(Area { w: filled.max(a.h), ..a }, a.h, color, 1.0);
        }
    }

    /// Histórico: o valor mais novo fica na direita e os antigos andam para a esquerda.
    pub fn history(&mut self, a: Area, values: &VecDeque<f32>, slots: usize, max: f32, color: Cor) {
        if values.len() < 2 {
            return;
        }
        let step = a.w / (slots - 1) as f32;
        let first = a.x + a.w - step * (values.len() - 1) as f32;
        let points: Vec<(f32, f32)> = values
            .iter()
            .enumerate()
            .map(|(i, v)| (first + step * i as f32, a.y + a.h * (1.0 - (v / max).clamp(0.0, 1.0))))
            .collect();

        let mut fill = points.clone();
        fill.push((a.x + a.w, a.y + a.h));
        fill.push((first, a.y + a.h));
        self.polygon(&fill, color, 0.2);

        let mut line = PathBuilder::new();
        line.move_to(points[0].0, points[0].1);
        points[1..].iter().for_each(|p| line.line_to(p.0, p.1));
        if let Some(path) = line.finish() {
            let stroke = Stroke {
                width: 1.5,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            self.pix.stroke_path(&path, &paint(color, 1.0), &stroke, Transform::identity(), None);
        }
    }

    /// Triângulo com exclamação, para o aviso não depender só da cor.
    pub fn warning(&mut self, x: f32, baseline: f32, size: f32, color: Cor) {
        let top = baseline - size * 0.9;
        self.polygon(&[(x + size / 2.0, top), (x + size, baseline), (x, baseline)], color, 1.0);
        let style = Style { size: size * 0.75, bold: true, color: Cor(255, 255, 255) };
        self.text(x + size / 2.0, baseline - size * 0.1, style, Align::Center, "!");
    }

    pub fn text_width(&self, style: Style, text: &str) -> f32 {
        let font = if style.bold { &self.bold } else { &self.regular };
        text.chars().map(|c| font.metrics(c, style.size).advance_width).sum()
    }

    /// Diminui a letra até o texto caber em `max_width`.
    pub fn fit(&self, mut style: Style, text: &str, max_width: f32) -> Style {
        while style.size > 9.0 && self.text_width(style, text) > max_width {
            style.size -= 0.5;
        }
        style
    }

    /// Escreve com a linha de base em `baseline` e devolve a largura usada.
    pub fn text(&mut self, x: f32, baseline: f32, style: Style, align: Align, text: &str) -> f32 {
        let width = self.text_width(style, text);
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        let font = if style.bold { &self.bold } else { &self.regular };
        let (w, h) = (self.pix.width() as i32, self.pix.height() as i32);
        let pixels = self.pix.data_mut();
        for c in text.chars() {
            let (m, coverage) = font.rasterize(c, style.size);
            let left = pen.round() as i32 + m.xmin;
            let top = baseline.round() as i32 - m.ymin - m.height as i32;
            for (i, &a) in coverage.iter().enumerate() {
                let (px, py) = (left + (i % m.width) as i32, top + (i / m.width) as i32);
                if a == 0 || px < 0 || py < 0 || px >= w || py >= h {
                    continue;
                }
                let at = ((py * w + px) * 4) as usize;
                let (r, g, b) = (style.color.0, style.color.1, style.color.2);
                for (channel, new) in pixels[at..at + 3].iter_mut().zip([r, g, b]) {
                    let (old, new, a) = (i32::from(*channel), i32::from(new), i32::from(a));
                    *channel = (old + (new - old) * a / 255) as u8;
                }
            }
            pen += m.advance_width;
        }
        width
    }

    /// Converte para o formato da telinha: 5 bits de vermelho, 6 de verde e 5 de azul.
    pub fn rgb565(&self) -> Vec<u16> {
        self.pix
            .data()
            .chunks_exact(4)
            .map(|p| u16::from(p[0] >> 3) << 11 | u16::from(p[1] >> 2) << 5 | u16::from(p[2] >> 3))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn canvas(w: u32, h: u32) -> Canvas {
        Canvas::new(w, h, &Config::parse("").unwrap().aparencia).unwrap()
    }

    #[test]
    fn cores_puras_em_rgb565() {
        let mut c = canvas(3, 1);
        for (i, cor) in [Cor(255, 0, 0), Cor(0, 255, 0), Cor(0, 0, 255)].into_iter().enumerate() {
            let x = i as f32;
            c.polygon(&[(x, 0.0), (x + 1.0, 0.0), (x + 1.0, 1.0), (x, 1.0)], cor, 1.0);
        }
        assert_eq!(c.rgb565(), [0xF800, 0x07E0, 0x001F]);
    }

    #[test]
    fn texto_longo_encolhe_e_nao_estoura_a_borda() {
        let mut c = canvas(60, 20);
        let style = Style { size: 16.0, bold: false, color: Cor(255, 255, 255) };
        let text = "Ryzen 7 5700X";
        let small = c.fit(style, text, 60.0);
        assert!(small.size < style.size && c.text_width(small, text) <= 60.0);
        // Escrever para fora da tela não pode derrubar o programa.
        c.text(-10.0, 25.0, style, Align::Left, text);
    }
}
