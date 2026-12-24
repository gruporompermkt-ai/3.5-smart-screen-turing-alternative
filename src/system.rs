//! O que o programa pergunta ao Windows: tela cheia, programas abertos, sorteio e segredos.

use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};

/// Um jogo ou vídeo ocupa a tela inteira. É o mesmo sinal que o Windows usa para calar avisos.
pub fn full_screen() -> bool {
    let mut state = 0;
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } == 0;
    ok && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
}

/// Nomes dos programas abertos, sem repetição: "cs2.exe".
pub fn programs() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            names.push(String::from_utf16_lossy(&entry.szExeFile[..end]));
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// Dá acesso a um arquivo como se já estivesse na memória. O Windows só lê os pedaços usados.
/// Vale até o programa fechar, então serve para arquivos que ninguém muda, como as fontes.
pub fn map_file(path: &Path) -> Option<&'static [u8]> {
    let file = std::fs::File::open(path).ok()?;
    let size = usize::try_from(file.metadata().ok()?.len()).ok().filter(|size| *size > 0)?;
    unsafe {
        let map = CreateFileMappingW(file.as_raw_handle(), null(), PAGE_READONLY, 0, 0, null());
        if map.is_null() {
            return None;
        }
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, size).Value;
        CloseHandle(map); // o acesso continua valendo sem ele
        (!view.is_null()).then(|| std::slice::from_raw_parts(view.cast(), size))
    }
}

/// Texto sorteado, só com letras minúsculas e números.
pub fn random_text(length: usize) -> String {
    let mut bytes = vec![0u8; length];
    let flags = BCRYPT_USE_SYSTEM_PREFERRED_RNG;
    let status = unsafe { BCryptGenRandom(null_mut(), bytes.as_mut_ptr(), length as u32, flags) };
    assert_eq!(status, 0, "o Windows não conseguiu sortear");
    // 32 símbolos: cada um usa exatamente 5 bits, sem favorecer nenhum.
    const SYMBOLS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    bytes.iter().map(|b| SYMBOLS[usize::from(b % 32)] as char).collect()
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hash = [0u8; 32];
    let algorithm = BCRYPT_SHA256_ALG_HANDLE;
    let status = unsafe {
        BCryptHash(algorithm, null(), 0, data.as_ptr(), data.len() as u32, hash.as_mut_ptr(), 32)
    };
    assert_eq!(status, 0, "o Windows não calculou o resumo");
    hash
}

/// Cifra com a chave da conta do Windows: outro usuário ou outro PC não consegue ler.
pub fn protect(secret: &[u8]) -> Option<Vec<u8>> {
    dpapi(secret, |input, output| unsafe {
        CryptProtectData(input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, output)
    })
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, |input, output| unsafe {
        CryptUnprotectData(input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, output)
    })
}

fn dpapi(data: &[u8], work: impl FnOnce(*const CRYPT_INTEGER_BLOB, *mut CRYPT_INTEGER_BLOB) -> i32) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    if work(&input, &mut output) == 0 {
        return None;
    }
    unsafe {
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumo_confere_com_o_exemplo_do_padrao() {
        let hex: String = sha256(b"abc").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn segredo_volta_igual_e_nao_fica_legivel() {
        let secret = b"um segredo qualquer";
        let hidden = protect(secret).unwrap();
        assert!(!hidden.windows(7).any(|w| w == b"segredo"));
        assert_eq!(unprotect(&hidden).unwrap(), secret);
        assert_eq!(unprotect(b"lixo"), None);
    }

    #[test]
    fn sorteio_so_usa_letras_e_numeros() {
        let (a, b) = (random_text(43), random_text(43));
        assert!(a != b && a.len() == 43 && crate::config::is_photo_id(&a[..24]));
    }

    #[test]
    fn arquivo_mapeado_e_igual_ao_lido() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(map_file(&path).unwrap(), std::fs::read(&path).unwrap());
        assert!(map_file(Path::new("nao-existe")).is_none());
    }

    #[test]
    fn acha_os_programas_abertos() {
        assert!(programs().iter().any(|name| name.eq_ignore_ascii_case("explorer.exe")));
    }
}
