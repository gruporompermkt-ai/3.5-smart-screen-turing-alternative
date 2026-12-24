//! Movimentos do céu: raios no temporal, estrelas que piscam, estrela cadente e neve.
//!
//! Tudo aqui mexe em poucos pontos por vez, porque o cabo da telinha é lento.

use crate::draw::{area, Area};
use crate::img::{screen, smoothstep, Img, Rgb, Rng, WHITE};
use crate::sky::{stars, Scene, Star};

const FLAKES: usize = 16;

struct Flake {
    x: f32,
    y: f32,
    r: f32,
    sway: f32,
}

pub struct Effects {
    rng: Rng,
    time: f32,
    /// Segundos até o próximo raio e até a próxima estrela cadente.
    next_bolt: f32,
    next_meteor: f32,
    bolt: Option<(f32, Vec<(f32, f32)>)>,
    meteor: Option<(f32, f32, f32)>,
    flakes: Vec<Flake>,
    twinkling: Vec<Star>,
}

impl Effects {
    pub fn new(w: usize, h: usize) -> Self {
        let bright = stars(w, h).filter(|s| s.glow > 0.5 && (s.y as f32) < h as f32 * 0.6);
        Effects {
            rng: Rng(0x7A31_44C9),
            time: 0.0,
            next_bolt: 2.0,
            next_meteor: 20.0,
            bolt: None,
            meteor: None,
            flakes: Vec::new(),
            twinkling: bright.take(14).collect(),
        }
    }

    /// Quantos quadros por segundo a cena pede.
    pub fn pace(&self, scene: &Scene) -> f32 {
        match () {
            _ if scene.storm || scene.snow || self.meteor.is_some() => 10.0,
            _ if Self::starry(scene) > 0.0 => 5.0,
            _ => 1.0,
        }
    }

    fn starry(scene: &Scene) -> f32 {
        smoothstep(-6.0, -13.0, scene.sun) * (1.0 - smoothstep(0.1, 0.6, scene.clouds))
    }

    /// Desenha em `out` só onde `open` é verdadeiro: o céu que não está atrás de um cartão.
    /// Guarda em `moved` as áreas que mudam.
    pub fn draw(&mut self, scene: &Scene, dt: f32, open: &[bool], out: &mut Img, moved: &mut Vec<Area>) {
        self.time += dt;
        let (w, h) = (out.w as f32, out.h as f32);
        let mut light = |out: &mut Img, a: Area, glow: &dyn Fn(f32, f32) -> (Rgb, f32)| {
            for y in (a.y.max(0.0) as usize)..(a.bottom().max(0.0) as usize).min(out.h) {
                for x in (a.x.max(0.0) as usize)..(a.right().max(0.0) as usize).min(out.w) {
                    let i = y * out.w + x;
                    if open[i] {
                        let (color, amount) = glow(x as f32, y as f32);
                        out.px[i] = screen(out.px[i], color, amount);
                    }
                }
            }
            moved.push(a);
        };

        let starry = Self::starry(scene);
        if starry > 0.0 {
            for (i, star) in self.twinkling.iter().enumerate() {
                // Em degraus, para cada estrela mudar poucas vezes por segundo.
                let wave = (self.time * (1.1 + i as f32 * 0.17) + i as f32 * 1.7).sin();
                let level = ((wave * 0.5 + 0.5) * 3.0).round() / 3.0;
                let (sx, sy) = (star.x as f32, star.y as f32);
                light(out, area(sx - 2.0, sy - 2.0, 5.0, 5.0), &|x, y| {
                    let d = (x - sx).abs() + (y - sy).abs();
                    ([220.0, 230.0, 255.0], level * starry * (1.0 - d * 0.36).max(0.0))
                });
            }
            self.next_meteor -= dt;
            if self.next_meteor <= 0.0 {
                self.next_meteor = self.rng.range(70.0, 200.0);
                self.meteor = Some((0.0, self.rng.range(0.25, 0.95) * w, self.rng.range(0.02, 0.2) * h));
            }
        }
        if let Some((age, x0, y0)) = &mut self.meteor {
            *age += dt;
            let (dx, dy) = (-0.9, 0.44);
            let head = *age * 260.0;
            let (hx, hy) = (*x0 + dx * head, *y0 + dy * head);
            let fade = 1.0 - *age / 1.1;
            for step in 0..9 {
                // A cauda em pedaços: um retângulo só, na diagonal, seria grande demais.
                let back = step as f32 * 8.0;
                let (cx, cy) = (hx - dx * back, hy - dy * back);
                let strength = fade * (1.0 - step as f32 / 9.0);
                light(out, area(cx - 6.0, cy - 5.0, 12.0, 10.0), &|x, y| {
                    let along = ((x - cx) * dx + (y - cy) * dy).abs();
                    let across = ((x - cx) * dy - (y - cy) * dx).abs();
                    let inside = if along <= 4.0 { 1.0 } else { 0.0 };
                    ([225.0, 236.0, 255.0], strength * inside * (1.3 - across * 0.8).max(0.0))
                });
            }
            if fade <= 0.0 {
                self.meteor = None;
            }
        }

        if scene.storm {
            self.next_bolt -= dt;
            if self.next_bolt <= 0.0 {
                self.next_bolt = self.rng.range(7.0, 22.0);
                self.bolt = Some((0.0, self.path(w, h)));
            }
        } else {
            self.bolt = None;
        }
        if let Some((age, path)) = &mut self.bolt {
            // Clareia, apaga e volta mais fraco, como um raio de verdade.
            let power = match *age {
                t if t < 0.14 => 1.0,
                t if t < 0.26 => 0.12,
                t if t < 0.42 => 0.7,
                _ => 0.0,
            };
            *age += dt;
            if power > 0.0 {
                let (x, _) = path[0];
                light(out, area(x - 70.0, 0.0, 140.0, 48.0), &|px, py| {
                    let d = ((px - x) / 70.0).hypot(py / 48.0);
                    ([196.0, 206.0, 255.0], power * 0.55 * (1.0 - d).max(0.0))
                });
                for pair in path.windows(2) {
                    let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                    let bounds = area(x0.min(x1) - 5.0, y0.min(y1), (x1 - x0).abs() + 10.0, y1 - y0 + 1.0);
                    light(out, bounds, &|px, py| {
                        let t = ((py - y0) / (y1 - y0).max(1.0)).clamp(0.0, 1.0);
                        let d = (px - (x0 + (x1 - x0) * t)).abs();
                        (WHITE, power * ((1.7 - d).clamp(0.0, 1.0) + 0.3 * (1.0 - d / 5.0).max(0.0)))
                    });
                }
            } else {
                self.bolt = None;
            }
        }

        if scene.snow && self.flakes.is_empty() {
            for _ in 0..FLAKES {
                let (x, y) = (self.rng.next() * w, self.rng.next() * h);
                self.flakes.push(Flake { x, y, r: self.rng.range(1.2, 2.8), sway: self.rng.range(0.0, 6.28) });
            }
        } else if !scene.snow {
            self.flakes.clear();
        }
        for flake in &mut self.flakes {
            flake.y += dt * (9.0 + flake.r * 7.0);
            if flake.y > h + 4.0 {
                (flake.x, flake.y) = (self.rng.next() * w, -4.0);
            }
            let x = flake.x + (self.time * 0.8 + flake.sway).sin() * 5.0;
            let (y, r) = (flake.y, flake.r);
            light(out, area(x - 4.0, y - 4.0, 8.0, 8.0), &|px, py| {
                (WHITE, 0.9 * (r + 0.5 - (px - x).hypot(py - y)).clamp(0.0, 1.0))
            });
        }
    }

    /// Caminho quebrado de um raio, das nuvens até o meio da tela.
    fn path(&mut self, w: f32, h: f32) -> Vec<(f32, f32)> {
        let mut at = (self.rng.range(0.12, 0.88) * w, 0.0);
        let end = h * self.rng.range(0.42, 0.62);
        let lean = self.rng.range(-0.5, 0.5);
        let mut path = vec![at];
        while at.1 < end {
            let down = self.rng.range(8.0, 20.0);
            at = (at.0 + down * lean + self.rng.range(-9.0, 9.0), at.1 + down);
            path.push(at);
        }
        path
    }
}
