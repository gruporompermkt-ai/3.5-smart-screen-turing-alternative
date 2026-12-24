//! O que as partes do programa dividem: configuração, leituras, clima, call e o quadro atual.

use crate::config::Config;
use crate::data::Item;
use crate::discord::{self, Call};
use crate::lcd::{self, Lcd, BYTES_PER_SECOND};
use crate::metrics::{clock, Metrics, Sample};
use crate::panel::{to_png, Inputs, Panel};
use crate::system;
use crate::tray;
use crate::weather::{self, Weather};
use serde::Deserialize;
use serialport::SerialPort;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Quadros por segundo quando há movimento. Mais que isto não passa pelo cabo.
const PACE: f32 = 10.0;
/// Bytes por quadro, com uma folga para o programa não ficar esperando a telinha.
const BUDGET: usize = BYTES_PER_SECOND / PACE as usize * 9 / 10;
/// Sem notícias do editor por este tempo, a página foi fechada e a simulação acaba.
const EDITOR_GONE: Duration = Duration::from_secs(8);

/// O que o editor pediu para mostrar no lugar da realidade.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pretend {
    pub minuto: Option<u32>,
    pub clima: Option<String>,
    pub call: bool,
    pub tela: Option<usize>,
    /// Imagem para conferir as cores e a posição.
    pub teste: bool,
}

/// Um momento do programa. Clonar é barato: as partes grandes são divididas.
#[derive(Clone)]
pub struct State {
    pub cfg: Arc<Config>,
    pub version: u64,
    pub sample: Arc<Sample>,
    pub reading: u64,
    pub cpu_name: Arc<str>,
    pub weather: Option<Arc<Weather>>,
    pub weather_error: String,
    pub call: Option<Arc<Call>>,
    pub call_version: u64,
    pub discord: discord::Status,
    pub full_screen: bool,
    pub programs: Arc<Vec<String>>,
    pub pretend: Pretend,
    pub editor_seen: Option<Instant>,
    /// A janela do editor em uso. As outras esperam, para uma não desfazer o que a outra mudou.
    pub editor_page: String,
    pub lcd: Result<String, String>,
    pub items: Arc<Vec<Item>>,
    pub frame: Arc<Vec<u16>>,
    pub frame_width: u16,
    pub frame_number: u64,
    pub screen: usize,
    pub stop: bool,
}

pub struct App {
    pub folder: PathBuf,
    state: Mutex<State>,
    changed: Condvar,
}

impl State {
    pub fn editor_open(&self) -> bool {
        self.editor_seen.is_some_and(|seen| seen.elapsed() < EDITOR_GONE)
    }
}

impl App {
    pub fn new(folder: PathBuf, cfg: Config) -> Self {
        let state = State {
            cfg: Arc::new(cfg),
            version: 0,
            sample: Arc::default(),
            reading: 0,
            cpu_name: "".into(),
            weather: None,
            weather_error: String::new(),
            call: None,
            call_version: 0,
            discord: discord::Status::default(),
            full_screen: false,
            programs: Arc::default(),
            pretend: Pretend::default(),
            editor_seen: None,
            editor_page: String::new(),
            lcd: Err("Procurando a telinha".into()),
            items: Arc::default(),
            frame: Arc::default(),
            frame_width: 480,
            frame_number: 0,
            screen: 0,
            stop: false,
        };
        App { folder, state: Mutex::new(state), changed: Condvar::new() }
    }

    pub fn photos(&self) -> PathBuf {
        self.folder.join("fotos")
    }

    pub fn config_file(&self) -> PathBuf {
        self.folder.join("telinha.json")
    }

    /// Um erro em uma parte do programa não pode travar as outras.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn now(&self) -> State {
        self.lock().clone()
    }

    pub fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let result = change(&mut self.lock());
        self.changed.notify_all();
        result
    }

    /// Espera até `until` ou até `ready` ser verdade. Devolve se foi por `ready`.
    pub fn wait(&self, until: Instant, ready: impl Fn(&State) -> bool) -> bool {
        let mut state = self.lock();
        while !ready(&state) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            state = self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }

    pub fn configure(&self, cfg: Config) -> Result<(), String> {
        cfg.save(&self.config_file())?;
        self.change(|s| {
            s.cfg = Arc::new(cfg);
            s.version += 1;
        });
        Ok(())
    }

    /// Lê o PC uma vez por segundo.
    pub fn read_computer(&self) {
        let metrics = Metrics::open();
        self.change(|s| s.cpu_name = metrics.cpu_name.as_str().into());
        let mut next = Instant::now();
        for turn in 0.. {
            next = (next + Duration::from_secs(1)).max(Instant::now());
            if self.wait(next, |s| s.stop) {
                return;
            }
            let now = self.now();
            let wants_programs = |t: &crate::config::Tela| matches!(t.quando, crate::config::Quando::Programa { .. });
            let programs = (turn % 3 == 0 && now.cfg.telas.iter().any(wants_programs))
                .then(|| Arc::new(system::programs()));
            let sample = Arc::new(metrics.read(&now.cfg.rede));
            let full_screen = system::full_screen();
            self.change(|s| {
                s.sample = sample;
                s.reading += 1;
                s.full_screen = full_screen;
                if let Some(programs) = programs {
                    s.programs = programs;
                }
            });
        }
    }

    /// Busca o clima a cada dez minutos, e logo que a cidade muda.
    pub fn follow_weather(&self) {
        const FRESH: Duration = Duration::from_secs(600);
        const TOO_OLD: Duration = Duration::from_secs(3 * 3600);
        let (mut failures, mut read_at) = (0u32, Instant::now());
        loop {
            let place = self.now().cfg.local.clone();
            let wait = match place.as_ref().map(weather::fetch) {
                None => {
                    self.change(|s| (s.weather, s.weather_error) = (None, String::new()));
                    Duration::from_secs(24 * 3600)
                }
                Some(Ok(weather)) => {
                    (failures, read_at) = (0, Instant::now());
                    // A cidade pode ter mudado durante a consulta.
                    self.change(|s| {
                        if s.cfg.local == place {
                            (s.weather, s.weather_error) = (Some(Arc::new(weather)), String::new());
                        }
                    });
                    FRESH
                }
                Some(Err(error)) => {
                    failures += 1;
                    self.change(|s| {
                        s.weather_error = error;
                        if read_at.elapsed() > TOO_OLD {
                            s.weather = None;
                        }
                    });
                    Duration::from_secs(15 << failures.min(5)).min(FRESH)
                }
            };
            self.wait(Instant::now() + wait, |s| s.stop || s.cfg.local != place);
            let now = self.now();
            if now.stop {
                return;
            }
            if now.cfg.local != place {
                self.change(|s| s.weather = None);
            }
        }
    }

    /// Desenha e envia os quadros até o programa ser fechado.
    pub fn draw_screen(&self) -> Result<(), String> {
        let mut panel = Panel::new(self.photos())?;
        let mut link = Link::default();
        let mut last = Instant::now();
        loop {
            let started = Instant::now();
            let dt = (started - last).as_secs_f32().min(0.3);
            last = started;
            let now = self.now();
            if now.stop {
                link.finish(&now.cfg, &panel);
                return Ok(());
            }
            let pretend = if now.editor_open() { now.pretend.clone() } else { Pretend::default() };
            let real = clock();
            let weather = pretend.clima.as_ref().and_then(|kind| Weather::pretend(kind, now.weather.as_deref()));
            let pretend_call = pretend.call.then(|| Call::pretend(real.unix as usize / 2));
            let mut frame = panel.render(
                &Inputs {
                    cfg: &now.cfg,
                    version: now.version,
                    sample: &now.sample,
                    reading: now.reading,
                    cpu_name: &now.cpu_name,
                    weather: weather.as_ref().or(now.weather.as_deref()),
                    call: pretend_call.as_ref().or(now.call.as_deref()),
                    call_version: now.call_version,
                    clock: pretend.minuto.map_or(real, |minute| real.at_minute(minute)),
                    full_screen: now.full_screen,
                    programs: &now.programs,
                    chosen: pretend.tela,
                },
                dt,
            );
            if pretend.teste {
                (frame.pixels, frame.pace) = (panel.test_card(&now.cfg), 1.0);
            }
            let complete = link.show(self, &now.cfg, &frame.pixels, &frame.first, frame.brightness);
            let items = (now.editor_open()).then(|| Arc::new(panel.items().to_vec()));
            self.change(|s| {
                if *s.frame != frame.pixels {
                    s.frame = Arc::new(frame.pixels);
                    s.frame_width = now.cfg.posicao.size().0;
                    s.frame_number += 1;
                }
                s.screen = frame.screen;
                if let Some(items) = items {
                    s.items = items;
                }
            });
            let pace = if complete { frame.pace } else { PACE };
            let next = started + Duration::from_secs_f32(1.0 / pace);
            let soon = started + Duration::from_secs_f32(1.0 / PACE);
            let before = (now.version, now.reading, now.call_version, now.pretend);
            self.wait(next, |s| {
                // Uma novidade adianta o quadro, sem passar do ritmo máximo.
                let news = before != (s.version, s.reading, s.call_version, s.pretend.clone());
                s.stop || (news && Instant::now() >= soon)
            });
            std::thread::sleep(soon.min(next).saturating_duration_since(Instant::now()));
        }
    }
}

impl App {
    /// Como uma tela fica com os dados de agora, em PNG. Usado nas miniaturas do editor.
    pub fn sketch(&self, cfg: Config) -> Result<Vec<u8>, String> {
        let now = self.now();
        let width = cfg.posicao.size().0;
        let call = Call::pretend(1);
        let mut panel = Panel::new(self.photos())?;
        let frame = panel.render(
            &Inputs {
                cfg: &Arc::new(cfg),
                version: 0,
                sample: &now.sample,
                reading: 0,
                cpu_name: &now.cpu_name,
                weather: now.weather.as_deref(),
                call: Some(now.call.as_deref().unwrap_or(&call)),
                call_version: 0,
                clock: clock(),
                full_screen: false,
                programs: &[],
                chosen: Some(0),
            },
            0.0,
        );
        Ok(to_png(&frame.pixels, width))
    }
}

/// A conexão com a telinha, que volta sozinha quando o cabo é recolocado.
#[derive(Default)]
struct Link {
    lcd: Option<Lcd<Box<dyn SerialPort>>>,
    port: String,
    retry: Option<Instant>,
    failures: u32,
}

impl Link {
    /// Envia o que couber no tempo de um quadro. Falso se ainda falta parte da imagem.
    fn show(&mut self, app: &App, cfg: &Config, pixels: &[u16], first: &[bool], brightness: u8) -> bool {
        if self.port != cfg.porta {
            (self.port, self.lcd, self.retry) = (cfg.porta.clone(), None, None);
        }
        if self.lcd.is_none() {
            if self.retry.is_some_and(|at| Instant::now() < at) {
                return true;
            }
            match lcd::connect(&cfg.porta) {
                Ok((port, lcd)) => {
                    (self.lcd, self.failures) = (Some(lcd), 0);
                    tray::status(&format!("Telinha conectada na {port}"));
                    app.change(|s| s.lcd = Ok(port));
                }
                Err(error) => return self.failed(app, error),
            }
        }
        let Some(lcd) = &mut self.lcd else { return true };
        match lcd.configure(cfg.posicao, brightness).and_then(|()| lcd.draw(pixels, first, BUDGET)) {
            Ok(sent) => sent == 0,
            Err(e) => self.failed(app, format!("Perdi a conexão com a telinha: {e}")),
        }
    }

    fn failed(&mut self, app: &App, error: String) -> bool {
        (self.lcd, self.retry) = (None, Some(Instant::now() + Duration::from_secs(3)));
        self.failures += 1;
        tray::status(&error);
        // Logo que o PC liga, a telinha pode demorar uns segundos. Só avisa se o problema persistir.
        if self.failures == 3 {
            tray::warn(&error);
        }
        app.change(|s| s.lcd = Err(error));
        true
    }

    /// Deixa um aviso na telinha, para números velhos não parecerem atuais.
    fn finish(&mut self, cfg: &Config, panel: &Panel) {
        if let Some(lcd) = &mut self.lcd {
            let _ = lcd.draw(&panel.stopped(cfg), &[], usize::MAX);
        }
    }
}
