//! As fotos que o usuário enviou pelo editor, guardadas em PNG na pasta de dados.

use crate::config::is_photo_id;
use crate::img::{mix, Img};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use tiny_skia::Pixmap;

/// Quantas fotos ficam prontas na memória.
const KEPT: usize = 12;

pub struct Photos {
    folder: PathBuf,
    ready: HashMap<(String, u32), Option<Rc<Img>>>,
}

impl Photos {
    pub fn new(folder: PathBuf) -> Self {
        Photos { folder, ready: HashMap::new() }
    }

    /// A foto em um tamanho próximo do que será usado, para não ficar serrilhada.
    pub fn get(&mut self, id: &str, w: f32, h: f32) -> Option<Rc<Img>> {
        if !is_photo_id(id) {
            return None;
        }
        let key = (id.to_string(), (w.max(h) / 40.0) as u32);
        if let Some(found) = self.ready.get(&key) {
            return found.clone();
        }
        let image = Pixmap::load_png(self.folder.join(format!("{id}.png"))).ok().map(|pix| {
            let mut image = Img::from_pixmap(&pix);
            while image.w as f32 >= w * 2.0 && image.h as f32 >= h * 2.0 {
                image = halved(&image);
            }
            Rc::new(image)
        });
        if self.ready.len() >= KEPT {
            self.ready.clear();
        }
        self.ready.insert(key, image.clone());
        image
    }

    /// Esquece o que está na memória, para notar fotos novas e apagadas.
    pub fn refresh(&mut self) {
        self.ready.clear();
    }
}

fn halved(image: &Img) -> Img {
    let (w, h) = (image.w / 2, image.h / 2);
    let at = |x: usize, y: usize| image.px[y * image.w + x];
    let px = (0..w * h).map(|i| {
        let (x, y) = (i % w * 2, i / w * 2);
        mix(mix(at(x, y), at(x + 1, y), 0.5), mix(at(x, y + 1), at(x + 1, y + 1), 0.5), 0.5)
    });
    Img { w, h, px: px.collect() }
}

/// Estica a foto para cobrir a tela inteira, sem distorcer.
pub fn cover(image: &Img, w: usize, h: usize) -> Img {
    let zoom = (image.w as f32 / w as f32).min(image.h as f32 / h as f32);
    let (cx, cy) = (image.w as f32 / 2.0, image.h as f32 / 2.0);
    let px = (0..w * h).map(|i| {
        let (dx, dy) = ((i % w) as f32 + 0.5 - w as f32 / 2.0, (i / w) as f32 + 0.5 - h as f32 / 2.0);
        image.at(cx + dx * zoom - 0.5, cy + dy * zoom - 0.5)
    });
    Img { w, h, px: px.collect() }
}
