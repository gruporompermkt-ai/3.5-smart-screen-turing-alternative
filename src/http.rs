//! Pedidos à internet pelo próprio Windows (WinHTTP), que já cuida de certificados e proxy.

use crate::metrics::wide;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;

/// Resposta maior que isto é recusada: nada do que o programa pede chega perto.
const LARGEST: usize = 8 * 1024 * 1024;

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        if handle.is_null() { Err(failure()) } else { Ok(Handle(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn failure() -> String {
    format!("sem resposta da internet ({})", std::io::Error::last_os_error())
}

pub fn get(url: &str) -> Result<Vec<u8>, String> {
    match request("GET", url, None)? {
        (200..=299, answer) => Ok(answer),
        (status, _) => Err(format!("o serviço respondeu com erro {status}")),
    }
}

/// Envia um formulário e devolve o código e o texto da resposta, mesmo quando é um erro.
pub fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<(u32, Vec<u8>), String> {
    let body: Vec<String> =
        fields.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect();
    request("POST", url, Some(body.join("&")))
}

/// Prepara um texto para ir em um endereço.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn request(method: &str, url: &str, body: Option<String>) -> Result<(u32, Vec<u8>), String> {
    let rest = url.strip_prefix("https://").ok_or("só endereços https são aceitos")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, path) = (wide(host), wide(&format!("/{path}")));
    unsafe {
        let agent = wide("telinha");
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 12_000);
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            wide(method).as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let headers = wide("Content-Type: application/x-www-form-urlencoded\r\n");
        let body = body.unwrap_or_default();
        let (headers, size) =
            if body.is_empty() { (null(), 0) } else { (headers.as_ptr(), headers.len() as u32 - 1) };
        let length = body.len() as u32;
        let sent = WinHttpSendRequest(request.0, headers, size, body.as_ptr().cast(), length, length, 0);
        if sent == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(failure());
        }

        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            null_mut(),
        );
        let mut answer = Vec::new();
        let mut chunk = vec![0u8; 16 * 1024];
        loop {
            let mut read = 0;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read) == 0 {
                return Err(failure());
            }
            if read == 0 {
                break;
            }
            answer.extend_from_slice(&chunk[..read as usize]);
            if answer.len() > LARGEST {
                return Err("a resposta veio grande demais".into());
            }
        }
        Ok((status, answer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endereco_com_acento_e_espaco() {
        assert_eq!(encode("São Paulo"), "S%C3%A3o%20Paulo");
    }

    #[test]
    fn recusa_endereco_sem_protecao() {
        assert!(get("http://exemplo.com").is_err());
    }
}
