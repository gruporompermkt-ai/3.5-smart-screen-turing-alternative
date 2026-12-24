//! Imagem em memória com as operações que o céu, o vidro e a chuva usam.

use tiny_skia::Pixmap;

/// Vermelho, verde e azul, de 0 a 255.
pub type Rgb = [f32; 3];

pub const WHITE: Rgb = [255.0; 3];

#[derive(Clone)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgb>,
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

pub fn scale(c: Rgb, by: f32) -> Rgb {
    c.map(|v| v * by)
}

/// Clareia sem estourar, como luz somada a uma foto.
pub fn screen(c: Rgb, light: Rgb, amount: f32) -> Rgb {
    std::array::from_fn(|i| 255.0 - (255.0 - c[i]) * (1.0 - light[i] / 255.0 * amount.clamp(0.0, 1.0)))
}

/// 0 antes de `from`, 1 depois de `to`, com passagem suave. Aceita `from` maior que `to`.
pub fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Claridade percebida, de 0 a 255.
pub fn luma(c: Rgb) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

pub fn saturate(c: Rgb, amount: f32) -> Rgb {
    let gray = luma(c);
    c.map(|v| gray + (v - gray) * amount)
}

impl Img {
    pub fn new(w: usize, h: usize, color: Rgb) -> Self {
        Img { w, h, px: vec![color; w * h] }
    }

    pub fn from_pixmap(pix: &Pixmap) -> Self {
        let px = pix.data().chunks_exact(4).map(|p| [p[0], p[1], p[2]].map(f32::from)).collect();
        Img { w: pix.width() as usize, h: pix.height() as usize, px }
    }

    pub fn copy_to(&self, pix: &mut Pixmap) {
        for (out, c) in pix.data_mut().chunks_exact_mut(4).zip(&self.px) {
            let [r, g, b] = c.map(|v| (v + 0.5) as u8);
            out.copy_from_slice(&[r, g, b, 255]);
        }
    }

    /// Cor em um ponto qualquer, misturando os quatro vizinhos. Fora da imagem, repete a borda.
    pub fn at(&self, x: f32, y: f32) -> Rgb {
        let (x, y) = (x.clamp(0.0, (self.w - 1) as f32), y.clamp(0.0, (self.h - 1) as f32));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let row = |y: usize| mix(self.px[y * self.w + x0], self.px[y * self.w + x1], fx);
        mix(row(y0), row(y1), fy)
    }

    /// Três médias seguidas equivalem, a olho, a um desfoque de lente.
    pub fn blurred(&self, radius: usize) -> Img {
        let mut a = self.px.clone();
        let mut b = a.clone();
        for _ in 0..3 {
            box_transposed(&a, &mut b, self.w, self.h, radius);
            box_transposed(&b, &mut a, self.h, self.w, radius);
        }
        Img { w: self.w, h: self.h, px: a }
    }
}

/// Média de cada linha, gravada como coluna: chamar duas vezes desfoca nos dois sentidos.
fn box_transposed(src: &[Rgb], dst: &mut [Rgb], w: usize, h: usize, r: usize) {
    let share = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut sum = [0.0; 3];
        for i in 0..=2 * r {
            let p = row[i.saturating_sub(r).min(w - 1)];
            (0..3).for_each(|c| sum[c] += p[c]);
        }
        for x in 0..w {
            dst[x * h + y] = sum.map(|v| v * share);
            let (leaves, enters) = (row[x.saturating_sub(r)], row[(x + r + 1).min(w - 1)]);
            (0..3).for_each(|c| sum[c] += enters[c] - leaves[c]);
        }
    }
}

/// Sorteio simples e repetível: a mesma semente dá sempre a mesma sequência.
pub struct Rng(pub u32);

impl Rng {
    /// De 0 a 1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    pub fn range(&mut self, from: f32, to: f32) -> f32 {
        lerp(from, to, self.next())
    }
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x8DA6_B343)
        ^ (y as u32).wrapping_mul(0xD816_3841)
        ^ seed.wrapping_mul(0xCB1A_B31F);
    n = (n ^ n >> 13).wrapping_mul(0x5BD1_E995);
    n = (n ^ n >> 15).wrapping_mul(0x27D4_EB2F);
    ((n ^ n >> 16) & 0xFF_FFFF) as f32 / 16_777_215.0
}

fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (ease(x - xi), ease(y - yi));
    let (xi, yi) = (xi as i32, yi as i32);
    let row = |y| lerp(hash(xi, y, seed), hash(xi.wrapping_add(1), y, seed), u);
    lerp(row(yi), row(yi.wrapping_add(1)), v)
}

/// Ruído natural, de 0 a 1: várias camadas, cada uma mais fina e mais fraca.
pub fn fbm(mut x: f32, mut y: f32, layers: u32, seed: u32) -> f32 {
    let (mut sum, mut total, mut weight) = (0.0, 0.0, 1.0);
    for i in 0..layers {
        sum += noise(x, y, seed + i) * weight;
        total += weight;
        weight *= 0.5;
        // Girar a cada camada esconde a grade do ruído.
        (x, y) = (1.6 * x + 1.2 * y, 1.6 * y - 1.2 * x);
    }
    sum / total
}
