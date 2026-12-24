//! O céu vivo: a cor acompanha a altura do sol, com nuvens, lua, estrelas e morros.

use crate::img::{fbm, lerp, luma, mix, saturate, scale, screen, smoothstep, Img, Rgb, Rng, WHITE};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    /// Altura do sol em graus. Negativa quando ele está abaixo do horizonte.
    pub sun: f32,
    /// Caminho do sol: 0 no nascer, 1 no pôr.
    pub day: f32,
    /// Caminho da lua: 0 no pôr do sol, 1 no nascer.
    pub night: f32,
    /// Fase da lua: 0 nova, 0,5 cheia, 1 nova de novo.
    pub moon: f32,
    /// Daqui em diante, tudo de 0 a 1.
    pub clouds: f32,
    pub rain: f32,
    pub fog: f32,
    pub storm: bool,
    pub snow: bool,
    /// Quanto as nuvens já andaram com o vento.
    pub drift: f32,
}

/// Altura do sol e as cores do céu no alto, no meio e no horizonte.
const PALETTE: [(f32, [Rgb; 3]); 9] = [
    (-16.0, [[3.0, 6.0, 20.0], [8.0, 16.0, 42.0], [20.0, 32.0, 68.0]]),
    (-9.0, [[9.0, 15.0, 44.0], [26.0, 32.0, 78.0], [66.0, 58.0, 106.0]]),
    (-4.0, [[20.0, 32.0, 82.0], [76.0, 62.0, 122.0], [206.0, 112.0, 104.0]]),
    (0.0, [[34.0, 60.0, 124.0], [138.0, 98.0, 142.0], [252.0, 146.0, 88.0]]),
    (4.0, [[40.0, 82.0, 154.0], [150.0, 132.0, 160.0], [255.0, 182.0, 108.0]]),
    (10.0, [[34.0, 94.0, 172.0], [108.0, 156.0, 200.0], [246.0, 210.0, 162.0]]),
    (20.0, [[24.0, 90.0, 176.0], [68.0, 144.0, 212.0], [168.0, 208.0, 232.0]]),
    (45.0, [[16.0, 80.0, 170.0], [48.0, 130.0, 208.0], [136.0, 194.0, 232.0]]),
    (90.0, [[14.0, 76.0, 168.0], [44.0, 126.0, 206.0], [130.0, 190.0, 232.0]]),
];

fn palette(sun: f32) -> [Rgb; 3] {
    let next = PALETTE.iter().position(|(at, _)| *at > sun).unwrap_or(PALETTE.len() - 1).max(1);
    let ((from, a), (to, b)) = (PALETTE[next - 1], PALETTE[next]);
    let t = ((sun - from) / (to - from)).clamp(0.0, 1.0);
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

impl Scene {
    /// Quanto está claro lá fora: 0 à noite, 1 de dia.
    pub fn light(&self) -> f32 {
        smoothstep(-9.0, 10.0, self.sun)
    }

    fn sun_color(&self) -> Rgb {
        let high = smoothstep(0.0, 22.0, self.sun);
        mix([255.0, 138.0, 62.0], [255.0, 246.0, 224.0], high)
    }

    fn is_night(&self) -> bool {
        self.sun < -3.0
    }

    /// Onde o sol, ou a lua à noite, aparece na tela.
    pub fn light_position(&self, w: f32, h: f32) -> (f32, f32) {
        if self.is_night() {
            let p = self.night.clamp(0.0, 1.0);
            (w * lerp(0.12, 0.88, p), h * (0.5 - 0.34 * (p * std::f32::consts::PI).sin()))
        } else {
            let height = (self.sun.max(0.0) / 90.0).powf(0.55);
            (w * lerp(0.08, 0.92, self.day.clamp(0.0, 1.0)), h * (0.84 - 0.68 * height) - self.sun.min(0.0) * 5.0)
        }
    }

    pub fn render(&self, w: usize, h: usize) -> Img {
        let mut img = Img::new(w, h, [0.0; 3]);
        let (fw, fh) = (w as f32, h as f32);
        let light = self.light();
        let cover = self.clouds.clamp(0.0, 1.0);
        // À noite o temporal escurece menos, senão a telinha vira um quadro preto.
        let gloom = (self.rain * 0.5 + if self.storm { 0.3 } else { 0.0 }).min(0.75) * lerp(0.3, 1.0, light);
        let horizon = fh * 0.9;

        let mut colors = palette(self.sun);
        if self.day < 0.5 {
            // O amanhecer é mais rosado que o entardecer.
            let pink = smoothstep(12.0, 2.0, self.sun) * smoothstep(-10.0, -2.0, self.sun);
            colors[2] = mix(colors[2], [255.0, 164.0, 158.0], pink * 0.45);
        }
        let closed = smoothstep(0.45, 1.0, cover);
        let gray = [[70.0, 84.0, 104.0], [108.0, 122.0, 140.0], [150.0, 162.0, 174.0]];
        let night_gray = [[19.0, 25.0, 44.0], [34.0, 42.0, 66.0], [58.0, 66.0, 96.0]];
        for i in 0..3 {
            let mut cloudy = mix(night_gray[i], gray[i], light);
            // Mesmo fechado, o fim de tarde deixa um pouco de cor.
            cloudy = mix(cloudy, colors[i], 0.22);
            colors[i] = scale(mix(colors[i], cloudy, closed * 0.92), 1.0 - gloom * 0.42);
        }
        let [top, mid, low] = colors;
        let bend: Rgb = std::array::from_fn(|i| 2.0 * mid[i] - 0.5 * (top[i] + low[i]));

        let (lx, ly) = self.light_position(fw, fh);
        let sun = self.sun_color();
        let warm = smoothstep(16.0, 0.0, self.sun);
        let veil = 1.0 - closed * 0.85;
        let visible = if self.is_night() { 0.0 } else { smoothstep(-3.0, 0.5, self.sun) };
        let glow_size = lerp(70.0, 150.0, warm);

        let (bright, dark) = self.cloud_colors(light, warm, mid, gloom);
        let drift = self.drift;
        for y in 0..h {
            let fy = y as f32;
            let t = (fy / horizon).min(1.0);
            let sky: Rgb = std::array::from_fn(|i| {
                (1.0 - t) * (1.0 - t) * top[i] + 2.0 * t * (1.0 - t) * bend[i] + t * t * low[i]
            });
            // As nuvens formam um teto visto de baixo: perto do horizonte ficam menores.
            let depth = 1.0 / (0.30 + (1.0 - t) * 0.95);
            for x in 0..w {
                let fx = x as f32;
                let mut c = sky;
                if visible > 0.0 {
                    let d = (fx - lx).hypot(fy - ly);
                    c = screen(c, sun, (-d / glow_size).exp() * lerp(0.62, 0.8, warm) * visible * veil);
                    c = screen(c, sun, (-d / 24.0).exp() * 0.8 * visible * veil);
                    let disc = smoothstep(17.5, 15.5, d);
                    c = mix(c, mix(sun, WHITE, 0.7), disc * visible * (1.0 - closed));
                }
                if cover > 0.02 {
                    let (u, v) = ((fx - fw / 2.0) * 0.0105 * depth + drift, depth * 2.3);
                    let shape = fbm(u, v, 5, 7);
                    let edge = lerp(0.66, 0.16, cover);
                    let density = smoothstep(edge, edge + 0.24, shape) * smoothstep(0.0, 0.12, cover);
                    if density > 0.0 {
                        let (tx, ty) = ((lx - fx) / fw, (ly - fy) / fh);
                        let size = tx.hypot(ty).max(0.05);
                        let lit = shape - fbm(u + tx / size * 0.16, v + ty / size * 0.16, 4, 7);
                        let lit = (0.55 + lit * 2.6 - (density - 0.5) * 0.35).clamp(0.0, 1.0);
                        c = mix(c, mix(dark, bright, lit), density * lerp(0.86, 0.95, closed));
                    }
                }
                img.px[y * w + x] = c;
            }
        }
        if self.is_night() || self.sun < 0.0 {
            self.stars(&mut img, horizon, cover);
        }
        if self.is_night() {
            self.moon(&mut img, lx, ly, 1.0 - closed);
        }
        self.hills(&mut img, low, light, warm, gloom);
        if self.fog > 0.0 {
            let mist = mix([34.0, 40.0, 54.0], [186.0, 194.0, 202.0], light);
            for (i, c) in img.px.iter_mut().enumerate() {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let wave = fbm(x * 0.008 + drift, y * 0.018, 3, 41);
                let amount = self.fog * (0.35 + 0.5 * y / fh) * (0.6 + 0.8 * wave);
                *c = mix(*c, mist, amount.clamp(0.0, 0.9));
            }
        }
        img
    }

    fn cloud_colors(&self, light: f32, warm: f32, mid: Rgb, gloom: f32) -> (Rgb, Rgb) {
        let sunset = warm * smoothstep(-8.0, -1.0, self.sun);
        let bright = mix([58.0, 68.0, 96.0], WHITE, light);
        let bright = mix(bright, [255.0, 176.0, 138.0], sunset * 0.8);
        let dark = mix([14.0, 18.0, 32.0], [132.0, 150.0, 174.0], light);
        let dark = mix(dark, [104.0, 78.0, 118.0], sunset * 0.7);
        let closed = smoothstep(0.55, 1.0, self.clouds);
        // Céu fechado tem pouco contraste entre as nuvens.
        let bright = mix(bright, scale(mid, 1.16), closed * 0.86);
        let dark = mix(dark, scale(mid, 0.74), closed * 0.8);
        (scale(bright, 1.0 - gloom * 0.35), scale(dark, 1.0 - gloom * 0.5))
    }

    fn stars(&self, img: &mut Img, horizon: f32, cover: f32) {
        let shown = smoothstep(-5.0, -13.0, self.sun) * (1.0 - smoothstep(0.1, 0.75, cover));
        if shown <= 0.0 {
            return;
        }
        for star in stars(img.w, img.h) {
            let fade = 1.0 - smoothstep(horizon * 0.5, horizon, star.y as f32);
            star.draw(img, shown * fade);
        }
    }

    fn moon(&self, img: &mut Img, cx: f32, cy: f32, shown: f32) {
        const R: f32 = 17.0;
        // Parte iluminada: o limite entre claro e escuro é meia elipse que atravessa o disco.
        let edge = (self.moon * std::f32::consts::TAU).cos();
        let full = 1.0 - (self.moon - 0.5).abs() * 2.0;
        for y in 0..img.h {
            for x in 0..img.w {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let d = dx.hypot(dy);
                if d > 190.0 {
                    continue;
                }
                let c = &mut img.px[y * img.w + x];
                *c = screen(*c, [150.0, 172.0, 220.0], (-d / 42.0).exp() * (0.12 + 0.4 * full) * shown);
                let disc = smoothstep(R + 0.7, R - 0.7, d);
                if disc > 0.0 {
                    let limit = (1.0 - (dy / R).powi(2)).max(0.0).sqrt() * edge;
                    let side = if self.moon < 0.5 { dx / R - limit } else { -dx / R - limit };
                    let lit = smoothstep(-0.10, 0.10, side);
                    let seas = fbm(dx * 0.11 + 9.0, dy * 0.11 + 4.0, 4, 23);
                    let ground = lerp(178.0, 250.0, smoothstep(0.3, 0.62, seas));
                    let rim = 1.0 - 0.22 * (d / R).powi(4);
                    let moon = mix(scale(*c, 1.12), scale([1.0, 0.985, 0.94], ground * rim), lit);
                    *c = mix(*c, moon, disc * shown);
                }
            }
        }
    }

    /// Três linhas de morros. Quanto mais longe, mais da cor do horizonte.
    fn hills(&self, img: &mut Img, low: Rgb, light: f32, warm: f32, gloom: f32) {
        let near = mix([4.0, 7.0, 16.0], [20.0, 52.0, 58.0], light);
        let near = mix(near, [38.0, 26.0, 50.0], warm * smoothstep(-8.0, 0.0, self.sun) * 0.75);
        let near = scale(near, 1.0 - gloom * 0.3);
        let haze = saturate(low, 0.8);
        for (layer, (base, height, width, depth)) in
            [(0.80, 40.0, 0.0085, 0.42), (0.875, 30.0, 0.0125, 0.68), (0.95, 22.0, 0.019, 0.9)]
                .into_iter()
                .enumerate()
        {
            let seed = 100 + layer as u32 * 10;
            for x in 0..img.w {
                let shape = fbm(x as f32 * width + 3.7 * layer as f32, 0.5, 4, seed);
                let ridge = img.h as f32 * base - (shape - 0.42) * height * 2.1;
                for y in (ridge.max(0.0) as usize)..img.h {
                    let into = y as f32 - ridge;
                    let mist = 0.30 * smoothstep(0.0, 55.0, into);
                    let color = mix(mix(haze, near, depth), haze, mist * (1.0 - depth * 0.5));
                    let c = &mut img.px[y * img.w + x];
                    *c = mix(*c, color, (into + 0.5).clamp(0.0, 1.0));
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Star {
    pub x: usize,
    pub y: usize,
    pub glow: f32,
    color: Rgb,
}

impl Star {
    pub fn draw(&self, img: &mut Img, amount: f32) {
        let a = self.glow * amount;
        let mut dot = |x: usize, y: usize, a: f32| {
            if x < img.w && y < img.h {
                let c = &mut img.px[y * img.w + x];
                *c = screen(*c, self.color, a);
            }
        };
        dot(self.x, self.y, a);
        if self.glow > 0.62 {
            for (dx, dy) in [(0, 1), (2, 1), (1, 0), (1, 2)] {
                dot(self.x + dx - 1, self.y + dy - 1, a * 0.34);
            }
        }
    }
}

/// As estrelas ficam sempre no mesmo lugar.
pub fn stars(w: usize, h: usize) -> impl Iterator<Item = Star> {
    let mut rng = Rng(0x57A2_1D05);
    (0..170).map(move |_| {
        let (x, y) = (1.0 + rng.next() * (w as f32 - 3.0), 1.0 + rng.next() * (h as f32 - 3.0));
        let glow = 0.16 + 0.84 * rng.next().powi(4);
        let color = mix([188.0, 208.0, 255.0], [255.0, 236.0, 210.0], rng.next());
        Star { x: x as usize, y: y as usize, glow, color }
    })
}

/// Dá a uma foto a luz da hora: quente no fim da tarde, escura e azulada à noite.
pub fn grade(photo: &Img, scene: &Scene) -> Img {
    let light = scene.light();
    let warm = smoothstep(14.0, 2.0, scene.sun) * smoothstep(-9.0, -1.0, scene.sun);
    let tint = mix([0.26, 0.32, 0.50], [1.0, 1.0, 1.0], light);
    let tint = mix(tint, [1.02, 0.82, 0.66], warm * 0.7);
    let dull = 1.0 - scene.clouds * 0.25 - scene.rain * 0.2;
    let dim = 1.0 - scene.rain * 0.22 - scene.clouds * 0.06;
    let px = photo.px.iter().map(|&c| {
        let c = saturate(c, dull);
        std::array::from_fn(|i| (c[i] * tint[i] * dim).clamp(0.0, 255.0))
    });
    Img { w: photo.w, h: photo.h, px: px.collect() }
}

/// Claridade média de um pedaço da imagem, para escolher o quanto escurecer o vidro.
pub fn brightness(img: &Img, x: usize, y: usize, w: usize, h: usize) -> f32 {
    let (mut sum, mut n) = (0.0, 0);
    for y in (y..(y + h).min(img.h)).step_by(4) {
        for x in (x..(x + w).min(img.w)).step_by(4) {
            sum += luma(img.px[y * img.w + x]);
            n += 1;
        }
    }
    sum / n.max(1) as f32
}
