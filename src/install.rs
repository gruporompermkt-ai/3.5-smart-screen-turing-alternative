//! Instala, atualiza e remove o programa, só para a conta de quem está usando o Windows.
//!
//! O instalador é o próprio programa: aberto de fora da pasta dele, ele oferece a instalação. Nada
//! aqui precisa de administrador.

use crate::metrics::wide;
use crate::{system, tray};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::core::GUID;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const NAME: &str = "Telinha";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PAGE: &str = env!("CARGO_PKG_REPOSITORY");
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Onde o Gerenciador de Tarefas anota o que o usuário desativou.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Telinha";

fn known_folder(id: &GUID) -> Result<PathBuf, String> {
    unsafe {
        let mut text = null_mut();
        let status = SHGetKnownFolderPath(id, 0, null_mut(), &mut text);
        let length = if status == 0 { (0..).take_while(|&i| *text.add(i) != 0).count() } else { 0 };
        let path = String::from_utf16_lossy(if length > 0 { std::slice::from_raw_parts(text, length) } else { &[] });
        CoTaskMemFree(text.cast());
        if path.is_empty() { Err("O Windows não informou as pastas da sua conta.".into()) } else { Ok(path.into()) }
    }
}

/// Onde o programa fica depois de instalado.
fn program() -> Result<PathBuf, String> {
    Ok(known_folder(&FOLDERID_LocalAppData)?.join("Programs").join(NAME).join("telinha.exe"))
}

/// Telas, fotos e ajustes. Ficam à parte, para sobreviver a uma atualização.
pub fn data() -> Result<PathBuf, String> {
    Ok(known_folder(&FOLDERID_RoamingAppData)?.join(NAME))
}

fn shortcut() -> Result<PathBuf, String> {
    Ok(known_folder(&FOLDERID_Programs)?.join("Telinha.lnk"))
}

/// Este processo é a cópia instalada, e não o arquivo baixado.
pub fn is_here() -> bool {
    let real = |path: PathBuf| path.canonicalize().ok();
    let (me, installed) = (std::env::current_exe().ok().and_then(real), program().ok().and_then(real));
    me.is_some() && me == installed
}

/* Registro do Windows, sempre na parte da conta do usuário. */

fn write(key: &str, name: &str, kind: u32, data: &[u8]) -> Result<(), String> {
    let (key, name) = (wide(key), wide(name));
    let (data, size) = (data.as_ptr().cast(), data.len() as u32);
    match unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), kind, data, size) } {
        0 => Ok(()),
        error => Err(format!("O Windows não deixou gravar um ajuste: {}", std::io::Error::from_raw_os_error(error as i32))),
    }
}

fn write_text(key: &str, name: &str, text: &str) -> Result<(), String> {
    let bytes: Vec<u8> = wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
    write(key, name, REG_SZ, &bytes)
}

fn read(key: &str, name: &str) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(name));
    let mut data = vec![0u8; 4096];
    let mut size = data.len() as u32;
    let any = RRF_RT_ANY;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), any, null_mut(), data.as_mut_ptr().cast(), &mut size)
    };
    data.truncate(size as usize);
    (status == 0).then_some(data)
}

fn erase(key: &str, name: &str) {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}

pub fn starts_with_windows() -> bool {
    // O primeiro byte ímpar quer dizer que foi desativado no Gerenciador de Tarefas.
    let turned_off = read(APPROVED, NAME).is_some_and(|b| b.first().is_some_and(|b| b % 2 == 1));
    read(RUN, NAME).is_some() && !turned_off
}

pub fn start_with_windows(on: bool) -> Result<(), String> {
    if !on {
        erase(RUN, NAME);
        return Ok(());
    }
    let program = program()?;
    if !program.exists() {
        return Err("Instale a Telinha para ela poder abrir com o Windows.".into());
    }
    erase(APPROVED, NAME);
    write_text(RUN, NAME, &format!("\"{}\" --inicio", program.display()))
}

/* Janelas de pergunta. */

struct Question<'a> {
    title: &'a str,
    text: &'a str,
    yes: &'a str,
    /// Caixinha de escolha e como ela começa.
    check: (&'a str, bool),
}

/// Mostra a pergunta. Devolve se a pessoa aceitou e como ficou a caixinha.
fn ask(q: &Question) -> (bool, bool) {
    const YES: i32 = 100;
    type Dialog = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut i32) -> i32;
    let (window, title, text, yes, check) = (wide(NAME), wide(q.title), wide(q.text), wide(q.yes), wide(q.check.0));
    let button = TASKDIALOG_BUTTON { nButtonID: YES, pszButtonText: yes.as_ptr() };
    unsafe {
        let mut config: TASKDIALOGCONFIG = std::mem::zeroed();
        config.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
        config.hInstance = GetModuleHandleW(null());
        config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | if q.check.1 { TDF_VERIFICATION_FLAG_CHECKED } else { 0 };
        config.dwCommonButtons = TDCBF_CANCEL_BUTTON;
        config.pszWindowTitle = window.as_ptr();
        config.Anonymous1.pszMainIcon = 1 as *const u16; // o ícone do próprio programa
        config.pszMainInstruction = title.as_ptr();
        config.pszContent = text.as_ptr();
        config.cButtons = 1;
        config.pButtons = &button;
        config.nDefaultButton = YES;
        config.pszVerificationText = check.as_ptr();
        config.cxWidth = 240;
        // Chamada pelo nome, porque só existe na versão atual dos controles do Windows.
        let library = LoadLibraryW(wide("comctl32.dll").as_ptr());
        if let Some(show) = GetProcAddress(library, c"TaskDialogIndirect".as_ptr().cast()) {
            let show: Dialog = std::mem::transmute(show);
            let (mut pressed, mut checked) = (0, 0);
            if show(&config, &mut pressed, null_mut(), &mut checked) == 0 {
                return (pressed == YES, checked != 0);
            }
        }
        let text = wide(&format!("{}\n\n{}", q.title, q.text));
        let answer = MessageBoxW(null_mut(), text.as_ptr(), window.as_ptr(), MB_OKCANCEL | MB_ICONQUESTION);
        (answer == IDOK, q.check.1)
    }
}

/// Pergunta antes de instalar ou atualizar. É o que aparece ao abrir o arquivo baixado.
pub fn offer() -> Result<(), String> {
    let update = program()?.exists();
    let mut text = String::from(if update {
        "Suas telas, fotos e ajustes continuam iguais."
    } else {
        "Fica só na sua conta do Windows e não precisa de administrador. \
         A personalização abre no navegador e só funciona neste PC."
    });
    if system::programs().iter().any(|name| name.eq_ignore_ascii_case("UsbMonitor.exe")) {
        text += "\n\nO UsbMonitor está aberto e usa a mesma telinha. Feche-o para a Telinha conseguir se conectar.";
    }
    let title = format!("{} a Telinha {VERSION}?", if update { "Atualizar" } else { "Instalar" });
    let (yes, startup) = ask(&Question {
        title: &title,
        text: &text,
        yes: if update { "Atualizar" } else { "Instalar" },
        check: ("Abrir com o Windows", !update || starts_with_windows()),
    });
    if yes { install(startup, &[]) } else { Ok(()) }
}

/// Instala sem perguntar nada. Uma atualização mantém a escolha de abrir ou não com o Windows.
pub fn install_quietly() -> Result<(), String> {
    let startup = !program()?.exists() || starts_with_windows();
    install(startup, &["--inicio"])
}

fn install(startup: bool, open_with: &[&str]) -> Result<(), String> {
    if !tray::close_other() {
        return Err("A Telinha que está aberta não fechou. Clique em Sair no ícone dela, perto do relógio, e tente de novo.".into());
    }
    let program = program()?;
    let folder = program.parent().ok_or("Pasta de instalação inválida.")?;
    copy_program(&program).map_err(|e| format!("Não consegui copiar o programa para {}: {e}", folder.display()))?;
    retire_old_task();
    start_with_windows(startup)?;
    create_shortcut(&shortcut()?, &program)?;
    register(&program)?;
    Command::new(&program)
        .args(open_with)
        .current_dir(folder)
        .spawn()
        .map_err(|e| format!("Instalei a Telinha, mas ela não abriu: {e}"))?;
    Ok(())
}

/// Grava os bytes em vez de copiar o arquivo: a cópia levaria junto a marca de "baixado da
/// internet", e o Windows perguntaria se pode abrir a cada vez que o PC ligasse.
fn copy_program(to: &Path) -> std::io::Result<()> {
    let bytes = std::fs::read(std::env::current_exe()?)?;
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut tries = 0;
    loop {
        match std::fs::write(to, &bytes) {
            // O antivírus pode segurar o arquivo antigo por alguns segundos.
            Err(_) if tries < 20 => tries += 1,
            result => return result,
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// A versão 0.1 abria com o Windows por uma tarefa com este nome. Com as duas, abriria a antiga.
fn retire_old_task() {
    let _ = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", NAME, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Aparece em Configurações > Aplicativos instalados, com a opção de desinstalar.
fn register(program: &Path) -> Result<(), String> {
    let path = program.display();
    let folder = program.parent().unwrap_or(program).display().to_string();
    for (name, text) in [
        ("DisplayName", NAME),
        ("DisplayVersion", VERSION),
        ("Publisher", "gruporompermkt-ai"),
        ("DisplayIcon", &path.to_string()),
        ("InstallLocation", &folder),
        ("URLInfoAbout", PAGE),
        ("UninstallString", &format!("\"{path}\" --desinstalar")),
    ] {
        write_text(UNINSTALL, name, text)?;
    }
    let size = std::fs::metadata(program).map_or(0, |m| m.len() / 1024) as u32;
    for (name, number) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        write(UNINSTALL, name, REG_DWORD, &number.to_le_bytes())?;
    }
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let (yes, everything) = ask(&Question {
        title: "Remover a Telinha deste PC?",
        text: "O programa, o atalho e a abertura com o Windows saem. A telinha fica apagada ou com a última imagem.",
        yes: "Remover",
        check: ("Apagar também minhas telas, fotos e ajustes", false),
    });
    if yes { remove(everything) } else { Ok(()) }
}

/// Tira o programa da pasta dele, para a primeira que aceitar, e diz onde ele ficou.
fn move_away<const N: usize>(program: &Path, folders: [Option<PathBuf>; N]) -> Option<PathBuf> {
    let name = format!("telinha-removida-{}.exe", std::process::id());
    folders.into_iter().flatten().map(|folder| folder.join(&name)).find(|to| std::fs::rename(program, to).is_ok())
}

/// Remove sem perguntar. `everything` inclui o que o usuário criou.
pub fn remove(everything: bool) -> Result<(), String> {
    if !tray::close_other() {
        return Err("A Telinha não fechou. Clique em Sair no ícone dela, perto do relógio, e tente de novo.".into());
    }
    erase(RUN, NAME);
    erase(APPROVED, NAME);
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(UNINSTALL).as_ptr()) };
    let _ = std::fs::remove_file(shortcut()?);
    if everything {
        let _ = std::fs::remove_dir_all(data()?);
    }
    // Um programa aberto não consegue se apagar, mas pode ser mudado de pasta e apagado depois.
    let program = program()?;
    // Na pasta temporária, o Windows limpa se algo sobrar. Se ela fica em outro disco, a mudança
    // não é possível, e serve a pasta de cima, que está no mesmo disco do programa.
    let above = program.parent().and_then(Path::parent).map(Path::to_path_buf);
    if let Some(leftover) = move_away(&program, [Some(std::env::temp_dir()), above]) {
        if let Some(folder) = program.parent() {
            let _ = std::fs::remove_dir(folder);
        }
        let _ = Command::new("cmd.exe")
            // Sem tratamento, porque o cmd entende aspas de um jeito só dele.
            .raw_arg("/d /c \"ping -n 4 127.0.0.1 >nul & del /q \"%SOBRA%\"\"")
            .env("SOBRA", &leftover)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    Ok(())
}

/* Atalho do menu Iniciar. O windows-sys não traz as tabelas de funções dos objetos do Windows,
então cada função é chamada pela posição que a documentação dá a ela. */

unsafe fn method<F>(object: *mut c_void, position: usize) -> F {
    let table = *object.cast::<*const usize>();
    std::mem::transmute_copy(&*table.add(position))
}

fn create_shortcut(link: &Path, program: &Path) -> Result<(), String> {
    const SHELL_LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    const RELEASE: usize = 2;
    type Ask = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type SetText = unsafe extern "system" fn(*mut c_void, *const u16) -> i32;
    type Save = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32;

    let text = |path: &Path| wide(&path.display().to_string());
    let (path, folder) = (text(program), text(program.parent().unwrap_or(program)));
    let (about, target) = (wide("Painel vivo para a telinha USB"), text(link));
    let failed = || "Não consegui criar o atalho no menu Iniciar.".to_string();
    if let Some(folder) = link.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut shell = null_mut();
        if CoCreateInstance(&ShellLink, null_mut(), CLSCTX_INPROC_SERVER, &SHELL_LINK, &mut shell) != 0 {
            return Err(failed());
        }
        // Posições na tabela: 7 é a descrição, 9 é a pasta de trabalho e 20 é o programa.
        for (position, value) in [(7, &about), (9, &folder), (20, &path)] {
            method::<SetText>(shell, position)(shell, value.as_ptr());
        }
        let mut file = null_mut();
        let mut status = method::<Ask>(shell, 0)(shell, &PERSIST_FILE, &mut file);
        if status == 0 {
            status = method::<Save>(file, 6)(file, target.as_ptr(), 1);
            method::<Release>(file, RELEASE)(file);
        }
        method::<Release>(shell, RELEASE)(shell);
        if status == 0 { Ok(()) } else { Err(failed()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programa_removido_vai_para_a_primeira_pasta_que_aceita() {
        let folder = std::env::temp_dir().join(format!("telinha-remocao-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("programa")).unwrap();
        let program = folder.join("programa").join("telinha.exe");
        std::fs::write(&program, "x").unwrap();
        let moved = move_away(&program, [Some(folder.join("nao-existe")), None, Some(folder.clone())]).unwrap();
        assert!(moved.is_file() && !program.exists() && moved.parent() == Some(&folder));
        assert_eq!(move_away(&program, [Some(folder.clone())]), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn as_pastas_ficam_na_conta_do_usuario() {
        let (program, data, link) = (program().unwrap(), data().unwrap(), shortcut().unwrap());
        assert!(program.ends_with(r"Programs\Telinha\telinha.exe") && data.ends_with("Telinha"));
        assert!(link.ends_with(r"Programs\Telinha.lnk") && program.is_absolute());
        assert!(!is_here(), "os testes não rodam da pasta instalada");
    }

    #[test]
    fn grava_le_e_apaga_no_registro() {
        let key = format!(r"Software\telinha-teste-{}", std::process::id());
        assert_eq!(read(&key, "nada"), None);
        write_text(&key, "texto", "João").unwrap();
        write(&key, "numero", REG_DWORD, &7u32.to_le_bytes()).unwrap();
        let text: Vec<u8> = wide("João").into_iter().flat_map(u16::to_le_bytes).collect();
        assert_eq!((read(&key, "texto"), read(&key, "numero")), (Some(text), Some(vec![7, 0, 0, 0])));
        erase(&key, "texto");
        assert_eq!(read(&key, "texto"), None);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
        assert_eq!(read(&key, "numero"), None);
    }

    #[test]
    fn o_atalho_aponta_para_o_programa() {
        let folder = std::env::temp_dir().join(format!("telinha-atalho-é-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (link, program) = (folder.join("Telinha.lnk"), std::env::current_exe().unwrap());
        create_shortcut(&link, &program).unwrap();
        // O Windows guarda a pasta inteira e, à parte, o nome do programa.
        let bytes = std::fs::read(&link).unwrap();
        for part in [program.parent().unwrap().as_os_str(), program.file_name().unwrap()] {
            let part = part.to_str().unwrap();
            let text: Vec<u8> = part.encode_utf16().flat_map(u16::to_le_bytes).collect();
            assert!(bytes.windows(text.len()).any(|w| w == text), "falta no atalho: {part}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Refaz o ícone do executável: `cargo test desenha_o_icone -- --ignored`.
    #[test]
    #[ignore]
    fn desenha_o_icone() {
        let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
        let images: Vec<_> = sizes.iter().map(|&size| crate::draw::icon_png(size)).collect();
        let mut ico = [0u16, 1, sizes.len() as u16].map(u16::to_le_bytes).concat();
        let mut at = ico.len() + 16 * sizes.len();
        for (size, image) in sizes.iter().zip(&images) {
            let side = *size as u8; // 256 vira 0, como o formato pede
            ico.extend([side, side, 0, 0, 1, 0, 32, 0]);
            ico.extend((image.len() as u32).to_le_bytes());
            ico.extend((at as u32).to_le_bytes());
            at += image.len();
        }
        ico.extend(images.concat());
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/icone.ico"), ico).unwrap();
    }
}
