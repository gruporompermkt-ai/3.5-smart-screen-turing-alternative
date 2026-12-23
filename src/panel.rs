//! O painel: onde cada informação fica e como ela aparece.

use crate::config::{Config, Cor};
use crate::draw::{area, load_background, Align, Area, Canvas, Style};
use crate::metrics::{clock, Clock, Sample};
use std::collections::{HashMap, VecDeque};
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

/// Quantas leituras o histórico guarda. Com o intervalo padrão, é 1 minuto.
pub const HISTORY: usize = 60;
const PAD: f32 = 12.0;
const MARGIN: f32 = 8.0;
/// Leituras seguidas de uso alto até avisar. Picos curtos de CPU e disco são normais.
const SUSTAINED: u32 = 5;

#[derive(Default)]
struct History {
    cpu: VecDeque<f32>,
    gpu: VecDeque<f32>,
    net: VecDeque<f32>,
    /// Há quantas leituras seguidas cada recurso está acima do limite.
    high: HashMap<String, u32>,
}

pub struct Panel {
    pub cfg: Config,
    cpu_name: String,
    canvas: Canvas,
    background: Option<Pixmap>,
    history: History,
}

/// Um dado secundário de um cartão. `alert` mostra o aviso ao lado.
struct Fact {
    text: String,
    alert: bool,
}

/// Número com vírgula decimal, como se escreve no Brasil.
fn number(value: f32, decimals: usize) -> String {
    format!("{value:.decimals$}").replace('.', ",")
}

fn gigabytes((used, total): (u64, u64)) -> String {
    let gb = |bytes: u64| number(bytes as f32 / 1_073_741_824.0, 1);
    format!("{} de {} GB", gb(used), gb(total))
}

fn rate(bytes_per_sec: f32) -> String {
    let kb = bytes_per_sec / 1024.0;
    match kb {
        _ if kb < 1000.0 => format!("{} KB/s", number(kb, 0)),
        _ if kb < 102_400.0 => format!("{} MB/s", number(kb / 1024.0, 1)),
        _ => format!("{} MB/s", number(kb / 1024.0, 0)),
    }
}

fn uptime(secs: u64) -> String {
    let (days, hours, minutes) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
    match (days, hours) {
        (0, 0) => format!("ligado há {minutes} min"),
        (0, _) => format!("ligado há {hours} h {minutes} min"),
        _ => format!("ligado há {days} d {hours} h"),
    }
}

fn date(c: &Clock) -> String {
    const DAYS: [&str; 7] = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];
    const MONTHS: [&str; 12] =
        ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    let t = &c.local;
    format!("{}, {} {}", DAYS[t.wDayOfWeek as usize % 7], t.wDay, MONTHS[(t.wMonth as usize + 11) % 12])
}

fn percent_of((used, total): (u64, u64)) -> f32 {
    used as f32 * 100.0 / total.max(1) as f32
}

fn push(history: &mut VecDeque<f32>, value: f32) {
    if history.len() == HISTORY {
        history.pop_front();
    }
    history.push_back(value);
}

impl Panel {
    pub fn new(cfg: Config, cpu_name: String) -> Result<Self, String> {
        let (w, h) = cfg.posicao.size();
        let (w, h) = (u32::from(w), u32::from(h));
        let image = &cfg.aparencia.imagem_de_fundo;
        let background =
            if image.is_empty() { None } else { Some(load_background(image, w, h)?) };
        let canvas = Canvas::new(w, h, &cfg.aparencia)?;
        Ok(Panel { cfg, cpu_name, canvas, background, history: History::default() })
    }

    /// Troca a configuração sem perder o histórico. Se a nova não servir, mantém a atual.
    pub fn reconfigure(&mut self, cfg: Config) -> Result<(), String> {
        let mut new = Panel::new(cfg, self.cpu_name.clone())?;
        std::mem::swap(&mut new.history, &mut self.history);
        *self = new;
        Ok(())
    }

    fn ink(&self, size: f32) -> Style {
        Style { size, bold: false, color: self.cfg.cores.texto }
    }

    fn strong(&self, size: f32) -> Style {
        Style { bold: true, ..self.ink(size) }
    }

    fn muted(&self, size: f32) -> Style {
        Style { color: self.cfg.cores.texto_fraco, ..self.ink(size) }
    }

    fn clear(&mut self) {
        let Cor(r, g, b) = self.cfg.cores.fundo;
        self.canvas.pix.fill(Color::from_rgba8(r, g, b, 255));
        if let Some(image) = &self.background {
            let paint = PixmapPaint::default();
            self.canvas.pix.draw_pixmap(0, 0, image.as_ref(), &paint, Transform::identity(), None);
        }
    }

    fn card(&mut self, a: Area) {
        let alpha = f32::from(self.cfg.aparencia.opacidade_cartoes) / 100.0;
        self.canvas.round_rect(a, 8.0, self.cfg.cores.cartao, alpha);
    }

    fn bar(&mut self, a: Area, percent: f32, color: Cor, alert: bool) {
        let color = if alert { self.cfg.cores.alerta } else { color };
        self.canvas.meter(a, percent, color, self.cfg.cores.cartao);
    }

    /// Verdadeiro quando `resource` passa do limite há várias leituras seguidas.
    fn sustained(&mut self, resource: String, high: bool) -> bool {
        let count = self.history.high.entry(resource).or_default();
        *count = if high { *count + 1 } else { 0 };
        *count >= SUSTAINED
    }

    /// Desenha o próximo quadro, já no formato da telinha.
    pub fn render(&mut self, s: &Sample) -> Vec<u16> {
        let gpu = s.gpu.clone().unwrap_or_default();
        push(&mut self.history.cpu, s.cpu.unwrap_or(0.0));
        push(&mut self.history.gpu, gpu.usage.unwrap_or(0.0));
        push(&mut self.history.net, s.net.map_or(0.0, |(rx, _)| rx));

        self.clear();
        let landscape = self.canvas.pix.width() > self.canvas.pix.height();
        let [cpu, video, ram, vram, disks, net] = if landscape {
            [
                area(8.0, 42.0, 228.0, 134.0),
                area(244.0, 42.0, 228.0, 134.0),
                area(8.0, 184.0, 228.0, 52.0),
                area(244.0, 184.0, 228.0, 52.0),
                area(8.0, 244.0, 228.0, 68.0),
                area(244.0, 244.0, 228.0, 68.0),
            ]
        } else {
            [
                area(8.0, 42.0, 304.0, 110.0),
                area(8.0, 160.0, 304.0, 110.0),
                area(8.0, 278.0, 148.0, 52.0),
                area(164.0, 278.0, 148.0, 52.0),
                area(8.0, 338.0, 304.0, 64.0),
                area(8.0, 410.0, 304.0, 62.0),
            ]
        };

        let (limits, colors) = (self.cfg.alerta.clone(), self.cfg.cores.clone());
        self.header();

        let cpu_facts = [
            s.cpu_mhz.map(|mhz| Fact { text: format!("{} GHz", number(mhz / 1000.0, 2)), alert: false }),
            s.busiest_core
                .map(|v| Fact { text: format!("maior núcleo {}%", number(v, 0)), alert: false }),
        ];
        let history = std::mem::take(&mut self.history.cpu);
        let alert = self.sustained("CPU".into(), s.cpu.is_some_and(|v| v >= limits.uso));
        let name = self.cpu_name.clone();
        self.processor(cpu, "CPU", &name, s.cpu, alert, cpu_facts, &history, colors.cpu);
        self.history.cpu = history;

        let gpu_facts = [
            gpu.temperature
                .map(|c| Fact { text: format!("{} °C", number(c, 0)), alert: c >= limits.temperatura }),
            gpu.watts.map(|w| Fact { text: format!("{} W", number(w, 0)), alert: false }),
        ];
        let name = if s.gpu.is_some() { gpu.name.as_str() } else { "placa NVIDIA não encontrada" };
        let history = std::mem::take(&mut self.history.gpu);
        // Placa de vídeo em 100% é normal em jogo, então o uso dela não vira alerta.
        self.processor(video, "GPU", name, gpu.usage, false, gpu_facts, &history, colors.gpu);
        self.history.gpu = history;

        self.memory(ram, "RAM", s.ram, colors.ram);
        self.memory(vram, "VRAM", gpu.vram, colors.vram);
        self.disks(disks, s);
        self.network(net, s);
        self.canvas.rgb565()
    }

    fn header(&mut self) {
        let now = clock();
        let width = self.canvas.pix.width() as f32;
        if self.background.is_some() {
            self.card(area(MARGIN, 5.0, width - 2.0 * MARGIN, 31.0));
        }
        let time = format!("{:02}:{:02}", now.local.wHour, now.local.wMinute);
        let (mut x, right) = (MARGIN + PAD, width - MARGIN - PAD);
        x += self.canvas.text(x, 30.0, self.strong(26.0), Align::Left, &time) + 10.0;
        x += self.canvas.text(x, 29.0, self.muted(16.0), Align::Left, &date(&now)) + 10.0;
        let text = uptime(now.uptime_secs);
        let style = self.canvas.fit(self.muted(16.0), &text, right - x);
        self.canvas.text(right, 29.0, style, Align::Right, &text);
    }

    /// Cartão grande: número principal, dois dados ao lado, histórico e barra.
    #[allow(clippy::too_many_arguments)]
    fn processor(
        &mut self,
        a: Area,
        title: &str,
        model: &str,
        usage: Option<f32>,
        alert: bool,
        facts: [Option<Fact>; 2],
        history: &VecDeque<f32>,
        color: Cor,
    ) {
        self.card(a);
        let (left, right) = (a.x + PAD, a.x + a.w - PAD);
        let (title_y, hero, hero_y, spacing) =
            if a.h >= 120.0 { (23.0, 44.0, 68.0, 20.0) } else { (20.0, 36.0, 60.0, 18.0) };
        let (title_y, baseline) = (a.y + title_y, a.y + hero_y);
        let width = self.canvas.text(left, title_y, self.strong(16.0), Align::Left, title);
        let style = self.canvas.fit(self.muted(14.0), model, right - left - width - 10.0);
        self.canvas.text(right, title_y, style, Align::Right, model);

        let value = usage.map_or("--".into(), |v| number(v, 0));
        let mut x = left;
        x += self.canvas.text(x, baseline, self.strong(hero), Align::Left, &value) + 2.0;
        x += self.canvas.text(x, baseline, self.muted(hero / 2.0), Align::Left, "%") + 6.0;
        if alert {
            self.canvas.warning(x, baseline, 18.0, self.cfg.cores.alerta);
            x += 24.0;
        }
        for (fact, up) in facts.into_iter().zip([spacing, 0.0]) {
            let Some(fact) = fact else { continue };
            let style = self.canvas.fit(self.ink(16.0), &fact.text, right - x);
            let width = self.canvas.text(right, baseline - up, style, Align::Right, &fact.text);
            if fact.alert {
                self.canvas.warning(right - width - 20.0, baseline - up, 15.0, self.cfg.cores.alerta);
            }
        }

        let top = baseline + 10.0;
        let bottom = a.y + a.h - 28.0;
        self.canvas.history(area(left, top, right - left, bottom - top), history, HISTORY, 100.0, color);
        let bar = area(left, a.y + a.h - 20.0, right - left, 8.0);
        self.bar(bar, usage.unwrap_or(0.0), color, alert);
    }

    fn memory(&mut self, a: Area, title: &str, used: Option<(u64, u64)>, color: Cor) {
        self.card(a);
        let (left, right) = (a.x + PAD, a.x + a.w - PAD);
        let percent = used.map_or(0.0, percent_of);
        let alert = percent >= self.cfg.alerta.uso;
        let mut x = left + self.canvas.text(left, a.y + 22.0, self.strong(15.0), Align::Left, title);
        x += 8.0;
        if alert {
            self.canvas.warning(x, a.y + 22.0, 15.0, self.cfg.cores.alerta);
            x += 20.0;
        }
        let text = used.map_or("--".into(), gigabytes);
        let style = self.canvas.fit(self.ink(15.0), &text, right - x);
        self.canvas.text(right, a.y + 22.0, style, Align::Right, &text);
        self.bar(area(left, a.y + 32.0, right - left, 8.0), percent, color, alert);
    }

    fn disks(&mut self, a: Area, s: &Sample) {
        const GAP: f32 = 8.0;
        const MIN_COLUMN: f32 = 44.0;
        self.card(a);
        let (left, right) = (a.x + PAD, a.x + a.w - PAD);
        self.canvas.text(left, a.y + 21.0, self.strong(15.0), Align::Left, "Discos");
        if s.disks.is_empty() {
            self.canvas.text(left, a.y + 46.0, self.muted(14.0), Align::Left, "nenhum disco para mostrar");
            return;
        }
        let fits = ((right - left + GAP) / (MIN_COLUMN + GAP)) as usize;
        let shown = &s.disks[..s.disks.len().min(fits)];
        let total = rate(shown.iter().map(|d| d.bytes_per_sec).sum());
        self.canvas.text(right, a.y + 21.0, self.ink(15.0), Align::Right, &total);

        let column = (right - left + GAP) / shown.len() as f32 - GAP;
        for (i, disk) in shown.iter().enumerate() {
            let x = left + i as f32 * (column + GAP);
            let alert = self.sustained(disk.letter.into(), disk.busy >= self.cfg.alerta.uso);
            let baseline = a.y + 42.0;
            let width =
                self.canvas.text(x, baseline, self.strong(13.0), Align::Left, &disk.letter.to_string());
            if alert {
                self.canvas.warning(x + width + 3.0, baseline, 12.0, self.cfg.cores.alerta);
            }
            // Com aviso não sobra espaço para o "%" nas colunas estreitas.
            let text = format!("{}{}", number(disk.busy, 0), if alert { "" } else { "%" });
            self.canvas.text(x + column, baseline, self.ink(13.0), Align::Right, &text);
            self.bar(area(x, a.y + 49.0, column, 6.0), disk.busy, self.cfg.cores.disco, alert);
        }
    }

    fn network(&mut self, a: Area, s: &Sample) {
        self.card(a);
        let (left, right) = (a.x + PAD, a.x + a.w - PAD);
        let color = self.cfg.cores.rede;
        let width = self.canvas.text(left, a.y + 21.0, self.strong(15.0), Align::Left, "Rede");
        // A escala acompanha o pico recente, com um piso para o ruído não parecer tráfego.
        let peak = self.history.net.iter().copied().fold(256.0 * 1024.0, f32::max);
        let chart = area(left + width + 12.0, a.y + 9.0, right - left - width - 12.0, 16.0);
        self.canvas.history(chart, &self.history.net, HISTORY, peak, color);

        let baseline = a.y + 50.0;
        let middle = (left + right) / 2.0 + 4.0;
        for (x, value, down) in [
            (left, s.net.map(|n| n.0), true),
            (middle, s.net.map(|n| n.1), false),
        ] {
            let (top, tip) = if down { (baseline - 10.0, baseline - 1.0) } else { (baseline - 1.0, baseline - 10.0) };
            self.canvas.polygon(&[(x, top), (x + 10.0, top), (x + 5.0, tip)], color, 1.0);
            let text = value.map_or("--".into(), rate);
            let style = self.canvas.fit(self.ink(16.0), &text, middle - left - 22.0);
            self.canvas.text(x + 15.0, baseline, style, Align::Left, &text);
        }
    }

    /// Fica na telinha depois que o programa fecha, para números velhos não parecerem atuais.
    pub fn render_stopped(&mut self) -> Vec<u16> {
        self.clear();
        let (w, h) = (self.canvas.pix.width() as f32, self.canvas.pix.height() as f32);
        self.canvas.text(w / 2.0, h / 2.0, self.muted(18.0), Align::Center, "monitor parado");
        self.canvas.rgb565()
    }

    /// Imagem para conferir a olho as cores, a posição e as bordas.
    pub fn render_test(&mut self) -> Vec<u16> {
        let (w, h) = (self.canvas.pix.width() as f32, self.canvas.pix.height() as f32);
        let (white, black) = (Cor(255, 255, 255), Cor(0, 0, 0));
        self.canvas.round_rect(area(0.0, 0.0, w, h), 0.0, white, 1.0);
        self.canvas.round_rect(area(2.0, 2.0, w - 4.0, h - 4.0), 0.0, black, 1.0);
        let title = Style { size: 22.0, bold: true, color: white };
        self.canvas.text(w / 2.0, 34.0, title, Align::Center, "ESTE LADO PARA CIMA");
        let bars = [
            ("VERMELHO", Cor(255, 0, 0), white),
            ("VERDE", Cor(0, 255, 0), black),
            ("AZUL", Cor(0, 0, 255), white),
            ("BRANCO", white, black),
        ];
        let height = (h - 60.0) / bars.len() as f32;
        for (i, (name, color, ink)) in bars.into_iter().enumerate() {
            let y = 50.0 + i as f32 * height;
            self.canvas.round_rect(area(12.0, y, w - 24.0, height - 6.0), 0.0, color, 1.0);
            let style = Style { size: 24.0, bold: true, color: ink };
            self.canvas.text(w / 2.0, y + height / 2.0 + 6.0, style, Align::Center, name);
        }
        self.canvas.rgb565()
    }

    pub fn save_png(&self, path: &str) -> Result<(), String> {
        self.canvas.pix.save_png(path).map_err(|e| format!("Não consegui salvar {path}: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textos_em_portugues() {
        assert_eq!(number(4.557, 2), "4,56");
        assert_eq!(gigabytes((13_314_398_618, 34_252_534_579)), "12,4 de 31,9 GB");
        assert_eq!(rate(0.0), "0 KB/s");
        assert_eq!(rate(1000.0 * 1024.0), "1,0 MB/s");
        assert_eq!(rate(355.06 * 1024.0 * 1024.0), "355 MB/s");
        assert_eq!(uptime(59 * 60), "ligado há 59 min");
        assert_eq!(uptime(2 * 3600 + 13 * 60), "ligado há 2 h 13 min");
        assert_eq!(uptime(3 * 86_400 + 3600), "ligado há 3 d 1 h");
    }

    #[test]
    fn desenha_mesmo_sem_nenhuma_leitura() {
        for posicao in ["deitada", "em-pe"] {
            let cfg = Config::parse(&format!("posicao = \"{posicao}\"")).unwrap();
            let mut panel = Panel::new(cfg, String::new()).unwrap();
            assert_eq!(panel.render(&Sample::default()).len(), 480 * 320);
        }
    }

    #[test]
    fn alerta_de_uso_so_aparece_quando_persiste() {
        let mut panel = Panel::new(Config::parse("").unwrap(), String::new()).unwrap();
        let mut read = |high| panel.sustained("CPU".into(), high);
        assert!((1..SUSTAINED).all(|_| !read(true)), "avisou cedo demais");
        assert!(read(true) && read(true));
        assert!(!read(false) && !read(true), "deveria recomeçar a contagem");
    }

    #[test]
    fn configuracao_ruim_nao_derruba_o_painel_atual() {
        let mut panel = Panel::new(Config::parse("").unwrap(), String::new()).unwrap();
        panel.render(&Sample::default());
        let bad = Config::parse("[aparencia]\nimagem_de_fundo = 'nao-existe.png'").unwrap();
        assert!(panel.reconfigure(bad).is_err());
        assert_eq!(panel.history.cpu.len(), 1);
        panel.reconfigure(Config::parse("brilho = 5").unwrap()).unwrap();
        assert_eq!((panel.cfg.brilho, panel.history.cpu.len()), (5, 1));
    }
}
