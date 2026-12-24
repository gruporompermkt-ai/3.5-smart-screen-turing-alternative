//! Gotas no vidro da telinha: as pequenas ficam paradas, as grandes escorrem e deixam rastro.
//!
//! Só os pontos em volta de uma gota que se move mudam de um quadro para o outro. É isso que
//! permite animar a chuva pelo cabo lento da telinha.

use crate::draw::{area, Area};
use crate::img::{mix, scale, screen, smoothstep, Img, Rgb, Rng, WHITE};

/// Gotas paradas na tela inteira com chuva forte.
const MOST_BEADS: f32 = 260.0;
const MOST_RUNNERS: usize = 3;

#[derive(Clone, Copy, Debug)]
struct Bead {
    x: f32,
    y: f32,
    r: f32,
    /// Deixa cada gota com um contorno um pouco diferente.
    shape: f32,
}

#[derive(Debug)]
struct Runner {
    bead: Bead,
    speed: f32,
    goal: f32,
    /// Segundos até mudar de velocidade: a gota gruda, solta e acelera.
    change: f32,
    trail: f32,
}

pub struct Rain {
    rng: Rng,
    beads: Vec<Bead>,
    runners: Vec<Runner>,
    arriving: f32,
    drying: f32,
    next_runner: f32,
}

/// Uma gota encosta em algum texto.
fn over(busy: &impl Fn(f32, f32) -> bool, x: f32, y: f32, r: f32) -> bool {
    [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].iter().any(|(dx, dy)| busy(x + dx, y + dy))
}

impl Rain {
    pub fn new() -> Self {
        Rain {
            rng: Rng(0x2F6E_2B1D),
            beads: Vec::new(),
            runners: Vec::new(),
            arriving: 0.0,
            drying: 0.0,
            next_runner: 1.0,
        }
    }

    pub fn is_dry(&self) -> bool {
        self.beads.is_empty() && self.runners.is_empty()
    }

    /// Avança `dt` segundos. `busy` diz onde há texto: ali só caem gotas pequenas.
    pub fn step(&mut self, dt: f32, amount: f32, w: f32, h: f32, busy: impl Fn(f32, f32) -> bool) {
        let goal = (amount.clamp(0.0, 1.0) * MOST_BEADS) as usize;
        // Em uns 25 segundos a tela fica molhada. Para secar, leva um minuto.
        self.arriving = (self.arriving + dt * goal as f32 / 25.0).min(40.0);
        while self.arriving >= 1.0 {
            self.arriving -= 1.0;
            if self.beads.len() < goal {
                self.land(w, h, &busy);
            }
        }
        if self.beads.len() > goal {
            self.drying += dt * MOST_BEADS / 60.0;
            while self.drying >= 1.0 && !self.beads.is_empty() {
                self.drying -= 1.0;
                let gone = (self.rng.next() * self.beads.len() as f32) as usize;
                self.beads.swap_remove(gone);
            }
        }

        self.next_runner -= dt;
        if goal > 0 && self.next_runner <= 0.0 && self.runners.len() < MOST_RUNNERS {
            self.next_runner = self.rng.range(0.6, 3.2) / amount.max(0.25);
            self.start_runner(w, h);
        }
        for i in (0..self.runners.len()).rev() {
            if !self.run(i, dt, h, &busy) {
                self.runners.swap_remove(i);
            }
        }
    }

    fn land(&mut self, w: f32, h: f32, busy: &impl Fn(f32, f32) -> bool) {
        let (x, y) = (self.rng.next() * w, self.rng.next() * h);
        let mut r = 1.0 + 6.2 * self.rng.next().powi(5);
        if over(busy, x, y, r) {
            if self.rng.next() < 0.7 {
                return;
            }
            r = r.min(1.3);
        }
        let shape = self.rng.range(0.0, 6.28);
        if self.beads.iter().all(|b| (b.x - x).hypot(b.y - y) > b.r + r + 0.6) {
            self.beads.push(Bead { x, y, r, shape });
        }
    }

    /// Uma gota parada fica pesada e desce, ou uma nova entra por cima.
    fn start_runner(&mut self, w: f32, h: f32) {
        let heavy = self.beads.iter().position(|b| b.r > 4.0 && b.y < h * 0.6);
        let bead = match heavy.filter(|_| self.rng.next() < 0.6) {
            Some(i) => self.beads.swap_remove(i),
            None => {
                let (x, shape) = (self.rng.range(8.0, w - 8.0), self.rng.range(0.0, 6.28));
                Bead { x, y: -8.0, r: 6.0, shape }
            }
        };
        let r = self.rng.range(5.5, 8.0);
        self.runners.push(Runner { bead: Bead { r, ..bead }, speed: 0.0, goal: 40.0, change: 0.5, trail: 0.0 });
    }

    /// Move uma gota. Falso quando ela saiu da tela ou acabou.
    fn run(&mut self, i: usize, dt: f32, h: f32, busy: &impl Fn(f32, f32) -> bool) -> bool {
        let (rng, beads) = (&mut self.rng, &mut self.beads);
        let Runner { bead, speed, goal, change, trail } = &mut self.runners[i];
        *change -= dt;
        if *change <= 0.0 {
            *change = rng.range(0.25, 1.1);
            *goal = [0.0, 14.0, 45.0, 80.0, 130.0][(rng.next() * 5.0) as usize % 5];
        }
        *speed += (*goal - *speed) * (dt * 5.0).min(1.0);
        let step = *speed * dt;
        bead.y += step;
        bead.x += (bead.y * 0.07 + bead.shape).sin() * step * 0.12;

        // Engole o que encontra pelo caminho e cresce.
        beads.retain(|b| {
            let touched = (b.x - bead.x).abs() < bead.r + b.r * 0.4
                && b.y < bead.y + bead.r + b.r
                && b.y > bead.y - step - bead.r;
            if touched {
                bead.r = (bead.r.powi(3) + b.r.powi(3) * 0.35).cbrt().min(9.5);
            }
            !touched
        });
        *trail += step;
        if *trail > rng.range(9.0, 26.0) {
            *trail = 0.0;
            let r = rng.range(0.9, 2.6);
            let (x, y) = (bead.x + rng.range(-1.2, 1.2), bead.y - bead.r * 1.6 - r - 1.0);
            // Em cima de um texto a gota passa sem deixar rastro.
            if !over(busy, x, y, r) {
                beads.push(Bead { x, y, r, shape: rng.range(0.0, 6.28) });
            }
            bead.r -= 0.12;
        }
        bead.y - bead.r * 1.6 < h && bead.r > 3.0
    }

    /// Tira as gotas de cima dos textos. Chamado quando eles mudam de lugar.
    pub fn uncover(&mut self, busy: impl Fn(f32, f32) -> bool) {
        self.beads.retain(|b| !over(&busy, b.x, b.y, b.r));
    }

    /// Os pedaços da tela com gotas escorrendo.
    pub fn moving(&self) -> impl Iterator<Item = Area> + '_ {
        self.runners.iter().map(|Runner { bead: b, .. }| {
            area(b.x - b.r - 2.0, b.y - b.r * 2.4 - 2.0, b.r * 2.0 + 4.0, b.r * 3.4 + 4.0)
        })
    }

    /// Desenha as gotas em `out`. Cada uma é uma lente que mostra `from` de cabeça para baixo.
    pub fn draw(&self, from: &Img, out: &mut Img, light: f32) {
        for bead in &self.beads {
            draw_drop(from, out, bead, 0.0, light);
        }
        for runner in &self.runners {
            draw_drop(from, out, &runner.bead, 0.35 + (runner.speed / 260.0).min(0.35), light);
        }
    }
}

/// `tail` estica a gota para cima, como quando ela escorre.
fn draw_drop(from: &Img, out: &mut Img, b: &Bead, tail: f32, light: f32) {
    let up = b.r * (1.0 + tail * 1.7);
    let (x0, x1) = ((b.x - b.r - 1.5).floor() as i32, (b.x + b.r + 1.5).ceil() as i32);
    let (y0, y1) = ((b.y - up - 1.5).floor() as i32, (b.y + b.r + 1.5).ceil() as i32);
    for y in y0.max(0)..=y1.min(out.h as i32 - 1) {
        for x in x0.max(0)..=x1.min(out.w as i32 - 1) {
            let dy = y as f32 - b.y;
            let ny = dy / if dy < 0.0 { up } else { b.r };
            let narrow = 1.0 - tail * 0.75 * smoothstep(0.0, -1.0, ny);
            let nx = (x as f32 - b.x) / (b.r * narrow);
            let angle = ny.atan2(nx);
            let wobble = 1.0 + 0.09 * (2.0 * angle + b.shape).sin() + 0.05 * (3.0 * angle - b.shape).sin();
            let d = nx.hypot(ny) / if tail > 0.0 { 1.0 } else { wobble };
            let cover = ((1.0 - d) * b.r + 0.6).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let reach = b.r * (1.6 + 3.0 * d * d) + 3.0;
            let mut c: Rgb = from.at(b.x - nx * reach, b.y - ny * reach);
            c = scale(c, 1.06 - 0.52 * d.min(1.0).powi(4));
            // A luz entra por cima e se concentra embaixo.
            c = screen(c, WHITE, smoothstep(0.1, 1.0, ny) * (0.12 + 0.26 * light));
            let shine = smoothstep(0.42, 0.1, (nx + 0.3).hypot(ny + 0.4));
            c = screen(c, WHITE, shine * (0.45 + 0.4 * light));
            let i = y as usize * out.w + x as usize;
            out.px[i] = mix(out.px[i], c, cover * 0.95);
        }
    }
}
