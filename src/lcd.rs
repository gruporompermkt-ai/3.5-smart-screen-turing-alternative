//! Conversa com a telinha Turing de 3,5" (USB35INCHIPSV2) pela porta serial.
//!
//! Implementação própria, feita a partir do formato documentado pelo projeto aberto
//! turing-smart-screen-python. Cada comando tem 6 bytes: quatro coordenadas de 10 bits e, no
//! fim, o número do comando. Comando e imagem vão em gravações separadas, como na referência.

use serde::Deserialize;
use serialport::{FlowControl, SerialPort, SerialPortInfo, SerialPortType};
use std::io::{self, Read, Write};
use std::time::Duration;

const HELLO: u8 = 69;
const SCREEN_ON: u8 = 109;
const SET_BRIGHTNESS: u8 = 110;
const SET_ORIENTATION: u8 = 121;
const DISPLAY_BITMAP: u8 = 197;

/// Lado, em pontos, dos blocos comparados para descobrir o que mudou entre dois quadros.
const TILE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Posicao {
    EmPe = 0,
    EmPeInvertida = 1,
    Deitada = 2,
    DeitadaInvertida = 3,
}

impl Posicao {
    /// Largura e altura da imagem nesta posição.
    pub fn size(self) -> (u16, u16) {
        match self {
            Posicao::EmPe | Posicao::EmPeInvertida => (320, 480),
            Posicao::Deitada | Posicao::DeitadaInvertida => (480, 320),
        }
    }
}

fn command(cmd: u8, x: u16, y: u16, ex: u16, ey: u16) -> [u8; 6] {
    [
        (x >> 2) as u8,
        ((x & 3) << 6 | y >> 4) as u8,
        ((y & 15) << 4 | ex >> 6) as u8,
        ((ex & 63) << 2 | ey >> 8) as u8,
        ey as u8,
        cmd,
    ]
}

fn orientation_packet(p: Posicao) -> [u8; 16] {
    let (w, h) = p.size();
    let mut b = [0; 16];
    b[5] = SET_ORIENTATION;
    b[6] = p as u8 + 100;
    b[7..9].copy_from_slice(&w.to_be_bytes());
    b[9..11].copy_from_slice(&h.to_be_bytes());
    b
}

/// Na telinha a escala é ao contrário: 0 é o mais claro e 255 o mais escuro.
fn brightness_level(percent: u8) -> u16 {
    (255.0 - f32::from(percent.min(100)) * 2.55) as u16
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Patch {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

/// Retângulos que mudaram de um quadro para o outro.
fn changed(old: Option<&[u16]>, new: &[u16], w: usize, h: usize) -> Vec<Patch> {
    let Some(old) = old else {
        return vec![Patch { x0: 0, y0: 0, x1: w, y1: h }];
    };
    let (mut done, mut open) = (Vec::new(), Vec::<Patch>::new());
    for y0 in (0..h).step_by(TILE) {
        let y1 = (y0 + TILE).min(h);
        let dirty = |x: usize| {
            let end = (x + TILE).min(w);
            (y0..y1).any(|y| old[y * w + x..y * w + end] != new[y * w + x..y * w + end])
        };
        let mut current = Vec::new();
        let mut x = 0;
        while x < w {
            if !dirty(x) {
                x += TILE;
                continue;
            }
            let x0 = x;
            while x < w && dirty(x) {
                x += TILE;
            }
            let x1 = x.min(w);
            // Continua o retângulo da faixa de cima quando ele ocupa as mesmas colunas.
            let above = open.iter().position(|p| p.x0 == x0 && p.x1 == x1);
            let top = above.map_or(y0, |i| open.swap_remove(i).y0);
            current.push(Patch { x0, y0: top, x1, y1 });
        }
        done.append(&mut open);
        open = current;
    }
    done.append(&mut open);
    done
}

pub struct Lcd<P> {
    port: P,
    position: Option<Posicao>,
    brightness: Option<u8>,
    shown: Option<Vec<u16>>,
}

impl<P: Read + Write> Lcd<P> {
    pub fn start(mut port: P) -> Result<Self, String> {
        let broken = |e: io::Error| format!("A telinha não aceitou o primeiro comando: {e}");
        port.write_all(&[HELLO; 6]).map_err(broken)?;
        // A Turing original não responde. Os outros modelos dizem o próprio tamanho.
        let mut reply = [0u8; 6];
        let mut n = 0;
        while n < reply.len() {
            match port.read(&mut reply[n..]) {
                Ok(k) if k > 0 => n += k,
                _ => break,
            }
        }
        if n == reply.len() && (reply == [2; 6] || reply == [3; 6]) {
            return Err("Esta telinha é de 5\" ou 7\", e o programa só atende a de 3,5\".".into());
        }
        port.write_all(&command(SCREEN_ON, 0, 0, 0, 0)).map_err(broken)?;
        Ok(Lcd { port, position: None, brightness: None, shown: None })
    }

    pub fn configure(&mut self, position: Posicao, brightness: u8) -> io::Result<()> {
        if self.position != Some(position) {
            self.port.write_all(&orientation_packet(position))?;
            self.position = Some(position);
            self.shown = None;
        }
        if self.brightness != Some(brightness) {
            let level = brightness_level(brightness);
            self.port.write_all(&command(SET_BRIGHTNESS, level, 0, 0, 0))?;
            self.brightness = Some(brightness);
        }
        Ok(())
    }

    /// Mostra um quadro em RGB565, enviando só o que mudou. Devolve quantos bytes foram enviados.
    pub fn draw(&mut self, frame: Vec<u16>) -> io::Result<usize> {
        let (w, h) = self.position.expect("configure vem antes de draw").size();
        let (w, h) = (usize::from(w), usize::from(h));
        assert_eq!(frame.len(), w * h, "quadro com tamanho errado");

        let mut sent = 0;
        for p in changed(self.shown.as_deref(), &frame, w, h) {
            let last = ((p.x1 - 1) as u16, (p.y1 - 1) as u16);
            let head = command(DISPLAY_BITMAP, p.x0 as u16, p.y0 as u16, last.0, last.1);
            self.port.write_all(&head)?;
            let pixels: Vec<u8> = (p.y0..p.y1)
                .flat_map(|y| &frame[y * w + p.x0..y * w + p.x1])
                .flat_map(|px| px.to_le_bytes())
                .collect();
            for chunk in pixels.chunks(w * 8) {
                self.port.write_all(chunk)?;
            }
            sent += head.len() + pixels.len();
        }
        self.shown = Some(frame);
        Ok(sent)
    }
}

fn is_lcd(port: &SerialPortInfo) -> bool {
    matches!(&port.port_type, SerialPortType::UsbPort(usb)
        if usb.serial_number.as_deref() == Some("USB35INCHIPSV2")
            || (usb.vid, usb.pid) == (0x1A86, 0x5722))
}

/// Portas seriais do PC, dizendo quais são a telinha.
pub fn ports() -> Vec<(String, bool)> {
    let found = serialport::available_ports().unwrap_or_default();
    found.iter().map(|p| (p.port_name.clone(), is_lcd(p))).collect()
}

/// Abre a telinha. `wanted` é o nome de uma porta ou "auto".
pub fn connect(wanted: &str) -> Result<(String, Lcd<Box<dyn SerialPort>>), String> {
    let ports = ports();
    let name = if wanted.eq_ignore_ascii_case("auto") {
        let lcd = ports.iter().find(|(_, is_lcd)| *is_lcd);
        lcd.ok_or("Não achei a telinha. Confira se o cabo USB está conectado.")?.0.clone()
    } else {
        wanted.to_string()
    };
    let mut port = serialport::new(&name, 115_200)
        .flow_control(FlowControl::Hardware)
        .timeout(Duration::from_secs(1))
        .open()
        .map_err(|e| {
            if ports.iter().any(|(p, _)| p.eq_ignore_ascii_case(&name)) {
                format!("A {name} está em uso. Feche o UsbMonitor, ou este programa se já estiver aberto. ({e})")
            } else {
                format!("Não consegui abrir a {name}: {e}")
            }
        })?;
    port.write_data_terminal_ready(true).map_err(|e| format!("Falha ao preparar a {name}: {e}"))?;
    let mut lcd = Lcd::start(port)?;
    lcd.port.set_timeout(Duration::from_secs(3)).map_err(|e| e.to_string())?;
    Ok((name, lcd))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    impl<P> Lcd<P> {
        pub fn into_port(self) -> P {
            self.port
        }
    }

    /// Telinha de mentira: entende os mesmos bytes e guarda a imagem que apareceria.
    #[derive(Default)]
    pub struct FakeLcd {
        width: usize,
        /// Largura a cada troca de posição.
        pub widths: Vec<usize>,
        pub screen: Vec<u16>,
        window: Option<(Patch, Vec<u8>)>,
        level: Option<u16>,
        reply: Vec<u8>,
    }

    impl FakeLcd {
        pub fn is_waiting(&self) -> bool {
            self.window.is_some()
        }
    }

    impl Read for FakeLcd {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.reply.is_empty() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let n = buf.len().min(self.reply.len());
            buf[..n].copy_from_slice(&self.reply.drain(..n).collect::<Vec<_>>());
            Ok(n)
        }
    }

    impl Write for FakeLcd {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            if let Some((p, mut data)) = self.window.take() {
                data.extend_from_slice(b);
                let size = (p.x1 - p.x0) * (p.y1 - p.y0) * 2;
                assert!(data.len() <= size, "mandou pontos demais");
                if data.len() < size {
                    self.window = Some((p, data));
                    return Ok(b.len());
                }
                for (i, px) in data.chunks(2).enumerate() {
                    let (dx, dy) = (i % (p.x1 - p.x0), i / (p.x1 - p.x0));
                    let at = (p.y0 + dy) * self.width + p.x0 + dx;
                    self.screen[at] = u16::from_le_bytes([px[0], px[1]]);
                }
                return Ok(b.len());
            }
            let n: Vec<usize> = b.iter().map(|&v| v as usize).collect();
            let (x, y) = (n[0] << 2 | n[1] >> 6, (n[1] & 63) << 4 | n[2] >> 4);
            let (ex, ey) = ((n[2] & 15) << 6 | n[3] >> 2, (n[3] & 3) << 8 | n[4]);
            match b[5] {
                HELLO | SCREEN_ON => assert_eq!(b.len(), 6),
                SET_BRIGHTNESS => self.level = Some(x as u16),
                SET_ORIENTATION => {
                    assert_eq!(b.len(), 16);
                    self.width = n[7] << 8 | n[8];
                    self.widths.push(self.width);
                    self.screen = vec![0xDEAD; self.width * (n[9] << 8 | n[10])];
                }
                DISPLAY_BITMAP => {
                    assert_eq!(b.len(), 6);
                    assert!(ex < self.width && ey < self.screen.len() / self.width);
                    self.window = Some((Patch { x0: x, y0: y, x1: ex + 1, y1: ey + 1 }, vec![]));
                }
                other => panic!("comando desconhecido: {other}"),
            }
            Ok(b.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    // Valores calculados à mão a partir do formato da referência.
    #[test]
    fn comandos_batem_com_a_referencia() {
        assert_eq!(command(DISPLAY_BITMAP, 1, 2, 479, 319), [0, 64, 39, 125, 63, 197]);
        assert_eq!(command(SET_BRIGHTNESS, 191, 0, 0, 0), [47, 192, 0, 0, 0, 110]);
        assert_eq!(
            orientation_packet(Posicao::Deitada),
            [0, 0, 0, 0, 0, 121, 102, 1, 224, 1, 64, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            orientation_packet(Posicao::EmPeInvertida),
            [0, 0, 0, 0, 0, 121, 101, 1, 64, 1, 224, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn brilho_e_invertido() {
        assert_eq!([0, 25, 100].map(brightness_level), [255, 191, 0]);
    }

    #[test]
    fn telinha_mostra_exatamente_o_que_foi_desenhado() {
        for position in [Posicao::Deitada, Posicao::EmPe] {
            let mut lcd = Lcd::start(FakeLcd::default()).unwrap();
            lcd.configure(position, 25).unwrap();
            assert_eq!(lcd.port.level, Some(191));

            let mut frame: Vec<u16> = (0..480 * 320u32).map(|i| (i * 7) as u16).collect();
            assert_eq!(lcd.draw(frame.clone()).unwrap(), 6 + 480 * 320 * 2);
            assert_eq!(lcd.port.screen, frame);

            // Quadro igual não gera tráfego.
            assert_eq!(lcd.draw(frame.clone()).unwrap(), 0);

            // Mudanças espalhadas, inclusive nos cantos, chegam certas e custam pouco.
            let end = frame.len() - 1;
            for i in [0, 319, 320, 479, 480, 50_000, 50_001, 77_777, end - 400, end] {
                frame[i] = !frame[i];
            }
            let sent = lcd.draw(frame.clone()).unwrap();
            assert!(sent > 0 && sent < 10_000, "enviou {sent} bytes");
            assert_eq!(lcd.port.screen, frame);
            assert!(!lcd.port.is_waiting(), "ficou imagem pela metade");
        }
    }

    #[test]
    fn faixas_iguais_viram_um_retangulo_so() {
        let old = vec![0u16; 64 * 64];
        let mut new = old.clone();
        for y in 20..60 {
            new[y * 64 + 20] = 1;
        }
        assert_eq!(changed(Some(&old), &new, 64, 64), [Patch { x0: 16, y0: 16, x1: 32, y1: 64 }]);
    }

    #[test]
    fn recusa_telinha_de_outro_tamanho() {
        let with_reply = |reply| Lcd::start(FakeLcd { reply, ..Default::default() });
        assert!(with_reply(vec![2; 6]).is_err());
        assert!(with_reply(vec![1; 6]).is_ok());
    }
}
