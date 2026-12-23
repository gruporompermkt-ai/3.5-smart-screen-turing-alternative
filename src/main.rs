//! Monitor de recursos para a telinha USB Turing de 3,5".

// Sem janela de terminal: em uso normal, o programa é só um ícone perto do relógio.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod config;
mod draw;
mod lcd;
mod metrics;
mod panel;
mod tray;

use config::Config;
use metrics::{wide, Metrics};
use panel::Panel;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Console::{
    AttachConsole, SetConsoleCtrlHandler, ATTACH_PARENT_PROCESS,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

const AJUDA: &str = "\
Uso: telinha [opções]

  (sem opções)        mostra os recursos do PC na telinha, com um ícone perto do relógio
  --teste             mostra uma imagem de teste na telinha e sai
  --imagem ARQUIVO    salva o painel em um PNG, sem usar a telinha
  --portas            lista as portas seriais do PC
  --config ARQUIVO    usa outro arquivo no lugar do telinha.toml";

static STOP: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

/// Pede para parar e espera o quadro atual acabar, para a telinha não ficar aguardando o resto de
/// uma imagem. A espera é curta porque o Windows força o encerramento em poucos segundos.
fn stop_and_wait() {
    STOP.store(true, SeqCst);
    for _ in 0..80 {
        if DONE.load(SeqCst) {
            break;
        }
        sleep(Duration::from_millis(50));
    }
}

/// Chamada pelo Windows no Ctrl+C e ao fechar o terminal de onde o programa foi aberto.
unsafe extern "system" fn on_close(_event: u32) -> i32 {
    stop_and_wait();
    1
}

/// Falso se o programa já estiver aberto.
fn first_instance() -> bool {
    // Fica aberto até o programa terminar, de propósito: é a marca de que ele está em uso.
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, wide("Local\\telinha").as_ptr()) };
    !mutex.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

fn wait_until(moment: Instant) {
    while !STOP.load(SeqCst) {
        let left = moment.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        sleep(left.min(Duration::from_millis(100)));
    }
}

/// O `telinha.toml` em uso. Avisa quando ele muda.
struct ConfigFile {
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
}

impl ConfigFile {
    fn find(chosen: Option<PathBuf>) -> Self {
        let beside_exe = std::env::current_exe().ok().map(|exe| exe.with_file_name("telinha.toml"));
        let path = chosen.or_else(|| {
            [beside_exe, Some("telinha.toml".into())].into_iter().flatten().find(|p| p.is_file())
        });
        let modified = path.as_deref().and_then(Self::modified);
        ConfigFile { path, modified }
    }

    fn modified(path: &Path) -> Option<SystemTime> {
        path.metadata().and_then(|m| m.modified()).ok()
    }

    fn read(&self) -> Result<Config, String> {
        let Some(path) = &self.path else { return Config::parse("") };
        let place = path.display();
        let text = std::fs::read_to_string(path).map_err(|e| format!("Não consegui ler {place}: {e}"))?;
        Config::parse(text.trim_start_matches('\u{feff}')).map_err(|e| format!("Erro em {place}: {e}"))
    }

    /// A configuração nova, se o arquivo foi salvo desde a última consulta.
    fn changed(&mut self) -> Option<Result<Config, String>> {
        let now = Self::modified(self.path.as_deref()?)?;
        if self.modified == Some(now) {
            return None;
        }
        self.modified = Some(now);
        Some(self.read())
    }
}

/// Aplica o arquivo de configuração se ele foi salvo. Com erro, mantém a configuração atual.
fn reload(file: &mut ConfigFile, panel: &mut Panel) {
    let Some(new) = file.changed() else { return };
    match new.and_then(|cfg| panel.reconfigure(cfg)) {
        Ok(()) => println!("Configuração atualizada."),
        Err(e) => {
            println!("{e}\nContinuo com a configuração anterior.");
            tray::warn(&format!("Mantive a configuração anterior. {e}"));
        }
    }
}

/// Atualiza a telinha até o programa ser fechado ou a porta mudar. Erro significa conexão perdida.
fn show<P: Read + Write>(
    lcd: &mut lcd::Lcd<P>,
    panel: &mut Panel,
    metrics: &Metrics,
    file: &mut ConfigFile,
) -> io::Result<()> {
    let port = panel.cfg.porta.clone();
    while !STOP.load(SeqCst) && panel.cfg.porta == port {
        let next = Instant::now() + Duration::from_millis(panel.cfg.intervalo_ms);
        lcd.configure(panel.cfg.posicao, panel.cfg.brilho)?;
        let sample = metrics.read(&panel.cfg);
        lcd.draw(panel.render(&sample))?;
        wait_until(next);
        reload(file, panel);
    }
    if STOP.load(SeqCst) {
        lcd.draw(panel.render_stopped())?;
    }
    Ok(())
}

fn run(mut file: ConfigFile) -> Result<(), String> {
    let metrics = Metrics::open();
    let mut panel = Panel::new(file.read()?, metrics.cpu_name.clone())?;

    let mut failures = 0;
    while !STOP.load(SeqCst) {
        let error = match lcd::connect(&panel.cfg.porta) {
            Ok((port, mut lcd)) => {
                failures = 0;
                println!("Telinha conectada na {port}.");
                tray::status(&format!("Telinha conectada na {port}"));
                match show(&mut lcd, &mut panel, &metrics, &mut file) {
                    Ok(()) => continue,
                    Err(e) => format!("Perdi a conexão com a telinha: {e}"),
                }
            }
            Err(e) => e,
        };
        failures += 1;
        if failures == 1 {
            println!("{error}\nVou continuar tentando.");
        }
        tray::status(&error);
        // Logo que o PC liga, a telinha pode demorar uns segundos. Só avisa se o problema persistir.
        if failures == 3 {
            tray::warn(&error);
        }
        wait_until(Instant::now() + Duration::from_secs(3));
        reload(&mut file, &mut panel);
    }
    DONE.store(true, SeqCst);
    Ok(())
}

/// Desenha com dados reais, lidos em sequência rápida para o histórico aparecer cheio.
fn save_image(cfg: Config, path: &str) -> Result<(), String> {
    let metrics = Metrics::open();
    let mut panel = Panel::new(cfg, metrics.cpu_name.clone())?;
    for _ in 0..panel::HISTORY {
        sleep(Duration::from_millis(100));
        panel.render(&metrics.read(&panel.cfg));
    }
    panel.save_png(path)?;
    println!("Imagem salva em {path}");
    Ok(())
}

fn show_test(cfg: Config) -> Result<(), String> {
    let (port, mut lcd) = lcd::connect(&cfg.porta)?;
    let start = Instant::now();
    let sent = lcd
        .configure(cfg.posicao, cfg.brilho)
        .and_then(|()| lcd.draw(Panel::new(cfg, String::new()).map_err(io::Error::other)?.render_test()))
        .map_err(|e| format!("A telinha parou de responder: {e}"))?;
    let secs = start.elapsed().as_secs_f32();
    println!("Imagem de teste enviada pela {port}: {} KB em {secs:.2} s.", sent / 1024);
    Ok(())
}

fn start() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut image, mut test, mut config) = (None, false, None);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("Falta o arquivo depois de {arg}\n\n{AJUDA}"));
        match arg.as_str() {
            "--imagem" => image = Some(value()?),
            "--config" => config = Some(PathBuf::from(value()?)),
            "--teste" => test = true,
            "--portas" => {
                for (name, is_lcd) in lcd::ports() {
                    println!("{name}{}", if is_lcd { "  <- telinha" } else { "" });
                }
                return Ok(());
            }
            _ => return Err(AJUDA.into()),
        }
    }
    let file = ConfigFile::find(config);
    match image {
        Some(path) => save_image(file.read()?, &path),
        None if test => show_test(file.read()?),
        None if !first_instance() => {
            Err("A telinha já está aberta. Procure o ícone dela perto do relógio.".into())
        }
        None => {
            unsafe { SetConsoleCtrlHandler(Some(on_close), 1) };
            tray::run(file.path.clone(), move || run(file))
        }
    }
}

fn main() -> ExitCode {
    // Com opções, responde no terminal de onde foi chamado. Sem opções, só pelo ícone.
    let from_terminal = std::env::args().len() > 1;
    if from_terminal {
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            if !from_terminal {
                let (text, title) = (wide(&e), wide("Telinha"));
                unsafe {
                    MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR)
                };
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcd::{tests::FakeLcd, Lcd};

    #[test]
    fn muda_ao_salvar_resiste_a_erros_e_para_com_a_imagem_inteira() {
        let path = std::env::temp_dir().join(format!("telinha-teste-{}.toml", std::process::id()));
        std::fs::write(&path, "intervalo_ms = 200").unwrap();
        let mut file = ConfigFile::find(Some(path.clone()));
        let metrics = Metrics::open();
        let mut panel = Panel::new(file.read().unwrap(), String::new()).unwrap();
        let mut lcd = Lcd::start(FakeLcd::default()).unwrap();

        std::thread::scope(|scope| {
            scope.spawn(|| {
                let steps = ["intervalo_ms = 200\nposicao = \"em-pe\"", "posicao = \"torta\""];
                for text in steps {
                    sleep(Duration::from_millis(700));
                    std::fs::write(&path, text).unwrap();
                }
                sleep(Duration::from_millis(700));
                STOP.store(true, SeqCst);
            });
            show(&mut lcd, &mut panel, &metrics, &mut file).unwrap();
        });

        let screen = lcd.into_port();
        assert_eq!(screen.widths, [480, 320], "só a configuração válida muda a posição");
        assert!(!screen.is_waiting(), "parou no meio de uma imagem");
        assert_eq!(screen.screen, panel.render_stopped());
        std::fs::remove_file(path).unwrap();
    }
}
