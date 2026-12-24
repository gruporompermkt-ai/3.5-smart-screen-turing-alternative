//! A biblioteca de dados: tudo o que pode aparecer na telinha, com nome, valor e unidade.

use crate::config::{Config, Cor, Funcao};
use crate::discord::Call;
use crate::formula::Formula;
use crate::metrics::{Clock, Sample};
use crate::sun::moon_name;
use crate::weather::{describe, Weather};
use std::collections::HashMap;

const GB: f64 = 1_073_741_824.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Unit {
    Percent,
    Degree,
    Watt,
    Gigabyte,
    /// Bytes por segundo. Vira KB/s ou MB/s conforme o tamanho.
    Rate,
    Gigahertz,
    Other(String, u8),
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub group: &'static str,
    /// Como aparece na biblioteca.
    pub name: String,
    /// Como aparece no bloco, bem curto.
    pub title: String,
    pub value: Value,
    pub unit: Unit,
    /// Valor que enche a barra. Zero acompanha o maior valor recente.
    pub max: f64,
}

/// Número com vírgula decimal, como se escreve no Brasil.
pub fn number(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}").replace('.', ",");
    if text.trim_start_matches(['-', '0', ',']).is_empty() { text.trim_start_matches('-').into() } else { text }
}

pub fn rate(bytes_per_sec: f64) -> (String, &'static str) {
    let kb = bytes_per_sec / 1024.0;
    match kb {
        _ if kb < 1000.0 => (number(kb, 0), "KB/s"),
        _ if kb < 102_400.0 => (number(kb / 1024.0, 1), "MB/s"),
        _ => (number(kb / 1024.0, 0), "MB/s"),
    }
}

impl Item {
    pub fn number(&self) -> Option<f64> {
        match self.value {
            Value::Number(n) => Some(n),
            _ => None,
        }
    }

    /// Valor e unidade separados, para cada um ter o seu tamanho de letra.
    pub fn parts(&self) -> (String, String) {
        let n = match &self.value {
            Value::Number(n) => *n,
            Value::Text(text) => return (text.clone(), String::new()),
            Value::None => return ("--".into(), String::new()),
        };
        let (text, unit) = match &self.unit {
            Unit::Percent => (number(n, 0), "%"),
            Unit::Degree => (number(n, 0), "°C"),
            Unit::Watt => (number(n, 0), "W"),
            Unit::Gigabyte => (number(n, if n < 100.0 { 1 } else { 0 }), "GB"),
            Unit::Rate => rate(n),
            Unit::Gigahertz => (number(n, 2), "GHz"),
            Unit::Other(unit, decimals) => (number(n, usize::from(*decimals)), unit.as_str()),
            Unit::None => (number(n, 0), ""),
        };
        (text, unit.into())
    }

    /// Valor e unidade juntos. Só o "%" e o "°" ficam grudados no número.
    pub fn text(&self) -> String {
        let (value, unit) = self.parts();
        let space = if unit.is_empty() || unit == "%" { "" } else { " " };
        format!("{value}{space}{unit}")
    }

    pub fn color(&self) -> Cor {
        match self.group {
            CPU => Cor(0x5A, 0xB2, 0xFF),
            GPU => Cor(0x3F, 0xDC, 0x97),
            MEMORY => Cor(0xB9, 0x9C, 0xFF),
            DISK => Cor(0xFF, 0xC4, 0x6B),
            NETWORK => Cor(0x55, 0xDD, 0xE6),
            CALL => Cor(0x8E, 0xA1, 0xFF),
            MINE => Cor(0xFF, 0x9E, 0xC4),
            _ => Cor(0xFF, 0xD1, 0x66),
        }
    }
}

pub const CPU: &str = "Processador";
pub const GPU: &str = "Placa de vídeo";
pub const MEMORY: &str = "Memória";
pub const DISK: &str = "Discos";
pub const NETWORK: &str = "Rede";
pub const CLOCK: &str = "Hora e PC";
pub const SKY: &str = "Clima e céu";
pub const CALL: &str = "Discord";
pub const MINE: &str = "Minhas funções";

/// De onde os dados saem em um dado momento.
pub struct Sources<'a> {
    pub cfg: &'a Config,
    pub sample: &'a Sample,
    pub cpu_name: &'a str,
    pub clock: Clock,
    pub sun: Option<(f64, f64)>,
    pub moon: f32,
    pub weather: Option<&'a Weather>,
    pub call: Option<&'a Call>,
}

#[derive(Default)]
pub struct Library {
    pub items: Vec<Item>,
    index: HashMap<String, usize>,
}

pub const DAYS: [&str; 7] = ["domingo", "segunda", "terça", "quarta", "quinta", "sexta", "sábado"];
const MONTHS: [&str; 12] = [
    "janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro",
    "outubro", "novembro", "dezembro",
];

fn short(text: &str) -> String {
    text.chars().take(3).collect()
}

fn uptime(secs: u64) -> String {
    let (days, hours, minutes) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} d {hours} h"),
    }
}

/// Contas do usuário já lidas, na ordem da configuração.
pub fn formulas(functions: &[Funcao]) -> Vec<Option<Formula>> {
    functions.iter().map(|f| Formula::parse(&f.formula).ok()).collect()
}

impl Library {
    pub fn get(&self, id: &str) -> Option<&Item> {
        self.index.get(id).map(|&i| &self.items[i])
    }

    pub fn number(&self, id: &str) -> Option<f64> {
        self.get(id)?.number()
    }

    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, group: &'static str, id: &str, name: &str, title: &str, value: Value, unit: Unit, max: f64) {
        self.index.insert(id.into(), self.items.len());
        let (id, name, title) = (id.into(), name.into(), title.into());
        self.items.push(Item { id, group, name, title, value, unit, max });
    }

    pub fn build(from: &Sources, formulas: &[Option<Formula>]) -> Self {
        let mut lib = Library::default();
        let n = |v: Option<f32>| v.map_or(Value::None, |v| Value::Number(f64::from(v)));
        let gb = |v: Option<u64>| v.map_or(Value::None, |v| Value::Number(v as f64 / GB));
        let share = |v: Option<(u64, u64)>| {
            v.map_or(Value::None, |(part, total)| Value::Number(part as f64 * 100.0 / total.max(1) as f64))
        };
        let text = |t: &str| if t.is_empty() { Value::None } else { Value::Text(t.into()) };
        let (s, t) = (from.sample, &from.clock.local);

        lib.add(CPU, "cpu.uso", "Uso do processador", "CPU", n(s.cpu), Unit::Percent, 100.0);
        lib.add(CPU, "cpu.ghz", "Velocidade", "Clock", n(s.cpu_mhz.map(|m| m / 1000.0)), Unit::Gigahertz, 6.0);
        let busiest = s.cores.iter().copied().max_by(f32::total_cmp);
        lib.add(CPU, "cpu.nucleo", "Núcleo mais ocupado", "Núcleo", n(busiest), Unit::Percent, 100.0);
        lib.add(CPU, "cpu.nome", "Modelo do processador", "CPU", text(from.cpu_name), Unit::None, 0.0);

        let gpu = s.gpu.clone().unwrap_or_default();
        lib.add(GPU, "gpu.uso", "Uso da placa de vídeo", "GPU", n(gpu.usage), Unit::Percent, 100.0);
        lib.add(GPU, "gpu.temp", "Temperatura", "Temp.", n(gpu.temperature), Unit::Degree, 100.0);
        let limit = gpu.watts_limit.map_or(300.0, f64::from);
        lib.add(GPU, "gpu.watts", "Consumo de energia", "Consumo", n(gpu.watts), Unit::Watt, limit);
        lib.add(GPU, "gpu.vram", "Memória de vídeo em uso", "VRAM", share(gpu.vram), Unit::Percent, 100.0);
        let total = gpu.vram.map_or(0.0, |v| v.1 as f64 / GB);
        lib.add(GPU, "gpu.vram_usada", "Memória de vídeo usada", "VRAM", gb(gpu.vram.map(|v| v.0)), Unit::Gigabyte, total);
        lib.add(GPU, "gpu.vram_total", "Memória de vídeo total", "VRAM total", gb(gpu.vram.map(|v| v.1)), Unit::Gigabyte, 0.0);
        lib.add(GPU, "gpu.mhz", "Velocidade da placa", "Clock", n(gpu.mhz), Unit::Other("MHz".into(), 0), 3200.0);
        lib.add(GPU, "gpu.ventoinha", "Ventoinha da placa", "Fan", n(gpu.fan), Unit::Percent, 100.0);
        lib.add(GPU, "gpu.nome", "Modelo da placa", "GPU", text(&gpu.name), Unit::None, 0.0);

        lib.add(MEMORY, "ram.uso", "Memória RAM em uso", "RAM", share(s.ram), Unit::Percent, 100.0);
        let total = s.ram.map_or(0.0, |r| r.1 as f64 / GB);
        lib.add(MEMORY, "ram.usada", "RAM usada", "RAM", gb(s.ram.map(|r| r.0)), Unit::Gigabyte, total);
        lib.add(MEMORY, "ram.livre", "RAM livre", "RAM livre", gb(s.ram.map(|r| r.1 - r.0)), Unit::Gigabyte, total);
        lib.add(MEMORY, "ram.total", "RAM total", "RAM total", gb(s.ram.map(|r| r.1)), Unit::Gigabyte, 0.0);

        let speed = s.disks.iter().map(|d| d.bytes_per_sec).sum::<f32>();
        lib.add(DISK, "disco.taxa", "Velocidade de todos os discos", "Discos", n(Some(speed)), Unit::Rate, 0.0);
        for d in &s.disks {
            let (l, id) = (d.letter, |end: &str| format!("disco.{}.{end}", d.letter.to_ascii_lowercase()));
            lib.add(DISK, &id("uso"), &format!("Disco {l}: ocupado"), &format!("Disco {l}"), n(Some(d.busy)), Unit::Percent, 100.0);
            lib.add(DISK, &id("taxa"), &format!("Disco {l}: velocidade"), &format!("Disco {l}"), n(Some(d.bytes_per_sec)), Unit::Rate, 0.0);
            let total = d.space.map_or(0.0, |v| v.1 as f64 / GB);
            lib.add(DISK, &id("livre"), &format!("Disco {l}: espaço livre"), &format!("{l} livre"), gb(d.space.map(|v| v.0)), Unit::Gigabyte, total);
            let full = d.space.map(|(free, total)| (total - free.min(total), total));
            lib.add(DISK, &id("cheio"), &format!("Disco {l}: espaço usado"), &format!("{l} cheio"), share(full), Unit::Percent, 100.0);
        }

        lib.add(NETWORK, "rede.baixando", "Baixando", "Baixando", n(s.net.map(|v| v.0)), Unit::Rate, 0.0);
        lib.add(NETWORK, "rede.enviando", "Enviando", "Enviando", n(s.net.map(|v| v.1)), Unit::Rate, 0.0);

        let (day, month) = (DAYS[t.wDayOfWeek as usize % 7], MONTHS[(t.wMonth as usize + 11) % 12]);
        let now = format!("{:02}:{:02}", t.wHour, t.wMinute);
        lib.add(CLOCK, "hora", "Hora", "Hora", text(&now), Unit::None, 0.0);
        lib.add(CLOCK, "hora.segundos", "Hora com segundos", "Hora", text(&format!("{now}:{:02}", t.wSecond)), Unit::None, 0.0);
        lib.add(CLOCK, "data.curta", "Data curta", "Data", text(&format!("{}, {} {}", short(day), t.wDay, short(month))), Unit::None, 0.0);
        lib.add(CLOCK, "data.longa", "Data por extenso", "Data", text(&format!("{day}, {} de {month}", t.wDay)), Unit::None, 0.0);
        lib.add(CLOCK, "pc.ligado", "Tempo ligado", "Ligado há", text(&uptime(from.clock.uptime_secs)), Unit::None, 0.0);

        let w = from.weather;
        let other = |unit: &str, decimals| Unit::Other(unit.into(), decimals);
        lib.add(SKY, "clima.temp", "Temperatura lá fora", "Lá fora", n(w.map(|w| w.temp)), Unit::Degree, 45.0);
        lib.add(SKY, "clima.sensacao", "Sensação térmica", "Sensação", n(w.map(|w| w.feels)), Unit::Degree, 45.0);
        lib.add(SKY, "clima.max", "Máxima de hoje", "Máx.", n(w.map(|w| w.max)), Unit::Degree, 45.0);
        lib.add(SKY, "clima.min", "Mínima de hoje", "Mín.", n(w.map(|w| w.min)), Unit::Degree, 45.0);
        lib.add(SKY, "clima.umidade", "Umidade do ar", "Umidade", n(w.map(|w| w.humidity)), Unit::Percent, 100.0);
        lib.add(SKY, "clima.vento", "Vento", "Vento", n(w.map(|w| w.wind)), other("km/h", 0), 80.0);
        lib.add(SKY, "clima.chuva", "Chuva agora", "Chuva", n(w.map(|w| w.rain)), other("mm/h", 1), 20.0);
        let chance = w.and_then(|w| w.hours.iter().take(4).map(|h| h.chance).max_by(f32::total_cmp));
        lib.add(SKY, "clima.chance", "Chance de chuva nas próximas horas", "Chuva", n(chance), Unit::Percent, 100.0);
        lib.add(SKY, "clima.agora", "Tempo agora", "Tempo", text(w.map_or("", |w| describe(w.code))), Unit::None, 0.0);
        let place = from.cfg.local.as_ref().map_or("", |l| l.nome.as_str());
        lib.add(SKY, "clima.local", "Cidade", "Cidade", text(place), Unit::None, 0.0);
        let time = |t: Option<f64>| t.map_or(Value::None, |t| Value::Text(from.clock.local_time(t)));
        lib.add(SKY, "sol.nasce", "Nascer do sol", "Nasce", time(from.sun.map(|s| s.0)), Unit::None, 0.0);
        lib.add(SKY, "sol.poe", "Pôr do sol", "Põe-se", time(from.sun.map(|s| s.1)), Unit::None, 0.0);
        lib.add(SKY, "lua", "Fase da lua", "Lua", text(moon_name(from.moon)), Unit::None, 0.0);

        let people = from.call.map(|c| c.people.len() as f32);
        lib.add(CALL, "discord.canal", "Canal de voz", "Canal", text(from.call.map_or("", |c| c.channel.as_str())), Unit::None, 0.0);
        lib.add(CALL, "discord.pessoas", "Pessoas na call", "Na call", n(people), Unit::None, 10.0);

        for (f, formula) in from.cfg.funcoes.iter().zip(formulas) {
            // Uma função pode usar as que vêm antes dela.
            let result = formula.as_ref().and_then(|formula| formula.value(&|id| lib.number(id)));
            let value = result.map_or(Value::None, Value::Number);
            lib.add(MINE, &f.id, &f.nome, &f.nome, value, Unit::Other(f.unidade.clone(), f.casas), f.max);
        }
        lib
    }

    /// Troca "{cpu.uso}" pelo valor. O que não existe fica como foi escrito.
    pub fn fill(&self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let Some(end) = rest[start..].find('}').map(|e| start + e) else { break };
            out.push_str(&rest[..start]);
            match self.get(rest[start + 1..end].trim()) {
                Some(item) => out.push_str(&item.text()),
                None => out.push_str(&rest[start..=end]),
            }
            rest = &rest[end + 1..];
        }
        out + rest
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::metrics::{clock, Disk, GpuSample};

    pub fn sample() -> Sample {
        let gb = |v: f64| (v * GB) as u64;
        Sample {
            cpu: Some(21.4),
            cores: (0..16).map(|i| i as f32 * 6.0).collect(),
            cpu_mhz: Some(4450.0),
            ram: Some((gb(16.7), gb(31.9))),
            gpu: Some(GpuSample {
                name: "RTX 5060".into(),
                usage: Some(75.0),
                temperature: Some(61.0),
                watts: Some(111.0),
                watts_limit: Some(145.0),
                mhz: Some(2700.0),
                fan: Some(38.0),
                vram: Some((gb(5.0), gb(8.0))),
            }),
            disks: ["C", "D", "E", "H"]
                .iter()
                .enumerate()
                .map(|(i, l)| Disk {
                    letter: l.chars().next().unwrap(),
                    busy: [50.0, 0.0, 3.0, 100.0][i],
                    bytes_per_sec: 113.0 * 1024.0,
                    space: Some((gb(140.0), gb(477.0))),
                })
                .collect(),
            net: Some((2.0 * 1024.0, 26.0 * 1024.0)),
            net_names: Vec::new(),
        }
    }

    pub fn library(cfg: &Config, sample: &Sample) -> Library {
        let clock = clock().at_minute(19 * 60 + 42);
        let (sun, weather) = (Some((clock.unix - 50_000.0, clock.unix)), Weather::pretend("chuva", None));
        let weather = weather.as_ref();
        let from = Sources { cfg, sample, cpu_name: "Ryzen 7 5700X", clock, sun, moon: 0.5, weather, call: None };
        Library::build(&from, &formulas(&cfg.funcoes))
    }

    #[test]
    fn textos_em_portugues() {
        assert_eq!(number(4.557, 2), "4,56");
        assert_eq!(number(-0.2, 0), "0");
        assert_eq!(rate(0.0), ("0".into(), "KB/s"));
        assert_eq!(rate(1000.0 * 1024.0), ("1,0".into(), "MB/s"));
        assert_eq!(rate(355.06 * 1024.0 * 1024.0), ("355".into(), "MB/s"));
        assert_eq!(uptime(59 * 60), "59 min");
        assert_eq!(uptime(2 * 3600 + 13 * 60), "2 h 13 min");
        assert_eq!(uptime(3 * 86_400 + 3600), "3 d 1 h");
    }

    #[test]
    fn valores_conferem_com_a_leitura() {
        let lib = library(&Config::default(), &sample());
        for (id, expected) in [
            ("cpu.uso", "21%"),
            ("cpu.ghz", "4,45 GHz"),
            ("cpu.nucleo", "90%"),
            ("gpu.temp", "61 °C"),
            ("ram.uso", "52%"),
            ("ram.usada", "16,7 GB"),
            ("disco.d.livre", "140 GB"),
            ("disco.d.cheio", "71%"),
            ("rede.enviando", "26 KB/s"),
            ("hora", "19:42"),
            ("sol.poe", "19:42"),
            ("clima.agora", "Chuva"),
            ("lua", "Lua cheia"),
            ("discord.canal", "--"),
        ] {
            assert_eq!(lib.get(id).unwrap_or_else(|| panic!("falta {id}")).text(), expected, "{id}");
        }
    }

    #[test]
    fn sem_leitura_mostra_tracos_em_vez_de_zero() {
        let lib = library(&Config::default(), &Sample::default());
        for id in ["cpu.uso", "gpu.temp", "ram.usada", "rede.baixando", "cpu.nucleo"] {
            assert_eq!(lib.get(id).unwrap().text(), "--", "{id}");
        }
    }

    #[test]
    fn funcoes_usam_os_dados_e_outras_funcoes() {
        let function = |id: &str, formula: &str, unit: &str, casas| Funcao {
            id: id.into(),
            nome: id.into(),
            formula: formula.into(),
            unidade: unit.into(),
            casas,
            max: 1.0,
        };
        let cfg = Config {
            funcoes: vec![
                function("f.kw", "gpu.watts / 1000", "kW", 3),
                function("f.custo", "f.kw * 0,95", "R$/h", 2),
                function("f.cedo", "f.depois", "", 0),
                function("f.depois", "1", "", 0),
            ],
            ..Config::default()
        };
        let lib = library(&cfg, &sample());
        assert_eq!(lib.get("f.kw").unwrap().text(), "0,111 kW");
        assert_eq!(lib.get("f.custo").unwrap().text(), "0,11 R$/h");
        assert_eq!(lib.get("f.cedo").unwrap().value, Value::None, "só enxerga as anteriores");
    }

    #[test]
    fn textos_com_dados_no_meio() {
        let lib = library(&Config::default(), &sample());
        assert_eq!(lib.fill("GPU {gpu.temp} e { cpu.uso }"), "GPU 61 °C e 21%");
        assert_eq!(lib.fill("{nada} {cpu.uso"), "{nada} {cpu.uso");
    }
}
