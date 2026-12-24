//! Painel vivo para a telinha USB Turing de 3,5": céu, clima, PC e Discord.

// Sem janela de terminal: em uso normal, o programa é um ícone perto do relógio.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod blocks;
mod config;
mod data;
mod discord;
mod draw;
mod effects;
mod formula;
mod glass;
mod glyphs;
mod http;
mod img;
mod install;
mod lcd;
mod metrics;
mod panel;
mod photos;
mod rain;
mod server;
mod sky;
mod sun;
mod system;
mod tray;
mod weather;

use app::App;
use config::Config;
use metrics::wide;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

const HELP: &str = "\
Opções da Telinha:

(nenhuma)\tinstala, atualiza ou abre a personalização
--inicio\tabre sem mostrar a personalização
--dados PASTA\troda sem instalar, guardando tudo na pasta
--instalar\tinstala sem perguntar
--desinstalar\tremove o programa (com --sim, não pergunta)";

/// Falso se o programa já estiver aberto.
fn first_instance() -> bool {
    // Fica aberto até o programa terminar, de propósito: é a marca de que ele está em uso.
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, wide("Local\\telinha").as_ptr()) };
    !mutex.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

/// Roda até alguém clicar em Sair ou o Windows desligar. `show` abre o editor logo no começo.
fn run(folder: PathBuf, show: bool) -> Result<(), String> {
    if !first_instance() {
        if show {
            tray::show_other();
        }
        return Ok(());
    }
    std::fs::create_dir_all(folder.join("fotos"))
        .map_err(|e| format!("Não consegui criar a pasta {}: {e}", folder.display()))?;
    let file = folder.join("telinha.json");
    let (cfg, problem) = match Config::load(&file) {
        Ok(cfg) => (cfg, None),
        Err(e) => {
            // Guarda o arquivo com defeito e abre com o painel inicial, em vez de não abrir.
            let copy = file.with_file_name("telinha-com-erro.json");
            let _ = std::fs::copy(&file, &copy);
            (Config::default(), Some(format!("{e} Voltei ao painel inicial e guardei o antigo em {}.", copy.display())))
        }
    };
    let app = Arc::new(App::new(folder, cfg));
    let port = server::start(&app)?;
    let done = Arc::new(std::sync::Mutex::new(false));

    let part = |work: fn(&App)| {
        let app = app.clone();
        std::thread::spawn(move || work(&app))
    };
    part(App::read_computer);
    part(App::follow_weather);
    part(discord::follow);
    let screen = {
        let (app, done) = (app.clone(), done.clone());
        std::thread::spawn(move || {
            let result = app.draw_screen();
            *done.lock().unwrap() = true;
            tray::finished();
            result
        })
    };
    tray::run(tray::Actions {
        editor: format!("http://127.0.0.1:{port}/"),
        show,
        greeting: problem,
        stop: Box::new(move || {
            app.change(|s| s.stop = true);
            // O Windows força o encerramento em poucos segundos, então a espera é curta.
            let limit = Instant::now() + Duration::from_secs(4);
            while !*done.lock().unwrap() && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(30));
            }
        }),
    });
    screen.join().unwrap_or_else(|_| Err("O programa parou por um erro interno.".into()))
}

fn start() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] if install::is_here() => run(install::data()?, true),
        [] => install::offer(),
        ["--inicio"] => run(install::data()?, false),
        ["--dados", folder] => run(folder.into(), false),
        ["--instalar"] => install::install_quietly(),
        ["--desinstalar"] => install::uninstall(),
        ["--desinstalar", "--sim"] => install::remove(false),
        _ => Err(HELP.into()),
    }
}

fn main() -> ExitCode {
    let Err(error) = start() else { return ExitCode::SUCCESS };
    let (text, title) = (wide(&error), wide("Telinha"));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR) };
    ExitCode::FAILURE
}
