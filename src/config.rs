//! Leitura do `telinha.toml`.

use crate::lcd::Posicao;
use serde::Deserialize;
use toml::{Table, Value};

/// O arquivo que acompanha o projeto também define os valores padrão, então os dois nunca divergem.
const PADRAO: &str = include_str!("../telinha.toml");

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
pub struct Cor(pub u8, pub u8, pub u8);

impl TryFrom<String> for Cor {
    type Error = String;

    fn try_from(texto: String) -> Result<Self, String> {
        texto
            .strip_prefix('#')
            .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .map(|n| Cor((n >> 16) as u8, (n >> 8) as u8, n as u8))
            .ok_or_else(|| format!("cor inválida \"{texto}\", use o formato #RRGGBB"))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub porta: String,
    pub posicao: Posicao,
    pub brilho: u8,
    pub intervalo_ms: u64,
    pub discos: Vec<String>,
    pub rede: String,
    pub alerta: Alerta,
    pub aparencia: Aparencia,
    pub cores: Cores,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alerta {
    pub uso: f32,
    pub temperatura: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aparencia {
    pub fonte: String,
    pub fonte_negrito: String,
    pub imagem_de_fundo: String,
    pub opacidade_cartoes: u8,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cores {
    pub fundo: Cor,
    pub cartao: Cor,
    pub texto: Cor,
    pub texto_fraco: Cor,
    pub cpu: Cor,
    pub ram: Cor,
    pub gpu: Cor,
    pub vram: Cor,
    pub disco: Cor,
    pub rede: Cor,
    pub alerta: Cor,
}

impl Config {
    /// Lê a configuração do usuário. O que não estiver nela fica com o valor padrão.
    pub fn parse(texto: &str) -> Result<Self, String> {
        let mut tabela: Table = PADRAO.parse().map_err(|e| format!("{e}"))?;
        merge(&mut tabela, texto.parse().map_err(|e| format!("{e}"))?);
        let cfg: Config = Value::Table(tabela).try_into().map_err(|e| format!("{e}"))?;

        if cfg.brilho > 100 || cfg.aparencia.opacidade_cartoes > 100 {
            return Err("brilho e opacidade_cartoes vão de 0 a 100".into());
        }
        if !(200..=60_000).contains(&cfg.intervalo_ms) {
            return Err("intervalo_ms vai de 200 a 60000".into());
        }
        Ok(cfg)
    }
}

fn merge(base: &mut Table, novo: Table) {
    for (chave, valor) in novo {
        if let (Some(Value::Table(b)), Value::Table(n)) = (base.get_mut(&chave), &valor) {
            merge(b, n.clone());
            continue;
        }
        base.insert(chave, valor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arquivo_vazio_usa_os_padroes() {
        assert_eq!(Config::parse("").unwrap(), Config::parse(PADRAO).unwrap());
    }

    #[test]
    fn muda_so_o_que_foi_escrito() {
        let padrao = Config::parse("").unwrap();
        let cfg = Config::parse("brilho = 7\nposicao = \"em-pe\"\n[cores]\ncpu = \"#010203\"").unwrap();
        assert_eq!(cfg.brilho, 7);
        assert_eq!(cfg.posicao, Posicao::EmPe);
        assert_eq!(cfg.cores.cpu, Cor(1, 2, 3));
        assert_eq!(cfg.cores.gpu, padrao.cores.gpu);
        assert_eq!(cfg.alerta, padrao.alerta);
    }

    #[test]
    fn recusa_valores_errados() {
        for ruim in [
            "brilho = 101",
            "intervalo_ms = 10",
            "brillho = 10",
            "posicao = \"torta\"",
            "[cores]\ncpu = \"azul\"",
            "[cores]\ncpu = \"#12345\"",
            "brilho = ",
        ] {
            assert!(Config::parse(ruim).is_err(), "deveria recusar: {ruim}");
        }
    }
}
