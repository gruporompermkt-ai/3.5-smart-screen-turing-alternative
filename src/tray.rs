//! Ícone perto do relógio: mostra o estado, abre o editor e fecha o programa.

use crate::metrics::wide;
use crate::{draw, install};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    AssocQueryStringW, ShellExecuteW, Shell_NotifyIconW, ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFY_ICON_MESSAGE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLICK: u32 = WM_APP + 1;
const FINISHED: u32 = WM_APP + 2;
const SHOW_EDITOR: u32 = WM_APP + 3;
const EDIT: usize = 1;
/// O mesmo número da versão 0.1, para o instalador saber fechar as duas.
const QUIT: usize = 2;
const STARTUP: usize = 3;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static ICON: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static STATUS: Mutex<String> = Mutex::new(String::new());
static ACTIONS: OnceLock<Actions> = OnceLock::new();

pub struct Actions {
    /// Endereço do editor.
    pub editor: String,
    /// Abre o editor assim que o ícone aparecer.
    pub show: bool,
    /// Aviso para mostrar assim que o ícone aparecer.
    pub greeting: Option<String>,
    /// Pede para o programa parar e espera a telinha terminar o que está mostrando.
    pub stop: Box<dyn Fn() + Send + Sync>,
}

/// Mostra o ícone e só volta quando `finished` for chamado.
pub fn run(actions: Actions) {
    let greeting = actions.greeting.clone();
    if actions.show {
        open_editor(&actions.editor);
    }
    let _ = ACTIONS.set(actions);
    let window = unsafe { create_window() };
    WINDOW.store(window as isize, SeqCst);
    notify(NIM_ADD, None);
    if let Some(text) = greeting {
        warn(&text);
    }
    unsafe {
        let mut message = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
    notify(NIM_DELETE, None);
}

/// Fecha o ícone. Pode ser chamado de qualquer parte do programa.
pub fn finished() {
    unsafe { PostMessageW(WINDOW.load(SeqCst) as HWND, FINISHED, 0, 0) };
}

fn current_status() -> String {
    STATUS.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Texto que aparece ao passar o mouse no ícone.
pub fn status(text: &str) {
    *STATUS.lock().unwrap_or_else(PoisonError::into_inner) = text.into();
    notify(NIM_MODIFY, None);
}

/// Aviso no canto da tela.
pub fn warn(text: &str) {
    notify(NIM_MODIFY, Some(text));
}

/// O programa que abre as páginas da internet neste PC.
fn default_browser() -> Option<PathBuf> {
    let (http, open, mut path, mut size) = (wide("http"), wide("open"), [0u16; 1024], 1024);
    let (http, open, text) = (http.as_ptr(), open.as_ptr(), path.as_mut_ptr());
    let status = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, http, open, text, &mut size) };
    let text = path.get(..(size as usize).checked_sub(1)?)?;
    (status == 0).then(|| String::from_utf16_lossy(text).into())
}

/// Mostra o editor em uma janela só dele, sem abas nem endereço, quando o navegador sabe fazer
/// isso. Nos outros, abre em uma aba comum.
fn open_editor(address: &str) {
    const KNOW_HOW: [&str; 4] = ["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe"];
    let browser = default_browser().filter(|path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        KNOW_HOW.contains(&name.as_str())
    });
    let own_window = |path: PathBuf| {
        let size = "--window-size=1480,920";
        std::process::Command::new(path).arg(format!("--app={address}")).arg(size).spawn().is_ok()
    };
    if !browser.is_some_and(own_window) {
        open_link(address);
    }
}

fn open_link(address: &str) {
    let (open, address) = (wide("open"), wide(address));
    unsafe {
        ShellExecuteW(null_mut(), open.as_ptr(), address.as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
}

/// A janela de um programa já aberto, desta versão ou da 0.1.
fn other_window() -> Option<HWND> {
    let name = wide("telinha");
    let window = unsafe { FindWindowW(name.as_ptr(), name.as_ptr()) };
    (!window.is_null()).then_some(window)
}

/// Pede ao programa já aberto que mostre o editor.
pub fn show_other() {
    if let Some(window) = other_window() {
        unsafe {
            // Sem esta permissão, o navegador abriria atrás das outras janelas.
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            AllowSetForegroundWindow(process);
            PostMessageW(window, SHOW_EDITOR, 0, 0);
        }
    }
}

/// Fecha o programa já aberto e espera ele sair. Falso se ele não fechou.
pub fn close_other() -> bool {
    let limit = Instant::now() + Duration::from_secs(12);
    while let Some(window) = other_window() {
        if Instant::now() > limit {
            return false;
        }
        unsafe { PostMessageW(window, WM_COMMAND, QUIT, 0) };
        std::thread::sleep(Duration::from_millis(250));
    }
    // A janela some um instante antes de o arquivo do programa ficar livre.
    std::thread::sleep(Duration::from_millis(400));
    true
}

fn notify(action: NOTIFY_ICON_MESSAGE, warning: Option<&str>) {
    let window = WINDOW.load(SeqCst) as HWND;
    if window.is_null() {
        return;
    }
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = CLICK;
        data.hIcon = ICON.load(SeqCst) as HICON;
        copy(&mut data.szTip, &current_status());
        if let Some(text) = warning {
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_WARNING;
            copy(&mut data.szInfoTitle, "Telinha");
            copy(&mut data.szInfo, text);
        }
        Shell_NotifyIconW(action, &data);
    }
}

/// Copia o que couber, deixando o zero que marca o fim do texto.
fn copy(target: &mut [u16], text: &str) {
    let room = target.len() - 1;
    target[..room].iter_mut().zip(text.encode_utf16()).for_each(|(slot, unit)| *slot = unit);
}

unsafe fn create_window() -> HWND {
    let class = wide("telinha");
    let instance = GetModuleHandleW(null());
    let mut info: WNDCLASSW = std::mem::zeroed();
    info.lpfnWndProc = Some(on_message);
    info.hInstance = instance;
    info.lpszClassName = class.as_ptr();
    RegisterClassW(&info);
    TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), SeqCst);

    let png = draw::icon_png(32);
    let (bytes, size) = (png.as_ptr(), png.len() as u32);
    let icon = CreateIconFromResourceEx(bytes, size, 1, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR);
    ICON.store(icon as isize, SeqCst);

    // Uma janela comum, nunca mostrada: é ela que recebe o aviso de que o Windows vai desligar.
    let (none, name) = (null_mut(), class.as_ptr());
    CreateWindowExW(0, name, name, WS_OVERLAPPED, 0, 0, 0, 0, none, null_mut(), instance, null())
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(actions) = ACTIONS.get() else { return DefWindowProcW(window, message, w, l) };
    match message {
        CLICK if l as u32 == WM_LBUTTONUP => open_editor(&actions.editor),
        CLICK if l as u32 == WM_RBUTTONUP => open_menu(window),
        SHOW_EDITOR => open_editor(&actions.editor),
        WM_COMMAND if w & 0xFFFF == EDIT => open_editor(&actions.editor),
        WM_COMMAND if w & 0xFFFF == STARTUP => {
            if let Err(e) = install::start_with_windows(!install::starts_with_windows()) {
                warn(&e);
            }
        }
        WM_COMMAND if w & 0xFFFF == QUIT => (actions.stop)(),
        WM_ENDSESSION if w != 0 => (actions.stop)(),
        FINISHED => PostQuitMessage(0),
        // A barra de tarefas foi criada depois do programa, ou reiniciou: põe o ícone de novo.
        _ if message == TASKBAR_CREATED.load(SeqCst) => notify(NIM_ADD, None),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

unsafe fn open_menu(window: HWND) {
    let menu = CreatePopupMenu();
    let status = wide(&current_status());
    let startup = if install::starts_with_windows() { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(menu, MF_GRAYED, 0, status.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, EDIT, wide("Personalizar").as_ptr());
    AppendMenuW(menu, startup, STARTUP, wide("Abrir com o Windows").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, QUIT, wide("Sair").as_ptr());
    SetMenuDefaultItem(menu, EDIT as u32, 0);
    let mut mouse = POINT { x: 0, y: 0 };
    GetCursorPos(&mut mouse);
    SetForegroundWindow(window); // sem isto, o menu não some ao clicar fora dele
    TrackPopupMenu(menu, TPM_RIGHTBUTTON, mouse.x, mouse.y, 0, window, null());
    DestroyMenu(menu);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_longo_e_cortado_e_termina_em_zero() {
        let mut target = [0u16; 5];
        copy(&mut target, "ação longa");
        assert_eq!(String::from_utf16_lossy(&target), "ação\0");
    }

    #[test]
    fn acha_o_navegador_do_pc() {
        assert!(default_browser().is_some_and(|path| path.is_file()), "todo Windows tem um navegador padrão");
    }
}
