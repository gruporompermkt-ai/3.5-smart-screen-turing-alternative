//! Ícone perto do relógio: mostra o estado, abre a configuração e fecha o programa.

use crate::metrics::wide;
use crate::{draw, stop_and_wait, STOP};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, NOTIFY_ICON_MESSAGE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLICK: u32 = WM_APP + 1;
const FINISHED: u32 = WM_APP + 2;
const EDIT: usize = 1;
const QUIT: usize = 2;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static ICON: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static CONFIG: OnceLock<PathBuf> = OnceLock::new();
static STATUS: Mutex<String> = Mutex::new(String::new());

/// Mostra o ícone enquanto `work` roda, e volta quando ele terminar.
pub fn run(
    config: Option<PathBuf>,
    work: impl FnOnce() -> Result<(), String> + Send,
) -> Result<(), String> {
    if let Some(path) = config {
        let _ = CONFIG.set(path);
    }
    let window = unsafe { create_window() } as isize;
    WINDOW.store(window, SeqCst);
    *STATUS.lock().unwrap() = "Telinha: conectando".into();
    notify(NIM_ADD, None);

    let result = std::thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let result = work();
            unsafe { PostMessageW(window as HWND, FINISHED, 0, 0) };
            result
        });
        unsafe {
            let mut message = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
        worker.join()
    });
    notify(NIM_DELETE, None);
    result.unwrap_or_else(|_| Err("O programa parou por um erro interno.".into()))
}

/// Texto que aparece ao passar o mouse no ícone.
pub fn status(text: &str) {
    *STATUS.lock().unwrap() = text.into();
    notify(NIM_MODIFY, None);
}

/// Aviso no canto da tela.
pub fn warn(text: &str) {
    notify(NIM_MODIFY, Some(text));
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
        copy(&mut data.szTip, &STATUS.lock().unwrap());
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

    let png = draw::icon_png();
    let icon = CreateIconFromResourceEx(
        png.as_ptr(),
        png.len() as u32,
        1,
        0x0003_0000,
        32,
        32,
        LR_DEFAULTCOLOR,
    );
    ICON.store(icon as isize, SeqCst);

    // Uma janela comum, nunca mostrada: é ela que recebe o aviso de que o Windows vai desligar.
    let (none, name) = (null_mut(), class.as_ptr());
    CreateWindowExW(0, name, name, WS_OVERLAPPED, 0, 0, 0, 0, none, null_mut(), instance, null())
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        CLICK if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) => open_menu(window),
        WM_COMMAND if w & 0xFFFF == EDIT => edit_config(),
        WM_COMMAND if w & 0xFFFF == QUIT => STOP.store(true, SeqCst),
        WM_ENDSESSION if w != 0 => stop_and_wait(),
        FINISHED => PostQuitMessage(0),
        // A barra de tarefas foi criada depois do programa, ou reiniciou: põe o ícone de novo.
        _ if message == TASKBAR_CREATED.load(SeqCst) => notify(NIM_ADD, None),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

unsafe fn open_menu(window: HWND) {
    let menu = CreatePopupMenu();
    let status = wide(&STATUS.lock().unwrap());
    let edit = if CONFIG.get().is_some() { MF_STRING } else { MF_GRAYED };
    AppendMenuW(menu, MF_GRAYED, 0, status.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, edit, EDIT, wide("Editar configuração").as_ptr());
    AppendMenuW(menu, MF_STRING, QUIT, wide("Sair").as_ptr());
    let mut mouse = POINT { x: 0, y: 0 };
    GetCursorPos(&mut mouse);
    SetForegroundWindow(window); // sem isto, o menu não some ao clicar fora dele
    TrackPopupMenu(menu, TPM_RIGHTBUTTON, mouse.x, mouse.y, 0, window, null());
    DestroyMenu(menu);
}

unsafe fn edit_config() {
    let Some(path) = CONFIG.get() else { return };
    let (editor, file) = (wide("notepad.exe"), wide(&format!("\"{}\"", path.display())));
    let open = wide("open");
    ShellExecuteW(null_mut(), open.as_ptr(), editor.as_ptr(), file.as_ptr(), null(), SW_SHOWNORMAL);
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
}
