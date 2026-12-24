//! Põe no executável o ícone, o nome, a versão e o manifesto, sem precisar das ferramentas da
//! Microsoft: o arquivo de recursos (.res) é escrito aqui, byte por byte.

use std::path::Path;
use std::{env, fs};

const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;
const LANGUAGE: u16 = 0x0416; // português do Brasil
const UNICODE: u16 = 1200;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icone.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = Vec::new();
    add(&mut res, 0, 0, &[]); // todo .res começa com um recurso vazio
    add_icon(&mut res, &fs::read("icone.ico").expect("falta o arquivo icone.ico"));
    add(&mut res, VERSION, 1, &version());
    add(&mut res, MANIFEST, 1, MANIFEST_TEXT.as_bytes());
    let file = Path::new(&env::var("OUT_DIR").unwrap()).join("telinha.res");
    fs::write(&file, res).expect("não consegui gravar os recursos");
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

fn align(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(4), 0);
}

fn add(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for part in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0x1030, LANGUAGE, 0, 0, 0, 0] {
        res.extend(part.to_le_bytes());
    }
    res.extend(data);
    align(res);
}

/// Separa os tamanhos do .ico, porque dentro do executável cada um é um recurso.
fn add_icon(res: &mut Vec<u8>, ico: &[u8]) {
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for n in 0..count {
        let entry = &ico[6 + 16 * usize::from(n)..][..16];
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
        add(res, ICON, n + 1, &ico[number(12)..][..number(8)]);
        group.extend(&entry[..12]);
        group.extend((n + 1).to_le_bytes());
    }
    add(res, ICON_GROUP, 1, &group);
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Um galho das informações de versão: nome, valor e, dentro dele, outros galhos.
fn node(name: &str, value: &[u8], is_text: bool, inside: &[Vec<u8>]) -> Vec<u8> {
    let length = if is_text { value.len() / 2 } else { value.len() };
    let mut out = vec![0, 0];
    out.extend((length as u16).to_le_bytes());
    out.extend(u16::from(is_text).to_le_bytes());
    out.extend(utf16(name));
    align(&mut out);
    out.extend(value);
    for part in inside {
        align(&mut out);
        out.extend(part);
    }
    let size = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&size);
    out
}

/// O nome e a versão que o Windows mostra no Gerenciador de Tarefas e nos avisos.
fn version() -> Vec<u8> {
    let text = env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts = text.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    let fixed = [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0];
    let fixed: Vec<u8> = fixed.into_iter().flat_map(u32::to_le_bytes).collect();
    let words = [
        ("FileDescription", "Telinha"),
        ("ProductName", "Telinha"),
        ("OriginalFilename", "telinha.exe"),
        ("LegalCopyright", "Licença MIT"),
        ("FileVersion", &text),
        ("ProductVersion", &text),
    ];
    let words: Vec<_> = words.iter().map(|(name, value)| node(name, &utf16(value), true, &[])).collect();
    let table = node(&format!("{LANGUAGE:04X}{UNICODE:04X}"), &[], true, &words);
    let languages = [LANGUAGE.to_le_bytes(), UNICODE.to_le_bytes()].concat();
    let languages = node("Translation", &languages, false, &[]);
    let inside = [node("StringFileInfo", &[], true, &[table]), node("VarFileInfo", &[], true, &[languages])];
    node("VS_VERSION_INFO", &fixed, false, &inside)
}

/// Sem administrador, com as janelas no estilo atual do Windows e nítidas em telas de alta definição.
const MANIFEST_TEXT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
</assembly>
"#;
