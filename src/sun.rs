//! Onde o sol e a lua estão, calculado a partir da hora e do lugar. Não precisa de internet.

const DAY: f64 = 86_400.0;

/// Altura do sol em graus e o quanto falta (ou passou) do meio-dia solar, em graus.
fn position(unix: f64, lat: f64, lon: f64) -> (f64, f64, f64) {
    let days = unix / DAY - 10_957.5; // desde o meio-dia de 1º de janeiro de 2000
    let g = (357.529 + 0.985_600_28 * days).to_radians();
    let l = (280.459 + 0.985_647_36 * days + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let tilt = (23.439 - 0.000_000_36 * days).to_radians();
    let ascension = (tilt.cos() * l.sin()).atan2(l.cos());
    let declination = (tilt.sin() * l.sin()).asin();
    let turned = (280.460_618_37 + 360.985_647_366_29 * days + lon).to_radians();
    let hour = turned - ascension;
    let lat = lat.to_radians();
    let height = (lat.sin() * declination.sin() + lat.cos() * declination.cos() * hour.cos()).asin();
    let hour = (hour.to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
    (height.to_degrees(), hour, declination)
}

pub fn height(unix: f64, lat: f64, lon: f64) -> f32 {
    position(unix, lat, lon).0 as f32
}

/// Nascer e pôr do sol do dia solar que contém `unix`. Vazio onde o sol não nasce ou não se põe.
pub fn rise_and_set(unix: f64, lat: f64, lon: f64) -> Option<(f64, f64)> {
    let mut noon = unix;
    for _ in 0..2 {
        noon -= position(noon, lat, lon).1 / 360.0 * DAY;
    }
    let declination = position(noon, lat, lon).2;
    let lat = lat.to_radians();
    // O sol "nasce" quando a borda de cima aparece, já contando a curva da luz no ar.
    let cos = ((-0.833f64).to_radians().sin() - lat.sin() * declination.sin())
        / (lat.cos() * declination.cos());
    (-1.0..=1.0).contains(&cos).then(|| {
        let half = cos.acos().to_degrees() / 360.0 * DAY;
        (noon - half, noon + half)
    })
}

/// Fase da lua: 0 nova, 0,25 crescente, 0,5 cheia, 0,75 minguante.
pub fn moon_phase(unix: f64) -> f32 {
    ((unix - 947_182_440.0) / (29.530_588_853 * DAY)).rem_euclid(1.0) as f32
}

pub fn moon_name(phase: f32) -> &'static str {
    const NAMES: [&str; 8] = [
        "Lua nova",
        "Crescente fina",
        "Quarto crescente",
        "Quase cheia",
        "Lua cheia",
        "Minguando",
        "Quarto minguante",
        "Minguante fina",
    ];
    NAMES[((phase * 8.0).round() as usize) % 8]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Horários oficiais, em minutos do dia no horário local.
    fn check(unix: f64, (lat, lon): (f64, f64), zone: f64, rise: f64, set: f64) {
        let (r, s) = rise_and_set(unix, lat, lon).unwrap();
        let local = |t: f64| (t + zone * 3600.0).rem_euclid(DAY) / 60.0;
        assert!((local(r) - rise).abs() < 2.5, "nascer {} e não {rise}", local(r));
        assert!((local(s) - set).abs() < 2.5, "pôr {} e não {set}", local(s));
        assert!(height((r + s) / 2.0, lat, lon) > 0.0 && height(s + 3600.0, lat, lon) < 0.0);
    }

    #[test]
    fn nascer_e_por_do_sol_conferem() {
        // São Paulo em 23/12/2026: 05:18 e 18:53 segundo a Open-Meteo.
        check(1_798_056_000.0, (-23.55, -46.64), -3.0, 318.0, 1133.0);
        // Londres em 21/06/2024: 04:43 e 21:21 segundo a prefeitura.
        check(1_718_971_200.0, (51.507, -0.128), 1.0, 283.0, 1281.0);
    }

    #[test]
    fn sol_da_meia_noite_nao_tem_por_do_sol() {
        assert_eq!(rise_and_set(1_718_971_200.0, 78.2, 15.6), None);
    }

    #[test]
    fn lua_cheia_e_nova_nos_dias_certos() {
        // Cheia em 25/01/2024 às 17:54 UTC, nova em 08/04/2024 às 18:21 UTC (eclipse).
        assert_eq!(moon_name(moon_phase(1_706_205_240.0)), "Lua cheia");
        assert_eq!(moon_name(moon_phase(1_712_600_460.0)), "Lua nova");
    }
}
