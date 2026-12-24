//! A configuração: telas, blocos, funções e aparelho. O editor grava e o programa lê.

use crate::formula::Formula;
use crate::lcd::Posicao;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Lado de cada quadradinho da grade, em pontos da telinha.
pub const CELL: u16 = 20;

/// Telas prontas. As três primeiras vêm ligadas em uma instalação nova.
pub const MODELS: &str = include_str!("../web/modelos.json");

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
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

impl From<Cor> for String {
    fn from(c: Cor) -> String {
        format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// "auto" acha a telinha sozinho. Para fixar, o nome da porta: "COM4".
    pub porta: String,
    pub posicao: Posicao,
    /// De 0 a 100. À noite, a telinha escurece aos poucos até `brilho_noite`.
    pub brilho: u8,
    pub brilho_noite: u8,
    pub fonte: String,
    /// Sem lugar escolhido, o céu segue só o relógio e não há clima.
    pub local: Option<Local>,
    pub alerta_uso: f32,
    pub alerta_temperatura: f32,
    /// Parte do nome da conexão de rede. Vazio mostra a mais ativa.
    pub rede: String,
    /// Segundos em cada tela, quando mais de uma é "sempre".
    pub revezar: u32,
    /// Número do aplicativo criado no Discord. Vazio desliga.
    pub discord: String,
    pub funcoes: Vec<Funcao>,
    pub telas: Vec<Tela>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Local {
    pub nome: String,
    #[serde(default)]
    pub regiao: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Funcao {
    /// Identifica a função nos blocos e em outras fórmulas: "f.custo".
    pub id: String,
    pub nome: String,
    pub formula: String,
    #[serde(default)]
    pub unidade: String,
    #[serde(default)]
    pub casas: u8,
    #[serde(default = "cem")]
    pub max: f64,
}

fn cem() -> f64 {
    100.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tela {
    pub nome: String,
    #[serde(default)]
    pub quando: Quando,
    #[serde(default)]
    pub fundo: Fundo,
    /// Gotas no vidro quando chove lá fora.
    #[serde(default = "sim")]
    pub gotas: bool,
    #[serde(default)]
    pub blocos: Vec<Bloco>,
}

fn sim() -> bool {
    true
}

/// Quando a tela aparece. As que têm motivo passam na frente das que são "sempre".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Quando {
    #[default]
    Sempre,
    Discord,
    TelaCheia,
    Programa {
        nomes: Vec<String>,
    },
    /// De uma hora até a outra, no formato "22:30". Pode passar da meia-noite.
    Horario {
        das: String,
        ate: String,
    },
    Nunca,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Fundo {
    #[default]
    Ceu,
    Fotos {
        fotos: Vec<String>,
        segundos: u32,
        /// A foto acompanha a luz da hora e o tempo lá fora.
        ambiente: bool,
    },
    Cor {
        cor: Cor,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tipo {
    #[default]
    Anel,
    Barra,
    Numero,
    Grafico,
    Resumo,
    Texto,
    Relogio,
    Clima,
    Previsao,
    Sol,
    Discos,
    Nucleos,
    Rede,
    Fotos,
    Call,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Superficie {
    #[default]
    Vidro,
    Escuro,
    Nenhum,
}

/// Um bloco da tela. Posição e tamanho são em quadradinhos da grade. Cada tipo usa só os campos
/// de que precisa.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bloco {
    pub tipo: Tipo,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub fundo: Superficie,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cor: Option<Cor>,
    /// Sem título próprio, usa o nome do dado.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub titulo: Option<String>,
    pub dado: String,
    pub extras: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    pub texto: String,
    pub fotos: Vec<String>,
    pub segundos: u32,
    /// Relógio: letras de vidro, data embaixo e segundos.
    pub letras_de_vidro: bool,
    pub data: bool,
    pub com_segundos: bool,
}

impl Default for Bloco {
    fn default() -> Self {
        Bloco {
            tipo: Tipo::Anel,
            x: 0,
            y: 0,
            w: 6,
            h: 6,
            fundo: Superficie::Vidro,
            cor: None,
            titulo: None,
            dado: String::new(),
            extras: Vec::new(),
            max: None,
            texto: String::new(),
            fotos: Vec::new(),
            segundos: 30,
            letras_de_vidro: true,
            data: true,
            com_segundos: false,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        #[derive(Deserialize)]
        struct Model {
            tela: Tela,
        }
        let models: Vec<Model> = serde_json::from_str(MODELS).expect("os modelos são testados");
        Config {
            porta: "auto".into(),
            posicao: Posicao::Deitada,
            brilho: 45,
            brilho_noite: 15,
            fonte: "Segoe UI".into(),
            local: None,
            alerta_uso: 90.0,
            alerta_temperatura: 80.0,
            rede: String::new(),
            revezar: 30,
            discord: String::new(),
            funcoes: Vec::new(),
            telas: models.into_iter().take(3).map(|m| m.tela).collect(),
        }
    }
}

/// O nome de uma foto guardada: só letras minúsculas e números, nunca um caminho.
pub fn is_photo_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// "22:30" em minutos desde a meia-noite.
pub fn minutes(text: &str) -> Option<u32> {
    let (h, m) = text.split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl Config {
    /// Largura e altura da grade, em quadradinhos.
    pub fn grid(&self) -> (u16, u16) {
        let (w, h) = self.posicao.size();
        (w / CELL, h / CELL)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let cfg: Config = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Configuração inválida: {e}"))?;
        cfg.check()?;
        Ok(cfg)
    }

    fn check(&self) -> Result<(), String> {
        let fail = |text: String| Err(text);
        if self.brilho > 100 || self.brilho_noite > 100 {
            return fail("O brilho vai de 0 a 100.".into());
        }
        if !(5..=3600).contains(&self.revezar) {
            return fail("O tempo de cada tela vai de 5 segundos a 1 hora.".into());
        }
        if self.local.as_ref().is_some_and(|l| l.lat.abs() > 90.0 || l.lon.abs() > 180.0) {
            return fail("O lugar escolhido não existe no mapa.".into());
        }
        if self.discord.len() > 24 || !self.discord.bytes().all(|b| b.is_ascii_digit()) {
            return fail("O número do aplicativo do Discord só tem algarismos.".into());
        }
        if self.funcoes.len() > 60 || !(1..=20).contains(&self.telas.len()) {
            return fail("São de 1 a 20 telas e até 60 funções.".into());
        }
        for (i, f) in self.funcoes.iter().enumerate() {
            let known = f.id.strip_prefix("f.").is_some_and(|id| {
                !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            });
            if !known || self.funcoes[..i].iter().any(|other| other.id == f.id) {
                return fail(format!("A função \"{}\" precisa de um nome só dela.", f.nome));
            }
            Formula::parse(&f.formula).map_err(|e| format!("Função \"{}\": {e}", f.nome))?;
        }
        let (columns, rows) = self.grid();
        for tela in &self.telas {
            if tela.blocos.len() > 60 {
                return fail(format!("A tela \"{}\" tem blocos demais.", tela.nome));
            }
            if let Quando::Horario { das, ate } = &tela.quando {
                if minutes(das).is_none() || minutes(ate).is_none() {
                    return fail(format!("O horário da tela \"{}\" não existe.", tela.nome));
                }
            }
            if let Fundo::Fotos { fotos, segundos, .. } = &tela.fundo {
                if *segundos < 5 || !fotos.iter().all(|id| is_photo_id(id)) {
                    return fail(format!("O fundo da tela \"{}\" não é válido.", tela.nome));
                }
            }
            for b in &tela.blocos {
                let fits = b.w >= 2 && b.h >= 1 && b.x + b.w <= columns && b.y + b.h <= rows;
                if !fits || b.segundos < 5 || !b.fotos.iter().all(|id| is_photo_id(id)) {
                    return fail(format!("Um bloco da tela \"{}\" não cabe na grade.", tela.nome));
                }
            }
        }
        Ok(())
    }

    /// Lê o arquivo. Se ele ainda não existe, devolve a configuração inicial.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("Não consegui ler {}: {e}", path.display())),
        }
    }

    /// Grava por inteiro em outro arquivo e só então troca, para nunca sobrar um pela metade.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("novo");
        std::fs::write(&temporary, text)
            .and_then(|()| std::fs::rename(&temporary, path))
            .map_err(|e| format!("Não consegui salvar {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_os_modelos_sao_validos() {
        let models: Vec<serde_json::Value> = serde_json::from_str(MODELS).unwrap();
        assert!(models.len() >= 6);
        for model in models {
            let tela: Tela = serde_json::from_value(model["tela"].clone()).unwrap();
            let cfg = Config { telas: vec![tela], ..Config::default() };
            cfg.check().unwrap_or_else(|e| panic!("{}: {e}", model["nome"]));
        }
    }

    #[test]
    fn grava_e_le_a_mesma_configuracao() {
        let path = std::env::temp_dir().join(format!("telinha-config-{}.json", std::process::id()));
        assert_eq!(Config::load(&path).unwrap(), Config::default());
        let cfg = Config { brilho: 7, posicao: Posicao::DeitadaInvertida, ..Config::default() };
        cfg.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), cfg);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn o_que_falta_fica_no_padrao() {
        let cfg = Config::parse(r#"{"brilho": 7}"#).unwrap();
        assert_eq!(cfg, Config { brilho: 7, ..Config::default() });
    }

    #[test]
    fn recusa_valores_errados() {
        for bad in [
            r#"{"brilho": 101}"#,
            r#"{"brillho": 10}"#,
            r#"{"posicao": "torta"}"#,
            r#"{"telas": []}"#,
            r#"{"discord": "12a"}"#,
            r#"{"local": {"nome": "Nada", "lat": 91, "lon": 0}}"#,
            r#"{"funcoes": [{"id": "f.a", "nome": "A", "formula": "1 +"}]}"#,
            r#"{"funcoes": [{"id": "a", "nome": "A", "formula": "1"}]}"#,
            r#"{"telas": [{"nome": "x", "blocos": [{"x": 20, "w": 6}]}]}"#,
            r#"{"telas": [{"nome": "x", "blocos": [{"cor": "azul"}]}]}"#,
            r#"{"telas": [{"nome": "x", "blocos": [{"fotos": ["../segredo"]}]}]}"#,
            r#"{"telas": [{"nome": "x", "quando": {"tipo": "horario", "das": "25:00", "ate": "1:00"}}]}"#,
            "{",
        ] {
            assert!(Config::parse(bad).is_err(), "deveria recusar: {bad}");
        }
    }
}
