//! Formas, textos, medidores e ícones desenhados em memória antes de irem para a telinha.

use crate::config::Cor;
use crate::glyphs::{self, Shape, Shelf};
use crate::img::Img;
use fontdue::{Font, FontSettings};
use std::collections::VecDeque;
use std::rc::Rc;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, SpreadMode, Stroke, Transform,
};

pub const WHITE: Cor = Cor(255, 255, 255);
pub const BLACK: Cor = Cor(0, 0, 0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}

impl Area {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn shrink(&self, by: f32) -> Area {
        area(self.x + by, self.y + by, (self.w - 2.0 * by).max(0.0), (self.h - 2.0 * by).max(0.0))
    }
}

#[derive(Clone, Copy)]
pub struct Style {
    pub size: f32,
    pub bold: bool,
    pub color: Cor,
    pub alpha: f32,
}

/// Texto principal, em negrito.
pub const fn strong(size: f32) -> Style {
    Style { size, bold: true, color: WHITE, alpha: 1.0 }
}

pub const fn ink(size: f32) -> Style {
    Style { size, bold: false, color: WHITE, alpha: 1.0 }
}

/// Texto de apoio: deixa passar um pouco do fundo.
pub const fn soft(size: f32) -> Style {
    Style { size, bold: false, color: WHITE, alpha: 0.76 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Nome, arquivo comum e arquivo em negrito. Todas vêm com o Windows.
pub const FONTS: [(&str, &str, &str); 8] = [
    ("Segoe UI", "segoeui.ttf", "seguisb.ttf"),
    ("Segoe UI fina", "segoeuil.ttf", "segoeuisl.ttf"),
    ("Segoe UI forte", "segoeui.ttf", "segoeuib.ttf"),
    ("Bahnschrift", "bahnschrift.ttf", "bahnschrift.ttf"),
    ("Trebuchet", "trebuc.ttf", "trebucbd.ttf"),
    ("Verdana", "verdana.ttf", "verdanab.ttf"),
    ("Georgia", "georgia.ttf", "georgiab.ttf"),
    ("Consolas", "consola.ttf", "consolab.ttf"),
];

pub struct Fonts {
    regular: Font,
    bold: Font,
    shelf: Shelf,
}

/// Um pedaço de texto: uma letra da fonte escolhida ou um desenho de outra fonte.
enum Unit {
    Letter(char),
    Shape(Shape),
}

pub fn font_file(name: &str) -> std::path::PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::PathBuf::from(windows).join("Fonts").join(name)
}

/// As fontes da lista que existem neste PC.
pub fn font_names() -> Vec<&'static str> {
    let exists = |(_, a, b): &&(&str, &str, &str)| font_file(a).is_file() && font_file(b).is_file();
    FONTS.iter().filter(exists).map(|(name, ..)| *name).collect()
}

impl Fonts {
    pub fn load(name: &str) -> Result<Self, String> {
        let (_, regular, bold) = FONTS
            .iter()
            .find(|(n, ..)| *n == name)
            .ok_or_else(|| format!("Não conheço a fonte \"{name}\"."))?;
        let open = |file: &str| {
            let bytes = std::fs::read(font_file(file))
                .map_err(|e| format!("Não consegui ler a fonte {name}: {e}"))?;
            Font::from_bytes(bytes, FontSettings::default())
                .map_err(|e| format!("A fonte {name} não pôde ser usada: {e}"))
        };
        Ok(Fonts { regular: open(regular)?, bold: open(bold)?, shelf: Shelf::default() })
    }

    fn get(&self, bold: bool) -> &Font {
        if bold { &self.bold } else { &self.regular }
    }

    fn units(&self, bold: bool, text: &str) -> Vec<Unit> {
        let font = self.get(bold);
        let chars: Vec<char> = text.chars().collect();
        let mut units = Vec::with_capacity(chars.len());
        let mut at = 0;
        while let Some(&c) = chars.get(at) {
            // Um "1" ou um "©" seguido de seletor é um emoji, mesmo que a fonte tenha a letra.
            let emoji = matches!(chars.get(at + 1), Some('\u{FE0F}' | '\u{20E3}'));
            let mut used = 1;
            match c {
                _ if glyphs::invisible(c) => {}
                // O Windows não tem bandeiras: ficam as letras do país.
                '\u{1F1E6}'..='\u{1F1FF}' => units.push(Unit::Letter((b'A' + (c as u32 - 0x1F1E6) as u8) as char)),
                _ if font.has_glyph(c) && !emoji => units.push(Unit::Letter(c)),
                _ => match glyphs::find(&chars[at..]) {
                    Some((shape, size)) => {
                        units.push(Unit::Shape(shape));
                        used = size;
                    }
                    None => units.push(Unit::Letter(c)),
                },
            }
            at += used;
        }
        units
    }
}

pub struct Canvas {
    pub pix: Pixmap,
    fonts: Rc<Fonts>,
    /// Sombra atrás dos textos, para os que ficam direto sobre o céu.
    pub shadow: bool,
}

fn paint(c: Cor, alpha: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(c.0, c.1, c.2, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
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

fn polyline(points: impl IntoIterator<Item = (f32, f32)>) -> Option<Path> {
    let mut p = PathBuilder::new();
    for (i, (x, y)) in points.into_iter().enumerate() {
        if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) }
    }
    p.finish()
}

fn fill(pix: &mut Pixmap, path: Option<Path>, paint: &Paint) {
    if let Some(path) = path {
        pix.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke(pix: &mut Pixmap, path: Option<Path>, width: f32, paint: &Paint) {
    let look = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    if let Some(path) = path {
        pix.stroke_path(&path, paint, &look, Transform::identity(), None);
    }
}

/// Ícone do programa: um medidor sobre vidro escuro.
pub fn icon_png(size: u32) -> Vec<u8> {
    let mut pix = Pixmap::new(size, size).expect("tamanho fixo e válido");
    let s = size as f32;
    fill(&mut pix, round_rect(area(0.0, 0.0, s, s), s * 0.24), &paint(Cor(0x16, 0x1C, 0x2E), 1.0));
    let points = |to: f32| {
        (0..=48).map(move |i| {
            let angle = (135.0 + to * i as f32 / 48.0).to_radians();
            (s * (0.5 + 0.3 * angle.cos()), s * (0.52 + 0.3 * angle.sin()))
        })
    };
    stroke(&mut pix, polyline(points(270.0)), s * 0.12, &paint(WHITE, 0.22));
    stroke(&mut pix, polyline(points(180.0)), s * 0.12, &paint(Cor(0x5A, 0xB2, 0xFF), 1.0));
    pix.encode_png().unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Sun,
    Moon,
    SunCloud,
    MoonCloud,
    Cloud,
    Drizzle,
    Rain,
    Storm,
    Fog,
    Snow,
}

impl Canvas {
    pub fn new(w: u32, h: u32, fonts: Rc<Fonts>) -> Self {
        let pix = Pixmap::new(w, h).expect("a telinha tem tamanho fixo");
        Canvas { pix, fonts, shadow: false }
    }

    pub fn round_rect(&mut self, a: Area, radius: f32, color: Cor, alpha: f32) {
        fill(&mut self.pix, round_rect(a, radius), &paint(color, alpha));
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], color: Cor, alpha: f32) {
        fill(&mut self.pix, polyline(points.iter().copied()), &paint(color, alpha));
    }

    pub fn line(&mut self, points: &[(f32, f32)], width: f32, color: Cor, alpha: f32) {
        stroke(&mut self.pix, polyline(points.iter().copied()), width, &paint(color, alpha));
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, color: Cor, alpha: f32) {
        fill(&mut self.pix, PathBuilder::from_circle(x, y, r), &paint(color, alpha));
    }

    /// Arco em graus, a partir da direita e no sentido do relógio.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, x: f32, y: f32, r: f32, width: f32, from: f32, sweep: f32, color: Cor, alpha: f32) {
        let mut paint = paint(color, alpha);
        self.arc_with(x, y, r, width, from, sweep, &mut paint);
    }

    #[allow(clippy::too_many_arguments)]
    fn arc_with(&mut self, x: f32, y: f32, r: f32, width: f32, from: f32, sweep: f32, paint: &mut Paint) {
        let steps = (sweep.abs() / 4.0).ceil().max(1.0) as usize;
        let points = (0..=steps).map(|i| {
            let angle = (from + sweep * i as f32 / steps as f32).to_radians();
            (x + r * angle.cos(), y + r * angle.sin())
        });
        paint.anti_alias = true;
        stroke(&mut self.pix, polyline(points), width, paint);
    }

    /// Medidor redondo, aberto embaixo.
    pub fn gauge(&mut self, x: f32, y: f32, r: f32, width: f32, share: f32, color: Cor) {
        const FROM: f32 = 135.0;
        const SWEEP: f32 = 270.0;
        self.arc(x, y, r, width, FROM, SWEEP, WHITE, 0.17);
        let share = share.clamp(0.0, 1.0);
        if share > 0.004 {
            let mut paint = gradient((x - r, y + r), (x + r, y - r), color, mix(color, WHITE, 0.45));
            self.arc_with(x, y, r, width, FROM, (SWEEP * share).max(1.0), &mut paint);
        }
    }

    /// Barra de 0 a 1, com o trilho apagado.
    pub fn meter(&mut self, a: Area, share: f32, color: Cor) {
        self.round_rect(a, a.h, WHITE, 0.17);
        let filled = a.w * share.clamp(0.0, 1.0);
        if filled >= 1.0 {
            let filled = Area { w: filled.max(a.h), ..a };
            let paint = gradient((a.x, a.y), (a.right(), a.y), color, mix(color, WHITE, 0.4));
            fill(&mut self.pix, round_rect(filled, a.h), &paint);
        }
    }

    /// Histórico: o valor mais novo fica na direita e os antigos andam para a esquerda.
    pub fn history(&mut self, a: Area, values: &VecDeque<f32>, slots: usize, max: f32, color: Cor) {
        if values.len() < 2 || a.h < 4.0 {
            return;
        }
        let step = a.w / (slots - 1) as f32;
        let first = a.right() - step * (values.len() - 1) as f32;
        let height = |v: f32| a.y + a.h * (1.0 - (v / max.max(0.001)).clamp(0.0, 1.0));
        let points: Vec<(f32, f32)> =
            values.iter().enumerate().map(|(i, v)| (first + step * i as f32, height(*v))).collect();
        let under = points.iter().copied().chain([(a.right(), a.bottom()), (first, a.bottom())]);
        let shade = fade((a.x, a.y), (a.x, a.bottom()), color, 0.46, 0.04);
        fill(&mut self.pix, polyline(under), &shade);
        self.line(&points, 2.0, mix(color, WHITE, 0.25), 1.0);
    }

    /// Foto que preenche a área sem distorcer, com cantos redondos.
    pub fn picture(&mut self, a: Area, radius: f32, image: &Img) {
        let zoom = (image.w as f32 / a.w).min(image.h as f32 / a.h);
        let (cx, cy) = (image.w as f32 / 2.0, image.h as f32 / 2.0);
        let (w, h) = (self.pix.width() as i32, self.pix.height() as i32);
        let radius = radius.min(a.w / 2.0).min(a.h / 2.0);
        let (middle_x, middle_y) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
        let pixels = self.pix.data_mut();
        for y in (a.y as i32).max(0)..(a.bottom().ceil() as i32).min(h) {
            for x in (a.x as i32).max(0)..(a.right().ceil() as i32).min(w) {
                let (dx, dy) = (x as f32 + 0.5 - middle_x, y as f32 + 0.5 - middle_y);
                let (qx, qy) = (dx.abs() - a.w / 2.0 + radius, dy.abs() - a.h / 2.0 + radius);
                let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                let cover = (0.5 - outside).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let c = image.at(cx + dx * zoom - 0.5, cy + dy * zoom - 0.5);
                let at = ((y * w + x) * 4) as usize;
                for (old, new) in pixels[at..at + 3].iter_mut().zip(c) {
                    *old = (f32::from(*old) + (new - f32::from(*old)) * cover + 0.5) as u8;
                }
            }
        }
    }

    /// Triângulo com exclamação, para o aviso não depender só da cor.
    pub fn warning(&mut self, x: f32, baseline: f32, size: f32, color: Cor) {
        let top = baseline - size * 0.9;
        self.polygon(&[(x + size / 2.0, top), (x + size, baseline), (x, baseline)], color, 1.0);
        self.text(x + size / 2.0, baseline - size * 0.1, strong(size * 0.75), Align::Center, "!");
    }

    pub fn text_width(&self, style: Style, text: &str) -> f32 {
        let font = self.fonts.get(style.bold);
        let width = |unit: Unit| match unit {
            Unit::Letter(c) => font.metrics(c, style.size).advance_width,
            Unit::Shape(shape) => shape.advance * style.size,
        };
        self.fonts.units(style.bold, text).into_iter().map(width).sum()
    }

    /// Diminui a letra até o texto caber em `max_width`.
    pub fn fit(&self, mut style: Style, text: &str, max_width: f32) -> Style {
        while style.size > 9.0 && self.text_width(style, text) > max_width {
            style.size -= 0.5;
        }
        style
    }

    /// Corta com reticências o texto que não cabe nem com a letra menor.
    pub fn clip(&self, style: Style, text: &str, max_width: f32) -> String {
        if self.text_width(style, text) <= max_width {
            return text.into();
        }
        let mut kept: Vec<char> = text.chars().collect();
        loop {
            kept.pop();
            let short = format!("{}…", kept.iter().collect::<String>().trim_end());
            if kept.is_empty() || self.text_width(style, &short) <= max_width {
                return short;
            }
        }
    }

    /// Escreve com a linha de base em `baseline` e devolve a largura usada.
    pub fn text(&mut self, x: f32, baseline: f32, style: Style, align: Align, text: &str) -> f32 {
        if self.shadow {
            for (down, alpha) in [(2.0, 0.22), (1.0, 0.34)] {
                let dark = Style { color: BLACK, alpha: alpha * style.alpha, ..style };
                self.glyphs(x + down * 0.5, baseline + down, dark, align, text, false);
            }
        }
        self.glyphs(x, baseline, style, align, text, true)
    }

    /// Sem `colors`, os emojis saem da cor do texto. É o que a sombra precisa.
    fn glyphs(&mut self, x: f32, baseline: f32, style: Style, align: Align, text: &str, colors: bool) -> f32 {
        let width = self.text_width(style, text);
        let (w, h) = (self.pix.width() as i32, self.pix.height() as i32);
        let pixels = self.pix.data_mut();
        let left = x - width * [0.0, 0.5, 1.0][align as usize];
        let color = [style.color.0, style.color.1, style.color.2].map(f32::from);
        rasterize(&self.fonts, style.bold, style.size, left, baseline, text, |px, py, a, own| {
            if px >= 0 && py >= 0 && px < w && py < h {
                let at = ((py * w + px) * 4) as usize;
                let color = own.filter(|_| colors).unwrap_or(color);
                for (old, new) in pixels[at..at + 3].iter_mut().zip(color) {
                    *old = (f32::from(*old) + (new - f32::from(*old)) * a * style.alpha + 0.5) as u8;
                }
            }
        });
        width
    }

    /// O texto como máscara, para virar letras de vidro: cobertura, largura e canto superior.
    pub fn mask(&self, x: f32, baseline: f32, size: f32, align: Align, text: &str) -> (Vec<f32>, usize, i32, i32) {
        let style = strong(size);
        let width = self.text_width(style, text);
        let start = x - width * [0.0, 0.5, 1.0][align as usize];
        let (left, top) = (start.floor() as i32 - 4, (baseline - size) as i32);
        let (w, h) = (width.ceil() as usize + 9, (size * 1.3) as usize + 6);
        let mut mask = vec![0.0f32; w * h];
        rasterize(&self.fonts, true, size, start, baseline, text, |px, py, a, _| {
            let (px, py) = (px - left, py - top);
            if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                let slot = &mut mask[py as usize * w + px as usize];
                *slot = slot.max(a);
            }
        });
        (mask, w, left, top)
    }

    /// Ícone do tempo, desenhado dentro de um quadrado de lado `size`.
    pub fn weather(&mut self, x: f32, y: f32, size: f32, icon: Icon) {
        const YELLOW: Cor = Cor(0xFF, 0xD2, 0x4D);
        const BLUE: Cor = Cor(0x6C, 0xC4, 0xFF);
        let u = size / 24.0;
        let at = |px: f32, py: f32| (x + px * u, y + py * u);
        let has_cloud = !matches!(icon, Icon::Sun | Icon::Moon);
        match icon {
            Icon::Sun | Icon::SunCloud => {
                let (cx, cy, r, ray) = if has_cloud { (8.5, 8.0, 3.6, 6.6) } else { (12.0, 12.0, 5.0, 10.0) };
                for i in 0..8 {
                    let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    let near = r + 2.0;
                    self.line(&[at(cx + c * near, cy + s * near), at(cx + c * ray, cy + s * ray)], 1.9 * u, YELLOW, 1.0);
                }
                let (px, py) = at(cx, cy);
                self.circle(px, py, r * u, YELLOW, 1.0);
            }
            Icon::Moon | Icon::MoonCloud => {
                let (cx, cy, r) = if has_cloud { (9.0, 8.0, 5.6) } else { (12.0, 12.0, 8.4) };
                // Dois arcos: o de fora e o que "morde" o disco.
                let outer = (0..=32).map(|i| (-75.0 + 210.0 * i as f32 / 32.0f32).to_radians());
                let mut points: Vec<_> = outer.map(|a| at(cx - r * a.cos(), cy + r * a.sin())).collect();
                let bite = (0..=24).map(|i| (128.0 - 170.0 * i as f32 / 24.0f32).to_radians());
                points.extend(bite.map(|a| at(cx + r * 0.42 - r * 0.78 * a.cos(), cy - r * 0.18 + r * 0.78 * a.sin())));
                self.polygon(&points, Cor(0xF4, 0xEC, 0xD2), 1.0);
            }
            _ => {}
        }
        if !has_cloud {
            return;
        }
        let up = if matches!(icon, Icon::SunCloud | Icon::MoonCloud | Icon::Cloud) { 2.5 } else { -1.5 };
        let mut cloud = PathBuilder::new();
        for (cx, cy, r) in [(7.6, 13.4, 3.9), (12.4, 10.4, 5.2), (17.2, 13.0, 4.3)] {
            let (px, py) = at(cx, cy + up);
            cloud.push_circle(px, py, r * u);
        }
        if let Some(rect) = tiny_skia::Rect::from_xywh(x + 7.6 * u, y + (11.5 + up) * u, 9.6 * u, 5.8 * u) {
            cloud.push_rect(rect);
        }
        let gray = if matches!(icon, Icon::Storm | Icon::Rain) { Cor(0xD5, 0xDD, 0xE8) } else { WHITE };
        fill(&mut self.pix, cloud.finish(), &paint(gray, 1.0));
        match icon {
            Icon::Drizzle => {
                for px in [9.0, 15.0] {
                    self.line(&[at(px, 19.0), at(px - 0.8, 21.4)], 1.8 * u, BLUE, 1.0);
                }
            }
            Icon::Rain => {
                for (px, py) in [(7.6, 18.6), (12.4, 19.6), (17.2, 18.6)] {
                    self.line(&[at(px, py), at(px - 1.3, py + 3.6)], 1.9 * u, BLUE, 1.0);
                }
            }
            Icon::Storm => {
                let bolt = [(13.4, 13.6), (8.6, 19.4), (11.6, 19.4), (10.2, 24.0), (15.6, 17.8), (12.5, 17.8), (14.8, 13.6)];
                self.polygon(&bolt.map(|(px, py)| at(px, py)), YELLOW, 1.0);
                for px in [6.4, 18.4] {
                    self.line(&[at(px, 18.8), at(px - 1.0, 21.8)], 1.8 * u, BLUE, 1.0);
                }
            }
            Icon::Fog => {
                for (from, to, py) in [(4.6, 19.4, 18.8), (7.0, 17.0, 21.8)] {
                    self.line(&[at(from, py), at(to, py)], 1.8 * u, WHITE, 0.75);
                }
            }
            Icon::Snow => {
                for (px, py) in [(7.4, 19.2), (12.2, 21.2), (17.0, 19.2)] {
                    let (px, py) = at(px, py);
                    self.circle(px, py, 1.3 * u, WHITE, 1.0);
                }
            }
            _ => {}
        }
    }

    /// Microfone ou fone cortado, em um círculo vermelho.
    pub fn muted(&mut self, x: f32, y: f32, r: f32, deaf: bool) {
        self.circle(x, y, r + 1.5, Cor(0x18, 0x1A, 0x24), 1.0);
        self.circle(x, y, r, Cor(0xE0, 0x44, 0x4A), 1.0);
        let u = r / 10.0;
        if deaf {
            self.arc(x, y + u, 4.6 * u, 1.8 * u, 180.0, 180.0, WHITE, 1.0);
            for side in [-4.6, 4.6] {
                self.line(&[(x + side * u, y + 1.4 * u), (x + side * u, y + 4.2 * u)], 2.6 * u, WHITE, 1.0);
            }
        } else {
            self.line(&[(x, y - 4.0 * u), (x, y - 0.4 * u)], 4.4 * u, WHITE, 1.0);
            self.arc(x, y - 0.4 * u, 4.4 * u, 1.4 * u, 0.0, 180.0, WHITE, 1.0);
            self.line(&[(x, y + 4.0 * u), (x, y + 6.0 * u)], 1.4 * u, WHITE, 1.0);
        }
        self.line(&[(x - 5.4 * u, y - 5.6 * u), (x + 5.4 * u, y + 5.6 * u)], 3.4 * u, Cor(0xE0, 0x44, 0x4A), 1.0);
        self.line(&[(x - 5.4 * u, y - 5.6 * u), (x + 5.4 * u, y + 5.6 * u)], 1.5 * u, WHITE, 1.0);
    }
}

fn gradient(from: (f32, f32), to: (f32, f32), a: Cor, b: Cor) -> Paint<'static> {
    shader(from, to, (a, 1.0), (b, 1.0))
}

fn fade(from: (f32, f32), to: (f32, f32), color: Cor, start: f32, end: f32) -> Paint<'static> {
    shader(from, to, (color, start), (color, end))
}

fn shader(from: (f32, f32), to: (f32, f32), a: (Cor, f32), b: (Cor, f32)) -> Paint<'static> {
    let stop = |at, (c, alpha): (Cor, f32)| {
        GradientStop::new(at, Color::from_rgba8(c.0, c.1, c.2, (alpha * 255.0) as u8))
    };
    let mut result = paint(a.0, a.1);
    let (from, to) = (Point::from_xy(from.0, from.1), Point::from_xy(to.0, to.1));
    let stops = vec![stop(0.0, a), stop(1.0, b)];
    if let Some(shader) = LinearGradient::new(from, to, stops, SpreadMode::Pad, Transform::identity()) {
        result.shader = shader;
    }
    result
}

/// Chama `dot` para cada ponto das letras, com a cobertura de 0 a 1 e a cor, se for a de um emoji.
fn rasterize(
    fonts: &Fonts, bold: bool, size: f32, left: f32, baseline: f32, text: &str,
    mut dot: impl FnMut(i32, i32, f32, Option<[f32; 3]>),
) {
    let mut pen = left;
    for unit in fonts.units(bold, text) {
        let (x, y) = (pen.round() as i32, baseline.round() as i32);
        match unit {
            Unit::Letter(c) => {
                let (m, coverage) = fonts.get(bold).rasterize(c, size);
                let (x, y) = (x + m.xmin, y - m.ymin - m.height as i32);
                for (i, &a) in coverage.iter().enumerate().filter(|(_, a)| **a > 0) {
                    dot(x + (i % m.width) as i32, y + (i / m.width) as i32, f32::from(a) / 255.0, None);
                }
                pen += m.advance_width;
            }
            Unit::Shape(shape) => {
                let drawn = fonts.shelf.get(shape, size);
                let (x, y) = (x + drawn.left, y - drawn.top);
                for (i, &[r, g, b, a]) in drawn.dots.iter().enumerate().filter(|(_, dot)| dot[3] > 0) {
                    let color = drawn.colored.then(|| [r, g, b].map(f32::from));
                    dot(x + (i % drawn.width) as i32, y + (i / drawn.width) as i32, f32::from(a) / 255.0, color);
                }
                pen += shape.advance * size;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> Canvas {
        Canvas::new(w, h, Rc::new(Fonts::load("Segoe UI").unwrap()))
    }

    #[test]
    fn texto_longo_encolhe_e_nao_estoura_a_borda() {
        let mut c = canvas(60, 20);
        let text = "Ryzen 7 5700X";
        let small = c.fit(ink(16.0), text, 60.0);
        assert!(small.size < 16.0 && c.text_width(small, text) <= 60.0);
        let cut = c.clip(ink(16.0), text, 60.0);
        assert!(cut.ends_with('…') && c.text_width(ink(16.0), &cut) <= 60.0);
        // Escrever para fora da tela não pode derrubar o programa.
        c.text(-10.0, 25.0, ink(16.0), Align::Left, text);
    }

    #[test]
    fn emoji_no_meio_do_texto_sai_colorido() {
        let mut c = canvas(120, 30);
        let style = ink(18.0);
        let (name, clean) = ("🔥 | Jogos", " | Jogos");
        let emoji = c.text_width(style, name) - c.text_width(style, clean);
        assert!((15.0..32.0).contains(&emoji), "{emoji}");
        c.text(2.0, 21.0, style, Align::Left, name);
        let colorful = c.pix.pixels().iter().filter(|p| p.red().abs_diff(p.blue()) > 60).count();
        assert!(colorful > 60, "{colorful}");
        // Marcas invisíveis não ocupam lugar, e uma bandeira vira as letras do país.
        assert_eq!(c.text_width(style, "a\u{200B}\u{FE0F}\u{202E}b"), c.text_width(style, "ab"));
        assert_eq!(c.text_width(style, "🇧🇷"), c.text_width(style, "BR"));
        assert!(c.text_width(style, "1️⃣") > c.text_width(style, "1"));
        // Na sombra, o emoji é só um vulto.
        c.pix.fill(tiny_skia::Color::WHITE);
        c.glyphs(2.0, 21.0, Style { color: BLACK, ..style }, Align::Left, name, false);
        assert!(c.pix.pixels().iter().all(|p| p.red() == p.blue()));
    }

    #[test]
    fn todas_as_fontes_da_lista_abrem() {
        let names = font_names();
        assert!(names.contains(&"Segoe UI"));
        for name in names {
            Fonts::load(name).unwrap();
        }
        assert!(Fonts::load("Comic Sans").is_err());
    }
}
