//! Monta cada quadro em camadas: céu ou foto, vidro, blocos e, por cima, a chuva.
//!
//! Cada camada fica guardada e só é refeita quando algo dela muda. O céu é a mais cara e muda
//! uma vez por minuto, os números mudam a cada leitura e só as gotas são refeitas a cada quadro.

use crate::blocks::{self, clock_face, corner, current, place, ClockFace, History, View, HISTORY};
use crate::config::{minutes, Bloco, Config, Cor, Fundo, Quando, Superficie, Tela, Tipo};
use crate::data::{formulas, Item, Library, Sources, Unit};
use crate::discord::Call;
use crate::draw::{area, soft, strong, Align, Area, Canvas, Fonts, BLACK, WHITE};
use crate::effects::Effects;
use crate::formula::Formula;
use crate::glass::Glass;
use crate::img::{lerp, Img};
use crate::lcd::TILE;
use crate::metrics::{Clock, Sample};
use crate::photos::{cover, Photos};
use crate::rain::Rain;
use crate::sky::{grade, Scene};
use crate::sun::{height, moon_phase, rise_and_set};
use crate::weather::Weather;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use tiny_skia::Pixmap;

/// Leituras seguidas de uso alto até avisar. Picos curtos de CPU e disco são normais.
const SUSTAINED: u32 = 5;

/// O que a telinha precisa saber em um momento.
pub struct Inputs<'a> {
    pub cfg: &'a Arc<Config>,
    /// Muda a cada configuração nova ou foto enviada.
    pub version: u64,
    pub sample: &'a Sample,
    /// Muda a cada leitura nova.
    pub reading: u64,
    pub cpu_name: &'a str,
    pub weather: Option<&'a Weather>,
    pub call: Option<&'a Call>,
    /// Muda quando alguém entra, sai, fala ou se cala.
    pub call_version: u64,
    pub clock: Clock,
    pub full_screen: bool,
    pub programs: &'a [String],
    /// Tela escolhida no editor. Sem escolha, valem as regras de cada uma.
    pub chosen: Option<usize>,
}

pub struct Frame {
    pub pixels: Vec<u16>,
    /// Blocos da telinha com movimento, que devem ser enviados antes dos outros.
    pub first: Vec<bool>,
    /// Quadros por segundo que a cena pede.
    pub pace: f32,
    pub screen: usize,
    pub brightness: u8,
}

struct Base {
    sharp: Img,
    soft: Img,
}

pub struct Panel {
    font: String,
    fonts: Rc<Fonts>,
    size: (usize, usize),
    photos: Photos,
    formulas: Vec<Option<Formula>>,
    library: Library,
    screen: usize,
    /// Configuração em que as gotas foram afastadas dos textos.
    placed: u64,
    version: u64,
    reading: u64,
    history: History,
    streak: HashMap<String, u32>,
    high: HashSet<String>,
    base_key: String,
    base: Base,
    glass_key: String,
    glass: Img,
    /// De onde vem a luz que brilha nas bordas do vidro.
    light: (f32, f32),
    content_key: String,
    content: Img,
    /// Onde há texto e onde o céu está livre.
    busy: Vec<bool>,
    open: Vec<bool>,
    rain: Rain,
    effects: Effects,
    moved: Vec<Area>,
}

/// Altura do sol, nuvens e chuva em um lugar e hora. Anda de minuto em minuto, para o céu não ser
/// refeito a cada quadro.
fn scene(clock: &Clock, lat: f64, lon: f64, weather: Option<&Weather>) -> (Scene, Option<(f64, f64)>) {
    let now = (clock.unix / 60.0).floor() * 60.0;
    let sun = rise_and_set(now, lat, lon);
    let (day, night) = match sun {
        Some((rise, set)) => {
            let dark = 86_400.0 - (set - rise);
            let night = if now > set { (now - set) / dark } else { 1.0 + (now - rise) / dark };
            ((now - rise) / (set - rise), night)
        }
        None => {
            let day = f64::from(clock.minute_of_day()) / 1440.0;
            (day, (day + 0.5).fract())
        }
    };
    let phase = moon_phase(now);
    let scene = Scene {
        sun: height(now, lat, lon),
        day: day as f32,
        night: night as f32,
        // No hemisfério sul a lua aparece virada: a crescente ilumina o lado esquerdo.
        moon: if lat < 0.0 { 1.0 - phase } else { phase },
        clouds: weather.map_or(0.22, Weather::cover),
        rain: weather.map_or(0.0, Weather::rain_amount),
        fog: weather.map_or(0.0, Weather::fog),
        storm: weather.is_some_and(Weather::is_storm),
        snow: weather.is_some_and(Weather::is_snow),
        drift: (now / 60.0 % 50_000.0) as f32 * 0.012,
    };
    (scene, sun)
}

/// Coordenadas da cidade escolhida. Sem ela, o fuso do PC já diz mais ou menos onde ele está.
fn coordinates(cfg: &Config, clock: &Clock) -> (f64, f64) {
    if let Some(local) = &cfg.local {
        return (local.lat, local.lon);
    }
    let local = f64::from(clock.minute_of_day()) * 60.0 + f64::from(clock.local.wSecond);
    // Os fusos andam de 15 em 15 minutos. Sem arredondar, o sol tremeria a cada quadro.
    let zone = ((local - clock.unix.rem_euclid(86_400.0)) / 900.0).round() / 4.0;
    (-15.0, (zone + 12.0).rem_euclid(24.0) * 15.0 - 180.0)
}

/// Diz se há texto em um ponto da tela.
fn covered(busy: &[bool], w: usize, h: usize) -> impl Fn(f32, f32) -> bool + '_ {
    let (across, down) = (w.div_ceil(TILE), h.div_ceil(TILE));
    move |x, y| {
        let (x, y) = (x.max(0.0) as usize / TILE, y.max(0.0) as usize / TILE);
        busy[y.min(down - 1) * across + x.min(across - 1)]
    }
}

fn same_program(running: &str, wanted: &str) -> bool {
    let clean = |name: &str| name.trim().to_lowercase().trim_end_matches(".exe").to_string();
    !wanted.trim().is_empty() && clean(running) == clean(wanted)
}

/// Qual tela aparece: a escolhida no editor, a primeira com motivo ou, sem nenhum, as "sempre".
pub fn choose(i: &Inputs) -> usize {
    let screens = &i.cfg.telas;
    if let Some(n) = i.chosen.filter(|n| *n < screens.len()) {
        return n;
    }
    let active = |tela: &Tela| match &tela.quando {
        Quando::Discord => i.call.is_some(),
        Quando::TelaCheia => i.full_screen,
        Quando::Programa { nomes } => {
            nomes.iter().any(|wanted| i.programs.iter().any(|running| same_program(running, wanted)))
        }
        Quando::Horario { das, ate } => minutes(das).zip(minutes(ate)).is_some_and(|(from, to)| {
            let now = i.clock.minute_of_day();
            if from <= to { (from..to).contains(&now) } else { now >= from || now < to }
        }),
        Quando::Sempre | Quando::Nunca => false,
    };
    if let Some(n) = screens.iter().position(active) {
        return n;
    }
    let always: Vec<usize> =
        (0..screens.len()).filter(|&n| screens[n].quando == Quando::Sempre).collect();
    let turn = (i.clock.unix / f64::from(i.cfg.revezar.max(1))) as usize;
    always.get(turn % always.len().max(1)).copied().unwrap_or(0)
}

/// Um bloco passa por cima do outro.
fn touch(a: &Bloco, b: &Bloco) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// O cartão de um bloco. Fotos ocupam o espaço inteiro e não precisam de um.
fn card(glass: &Glass, out: &mut Img, b: &Bloco) {
    let a = place(b);
    match b.fundo {
        _ if b.tipo == Tipo::Fotos => {}
        Superficie::Vidro => glass.card(out, a, corner(a)),
        Superficie::Escuro => glass.dark(out, a, corner(a)),
        Superficie::Nenhum => {}
    }
}

fn letters(glass: &Glass, out: &mut Img, canvas: &Canvas, face: &ClockFace) {
    let (mask, width, left, top) = canvas.mask(face.x, face.baseline, face.size, face.align, &face.time);
    glass.letters(out, &mask, width, left, top);
}

/// Pontinhos quase invisíveis que escondem os degraus de cor. A telinha só tem 32 tons de cada
/// cor, e sem isto o céu ficaria em faixas.
fn to_screen(image: &Img) -> Vec<u16> {
    let level = |v: f32, steps: f32, dot: f32| ((v / 255.0 * steps + dot) as u16).min(steps as u16);
    let pixel = |(i, c): (usize, &[f32; 3])| {
        let (x, y) = ((i % image.w) as f32, (i / image.w) as f32);
        let dot = (52.982_918 * (0.067_110_56 * x + 0.005_837_15 * y).fract()).fract();
        level(c[0], 31.0, dot) << 11 | level(c[1], 63.0, dot) << 5 | level(c[2], 31.0, dot)
    };
    image.px.iter().enumerate().map(pixel).collect()
}

impl Panel {
    pub fn new(photos: PathBuf) -> Result<Self, String> {
        let empty = || Img::new(1, 1, [0.0; 3]);
        Ok(Panel {
            font: "Segoe UI".into(),
            fonts: Rc::new(Fonts::load("Segoe UI")?),
            size: (0, 0),
            photos: Photos::new(photos),
            formulas: Vec::new(),
            library: Library::default(),
            screen: usize::MAX,
            placed: u64::MAX,
            version: u64::MAX,
            reading: u64::MAX,
            history: History::new(),
            streak: HashMap::new(),
            high: HashSet::new(),
            base_key: String::new(),
            base: Base { sharp: empty(), soft: empty() },
            glass_key: String::new(),
            glass: empty(),
            light: (0.0, -1.0),
            content_key: String::new(),
            content: empty(),
            busy: Vec::new(),
            open: Vec::new(),
            rain: Rain::new(),
            effects: Effects::new(1, 1),
            moved: Vec::new(),
        })
    }

    /// Desenha o próximo quadro. `dt` é o tempo desde o anterior, em segundos.
    pub fn render(&mut self, i: &Inputs, dt: f32) -> Frame {
        let cfg = i.cfg;
        let (w, h) = cfg.posicao.size();
        let (w, h) = (usize::from(w), usize::from(h));
        if self.size != (w, h) {
            self.size = (w, h);
            self.rain = Rain::new();
            self.effects = Effects::new(w, h);
            self.moved.clear();
        }
        if self.version != i.version {
            self.version = i.version;
            self.photos.refresh();
            self.formulas = formulas(&cfg.funcoes);
            if self.font != cfg.fonte {
                // Uma fonte que sumiu do PC não pode apagar a telinha: fica a atual.
                if let Ok(fonts) = Fonts::load(&cfg.fonte) {
                    self.fonts = Rc::new(fonts);
                }
                self.font = cfg.fonte.clone();
            }
        }
        let screen = choose(i);
        let tela = &cfg.telas[screen];
        let (lat, lon) = coordinates(cfg, &i.clock);
        let (scene, sun) = scene(&i.clock, lat, lon, i.weather);
        let library = Library::build(
            &Sources {
                cfg,
                sample: i.sample,
                cpu_name: i.cpu_name,
                clock: i.clock,
                sun,
                moon: moon_phase(i.clock.unix),
                weather: i.weather,
                call: i.call,
            },
            &self.formulas,
        );
        if self.reading != i.reading {
            self.reading = i.reading;
            self.record(cfg, &library);
        }

        let photo = match &tela.fundo {
            Fundo::Fotos { fotos, segundos, .. } => current(fotos, *segundos, i.clock.unix),
            _ => None,
        };
        let base_key = format!("{} {screen} {photo:?} {scene:?}", i.version);
        if self.base_key != base_key {
            self.base = self.paint_base(tela, photo, &scene, w, h);
            self.base_key = base_key;
            self.glass_key.clear();
        }
        let canvas = Canvas::new(w as u32, h as u32, self.fonts.clone());
        let columns = cfg.grid().0;
        let face = |b: &Bloco| {
            let glass_letters = b.tipo == Tipo::Relogio && b.letras_de_vidro;
            glass_letters.then(|| clock_face(&canvas, b, columns, &library))
        };
        let faces: Vec<_> = tela.blocos.iter().map(face).collect();
        let glass_key = faces.iter().flatten().fold(String::from("ok"), |key, face| key + " " + &face.time);
        if self.glass_key != glass_key {
            self.paint_glass(tela, &scene, &canvas, &faces);
            self.glass_key = glass_key;
            self.content_key.clear();
        }
        let slides: Vec<_> = tela
            .blocos
            .iter()
            .filter(|b| b.tipo == Tipo::Fotos)
            .map(|b| current(&b.fotos, b.segundos, i.clock.unix))
            .collect();
        let content_key = format!("{} {} {} {slides:?}", i.reading, i.call_version, i.clock.local.wSecond);
        if self.content_key != content_key {
            let view = View {
                cfg,
                lib: &library,
                sample: i.sample,
                history: &self.history,
                high: &self.high,
                weather: i.weather,
                call: i.call,
                clock: i.clock,
                sun,
            };
            let mut canvas = canvas;
            self.glass.copy_to(&mut canvas.pix);
            for (n, b) in tela.blocos.iter().enumerate() {
                if tela.blocos[..n].iter().any(|below| touch(b, below)) {
                    // O vidro de cima desfoca o bloco de baixo, como desfoca o céu.
                    let sharp = Img::from_pixmap(&canvas.pix);
                    let glass = Glass { soft: &sharp.blurred(14), sharp: &sharp, light: self.light };
                    let mut out = sharp.clone();
                    card(&glass, &mut out, b);
                    if let Some(face) = &faces[n] {
                        letters(&glass, &mut out, &canvas, face);
                    }
                    out.copy_to(&mut canvas.pix);
                }
                blocks::draw(&mut canvas, b, &mut self.photos, &view);
            }
            self.content = Img::from_pixmap(&canvas.pix);
            let moved = self.screen != screen || self.placed != i.version;
            self.find_text(tela, &faces);
            self.content_key = content_key;
            if moved {
                (self.screen, self.placed) = (screen, i.version);
                self.rain.uncover(covered(&self.busy, w, h));
            }
        }

        let mut out = self.content.clone();
        let mut moved = Vec::new();
        if matches!(tela.fundo, Fundo::Ceu) {
            self.effects.draw(&scene, dt, &self.open, &mut out, &mut moved);
        }
        let falling = if tela.gotas { scene.rain } else { 0.0 };
        let across = w.div_ceil(TILE);
        self.rain.step(dt, falling, w as f32, h as f32, covered(&self.busy, w, h));
        self.rain.draw(&self.content, &mut out, scene.light());
        moved.extend(self.rain.moving());
        let mut first = vec![false; self.busy.len()];
        for a in moved.iter().chain(&self.moved) {
            let tiles = |from: f32, to: f32, most: usize| {
                (from.max(0.0) as usize / TILE)..((to.max(0.0) as usize).div_ceil(TILE)).min(most)
            };
            for y in tiles(a.y, a.bottom(), h.div_ceil(TILE)) {
                for x in tiles(a.x, a.right(), across) {
                    first[y * across + x] = true;
                }
            }
        }
        self.moved = moved;

        let sky = if matches!(tela.fundo, Fundo::Ceu) { self.effects.pace(&scene) } else { 1.0 };
        let pace = if self.rain.is_dry() { sky } else { 10.0 };
        let brightness = lerp(cfg.brilho_noite.into(), cfg.brilho.into(), scene.light()).round() as u8;
        self.library = library;
        Frame { pixels: to_screen(&out), first, pace, screen, brightness }
    }

    /// A biblioteca de dados do último quadro, com os valores de agora.
    pub fn items(&self) -> &[Item] {
        &self.library.items
    }

    /// Guarda a leitura no histórico e atualiza os alertas.
    fn record(&mut self, cfg: &Config, library: &Library) {
        for item in &library.items {
            let Some(value) = item.number() else { continue };
            let values = self.history.entry(item.id.clone()).or_default();
            if values.len() == HISTORY {
                values.pop_front();
            }
            values.push_back(value as f32);

            let id = item.id.as_str();
            // Placa de vídeo em 100% é normal em jogo, então o uso dela não vira alerta.
            let usage = matches!(id, "cpu.uso" | "ram.uso" | "gpu.vram")
                || (id.starts_with("disco.") && id.ends_with(".uso"));
            let above = match item.unit {
                Unit::Percent if usage => value >= f64::from(cfg.alerta_uso),
                Unit::Degree if id == "gpu.temp" => value >= f64::from(cfg.alerta_temperatura),
                _ => continue,
            };
            let count = self.streak.entry(id.into()).or_default();
            *count = if above { *count + 1 } else { 0 };
            let enough = if id == "gpu.temp" { 1 } else { SUSTAINED };
            if *count >= enough {
                self.high.insert(id.into());
            } else {
                self.high.remove(id);
            }
        }
    }

    fn paint_base(&mut self, tela: &Tela, photo: Option<&String>, scene: &Scene, w: usize, h: usize) -> Base {
        let image = match &tela.fundo {
            Fundo::Cor { cor } => Img::new(w, h, [cor.0, cor.1, cor.2].map(f32::from)),
            Fundo::Fotos { ambiente, .. } => {
                match photo.and_then(|id| self.photos.get(id, w as f32, h as f32)) {
                    Some(photo) if *ambiente => grade(&cover(&photo, w, h), scene),
                    Some(photo) => cover(&photo, w, h),
                    None => scene.render(w, h),
                }
            }
            Fundo::Ceu => scene.render(w, h),
        };
        // Com chuva, o que está atrás do vidro molhado perde a nitidez.
        let sharp = if tela.gotas && scene.rain > 0.0 { image.blurred(2) } else { image };
        Base { soft: sharp.blurred(7), sharp }
    }

    fn paint_glass(&mut self, tela: &Tela, scene: &Scene, canvas: &Canvas, faces: &[Option<ClockFace>]) {
        let Base { sharp, soft } = &self.base;
        let (w, h) = (sharp.w as f32, sharp.h as f32);
        let (x, y) = scene.light_position(w, h);
        let (dx, dy) = (x - w / 2.0, y - h * 0.62);
        let size = dx.hypot(dy).max(1.0);
        self.light = (dx / size, dy / size);
        let glass = Glass { sharp, soft, light: self.light };
        let mut out = sharp.clone();
        for b in &tela.blocos {
            card(&glass, &mut out, b);
        }
        for face in faces.iter().flatten() {
            letters(&glass, &mut out, canvas, face);
        }
        self.glass = out;
    }

    /// Descobre onde há texto, comparando os blocos prontos com o vidro vazio.
    fn find_text(&mut self, tela: &Tela, faces: &[Option<ClockFace>]) {
        let (w, h) = self.size;
        let (across, down) = (w.div_ceil(TILE), h.div_ceil(TILE));
        self.busy = vec![false; across * down];
        for (i, (a, b)) in self.content.px.iter().zip(&self.glass.px).enumerate() {
            if (a[1] - b[1]).abs() > 24.0 {
                self.busy[i / w / TILE * across + i % w / TILE] = true;
            }
        }
        for (face, b) in faces.iter().zip(&tela.blocos) {
            let (Some(face), a) = (face, place(b)) else { continue };
            for y in ((face.baseline - face.size * 0.75).max(0.0) as usize / TILE)..=(face.baseline as usize / TILE).min(down - 1) {
                for x in (a.x as usize / TILE)..=(a.right() as usize / TILE).min(across - 1) {
                    self.busy[y * across + x] = true;
                }
            }
        }
        self.open = (0..w * h).map(|i| !self.busy[i / w / TILE * across + i % w / TILE]).collect();
        for b in tela.blocos.iter().filter(|b| b.fundo != Superficie::Nenhum) {
            let a = place(b);
            for y in a.y as usize..(a.bottom() as usize).min(h) {
                self.open[y * w + a.x as usize..y * w + (a.right() as usize).min(w)].fill(false);
            }
        }
    }

    fn plain(&self, cfg: &Config) -> Canvas {
        let (w, h) = cfg.posicao.size();
        let mut canvas = Canvas::new(w.into(), h.into(), self.fonts.clone());
        canvas.pix.fill(tiny_skia::Color::BLACK);
        canvas
    }

    /// Fica na telinha depois que o programa fecha, para números velhos não parecerem atuais.
    pub fn stopped(&self, cfg: &Config) -> Vec<u16> {
        let mut c = self.plain(cfg);
        let (w, h) = (c.pix.width() as f32, c.pix.height() as f32);
        c.text(w / 2.0, h / 2.0, soft(18.0), Align::Center, "monitor parado");
        to_screen(&Img::from_pixmap(&c.pix))
    }

    /// Imagem para conferir a olho as cores, a posição e as bordas.
    pub fn test_card(&self, cfg: &Config) -> Vec<u16> {
        let mut c = self.plain(cfg);
        let (w, h) = (c.pix.width() as f32, c.pix.height() as f32);
        c.round_rect(area(0.0, 0.0, w, h), 0.0, WHITE, 1.0);
        c.round_rect(area(2.0, 2.0, w - 4.0, h - 4.0), 0.0, BLACK, 1.0);
        c.text(w / 2.0, 34.0, strong(22.0), Align::Center, "ESTE LADO PARA CIMA");
        let bars = [
            ("VERMELHO", Cor(255, 0, 0), WHITE),
            ("VERDE", Cor(0, 255, 0), BLACK),
            ("AZUL", Cor(0, 0, 255), WHITE),
            ("BRANCO", WHITE, BLACK),
        ];
        let height = (h - 60.0) / bars.len() as f32;
        for (i, (name, color, ink)) in bars.into_iter().enumerate() {
            let y = 50.0 + i as f32 * height;
            c.round_rect(area(12.0, y, w - 24.0, height - 6.0), 0.0, color, 1.0);
            let style = crate::draw::Style { color: ink, ..strong(24.0) };
            c.text(w / 2.0, y + height / 2.0 + 6.0, style, Align::Center, name);
        }
        to_screen(&Img::from_pixmap(&c.pix))
    }
}

/// Transforma um quadro da telinha em PNG, com as mesmas cores que ela mostra.
pub fn to_png(pixels: &[u16], width: u16) -> Vec<u8> {
    let height = pixels.len() / usize::from(width);
    let Some(mut pix) = Pixmap::new(width.into(), height as u32) else { return Vec::new() };
    for (out, p) in pix.data_mut().chunks_exact_mut(4).zip(pixels) {
        let full = |v: u16, most: u32| (u32::from(v) * 255 / most) as u8;
        out.copy_from_slice(&[full(p >> 11, 31), full(p >> 5 & 63, 63), full(p & 31, 31), 255]);
    }
    pix.encode_png().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Bloco, Local};
    use crate::data::tests::sample;
    use crate::lcd::Posicao;
    use crate::metrics::clock;

    fn panel() -> Panel {
        Panel::new(std::env::temp_dir().join("telinha-sem-fotos")).unwrap()
    }

    fn inputs<'a>(cfg: &'a Arc<Config>, sample: &'a Sample) -> Inputs<'a> {
        Inputs {
            cfg,
            version: 1,
            sample,
            reading: 1,
            cpu_name: "Ryzen 7 5700X",
            weather: None,
            call: None,
            call_version: 0,
            clock: clock().at_minute(12 * 60),
            full_screen: false,
            programs: &[],
            chosen: None,
        }
    }

    #[test]
    fn cores_puras_continuam_puras() {
        let image = Img { w: 4, h: 1, px: vec![[255.0, 0.0, 0.0], [0.0, 255.0, 0.0], [0.0, 0.0, 255.0], [255.0; 3]] };
        assert_eq!(to_screen(&image), [0xF800, 0x07E0, 0x001F, 0xFFFF]);
    }

    #[test]
    fn cada_tela_aparece_na_hora_certa() {
        let quando = |q| Tela { nome: "x".into(), quando: q, fundo: Fundo::Ceu, gotas: true, blocos: vec![] };
        let cfg = Arc::new(Config {
            revezar: 30,
            telas: vec![
                quando(Quando::Sempre),
                quando(Quando::Discord),
                quando(Quando::Programa { nomes: vec!["CS2".into()] }),
                quando(Quando::TelaCheia),
                quando(Quando::Horario { das: "22:00".into(), ate: "06:00".into() }),
                quando(Quando::Nunca),
            ],
            ..Config::default()
        });
        let s = Sample::default();
        let base = inputs(&cfg, &s);
        assert_eq!(choose(&base), 0);
        let programs = ["explorer.exe".to_string(), "cs2.exe".to_string()];
        assert_eq!(choose(&Inputs { programs: &programs, ..inputs(&cfg, &s) }), 2);
        assert_eq!(choose(&Inputs { full_screen: true, ..inputs(&cfg, &s) }), 3);
        let call = Call::default();
        assert_eq!(choose(&Inputs { call: Some(&call), full_screen: true, ..inputs(&cfg, &s) }), 1);
        for (minute, expected) in [(23 * 60, 4), (5 * 60 + 59, 4), (6 * 60, 0), (21 * 60 + 59, 0)] {
            assert_eq!(choose(&Inputs { clock: clock().at_minute(minute), ..inputs(&cfg, &s) }), expected);
        }
        assert_eq!(choose(&Inputs { chosen: Some(5), ..inputs(&cfg, &s) }), 5);
        assert_eq!(choose(&Inputs { chosen: Some(99), ..inputs(&cfg, &s) }), 0);
    }

    #[test]
    fn telas_sempre_se_revezam() {
        let mut cfg = Config::default();
        cfg.telas.truncate(1);
        cfg.telas.push(cfg.telas[0].clone());
        let (cfg, s) = (Arc::new(cfg), Sample::default());
        let mut now = inputs(&cfg, &s);
        now.clock.unix = 30.0 * 1000.0;
        assert_eq!(choose(&now), 0);
        now.clock.unix += 30.0;
        assert_eq!(choose(&now), 1);
    }

    /// Todos os blocos, em todos os tamanhos, com e sem dados: nada pode derrubar o programa.
    #[test]
    fn todo_bloco_cabe_em_qualquer_tamanho() {
        use Tipo::*;
        let all = [Anel, Barra, Numero, Grafico, Resumo, Texto, Relogio, Clima, Previsao, Sol, Discos, Nucleos, Rede, Fotos, Call];
        let (full, empty) = (sample(), Sample::default());
        let weather = Weather::pretend("temporal", None).unwrap();
        let people = crate::discord::Call::pretend(1);
        let mut panel = panel();
        let mut version = 0;
        for (w, h) in [(2, 1), (2, 2), (3, 8), (6, 6), (12, 3), (24, 2), (24, 16)] {
            let blocos = all.iter().map(|&tipo| Bloco {
                tipo,
                w,
                h,
                dado: "cpu.uso".into(),
                extras: vec!["gpu.temp".into(), "ram.usada".into(), "nada".into()],
                texto: "Um texto {cpu.uso}\ncom duas linhas".into(),
                com_segundos: h > 3,
                ..Bloco::default()
            });
            let tela = Tela { nome: "x".into(), quando: Quando::Sempre, fundo: Fundo::Ceu, gotas: true, blocos: blocos.collect() };
            let cfg = Arc::new(Config { telas: vec![tela], ..Config::default() });
            for with_data in [true, false] {
                version += 1;
                let mut i = inputs(&cfg, if with_data { &full } else { &empty });
                (i.version, i.reading) = (version, version);
                if with_data {
                    (i.weather, i.call) = (Some(&weather), Some(&people));
                }
                assert_eq!(panel.render(&i, 0.1).pixels.len(), 480 * 320);
            }
        }
    }

    #[test]
    fn so_a_chuva_se_mexe_entre_duas_leituras() {
        let cfg = Arc::new(Config::default());
        let (s, weather) = (sample(), Weather::pretend("chuva", None));
        let mut panel = panel();
        let mut i = inputs(&cfg, &s);
        i.weather = weather.as_ref();
        for _ in 0..300 {
            panel.render(&i, 0.1);
        }
        let mut busiest = 0;
        let mut before = panel.render(&i, 0.1);
        for _ in 0..50 {
            let after = panel.render(&i, 0.1);
            assert_eq!(after.pace, 10.0);
            let changed = before.pixels.iter().zip(&after.pixels).filter(|(a, b)| a != b).count();
            busiest = busiest.max(changed);
            before = after;
        }
        assert!(busiest > 0, "a chuva está parada");
        assert!(busiest * 2 < crate::lcd::BYTES_PER_SECOND / 10, "{busiest} pontos não cabem no cabo");
    }

    #[test]
    fn o_ceu_so_e_refeito_a_cada_minuto() {
        let (cfg, s) = (Arc::new(Config::default()), sample());
        let mut panel = panel();
        let mut i = inputs(&cfg, &s);
        i.clock.unix = (i.clock.unix / 60.0).floor() * 60.0;
        panel.render(&i, 0.1);
        let first = panel.base_key.clone();
        i.clock.unix += 59.0;
        panel.render(&i, 0.1);
        assert_eq!(panel.base_key, first);
        i.clock.unix += 1.0;
        panel.render(&i, 0.1);
        assert_ne!(panel.base_key, first);
    }

    #[test]
    fn alerta_de_uso_so_aparece_quando_persiste() {
        let cfg = Arc::new(Config::default());
        let busy = Sample { cpu: Some(99.0), ..sample() };
        let mut panel = panel();
        for reading in 1..=5 {
            assert!(!panel.high.contains("cpu.uso"), "avisou cedo demais");
            panel.render(&Inputs { reading, ..inputs(&cfg, &busy) }, 1.0);
        }
        assert!(panel.high.contains("cpu.uso") && panel.high.contains("disco.h.uso"));
        assert!(!panel.high.contains("disco.d.uso"));
        panel.render(&Inputs { reading: 6, ..inputs(&cfg, &sample()) }, 1.0);
        assert!(!panel.high.contains("cpu.uso"));
        assert_eq!(panel.history["cpu.uso"].len(), 6);
    }

    #[test]
    fn o_bloco_de_cima_esconde_o_de_baixo() {
        let block = |dado: &str, titulo: &str| Bloco {
            tipo: Tipo::Barra,
            w: 12,
            h: 3,
            dado: dado.into(),
            titulo: Some(titulo.into()),
            ..Bloco::default()
        };
        // O bloco de baixo muda. Coberto por outro igual, a mudança quase não aparece.
        let changed = |covered: bool, below: [&str; 2]| {
            let draw = |title: &str| {
                let mut blocos = vec![block("ram.uso", title)];
                if covered {
                    blocos.push(block("cpu.uso", "Em cima"));
                }
                let tela = Tela { nome: "x".into(), quando: Quando::Sempre, fundo: Fundo::Ceu, gotas: false, blocos };
                let cfg = Arc::new(Config { telas: vec![tela], ..Config::default() });
                panel().render(&inputs(&cfg, &sample()), 0.1).pixels
            };
            let strong = |(a, b): &(u16, u16)| (a >> 5 & 63).abs_diff(b >> 5 & 63) > 12;
            draw(below[0]).into_iter().zip(draw(below[1])).filter(strong).count()
        };
        let (alone, covered) = (changed(false, ["MMMMMM", "iiii"]), changed(true, ["MMMMMM", "iiii"]));
        // Só a borda, que entorta a imagem de trás como uma lente, ainda mostra um resto.
        assert!(alone > 100 && covered * 10 < alone, "sozinho {alone}, coberto {covered}");
    }

    #[test]
    fn a_noite_a_telinha_escurece() {
        let cfg = Arc::new(Config { brilho: 60, brilho_noite: 10, ..Config::default() });
        let s = sample();
        let mut panel = panel();
        let mut at = |hour: u32| {
            let mut i = inputs(&cfg, &s);
            i.clock = clock().at_minute(hour * 60);
            panel.render(&i, 0.1).brightness
        };
        assert_eq!((at(12), at(0)), (60, 10));
    }

    #[test]
    fn gira_para_ficar_em_pe() {
        let mut cfg = Config { posicao: Posicao::EmPe, ..Config::default() };
        cfg.telas[0].blocos.clear();
        let (cfg, s) = (Arc::new(cfg), sample());
        assert_eq!(panel().render(&inputs(&cfg, &s), 0.1).pixels.len(), 480 * 320);
    }

    /// As imagens da página do projeto, só com dados de exemplo:
    /// `cargo test desenha_as_imagens -- --ignored`.
    #[test]
    #[ignore]
    fn desenha_as_imagens_do_projeto() {
        use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
        let models: Vec<serde_json::Value> = serde_json::from_str(crate::config::MODELS).unwrap();
        let draw = |(model, minute, weather): (&str, u32, &str)| {
            let tela = models.iter().find(|m| m["id"] == model).unwrap()["tela"].clone();
            let local = Local { nome: "São Paulo".into(), regiao: String::new(), lat: -23.55, lon: -46.64 };
            let telas = vec![serde_json::from_value(tela).unwrap()];
            let cfg = Arc::new(Config { telas, local: Some(local), ..Config::default() });
            let (weather, call) = (Weather::pretend(weather, None), Call::pretend(1));
            let (mut panel, mut sample, mut frame) = (panel(), sample(), None);
            for step in 0..400u64 {
                // Um uso que sobe e desce, para os gráficos terem o que mostrar.
                let wave = |speed: f32, size: f32| (step as f32 * speed).sin() * size;
                let usage = 62.0 + wave(0.21, 14.0) + wave(0.73, 9.0);
                sample.cpu = Some(31.0 + wave(0.17, 11.0) + wave(0.61, 7.0));
                sample.gpu.as_mut().unwrap().usage = Some(usage);
                sample.net = Some((2.1e6 + wave(0.33, 1.6e6), 3.2e5 + wave(0.5, 2.1e5)));
                let now = Inputs {
                    reading: step.min(90),
                    weather: weather.as_ref(),
                    call: Some(&call),
                    clock: clock().at_minute(minute),
                    chosen: Some(0),
                    ..inputs(&cfg, &sample)
                };
                frame = Some(panel.render(&now, 0.1));
            }
            Pixmap::decode_png(&to_png(&frame.unwrap().pixels, 480)).unwrap()
        };
        for (file, shots) in [
            ("dia", [("ceu", 325, "limpo"), ("ceu", 720, "limpo"), ("ceu", 1125, "nuvens"), ("ceu", 1320, "limpo")]),
            ("telas", [("call", 1080, "chuva"), ("jogo", 1410, "temporal"), ("completo", 960, "nublado"), ("previsao", 920, "chuva")]),
        ] {
            let mut sheet = Pixmap::new(976, 656).unwrap();
            for (n, shot) in shots.into_iter().enumerate() {
                let place = Transform::from_translate((n % 2 * 496) as f32, (n / 2 * 336) as f32);
                let smooth = PixmapPaint { quality: FilterQuality::Nearest, ..Default::default() };
                sheet.draw_pixmap(0, 0, draw(shot).as_ref(), &smooth, place, None);
            }
            sheet.save_png(format!("{}/imagens/{file}.png", env!("CARGO_MANIFEST_DIR"))).unwrap();
        }
    }
}
