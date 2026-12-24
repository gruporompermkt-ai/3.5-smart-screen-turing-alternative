//! Emojis e letras que a fonte escolhida não tem. Nomes do Discord trazem de tudo.
//!
//! O Windows já vem com fontes para isso. Cada uma só é aberta quando aparece uma letra dela, e
//! é mapeada em vez de lida: a de emojis tem 13 MB, e quase nada dela é usado.

use crate::draw::font_file;
use crate::system;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Rect, Transform};
use ttf_parser::gsub::SubstitutionSubtable;
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

/// Na ordem em que são consultadas. A de emojis vem antes porque só ela tem cores.
const FILES: [&str; 13] = [
    EMOJI,
    "seguisym.ttf", // símbolos e letras enfeitadas
    "YuGothM.ttc",  // japonês
    "msyh.ttc",     // chinês
    "malgun.ttf",   // coreano
    "segoeui.ttf",  // cirílico, grego, árabe e hebraico
    "LeelawUI.ttf", // tailandês
    "Nirmala.ttc",  // línguas da Índia
    "seguihis.ttf", // runas
    "gadugi.ttf",
    "javatext.ttf",
    "himalaya.ttf",
    "ebrima.ttf",
];
const EMOJI: &str = "seguiemj.ttf";

fn face(n: usize) -> Option<&'static Face<'static>> {
    static OPEN: [OnceLock<Option<Face<'static>>>; FILES.len()] = [const { OnceLock::new() }; FILES.len()];
    OPEN[n].get_or_init(|| Face::parse(system::map_file(&font_file(FILES[n]))?, 0).ok()).as_ref()
}

/// Um desenho de outra fonte. A largura é a da letra de tamanho 1.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    font: usize,
    glyph: u16,
    pub advance: f32,
}

/// Caracteres que só dão instruções e nunca aparecem: controles, direção do texto e seletores.
pub fn invisible(c: char) -> bool {
    matches!(c,
        '\0'..='\u{1F}' | '\u{7F}'..='\u{9F}' | '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}'
        | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}'
        | '\u{FFF0}'..='\u{FFFB}' | '\u{E0000}'..='\u{E0FFF}')
}

/// Procura o desenho do começo de `text` e diz quantos caracteres ele representa.
pub fn find(text: &[char]) -> Option<(Shape, usize)> {
    let first = *text.first()?;
    (0..FILES.len()).find_map(|font| {
        let face = face(font)?;
        let (glyph, used) = if FILES[font] == EMOJI {
            let (glyph, joined) = join(face, text)?;
            layers(face, glyph)?; // sem cores, a fonte de símbolos desenha melhor
            (glyph, joined.max(cluster(text)))
        } else {
            (face.glyph_index(first)?.0, 1)
        };
        let advance = f32::from(face.glyph_hor_advance(GlyphId(glyph))?) / f32::from(face.units_per_em());
        Some((Shape { font, glyph, advance }, used))
    })
}

fn modifier(c: char) -> bool {
    matches!(c, '\u{FE0E}' | '\u{FE0F}' | '\u{20E3}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}')
}

/// Quantos caracteres formam o emoji do começo: tom de pele, família e profissão são vários.
fn cluster(text: &[char]) -> usize {
    let mut end = 1;
    while let Some(&c) = text.get(end) {
        match c {
            _ if modifier(c) => end += 1,
            '\u{200D}' if end + 1 < text.len() => end += 2,
            _ => break,
        }
    }
    end
}

/// O emoji do começo, com o maior pedaço da sequência que a fonte sabe juntar em um desenho só.
fn join(face: &Face, text: &[char]) -> Option<(u16, usize)> {
    let mut parts: Vec<(GlyphId, usize)> = Vec::new();
    for (i, &c) in text.iter().take(cluster(text)).enumerate() {
        match (c, parts.last_mut()) {
            // Só pede a versão colorida: não faz parte do desenho.
            ('\u{FE0E}' | '\u{FE0F}', Some(last)) => last.1 = i + 1,
            _ => match face.glyph_index(c) {
                Some(glyph) => parts.push((glyph, i + 1)),
                None => break,
            },
        }
    }
    let mut best = *parts.first()?;
    let mut longest = 1;
    let rules = face.tables().gsub.and_then(|gsub| Some((gsub.lookups, gsub.features.find(Tag::from_bytes(b"ccmp"))?)));
    let Some((lookups, feature)) = rules.filter(|_| parts.len() > 1) else { return Some((best.0 .0, best.1)) };
    let tables = feature.lookup_indices.into_iter().filter_map(|n| lookups.get(n)).flat_map(|l| l.subtables.into_iter());
    for table in tables {
        let SubstitutionSubtable::Ligature(table) = table else { continue };
        let set = table.coverage.get(parts[0].0).and_then(|n| table.ligature_sets.get(n));
        for whole in set.into_iter().flatten() {
            let size = usize::from(whole.components.len()) + 1;
            let same = || whole.components.into_iter().zip(&parts[1..]).all(|(a, b)| a == b.0);
            if size > longest && size <= parts.len() && same() {
                (best, longest) = ((whole.glyph, parts[size - 1].1), size);
            }
        }
    }
    Some((best.0 .0, best.1))
}

/// As camadas de um emoji, de baixo para cima: desenho e cor. Sem cor, vale a do texto.
fn layers(face: &Face, glyph: u16) -> Option<Vec<(u16, Option<[u8; 4]>)>> {
    let table = |tag: &[u8; 4]| face.raw_face().table(Tag::from_bytes(tag));
    let (colr, cpal) = (table(b"COLR")?, table(b"CPAL")?);
    let short = |t: &[u8], at: usize| Some(usize::from(u16::from_be_bytes(t.get(at..at + 2)?.try_into().ok()?)));
    let long = |t: &[u8], at: usize| Some(u32::from_be_bytes(t.get(at..at + 4)?.try_into().ok()?) as usize);
    let (count, records, parts) = (short(colr, 2)?, long(colr, 4)?, long(colr, 8)?);
    let (mut low, mut high, wanted) = (0, count, usize::from(glyph));
    while low < high {
        let middle = (low + high) / 2;
        if short(colr, records + middle * 6)? < wanted { low = middle + 1 } else { high = middle }
    }
    let record = records + low * 6;
    if low == count || short(colr, record)? != wanted {
        return None;
    }
    let (first, amount) = (short(colr, record + 2)?, short(colr, record + 4)?);
    let palette = long(cpal, 8)? + short(cpal, 12)? * 4;
    (first..first + amount)
        .map(|n| {
            let part = short(colr, parts + n * 4)? as u16;
            let color = match short(colr, parts + n * 4 + 2)? {
                0xFFFF => None,
                n => match *cpal.get(palette + n * 4..palette + n * 4 + 4)? {
                    [b, g, r, a] => Some([r, g, b, a]),
                    _ => return None,
                },
            };
            Some((part, color))
        })
        .collect()
}

struct Outline(PathBuilder);

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn outline(face: &Face, glyph: u16) -> Option<Path> {
    let mut path = Outline(PathBuilder::new());
    face.outline_glyph(GlyphId(glyph), &mut path)?;
    path.0.finish()
}

/// Um desenho pronto para pintar. `left` e `top` contam a partir do começo da linha de base.
#[derive(Default)]
pub struct Drawn {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    /// Vermelho, verde, azul e cobertura de cada ponto.
    pub dots: Vec<[u8; 4]>,
    /// Sem isto, só a cobertura vale e a cor é a do texto.
    pub colored: bool,
}

fn draw(shape: Shape, size: f32) -> Option<Drawn> {
    let face = face(shape.font)?;
    let colors = layers(face, shape.glyph);
    let colored = colors.is_some();
    let parts: Vec<(Path, [u8; 4])> = colors
        .unwrap_or_else(|| vec![(shape.glyph, None)])
        .into_iter()
        .filter_map(|(glyph, color)| Some((outline(face, glyph)?, color.unwrap_or([255; 4]))))
        .collect();
    let all = parts.iter().map(|(path, _)| path.bounds()).reduce(|a, b| {
        Rect::from_ltrb(a.left().min(b.left()), a.top().min(b.top()), a.right().max(b.right()), a.bottom().max(b.bottom()))
            .unwrap_or(a)
    })?;
    // Na fonte, o y cresce para cima.
    let scale = size / f32::from(face.units_per_em());
    let (left, top) = ((all.left() * scale).floor() as i32 - 1, (all.bottom() * scale).ceil() as i32 + 1);
    let (width, height) = ((all.width() * scale).ceil() as u32 + 3, (all.height() * scale).ceil() as u32 + 3);
    let mut pix = Pixmap::new(width, height)?;
    let place = Transform::from_row(scale, 0.0, 0.0, -scale, -left as f32, top as f32);
    let mut paint = Paint::default();
    for (path, [r, g, b, a]) in &parts {
        paint.set_color_rgba8(*r, *g, *b, *a);
        pix.fill_path(path, &paint, FillRule::Winding, place, None);
    }
    let dots = pix.pixels().iter().map(|p| p.demultiply()).map(|p| [p.red(), p.green(), p.blue(), p.alpha()]).collect();
    Some(Drawn { left, top, width: width as usize, dots, colored })
}

/// Os desenhos já feitos, para não repetir a cada quadro.
#[derive(Default)]
pub struct Shelf(RefCell<HashMap<(usize, u16, u32), Rc<Drawn>>>);

impl Shelf {
    pub fn get(&self, shape: Shape, size: f32) -> Rc<Drawn> {
        let mut known = self.0.borrow_mut();
        if known.len() > 400 {
            known.clear();
        }
        let key = (shape.font, shape.glyph, size.to_bits());
        known.entry(key).or_insert_with(|| Rc::new(draw(shape, size).unwrap_or_default())).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(text: &str) -> Option<(Shape, usize)> {
        find(&text.chars().collect::<Vec<_>>())
    }

    #[test]
    fn emoji_vem_colorido_e_uma_sequencia_vira_um_desenho_so() {
        let (plain, used) = look("👍 ok").unwrap();
        assert_eq!(used, 1);
        assert!(draw(plain, 20.0).unwrap().colored);
        let (tone, used) = look("👍🏽 ok").unwrap();
        assert!(used == 2 && tone.glyph != plain.glyph, "o tom de pele muda o desenho");
        let (man, _) = look("👨").unwrap();
        let (coder, used) = look("👨‍💻!").unwrap();
        assert!(used == 3 && coder.glyph != man.glyph);
        // Coração em chamas: tem um seletor no meio, que não faz parte do desenho.
        let (burning, used) = look("❤️‍🔥").unwrap();
        assert!(used == 4 && burning.glyph != look("❤️").unwrap().0.glyph);
        // O que a fonte não junta aparece pelo primeiro, sem deixar sobras.
        assert_eq!(look("👨‍👩‍👧‍👦x").unwrap().1, 7);
    }

    #[test]
    fn letras_de_outros_alfabetos_sao_achadas() {
        for text in ["★", "𝓛", "あ", "漢", "한", "Ж", "ก", "अ", "ᚱ", "ᗩ", "꧁"] {
            let (shape, used) = look(text).unwrap_or_else(|| panic!("falta {text}"));
            let drawn = draw(shape, 24.0).unwrap();
            assert!(used == 1 && shape.advance > 0.0 && !drawn.colored, "{text}");
            assert!(drawn.dots.iter().any(|dot| dot[3] > 200), "{text} saiu em branco");
        }
        assert!(look("\u{10FFFF}").is_none());
        assert!(find(&[]).is_none());
    }

    #[test]
    fn desenho_repetido_vem_da_prateleira() {
        let shelf = Shelf::default();
        let (shape, _) = look("🔥").unwrap();
        assert!(Rc::ptr_eq(&shelf.get(shape, 20.0), &shelf.get(shape, 20.0)));
        assert!(!Rc::ptr_eq(&shelf.get(shape, 20.0), &shelf.get(shape, 21.0)));
    }
}
