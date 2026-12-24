//! O tempo lá fora, pela Open-Meteo: não pede cadastro nem chave.
//!
//! São estimativas de modelos de previsão, e não medições. Vão para o serviço só as coordenadas
//! da cidade escolhida, arredondadas para cerca de 1 km.

use crate::config::Local;
use crate::draw::Icon;
use crate::http;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub temp: f32,
    pub feels: f32,
    pub humidity: f32,
    pub wind: f32,
    /// Chuva em milímetros por hora.
    pub rain: f32,
    /// Céu coberto, de 0 a 1.
    pub clouds: f32,
    /// Código do tempo da Organização Meteorológica Mundial.
    pub code: u8,
    pub max: f32,
    pub min: f32,
    pub hours: Vec<Hour>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    pub hour: u8,
    pub temp: f32,
    pub code: u8,
    pub chance: f32,
    pub day: bool,
}

#[derive(Deserialize)]
struct Answer {
    current: Current,
    hourly: Hourly,
    daily: Daily,
}

#[derive(Deserialize)]
struct Current {
    interval: f32,
    temperature_2m: f32,
    apparent_temperature: f32,
    relative_humidity_2m: f32,
    precipitation: f32,
    weather_code: u8,
    cloud_cover: f32,
    wind_speed_10m: f32,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<String>,
    temperature_2m: Vec<Option<f32>>,
    weather_code: Vec<Option<u8>>,
    precipitation_probability: Vec<Option<f32>>,
    is_day: Vec<Option<u8>>,
}

#[derive(Deserialize)]
struct Daily {
    temperature_2m_max: Vec<Option<f32>>,
    temperature_2m_min: Vec<Option<f32>>,
}

pub fn fetch(place: &Local) -> Result<Weather, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,precipitation,\
         weather_code,cloud_cover,wind_speed_10m\
         &hourly=temperature_2m,weather_code,precipitation_probability,is_day&forecast_hours=9\
         &daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto",
        place.lat, place.lon
    );
    parse(&http::get(&url)?)
}

fn parse(json: &[u8]) -> Result<Weather, String> {
    let Answer { current: now, hourly, daily } =
        serde_json::from_slice(json).map_err(|e| format!("não entendi a previsão: {e}"))?;
    let first = |v: &[Option<f32>], other: f32| v.first().copied().flatten().unwrap_or(other);
    let hours = hourly.time.iter().enumerate().filter_map(|(i, time)| {
        Some(Hour {
            hour: time.get(11..13)?.parse().ok()?,
            temp: (*hourly.temperature_2m.get(i)?)?,
            code: (*hourly.weather_code.get(i)?)?,
            chance: hourly.precipitation_probability.get(i).copied().flatten().unwrap_or(0.0),
            day: hourly.is_day.get(i).copied().flatten() == Some(1),
        })
    });
    Ok(Weather {
        temp: now.temperature_2m,
        feels: now.apparent_temperature,
        humidity: now.relative_humidity_2m,
        wind: now.wind_speed_10m,
        rain: now.precipitation * 3600.0 / now.interval.max(60.0),
        clouds: now.cloud_cover / 100.0,
        code: now.weather_code,
        max: first(&daily.temperature_2m_max, now.temperature_2m),
        min: first(&daily.temperature_2m_min, now.temperature_2m),
        hours: hours.collect(),
    })
}

/// Cidades com esse nome.
pub fn search(name: &str) -> Result<Vec<Local>, String> {
    #[derive(Deserialize)]
    struct Found {
        #[serde(default)]
        results: Vec<Place>,
    }
    #[derive(Deserialize)]
    struct Place {
        name: String,
        latitude: f64,
        longitude: f64,
        #[serde(default)]
        admin1: String,
        #[serde(default)]
        country: String,
    }
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=10&language=pt&format=json",
        http::encode(name)
    );
    let found: Found =
        serde_json::from_slice(&http::get(&url)?).map_err(|e| format!("não entendi a busca: {e}"))?;
    let place = |p: Place| Local {
        regiao: [p.admin1, p.country].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "),
        nome: p.name,
        lat: p.latitude,
        lon: p.longitude,
    };
    Ok(found.results.into_iter().map(place).collect())
}

impl Weather {
    /// Um tempo inventado, para ver no editor como a tela fica.
    pub fn pretend(kind: &str, real: Option<&Weather>) -> Option<Weather> {
        let (code, clouds, rain) = match kind {
            "limpo" => (0, 0.0, 0.0),
            "nuvens" => (2, 0.45, 0.0),
            "nublado" => (3, 1.0, 0.0),
            "garoa" => (53, 1.0, 0.6),
            "chuva" => (63, 1.0, 5.0),
            "temporal" => (95, 1.0, 14.0),
            "neblina" => (45, 0.8, 0.0),
            "neve" => (73, 1.0, 1.0),
            _ => return None,
        };
        let base = real.cloned().unwrap_or_else(|| Weather {
            temp: 24.0,
            feels: 25.0,
            humidity: 70.0,
            wind: 8.0,
            rain: 0.0,
            clouds: 0.0,
            code: 0,
            max: 29.0,
            min: 19.0,
            hours: (0..9u8)
                .map(|i| Hour { hour: (15 + i) % 24, temp: 24.0 - f32::from(i) * 0.6, code: 2, chance: 20.0, day: i < 4 })
                .collect(),
        });
        Some(Weather { code, clouds, rain, ..base })
    }

    /// Força da chuva, de 0 a 1.
    pub fn rain_amount(&self) -> f32 {
        let named: f32 = match self.code {
            51 => 0.2,
            53 | 56 | 61 => 0.34,
            55 | 57 | 80 => 0.45,
            63 | 66 | 81 => 0.66,
            95 => 0.72,
            65 | 67 | 82 | 96 | 99 => 1.0,
            _ => 0.0,
        };
        let measured = (self.rain / 12.0).sqrt().min(1.0);
        if self.is_snow() { 0.0 } else { named.max(measured) }
    }

    pub fn is_snow(&self) -> bool {
        matches!(self.code, 71..=77 | 85 | 86)
    }

    pub fn is_storm(&self) -> bool {
        self.code >= 95
    }

    pub fn fog(&self) -> f32 {
        if matches!(self.code, 45 | 48) { 0.85 } else { 0.0 }
    }

    /// Céu coberto, sem contradizer o tempo: não há chuva com céu limpo.
    pub fn cover(&self) -> f32 {
        if self.rain_amount() > 0.0 || self.is_snow() { self.clouds.max(0.85) } else { self.clouds }
    }
}

pub fn describe(code: u8) -> &'static str {
    match code {
        0 => "Céu limpo",
        1 => "Poucas nuvens",
        2 => "Parte nublado",
        3 => "Nublado",
        45 | 48 => "Neblina",
        51..=57 => "Garoa",
        61 | 66 => "Chuva fraca",
        63 => "Chuva",
        65 | 67 => "Chuva forte",
        71..=77 | 85 | 86 => "Neve",
        80 | 81 => "Pancadas",
        82 => "Chuva forte",
        95..=99 => "Temporal",
        _ => "Tempo instável",
    }
}

pub fn icon(code: u8, day: bool) -> Icon {
    match code {
        0 | 1 => if day { Icon::Sun } else { Icon::Moon },
        2 => if day { Icon::SunCloud } else { Icon::MoonCloud },
        3 => Icon::Cloud,
        45 | 48 => Icon::Fog,
        51..=57 => Icon::Drizzle,
        71..=77 | 85 | 86 => Icon::Snow,
        95..=99 => Icon::Storm,
        _ => Icon::Rain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resposta real da Open-Meteo, guardada em 23/12/2026.
    const REAL: &str = r#"{"utc_offset_seconds":-10800,"timezone":"America/Sao_Paulo",
        "current":{"time":"2026-12-23T19:00","interval":900,"temperature_2m":30.3,
        "apparent_temperature":38.2,"relative_humidity_2m":86,"precipitation":0.13,"weather_code":95,
        "cloud_cover":100,"wind_speed_10m":5.0},
        "hourly":{"time":["2026-12-23T19:00","2026-12-23T20:00","2026-12-23T21:00"],
        "temperature_2m":[30.3,27.4,null],"weather_code":[95,81,53],
        "precipitation_probability":[8,null,4],"is_day":[1,0,0]},
        "daily":{"time":["2026-12-23"],"temperature_2m_max":[39.6],"temperature_2m_min":[23.1]}}"#;

    #[test]
    fn le_a_resposta_do_servico() {
        let w = parse(REAL.as_bytes()).unwrap();
        assert_eq!((w.temp, w.code, w.max, w.min), (30.3, 95, 39.6, 23.1));
        assert!((w.rain - 0.52).abs() < 0.001, "0,13 mm em 15 minutos");
        assert!(w.is_storm() && w.rain_amount() > 0.7);
        let hours: Vec<_> = w.hours.iter().map(|h| (h.hour, h.chance, h.day)).collect();
        assert_eq!(hours, [(19, 8.0, true), (20, 0.0, false)], "hora sem temperatura fica de fora");
        assert!(parse(b"{}").is_err() && parse(b"<html>").is_err());
    }

    #[test]
    fn chuva_nunca_vem_com_ceu_limpo() {
        let w = Weather::pretend("chuva", None).unwrap();
        assert!(Weather { clouds: 0.1, ..w }.cover() >= 0.85);
        assert_eq!(Weather::pretend("neve", None).unwrap().rain_amount(), 0.0);
        assert_eq!(Weather::pretend("limpo", None).unwrap().cover(), 0.0);
        assert!(Weather::pretend("furacao", None).is_none());
    }
}
