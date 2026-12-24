//! Os blocos: como cada tipo aparece dentro do espaço que recebeu na grade.

use crate::config::{Bloco, Config, Cor, Superficie, Tipo, CELL};
use crate::data::{Item, Library, Unit};
use crate::discord::{Call, Person};
use crate::draw::{area, ink, soft, strong, Align, Area, Canvas, Style, WHITE};
use crate::metrics::{Clock, Sample};
use crate::photos::Photos;
use crate::weather::{describe, icon, Weather};
use std::collections::{HashMap, HashSet, VecDeque};

/// Quantas leituras o histórico guarda: um minuto, com uma por segundo.
pub const HISTORY: usize = 60;
const RED: Cor = Cor(0xFF, 0x5C, 0x60);
const GOLD: Cor = Cor(0xFF, 0xD1, 0x66);
const GREEN: Cor = Cor(0x3B, 0xD6, 0x71);

pub type History = HashMap<String, VecDeque<f32>>;

/// Tudo o que os blocos podem mostrar em um momento.
pub struct View<'a> {
    pub cfg: &'a Config,
    pub lib: &'a Library,
    pub sample: &'a Sample,
    pub history: &'a History,
    /// Dados que passaram do limite de alerta.
    pub high: &'a HashSet<String>,
    pub weather: Option<&'a Weather>,
    pub call: Option<&'a Call>,
    pub clock: Clock,
    pub sun: Option<(f64, f64)>,
}

/// O espaço de um bloco na telinha, com uma folga entre vizinhos.
pub fn place(b: &Bloco) -> Area {
    let px = |cells: u16| f32::from(cells * CELL);
    area(px(b.x) + 4.0, px(b.y) + 4.0, px(b.w) - 8.0, px(b.h) - 8.0)
}

pub fn corner(a: Area) -> f32 {
    (a.h.min(a.w) * 0.24).clamp(10.0, 24.0)
}

/// O dado principal de um bloco, pronto para desenhar.
struct Main {
    title: String,
    value: String,
    unit: String,
    max: f64,
    share: f32,
    color: Cor,
    alert: bool,
}

impl View<'_> {
    fn main(&self, b: &Bloco) -> Main {
        let missing = Item {
            id: b.dado.clone(),
            group: "",
            name: b.dado.clone(),
            title: "Escolha o dado".into(),
            value: crate::data::Value::None,
            unit: Unit::None,
            max: 1.0,
        };
        let item = self.lib.get(&b.dado).unwrap_or(&missing);
        let alert = self.high.contains(&b.dado);
        let (value, unit) = item.parts();
        let peak = self.history.get(&b.dado).into_iter().flatten().copied().fold(0.0, f32::max);
        // Sem máximo conhecido, acompanha o pico, com um piso para o ruído não parecer uso.
        let floor = if item.unit == Unit::Rate { 256.0 * 1024.0 } else { 1.0 };
        let known = b.max.filter(|m| *m > 0.0).or(Some(item.max).filter(|m| *m > 0.0));
        let max = known.unwrap_or(f64::from(peak).max(floor));
        Main {
            title: b.titulo.clone().unwrap_or_else(|| item.title.clone()),
            value,
            unit,
            max,
            share: item.number().map_or(0.0, |n| (n / max) as f32),
            color: if alert { RED } else { b.cor.unwrap_or_else(|| item.color()) },
            alert,
        }
    }

    fn extras(&self, b: &Bloco) -> Vec<(String, bool)> {
        let read = |id: &String| {
            let item = self.lib.get(id)?;
            // Uma porcentagem sozinha não diz do que é. As outras unidades já se explicam.
            let name = if item.unit == Unit::Percent { format!("{} ", item.title) } else { String::new() };
            Some((name + &item.text(), self.high.contains(id)))
        };
        b.extras.iter().filter_map(read).collect()
    }

    fn is_day(&self) -> bool {
        match self.sun {
            Some((rise, set)) => (rise..set).contains(&self.clock.unix),
            None => (6..18).contains(&self.clock.local.wHour),
        }
    }
}

pub fn draw(c: &mut Canvas, b: &Bloco, photos: &mut Photos, v: &View) {
    let a = place(b);
    c.shadow = b.fundo == Superficie::Nenhum;
    match b.tipo {
        Tipo::Anel => ring(c, b, a, v),
        Tipo::Barra => bar(c, b, a, v),
        Tipo::Numero => number(c, b, a, v),
        Tipo::Grafico => graph(c, b, a, v),
        Tipo::Resumo => summary(c, b, a, v),
        Tipo::Texto => text(c, b, a, v),
        Tipo::Relogio => clock(c, b, a, v),
        Tipo::Clima => weather(c, a, v),
        Tipo::Previsao => forecast(c, a, v),
        Tipo::Sol => sun(c, a, v),
        Tipo::Discos => disks(c, b, a, v),
        Tipo::Nucleos => cores(c, b, a, v),
        Tipo::Rede => network(c, b, a, v),
        Tipo::Fotos => slides(c, b, a, photos, v),
        Tipo::Call => call(c, a, v),
    }
    c.shadow = false;
}

/// Número grande com a unidade menor ao lado, encolhendo até caber. Devolve a largura.
fn value(c: &mut Canvas, x: f32, baseline: f32, size: f32, align: Align, max_width: f32, number: &str, unit: &str) -> f32 {
    let mut size = size;
    let gap = |size: f32| if unit.is_empty() { 0.0 } else { size * 0.06 };
    let widths = |c: &Canvas, size: f32| {
        (c.text_width(strong(size), number), c.text_width(soft(size * 0.5), unit))
    };
    while size > 10.0 && { let (n, u) = widths(c, size); n + gap(size) + u > max_width } {
        size -= 0.5;
    }
    let (n, u) = widths(c, size);
    let total = n + gap(size) + u;
    let left = x - total * [0.0, 0.5, 1.0][align as usize];
    c.text(left, baseline, strong(size), Align::Left, number);
    c.text(left + n + gap(size), baseline, soft(size * 0.5), Align::Left, unit);
    total
}

/// Dado de apoio, com o aviso ao lado quando passou do limite.
fn fact(c: &mut Canvas, x: f32, baseline: f32, style: Style, align: Align, max_width: f32, (text, alert): &(String, bool)) {
    let style = c.fit(style, text, max_width);
    let width = c.text(x, baseline, style, align, text);
    if *alert {
        let left = x - width * [0.0, 0.5, 1.0][align as usize];
        c.warning(left - style.size - 3.0, baseline, style.size * 0.92, RED);
    }
}

fn ring(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let d = v.main(b);
    let extras = v.extras(b);
    let inner = a.shrink((a.w.min(a.h) * 0.085).clamp(3.0, 11.0));
    let wide = inner.w > inner.h * 1.7;
    let room = ((inner.h - inner.w) / 16.0) as usize;
    let below = if wide { 0 } else { extras.len().min(room).min(2) };
    let size = inner.w.min(inner.h - 16.0 * below as f32);
    let width = (size * 0.1).clamp(3.0, 12.0);
    let r = (size - width) / 2.0;
    let x = if wide { inner.x + size / 2.0 } else { inner.x + inner.w / 2.0 };
    let y = inner.y + (inner.h - 16.0 * below as f32) / 2.0 + size * 0.045;
    c.gauge(x, y, r, width, d.share, d.color);
    // O grau fica no alto e do tamanho do número, como se escreve: "61°".
    let degree = d.unit == "°C";
    let (text, unit) = if degree { (format!("{}°", d.value), "") } else { (d.value.clone(), d.unit.as_str()) };
    let long = unit.chars().count() > 1;
    let number_y = y + size * if long { 0.07 } else { 0.115 };
    let middle = if degree { x + size * 0.035 } else { x };
    value(c, middle, number_y, size * 0.35, Align::Center, (r - width) * 1.86, &text, if long { "" } else { unit });
    if long {
        c.text(x, number_y + size * 0.15, soft((size * 0.125).max(9.0)), Align::Center, unit);
    }
    let title_y = y + r * 0.98;
    if d.alert {
        c.warning(x - size * 0.08, y - size * 0.2, size * 0.16, RED);
    }
    if wide {
        let left = x + r + width / 2.0 + 12.0;
        let room = inner.right() - left;
        let lines = extras.len().min(((inner.h - 18.0) / 19.0).max(0.0) as usize);
        let top = inner.y + (inner.h - 19.0 * lines as f32) / 2.0 + 6.0;
        let title = c.fit(strong(17.0), &d.title, room);
        c.text(left, top, title, Align::Left, &d.title);
        for (i, extra) in extras.iter().take(lines).enumerate() {
            fact(c, left, top + 19.0 * (i + 1) as f32, soft(14.0), Align::Left, room, extra);
        }
    } else {
        let title = c.fit(soft((size * 0.155).clamp(10.0, 18.0)), &d.title, r * 1.3);
        c.text(x, title_y, title, Align::Center, &d.title);
        for (i, extra) in extras.iter().take(below).enumerate() {
            let line = inner.bottom() - 2.0 - 16.0 * (below - 1 - i) as f32;
            fact(c, x, line, soft(13.0), Align::Center, inner.w, extra);
        }
    }
}

fn bar(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let d = v.main(b);
    let pad = if a.h < 44.0 { 10.0 } else { 14.0 };
    let (left, right) = (a.x + pad, a.right() - pad);
    if a.h < 26.0 {
        let h = (a.h * 0.6).min(8.0);
        return c.meter(area(left, a.y + (a.h - h) / 2.0, right - left, h), d.share, d.color);
    }
    let extras = v.extras(b);
    if a.h >= 76.0 {
        let title = c.fit(soft(15.0), &d.title, right - left);
        c.text(left, a.y + pad + 11.0, title, Align::Left, &d.title);
        let baseline = a.bottom() - pad - 19.0;
        let size = (a.h - 2.0 * pad - 34.0).clamp(20.0, 46.0);
        let used = value(c, left, baseline, size, Align::Left, right - left, &d.value, &d.unit);
        if let Some(extra) = extras.first() {
            fact(c, right, baseline, soft(14.0), Align::Right, right - left - used - 24.0, extra);
        }
        return c.meter(area(left, a.bottom() - pad - 8.0, right - left, 8.0), d.share, d.color);
    }
    let baseline = a.y + (a.h - 31.0) / 2.0 + 13.0;
    let mut x = left + c.text(left, baseline, strong(15.0), Align::Left, &d.title) + 8.0;
    if d.alert {
        c.warning(x, baseline, 14.0, RED);
        x += 20.0;
    }
    let used = value(c, right, baseline, 17.0, Align::Right, right - x, &d.value, &d.unit);
    if let Some(extra) = extras.first() {
        let room = right - used - 10.0 - x;
        if room > c.text_width(soft(10.0), &extra.0) {
            fact(c, right - used - 10.0, baseline, soft(14.0), Align::Right, room, extra);
        }
    }
    c.meter(area(left, baseline + 11.0, right - left, 7.0), d.share, d.color);
}

fn number(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let d = v.main(b);
    let pad = (a.h * 0.13).clamp(6.0, 14.0);
    let (left, right) = (a.x + pad + 2.0, a.right() - pad - 2.0);
    if a.h < 46.0 {
        let baseline = a.y + a.h / 2.0 + 6.0;
        let used = value(c, right, baseline, (a.h * 0.6).min(20.0), Align::Right, (right - left) * 0.7, &d.value, &d.unit);
        let title = c.fit(soft(14.0), &d.title, right - left - used - 6.0);
        let title_text = c.clip(title, &d.title, right - left - used - 6.0);
        c.text(left, baseline - 1.0, title, Align::Left, &title_text);
        return;
    }
    let title = c.fit(soft(14.0), &d.title, right - left - if d.alert { 20.0 } else { 0.0 });
    let width = c.text(left, a.y + pad + 10.0, title, Align::Left, &d.title);
    if d.alert {
        c.warning(left + width + 5.0, a.y + pad + 10.0, 13.0, RED);
    }
    let extras = v.extras(b);
    let below = if a.h >= 92.0 { extras.len().min(1) as f32 * 20.0 } else { 0.0 };
    let room = a.h - 2.0 * pad - 16.0 - below;
    let size = (room * 1.12).clamp(14.0, 72.0);
    let baseline = a.y + pad + 16.0 + room / 2.0 + size * 0.36;
    value(c, left, baseline, size, Align::Left, right - left, &d.value, &d.unit);
    if below > 0.0 {
        fact(c, left, a.bottom() - pad, soft(14.0), Align::Left, right - left, &extras[0]);
    }
}

fn graph(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let d = v.main(b);
    let pad = (a.h * 0.14).clamp(6.0, 13.0);
    let (left, right) = (a.x + pad, a.right() - pad);
    let baseline = a.y + pad + 12.0;
    let used = value(c, right, baseline, 18.0, Align::Right, (right - left) * 0.6, &d.value, &d.unit);
    let title = c.fit(strong(15.0), &d.title, right - left - used - 8.0);
    c.text(left, baseline, title, Align::Left, &d.title);
    if let Some(values) = v.history.get(&b.dado) {
        let top = baseline + 8.0;
        let chart = area(left, top, right - left, a.bottom() - pad - top);
        c.history(chart, values, HISTORY, d.max as f32, d.color);
    }
}

/// Cartão grande: número principal, dados ao lado, histórico e barra.
fn summary(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let d = v.main(b);
    let pad = (a.h * 0.1).clamp(8.0, 14.0);
    let (left, right) = (a.x + pad, a.right() - pad);
    let title_y = a.y + pad + 12.0;
    let width = c.text(left, title_y, strong(17.0), Align::Left, &d.title);
    let model = v.lib.get(if b.dado.starts_with("gpu.") { "gpu.nome" } else { "cpu.nome" });
    if let Some(model) = model.map(Item::text).filter(|_| b.dado.starts_with("cpu.") || b.dado.starts_with("gpu.")) {
        let style = c.fit(soft(14.0), &model, right - left - width - 12.0);
        c.text(right, title_y, style, Align::Right, &model);
    }
    let hero = (a.h * 0.33).clamp(24.0, 60.0);
    let baseline = title_y + 8.0 + hero * 0.74;
    let mut x = left + value(c, left, baseline, hero, Align::Left, (right - left) * 0.62, &d.value, &d.unit) + 10.0;
    if d.alert {
        c.warning(x, baseline, 18.0, RED);
        x += 24.0;
    }
    let extras = v.extras(b);
    let spacing = (hero * 0.45).min(21.0);
    for (i, extra) in extras.iter().rev().take(2).enumerate() {
        fact(c, right, baseline - spacing * i as f32, ink(16.0), Align::Right, right - x, extra);
    }
    let bar_y = a.bottom() - pad - 7.0;
    let top = baseline + 10.0;
    if let Some(values) = v.history.get(&b.dado) {
        c.history(area(left, top, right - left, bar_y - 9.0 - top), values, HISTORY, d.max as f32, d.color);
    }
    if bar_y > baseline + 4.0 {
        c.meter(area(left, bar_y, right - left, 7.0), d.share, d.color);
    }
}

/// Sem cartão atrás, o texto encosta na borda mais próxima da tela.
fn side(b: &Bloco, columns: u16) -> Align {
    match b.fundo {
        Superficie::Nenhum if b.x == 0 => Align::Left,
        Superficie::Nenhum if b.x + b.w >= columns => Align::Right,
        _ => Align::Center,
    }
}

fn anchor(a: Area, align: Align) -> f32 {
    a.x + a.w * [0.0, 0.5, 1.0][align as usize]
}

fn text(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let inner = a.shrink(if b.fundo == Superficie::Nenhum { 4.0 } else { 9.0 });
    let filled = v.lib.fill(if b.texto.is_empty() { "Escreva algo" } else { &b.texto });
    let lines: Vec<&str> = filled.lines().collect();
    let style = Style { color: b.cor.unwrap_or(WHITE), ..strong(inner.h / lines.len().max(1) as f32 / 1.25) };
    let mut style = Style { size: style.size.min(56.0), ..style };
    for line in &lines {
        style = c.fit(style, line, inner.w);
    }
    let align = side(b, v.cfg.grid().0);
    let height = style.size * 1.25;
    let top = inner.y + (inner.h - height * lines.len() as f32) / 2.0;
    for (i, line) in lines.iter().enumerate() {
        let line = c.clip(style, line, inner.w);
        c.text(anchor(inner, align), top + height * i as f32 + style.size * 0.96, style, align, &line);
    }
}

/// Onde ficam a hora e a data dentro do bloco do relógio.
pub struct ClockFace {
    pub time: String,
    pub x: f32,
    pub baseline: f32,
    pub size: f32,
    pub align: Align,
    date: Option<(String, f32, f32)>,
}

pub fn clock_face(c: &Canvas, b: &Bloco, columns: u16, lib: &Library) -> ClockFace {
    let a = place(b);
    let inner = a.shrink(if b.fundo == Superficie::Nenhum { 3.0 } else { (a.h * 0.12).clamp(5.0, 12.0) });
    let read = |id: &str| lib.get(id).map(Item::text).unwrap_or_default();
    let time = read(if b.com_segundos { "hora.segundos" } else { "hora" });
    let row = if b.data && inner.h >= 46.0 { (inner.h * 0.2).clamp(17.0, 28.0) } else { 0.0 };
    // Os algarismos ocupam uns 72% do tamanho nominal da letra.
    let by_width = inner.w / (c.text_width(strong(100.0), "00:00:00".get(..time.len()).unwrap_or(&time)) / 100.0);
    let size = ((inner.h - row) / 0.76).min(by_width).max(10.0);
    let align = side(b, columns);
    let top = inner.y + (inner.h - size * 0.72 - row) / 2.0;
    let baseline = top + size * 0.72;
    let x = anchor(inner, align);
    let date = (row > 0.0).then(|| {
        let style = c.fit(soft(row * 0.74), &read("data.longa"), inner.w);
        (read("data.longa"), baseline + row * 0.94, style.size)
    });
    ClockFace { time, x, baseline, size, align, date }
}

fn clock(c: &mut Canvas, b: &Bloco, _a: Area, v: &View) {
    let face = clock_face(c, b, v.cfg.grid().0, v.lib);
    if !b.letras_de_vidro {
        let style = Style { color: b.cor.unwrap_or(WHITE), ..strong(face.size) };
        c.text(face.x, face.baseline, style, face.align, &face.time);
    }
    if let Some((date, baseline, size)) = face.date {
        c.text(face.x, baseline, Style { alpha: 0.95, ..ink(size) }, face.align, &date);
    }
}

fn weather(c: &mut Canvas, a: Area, v: &View) {
    let inner = a.shrink((a.h * 0.1).clamp(3.0, 14.0));
    let Some(w) = v.weather else {
        let message = if v.cfg.local.is_some() { "Buscando o clima" } else { "Escolha a cidade" };
        let style = c.fit(soft(15.0), message, inner.w);
        c.text(a.x + a.w / 2.0, a.y + a.h / 2.0 + 5.0, style, Align::Center, message);
        return;
    };
    let symbol = icon(w.code, v.is_day());
    let temp = format!("{}°", crate::data::number(w.temp.into(), 0));
    let sky = describe(w.code);
    let place = v.cfg.local.as_ref().map_or("", |l| l.nome.as_str());
    if inner.h < 48.0 {
        // Uma linha: ícone, temperatura e, se couber, o tempo por escrito.
        let size = inner.h.min(34.0);
        let number = strong((size * 0.86).min(26.0));
        let words = c.text_width(soft(14.0), sky);
        let base = size + 5.0 + c.text_width(number, &temp);
        let show = base + 8.0 + words <= inner.w;
        let total = if show { base + 8.0 + words } else { base };
        let x = inner.x + (inner.w - total) / 2.0;
        c.weather(x, a.y + (a.h - size) / 2.0, size, symbol);
        let baseline = a.y + a.h / 2.0 + number.size * 0.36;
        c.text(x + size + 5.0, baseline, number, Align::Left, &temp);
        if show {
            c.text(x + base + 8.0, baseline - 1.0, soft(14.0), Align::Left, sky);
        }
        return;
    }
    if inner.h < 96.0 {
        let icon_size = (inner.h * 0.68).min(inner.w * 0.4);
        let rows = if inner.h >= 66.0 { 2.0 } else { 1.0 };
        let top = inner.y + (inner.h - icon_size - 3.0 - rows * 15.0).max(0.0) / 2.0;
        let icon_size = icon_size.min(inner.h - rows * 15.0 - 2.0);
        c.weather(inner.x + 2.0, top, icon_size, symbol);
        let number = c.fit(strong(icon_size * 0.92), &temp, inner.w - icon_size - 8.0);
        c.text(inner.right() - 2.0, top + icon_size * 0.5 + number.size * 0.36, number, Align::Right, &temp);
        let line = top + icon_size + 14.0;
        let style = c.fit(strong(14.0), sky, inner.w - 4.0);
        c.text(inner.x + 3.0, line, style, Align::Left, sky);
        if rows > 1.0 {
            let style = c.fit(soft(12.5), place, inner.w - 4.0);
            let place = c.clip(style, place, inner.w - 4.0);
            c.text(inner.x + 3.0, line + 15.0, style, Align::Left, &place);
        }
        return;
    }
    let icon_size = (inner.h * 0.46).min(inner.w * 0.36);
    c.weather(inner.x, inner.y, icon_size, symbol);
    let number = c.fit(strong(icon_size * 0.98), &temp, inner.w - icon_size - 10.0);
    c.text(inner.right() - 2.0, inner.y + icon_size * 0.5 + number.size * 0.36, number, Align::Right, &temp);
    let whole = |v: f32| crate::data::number(v.into(), 0);
    let details = [
        (sky.to_string(), strong(17.0)),
        (format!("Sensação {}°  ·  máx. {}°  mín. {}°", whole(w.feels), whole(w.max), whole(w.min)), soft(14.0)),
        (place.to_string(), soft(14.0)),
    ];
    let mut baseline = inner.y + icon_size + 20.0;
    for (line, style) in details {
        if baseline > inner.bottom() + 1.0 {
            break;
        }
        let style = c.fit(style, &line, inner.w - 2.0);
        c.text(inner.x + 2.0, baseline, style, Align::Left, &line);
        baseline += 18.5;
    }
}

fn forecast(c: &mut Canvas, a: Area, v: &View) {
    let inner = a.shrink((a.h * 0.11).clamp(4.0, 12.0));
    let hours = v.weather.map_or(&[][..], |w| w.hours.get(1..).unwrap_or(&[]));
    if hours.is_empty() {
        return c_message(c, a, if v.cfg.local.is_some() { "Buscando a previsão" } else { "Escolha a cidade" });
    }
    let shown = hours.len().min((inner.w / 42.0) as usize).max(1);
    let column = inner.w / shown as f32;
    let icon_size = (inner.h - 34.0).clamp(12.0, 34.0).min(column * 0.9);
    let top = inner.y + (inner.h - icon_size - 34.0) / 2.0;
    for (i, hour) in hours.iter().take(shown).enumerate() {
        let x = inner.x + column * (i as f32 + 0.5);
        c.text(x, top + 10.0, soft(13.0), Align::Center, &format!("{}h", hour.hour));
        c.weather(x - icon_size / 2.0, top + 14.0, icon_size, icon(hour.code, hour.day));
        let temp = format!("{}°", crate::data::number(hour.temp.into(), 0));
        c.text(x + 1.0, top + icon_size + 32.0, strong(16.0), Align::Center, &temp);
    }
}

fn c_message(c: &mut Canvas, a: Area, message: &str) {
    let style = c.fit(soft(15.0), message, a.w - 16.0);
    c.text(a.x + a.w / 2.0, a.y + a.h / 2.0 + 5.0, style, Align::Center, message);
}

/// O caminho do sol entre o nascer e o pôr, com a posição de agora.
fn sun(c: &mut Canvas, a: Area, v: &View) {
    let inner = a.shrink((a.h * 0.13).clamp(5.0, 13.0));
    let Some((rise, set)) = v.sun else { return c_message(c, a, "Sol o dia todo") };
    let (base, top) = (inner.bottom() - 19.0, inner.y + 6.0);
    let at = |p: f32| {
        (inner.x + 6.0 + (inner.w - 12.0) * p, base - (base - top) * (p * std::f32::consts::PI).sin())
    };
    let now = ((v.clock.unix - rise) / (set - rise)) as f32;
    let points = |from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=32).map(|i| at(from + (to - from) * i as f32 / 32.0)).collect()
    };
    c.line(&points(0.0, 1.0), 2.5, WHITE, 0.28);
    c.line(&[(inner.x, base), (inner.right(), base)], 1.0, WHITE, 0.35);
    if (0.0..=1.0).contains(&now) {
        c.line(&points(0.0, now.max(0.01)), 3.0, GOLD, 1.0);
        let (x, y) = at(now);
        c.circle(x, y, 9.0, GOLD, 0.3);
        c.circle(x, y, 5.5, GOLD, 1.0);
    }
    let small = soft(13.0);
    c.text(inner.x, inner.bottom(), small, Align::Left, &format!("↑ {}", v.clock.local_time(rise)));
    c.text(inner.right(), inner.bottom(), small, Align::Right, &format!("↓ {}", v.clock.local_time(set)));
}

fn disks(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    const GAP: f32 = 10.0;
    const MIN_COLUMN: f32 = 42.0;
    let inner = a.shrink((a.h * 0.16).clamp(6.0, 13.0));
    let list = &v.sample.disks;
    if list.is_empty() {
        return c_message(c, a, "Nenhum disco para mostrar");
    }
    let color = b.cor.unwrap_or(Cor(0xFF, 0xC4, 0x6B));
    let mut top = inner.y;
    if inner.h >= 40.0 {
        let title = b.titulo.as_deref().unwrap_or("Discos");
        c.text(inner.x, top + 12.0, strong(15.0), Align::Left, title);
        if let Some(speed) = v.lib.get("disco.taxa") {
            c.text(inner.right(), top + 12.0, soft(14.0), Align::Right, &speed.text());
        }
        top += 20.0;
    }
    let fits = ((inner.w + GAP) / (MIN_COLUMN + GAP)).max(1.0) as usize;
    let shown = &list[..list.len().min(fits)];
    let column = (inner.w + GAP) / shown.len() as f32 - GAP;
    let baseline = top + (inner.bottom() - top - 24.0).max(0.0) / 2.0 + 12.0;
    for (i, disk) in shown.iter().enumerate() {
        let x = inner.x + i as f32 * (column + GAP);
        let alert = v.high.contains(&format!("disco.{}.uso", disk.letter.to_ascii_lowercase()));
        let width = c.text(x, baseline, strong(14.0), Align::Left, &disk.letter.to_string());
        // Com aviso, uma coluna estreita só comporta o número menor e sem o "%".
        let (icon, size) = if column < 56.0 { (10.0, 11.0) } else { (12.0, 13.0) };
        if alert {
            c.warning(x + width + 3.0, baseline, icon, RED);
            c.text(x + column, baseline, ink(size), Align::Right, &format!("{:.0}", disk.busy));
        } else {
            c.text(x + column, baseline, ink(13.0), Align::Right, &format!("{:.0}%", disk.busy));
        }
        c.meter(area(x, baseline + 6.0, column, 6.0), disk.busy / 100.0, if alert { RED } else { color });
    }
}

fn cores(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let inner = a.shrink((a.h * 0.14).clamp(5.0, 12.0));
    let list = &v.sample.cores;
    if list.is_empty() {
        return c_message(c, a, "Lendo os núcleos");
    }
    let mut top = inner.y;
    if inner.h >= 44.0 {
        c.text(inner.x, top + 12.0, strong(15.0), Align::Left, b.titulo.as_deref().unwrap_or("Núcleos"));
        if let Some(usage) = v.lib.get("cpu.uso") {
            c.text(inner.right(), top + 12.0, soft(14.0), Align::Right, &usage.text());
        }
        top += 21.0;
    }
    let color = b.cor.unwrap_or(Cor(0x5A, 0xB2, 0xFF));
    let gap = if list.len() > 24 { 1.5 } else { 3.0 };
    let width = ((inner.w + gap) / list.len() as f32 - gap).max(1.0);
    let height = inner.bottom() - top;
    for (i, usage) in list.iter().enumerate() {
        let x = inner.x + i as f32 * (width + gap);
        c.round_rect(area(x, top, width, height), width.min(6.0) / 2.0, WHITE, 0.15);
        let filled = (height * usage / 100.0).clamp(2.0, height);
        c.round_rect(area(x, inner.bottom() - filled, width, filled), width.min(6.0) / 2.0, color, 1.0);
    }
}

fn arrow(c: &mut Canvas, x: f32, baseline: f32, down: bool, color: Cor) {
    let (top, tip) = if down { (baseline - 10.0, baseline - 1.0) } else { (baseline - 1.0, baseline - 10.0) };
    c.polygon(&[(x, top), (x + 10.0, top), (x + 5.0, tip)], color, 1.0);
}

fn network(c: &mut Canvas, b: &Bloco, a: Area, v: &View) {
    let inner = a.shrink((a.h * 0.17).clamp(5.0, 13.0));
    let color = b.cor.unwrap_or(Cor(0x55, 0xDD, 0xE6));
    let rates = ["rede.baixando", "rede.enviando"].map(|id| v.lib.get(id).map(Item::text).unwrap_or_default());
    let mut baseline = a.y + a.h / 2.0 + 6.0;
    if inner.h >= 42.0 {
        let title = b.titulo.as_deref().unwrap_or("Rede");
        let width = c.text(inner.x, inner.y + 12.0, strong(15.0), Align::Left, title);
        baseline = inner.bottom() - 2.0;
        if let Some(values) = v.history.get("rede.baixando") {
            // A escala acompanha o pico recente, com um piso para o ruído não parecer tráfego.
            let peak = values.iter().copied().fold(256.0 * 1024.0, f32::max);
            let chart = area(inner.x + width + 12.0, inner.y, inner.w - width - 12.0, baseline - 20.0 - inner.y);
            c.history(chart, values, HISTORY, peak, color);
        }
    }
    let half = inner.w / 2.0;
    for (i, text) in rates.iter().enumerate() {
        let x = inner.x + half * i as f32 + if i == 1 { 4.0 } else { 0.0 };
        arrow(c, x, baseline, i == 0, color);
        let style = c.fit(strong(16.0), text, half - 20.0);
        c.text(x + 15.0, baseline, style, Align::Left, text);
    }
}

/// Qual foto da lista aparece agora.
pub fn current<'a>(list: &'a [String], seconds: u32, unix: f64) -> Option<&'a String> {
    let turn = (unix / f64::from(seconds.max(1))) as usize;
    list.get(turn % list.len().max(1))
}

fn slides(c: &mut Canvas, b: &Bloco, a: Area, photos: &mut Photos, v: &View) {
    let image = current(&b.fotos, b.segundos, v.clock.unix).and_then(|id| photos.get(id, a.w, a.h));
    match image {
        Some(image) => c.picture(a, corner(a), &image),
        None => c_message(c, a, if b.fotos.is_empty() { "Escolha as fotos" } else { "Foto não encontrada" }),
    }
}

/// Quem está na call. O contorno verde mostra quem está falando.
fn call(c: &mut Canvas, a: Area, v: &View) {
    let Some(call) = v.call else { return c_message(c, a, "Fora de call") };
    let inner = a.shrink((a.h * 0.07).clamp(6.0, 14.0));
    let mut top = inner.y;
    if inner.h >= 60.0 {
        c.circle(inner.x + 6.0, top + 8.0, 5.0, GREEN, 1.0);
        let count = format!("{} na call", call.people.len());
        let width = c.text(inner.right(), top + 13.0, soft(14.0), Align::Right, &count);
        let room = inner.w - width - 30.0;
        let title = c.clip(strong(17.0), &call.channel, room);
        c.text(inner.x + 18.0, top + 13.0, strong(17.0), Align::Left, &title);
        top += 24.0;
    }
    let space = area(inner.x, top, inner.w, inner.bottom() - top);
    let names = if space.h >= 44.0 { 17.0 } else { 0.0 };
    let size_for = |count: usize, rows: usize| {
        let columns = count.div_ceil(rows);
        ((space.w / columns as f32) * 0.8).min(space.h / rows as f32 - names - 7.0).min(92.0)
    };
    let best = |count: usize| (1..=4).map(|rows| (size_for(count, rows), rows)).max_by(|a, b| a.0.total_cmp(&b.0));
    let mut shown = call.people.len().max(1);
    while shown > 1 && best(shown).is_some_and(|(size, _)| size < 26.0) {
        shown -= 1;
    }
    let (size, rows) = best(shown).unwrap_or((26.0, 1));
    let columns = shown.div_ceil(rows);
    let row_height = space.h / rows as f32;
    for (i, person) in call.people.iter().take(shown).enumerate() {
        let in_row = columns.min(shown - i / columns * columns);
        let width = space.w / columns as f32;
        let left = space.x + (space.w - width * in_row as f32) / 2.0;
        let x = left + width * ((i % columns) as f32 + 0.5);
        let y = space.y + row_height * (i / columns) as f32 + (row_height - names) / 2.0;
        let rest = call.people.len() - shown;
        if rest > 0 && i == shown - 1 {
            c.circle(x, y, size / 2.0, WHITE, 0.2);
            c.text(x, y + size * 0.13, strong(size * 0.36), Align::Center, &format!("+{}", rest + 1));
            continue;
        }
        avatar(c, x, y, size, person);
        if names > 0.0 {
            let style = Style { alpha: if person.speaking { 1.0 } else { 0.8 }, ..ink(13.0) };
            let name = c.clip(style, &person.name, width - 6.0);
            c.text(x, y + size / 2.0 + 17.0, style, Align::Center, &name);
        }
    }
}

/// Até duas letras do nome. Enfeites só entram quando o nome não tem letra nenhuma.
fn initials(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() { name.chars().find(|c| !c.is_whitespace()).into_iter().collect() } else { letters }
}

fn avatar(c: &mut Canvas, x: f32, y: f32, size: f32, person: &Person) {
    let r = size / 2.0;
    if person.speaking {
        c.circle(x, y, r + 1.5, GREEN, 1.0);
    }
    let inside = if person.speaking { r - 2.5 } else { r - 1.0 };
    match &person.picture {
        Some(picture) => c.picture(area(x - inside, y - inside, inside * 2.0, inside * 2.0), inside, picture),
        None => {
            const COLORS: [Cor; 6] = [
                Cor(0x58, 0x65, 0xF2),
                Cor(0xE0, 0x6A, 0x5B),
                Cor(0x2F, 0xA3, 0x7C),
                Cor(0xC9, 0x7B, 0x2A),
                Cor(0xA4, 0x5B, 0xC9),
                Cor(0x3A, 0x8F, 0xC9),
            ];
            let pick = person.id.bytes().map(usize::from).sum::<usize>() % COLORS.len();
            c.circle(x, y, inside, COLORS[pick], 1.0);
            c.text(x, y + size * 0.14, strong(size * 0.38), Align::Center, &initials(&person.name));
        }
    }
    if person.muted || person.deaf {
        let badge = (size * 0.17).clamp(6.0, 12.0);
        c.muted(x + r * 0.7, y + r * 0.7, badge, person.deaf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iniciais_ignoram_os_enfeites_do_nome() {
        for (name, expected) in [("Ana Clara", "AC"), ("🔥bia🔥", "B"), ("꧁ Zé ꧂", "Z"), ("★ ✦", "★"), ("", "")] {
            assert_eq!(initials(name), expected);
        }
    }
}
