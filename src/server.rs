//! O editor: uma página servida só para este PC, em http://127.0.0.1.
//!
//! Outros aparelhos da rede não alcançam este endereço. Contra páginas da internet abertas no
//! mesmo navegador, cada pedido tem de vir com o endereço certo e com um cabeçalho que só a página
//! do editor consegue mandar.

use crate::app::{App, Pretend};
use crate::config::{is_photo_id, Config, MODELS};
use crate::data::{Item, Value as Data};
use crate::discord::{self, Stage};
use crate::formula::Formula;
use crate::{draw, install, lcd, system, weather};
use serde_json::{json, Value};
use std::io::Read;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server};
use tiny_skia::Pixmap;

const FIRST_PORT: u16 = 3535;
/// O navegador deixa um pedido em espera por página, então são várias filas.
const WORKERS: usize = 8;
const LARGEST_PHOTO: usize = 8 * 1024 * 1024;
const LARGEST_TEXT: usize = 1024 * 1024;

struct Reply {
    status: u16,
    kind: &'static str,
    body: Vec<u8>,
    extra: Vec<(&'static str, String)>,
}

type Answer = Result<Reply, (u16, String)>;

fn reply(kind: &'static str, body: impl Into<Vec<u8>>) -> Answer {
    Ok(Reply { status: 200, kind, body: body.into(), extra: Vec::new() })
}

fn json_reply(value: Value) -> Answer {
    reply("application/json", value.to_string())
}

fn wrong(message: impl Into<String>) -> (u16, String) {
    (400, message.into())
}

/// Abre o editor na primeira porta livre e devolve o número dela.
pub fn start(app: &Arc<App>) -> Result<u16, String> {
    let open = |port| Some((port, Server::http((Ipv4Addr::LOCALHOST, port)).ok()?));
    let (port, server) = (FIRST_PORT..FIRST_PORT + 20)
        .find_map(open)
        .ok_or("Não consegui abrir o editor: outros programas ocupam as portas 3535 a 3554.")?;
    let server = Arc::new(server);
    for _ in 0..WORKERS {
        let (server, app) = (server.clone(), app.clone());
        std::thread::spawn(move || {
            while let Ok(request) = server.recv() {
                serve(&app, port, request);
            }
        });
    }
    Ok(port)
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn serve(app: &App, port: u16, mut request: Request) {
    let answer = handle(app, port, &mut request);
    let reply = answer.unwrap_or_else(|(status, message)| Reply {
        status,
        kind: "application/json",
        body: json!({ "erro": message }).to_string().into_bytes(),
        extra: Vec::new(),
    });
    let mut response = Response::from_data(reply.body).with_status_code(reply.status);
    let fixed = [
        ("Content-Type", reply.kind),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
        ("Referrer-Policy", "no-referrer"),
        (
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             img-src 'self' blob: data:; connect-src 'self'; base-uri 'none'; form-action 'none'; \
             frame-ancestors 'none'",
        ),
    ];
    let extra = reply.extra.iter().map(|(name, value)| (*name, value.as_str()));
    for (name, value) in fixed.into_iter().chain(extra) {
        if let Ok(header) = Header::from_bytes(name, value) {
            response.add_header(header);
        }
    }
    // Se o navegador desistiu do pedido, não há o que fazer.
    let _ = request.respond(response);
}

fn handle(app: &App, port: u16, request: &mut Request) -> Answer {
    let places = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !header(request, "Host").is_some_and(|host| places.iter().any(|p| p == host)) {
        return Err((403, "Endereço não permitido.".into()));
    }
    let origin = header(request, "Origin").map(|o| o.trim_start_matches("http://"));
    if origin.is_some_and(|origin| places.iter().all(|p| p != origin)) {
        return Err((403, "Página não permitida.".into()));
    }
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let method = request.method().clone();
    if let Some(action) = path.strip_prefix("/api/") {
        if header(request, "X-Telinha").is_none() {
            return Err((403, "Pedido não permitido.".into()));
        }
        return api(app, &method, action, query, request);
    }
    if method != Method::Get {
        return Err((405, "Este endereço só mostra páginas.".into()));
    }
    page(app, path)
}

/// Ao desenvolver, a página é lida do disco, para mudar sem compilar de novo.
macro_rules! file {
    ($name:literal) => {{
        #[cfg(debug_assertions)]
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/web/", $name)).unwrap_or_default();
        #[cfg(not(debug_assertions))]
        let bytes = include_bytes!(concat!("../web/", $name)).to_vec();
        bytes
    }};
}

fn page(app: &App, path: &str) -> Answer {
    match path {
        "/" => reply("text/html; charset=utf-8", file!("index.html")),
        "/editor.js" => reply("text/javascript; charset=utf-8", file!("editor.js")),
        "/icones.js" => reply("text/javascript; charset=utf-8", file!("icones.js")),
        "/editor.css" => reply("text/css; charset=utf-8", file!("editor.css")),
        "/licencas.txt" => reply("text/plain; charset=utf-8", include_bytes!("../LICENCAS.txt").to_vec()),
        "/icone.png" => reply("image/png", draw::icon_png(64)),
        "/icone-discord.png" => reply("image/png", discord::app_icon()),
        _ => {
            let id = path.strip_prefix("/fotos/").and_then(|p| p.strip_suffix(".png"));
            let id = id.filter(|id| is_photo_id(id)).ok_or((404, "Não achei.".to_string()))?;
            let bytes = std::fs::read(app.photos().join(format!("{id}.png")));
            reply("image/png", bytes.map_err(|_| (404, "Não achei a foto.".to_string()))?)
        }
    }
}

fn body(request: &mut Request, most: usize) -> Result<Vec<u8>, (u16, String)> {
    let mut data = Vec::new();
    let read = request.as_reader().take(most as u64 + 1).read_to_end(&mut data);
    read.map_err(|_| wrong("O envio foi interrompido."))?;
    if data.len() > most { Err((413, "Arquivo grande demais.".into())) } else { Ok(data) }
}

fn json_body(request: &mut Request) -> Result<Value, (u16, String)> {
    serde_json::from_slice(&body(request, LARGEST_TEXT)?).map_err(|e| wrong(format!("Pedido inválido: {e}")))
}

/// Um valor do endereço: "?nome=S%C3%A3o+Paulo".
fn parameter(query: &str, name: &str) -> Option<String> {
    let value = query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?;
    let mut bytes = Vec::new();
    let mut rest = value.bytes();
    while let Some(b) = rest.next() {
        bytes.push(match b {
            b'+' => b' ',
            b'%' => {
                let digits = [rest.next()?, rest.next()?];
                u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
            }
            _ => b,
        });
    }
    String::from_utf8(bytes).ok()
}

fn describe(item: &Item) -> Value {
    let color = item.color();
    let (value, unit) = item.parts();
    json!({
        "id": item.id,
        "grupo": item.group,
        "nome": item.name,
        "titulo": item.title,
        "texto": item.text(),
        "valor": value,
        "unidade": unit,
        "numero": matches!(item.value, Data::Number(_)),
        "medida": item.max > 0.0,
        "cor": String::from(color),
    })
}

/// O que muda a toda hora: valores, conexões e a tela que está aparecendo.
fn now(app: &App) -> Value {
    let s = app.now();
    let clock = crate::metrics::clock();
    let text = |id: &str| s.items.iter().find(|i| i.id == id).map(Item::text);
    json!({
        "dados": s.items.iter().map(describe).collect::<Vec<_>>(),
        "tela": s.screen,
        "minuto": clock.minute_of_day(),
        "nasce": text("sol.nasce"),
        "poe": text("sol.poe"),
        "telinha": match &s.lcd {
            Ok(port) => json!({ "conectada": true, "porta": port }),
            Err(error) => json!({ "conectada": false, "erro": error }),
        },
        "clima": {
            "pronto": s.weather.is_some(),
            "erro": s.weather_error,
            "descricao": s.weather.as_ref().map(|w| weather::describe(w.code)),
            "codigo": s.weather.as_ref().map(|w| w.code),
            "temp": s.weather.as_ref().map(|w| w.temp),
            "max": s.weather.as_ref().map(|w| w.max),
            "min": s.weather.as_ref().map(|w| w.min),
        },
        "discord": {
            "estado": match s.discord.stage {
                Stage::Off => "desligado",
                Stage::Closed => "fechado",
                Stage::NeedsPermission => "autorizar",
                Stage::Asking => "pedindo",
                Stage::Connected => "conectado",
            },
            "conta": s.discord.user,
            "erro": s.discord.error,
            "canal": s.call.as_ref().map(|c| c.channel.clone()),
            "pessoas": s.call.as_ref().map(|c| c.people.len()),
        },
    })
}

fn photo_ids(app: &App) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(app.photos()) else { return Vec::new() };
    let mut found: Vec<_> = files
        .flatten()
        .filter_map(|file| {
            let id = file.file_name().to_str()?.strip_suffix(".png")?.to_string();
            is_photo_id(&id).then_some((file.metadata().ok()?.modified().ok()?, id))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, id)| id).collect()
}

fn save_photo(app: &App, png: &[u8]) -> Answer {
    let picture = Pixmap::decode_png(png).map_err(|_| wrong("Não consegui abrir esta imagem."))?;
    if picture.width() > 2400 || picture.height() > 2400 || picture.width() < 8 || picture.height() < 8 {
        return Err(wrong("A imagem precisa ter entre 8 e 2400 pontos de lado."));
    }
    if photo_ids(app).len() >= 200 {
        return Err(wrong("São no máximo 200 fotos. Apague alguma antes."));
    }
    let id = system::random_text(16);
    std::fs::create_dir_all(app.photos())
        .and_then(|()| std::fs::write(app.photos().join(format!("{id}.png")), png))
        .map_err(|e| (500, format!("Não consegui guardar a foto: {e}")))?;
    json_reply(json!({ "id": id }))
}

fn api(app: &App, method: &Method, action: &str, query: &str, request: &mut Request) -> Answer {
    if let Some(page) = header(request, "X-Pagina").map(String::from) {
        let in_use = app.change(|s| {
            if action == "inicio" {
                s.editor_page = page.clone();
            }
            s.editor_page.is_empty() || s.editor_page == page
        });
        if !in_use {
            return Err((409, "O editor está aberto em outra janela.".into()));
        }
    }
    app.change(|s| s.editor_seen = Some(Instant::now()));
    match (method, action) {
        (Method::Get, "inicio") => {
            // Uma página nova começa mostrando a realidade.
            app.change(|s| s.pretend = Pretend::default());
            let cfg = app.now().cfg;
            json_reply(json!({
                "config": *cfg,
                "padrao": Config::default(),
                "modelos": serde_json::from_str::<Value>(MODELS).unwrap_or_default(),
                "fontes": draw::font_names(),
                "versao": env!("CARGO_PKG_VERSION"),
                "retorno": discord::REDIRECT,
            }))
        }
        (Method::Get, "agora") => json_reply(now(app)),
        (Method::Get, "quadro") => {
            let seen: u64 = parameter(query, "depois").and_then(|n| n.parse().ok()).unwrap_or(0);
            app.wait(Instant::now() + Duration::from_secs(4), |s| s.frame_number != seen || s.stop);
            let s = app.now();
            if s.frame_number == seen {
                return Ok(Reply { status: 204, kind: "application/octet-stream", body: Vec::new(), extra: Vec::new() });
            }
            let body: Vec<u8> = s.frame.iter().flat_map(|p| p.to_le_bytes()).collect();
            let extra = vec![
                ("X-Quadro", s.frame_number.to_string()),
                ("X-Largura", s.frame_width.to_string()),
                ("X-Tela", s.screen.to_string()),
            ];
            Ok(Reply { status: 200, kind: "application/octet-stream", body, extra })
        }
        (Method::Put, "config") => {
            let text = String::from_utf8(body(request, LARGEST_TEXT)?).map_err(|_| wrong("Texto inválido."))?;
            app.configure(Config::parse(&text).map_err(wrong)?).map_err(|e| (500, e))?;
            json_reply(json!({ "certo": true }))
        }
        (Method::Post, "simular") => {
            let pretend: Pretend =
                serde_json::from_value(json_body(request)?).map_err(|e| wrong(format!("Pedido inválido: {e}")))?;
            if pretend.minuto.is_some_and(|m| m >= 1440) {
                return Err(wrong("Esta hora não existe."));
            }
            app.change(|s| s.pretend = pretend);
            json_reply(json!({ "certo": true }))
        }
        (Method::Post, "miniatura") => {
            let asked = json_body(request)?;
            let mut cfg = serde_json::to_value(&*app.now().cfg).unwrap_or_default();
            cfg["telas"] = json!([asked["tela"]]);
            cfg["posicao"] = asked["posicao"].clone();
            let cfg = Config::parse(&cfg.to_string()).map_err(wrong)?;
            reply("image/png", app.sketch(cfg).map_err(|e| (500, e))?)
        }
        (Method::Post, "formula") => {
            let asked = json_body(request)?;
            let formula = Formula::parse(asked["formula"].as_str().unwrap_or_default()).map_err(wrong)?;
            let items = app.now().items;
            let find = |id: &str| items.iter().find(|i| i.id == id);
            let unknown: Vec<&str> = formula.uses().into_iter().filter(|id| find(id).is_none()).collect();
            if let Some(id) = unknown.first() {
                return Err(wrong(format!("não conheço o dado \"{id}\"")));
            }
            json_reply(json!({ "valor": formula.value(&|id| find(id)?.number()) }))
        }
        (Method::Get, "cidades") => {
            let name = parameter(query, "nome").unwrap_or_default();
            if !(2..=80).contains(&name.trim().chars().count()) {
                return json_reply(json!([]));
            }
            json_reply(json!(weather::search(name.trim()).map_err(|e| (502, e))?))
        }
        (Method::Get, "fotos") => json_reply(json!(photo_ids(app))),
        (Method::Post, "fotos") => {
            let png = body(request, LARGEST_PHOTO)?;
            save_photo(app, &png)
        }
        (Method::Delete, _) if action.starts_with("fotos/") => {
            let id = &action["fotos/".len()..];
            if !is_photo_id(id) {
                return Err((404, "Não achei a foto.".into()));
            }
            std::fs::remove_file(app.photos().join(format!("{id}.png")))
                .map_err(|_| (404, "Não achei a foto.".to_string()))?;
            app.change(|s| s.version += 1);
            json_reply(json!({ "certo": true }))
        }
        (Method::Get, "aparelho") => json_reply(json!({
            "portas": lcd::ports().into_iter().map(|(nome, telinha)| json!({ "nome": nome, "telinha": telinha })).collect::<Vec<_>>(),
            "redes": app.now().sample.net_names,
            "programas": system::programs(),
            "iniciar": install::starts_with_windows(),
        })),
        (Method::Post, "iniciar") => {
            let on = json_body(request)?["ligado"] == true;
            install::start_with_windows(on).map_err(|e| (500, e))?;
            json_reply(json!({ "iniciar": install::starts_with_windows() }))
        }
        (Method::Post, "discord") => {
            match json_body(request)?["acao"].as_str() {
                Some("conectar") => app.change(|s| s.discord.wanted = true),
                Some("esquecer") => discord::forget(app),
                _ => return Err(wrong("Pedido inválido.")),
            }
            json_reply(json!({ "certo": true }))
        }
        _ => Err((404, "Não achei.".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpStream;

    struct Editor {
        app: Arc<App>,
        port: u16,
    }

    impl Editor {
        fn open(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("telinha-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let app = Arc::new(App::new(folder, Config::default()));
            let port = start(&app).unwrap();
            Editor { app, port }
        }

        fn send(&self, line: &str, headers: &[(&str, &str)], body: &[u8]) -> (u16, String) {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            let mut text = format!("{line} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
            for (name, value) in headers {
                text += &format!("{name}: {value}\r\n");
            }
            stream.write_all((text + "\r\n").as_bytes()).unwrap();
            stream.write_all(body).unwrap();
            let mut answer = Vec::new();
            stream.read_to_end(&mut answer).unwrap();
            let answer = String::from_utf8_lossy(&answer).into_owned();
            let status = answer.split(' ').nth(1).unwrap().parse().unwrap();
            (status, answer.split_once("\r\n\r\n").unwrap().1.to_string())
        }

        fn api(&self, line: &str, body: &[u8]) -> (u16, String) {
            self.send(line, &[("Host", &format!("127.0.0.1:{}", self.port)), ("X-Telinha", "1")], body)
        }
    }

    impl Drop for Editor {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.app.folder);
        }
    }

    #[test]
    fn so_atende_a_propria_pagina() {
        let editor = Editor::open("porteiro");
        let here = format!("127.0.0.1:{}", editor.port);
        let page = format!("http://{here}");
        let status = |headers: &[(&str, &str)]| editor.send("GET /api/agora", headers, b"").0;
        assert_eq!(status(&[("Host", &here), ("X-Telinha", "1")]), 200);
        assert_eq!(status(&[("Host", &here), ("X-Telinha", "1"), ("Origin", &page)]), 200);
        assert_eq!(status(&[("Host", &here)]), 403, "sem o cabeçalho do editor");
        assert_eq!(status(&[("Host", "site-malvado.com"), ("X-Telinha", "1")]), 403, "nome que aponta para cá");
        assert_eq!(status(&[("Host", &here), ("X-Telinha", "1"), ("Origin", "https://site-malvado.com")]), 403);
        assert_eq!(editor.send("GET /", &[("Host", &here)], b"").0, 200, "a página abre");
        assert_eq!(editor.send("GET /licencas.txt", &[("Host", &here)], b"").0, 200);
        assert_eq!(editor.send("GET /", &[("Host", "site-malvado.com")], b"").0, 403);
        assert_eq!(editor.send("OPTIONS /api/config", &[("Host", &here), ("Origin", "https://a.com")], b"").0, 403);
    }

    #[test]
    fn grava_a_configuracao_certa_e_recusa_a_errada() {
        let editor = Editor::open("config");
        let mut cfg = Config { brilho: 33, ..Config::default() };
        cfg.telas.truncate(1);
        let text = serde_json::to_string(&cfg).unwrap();
        assert_eq!(editor.api("PUT /api/config", text.as_bytes()).0, 200);
        assert_eq!((editor.app.now().cfg.brilho, editor.app.now().version), (33, 1));
        assert_eq!(Config::load(&editor.app.config_file()).unwrap(), cfg);

        let (status, answer) = editor.api("PUT /api/config", text.replace("\"brilho\":33", "\"brilho\":130").as_bytes());
        assert!(status == 400 && answer.contains("brilho"), "{answer}");
        assert_eq!(editor.api("PUT /api/config", b"nada").0, 400);
        assert_eq!(editor.app.now().cfg.brilho, 33);
    }

    #[test]
    fn so_uma_janela_do_editor_por_vez() {
        let editor = Editor::open("janelas");
        let host = format!("127.0.0.1:{}", editor.port);
        let ask = |page: &str, line: &str| {
            editor.send(line, &[("Host", &host), ("X-Telinha", "1"), ("X-Pagina", page)], b"").0
        };
        assert_eq!(ask("a", "GET /api/agora"), 200, "o programa acabou de abrir de novo");
        assert_eq!(ask("a", "GET /api/inicio"), 200);
        assert_eq!(ask("b", "GET /api/inicio"), 200, "a janela nova assume");
        assert_eq!((ask("a", "GET /api/agora"), ask("b", "GET /api/agora")), (409, 200));
        assert_eq!((ask("a", "PUT /api/config"), ask("a", "GET /api/quadro?depois=0")), (409, 409));
        assert_eq!(ask("a", "GET /api/inicio"), 200, "\"Usar aqui\"");
        assert_eq!((ask("a", "GET /api/agora"), ask("b", "GET /api/agora")), (200, 409));
    }

    #[test]
    fn fotos_entram_aparecem_e_saem() {
        let editor = Editor::open("fotos");
        let png = draw::icon_png(64);
        let (status, answer) = editor.api("POST /api/fotos", &png);
        assert_eq!(status, 200, "{answer}");
        let id = serde_json::from_str::<Value>(&answer).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(editor.api("GET /api/fotos", b"").1, format!("[\"{id}\"]"));
        let host = format!("127.0.0.1:{}", editor.port);
        assert_eq!(editor.send(&format!("GET /fotos/{id}.png"), &[("Host", &host)], b"").0, 200);
        assert_eq!(editor.api(&format!("DELETE /api/fotos/{id}"), b"").0, 200);
        assert_eq!(editor.api("GET /api/fotos", b"").1, "[]");

        assert_eq!(editor.api("POST /api/fotos", b"<script>").0, 400, "não é imagem");
        assert_eq!(editor.api("POST /api/fotos", &draw::icon_png(4)).0, 400, "pequena demais");
        for path in ["../telinha", "..%2Ftelinha", "C:\\a", ""] {
            assert_eq!(editor.api(&format!("DELETE /api/fotos/{path}"), b"").0, 404, "{path}");
            assert_eq!(editor.send(&format!("GET /fotos/{path}.png"), &[("Host", &host)], b"").0, 404, "{path}");
        }
    }

    #[test]
    fn entende_enderecos_com_acento() {
        assert_eq!(parameter("a=1&nome=S%C3%A3o+Jos%C3%A9%20dos", "nome").unwrap(), "São José dos");
        assert_eq!(parameter("nome=%G1", "nome"), None);
        assert_eq!(parameter("outro=1", "nome"), None);
    }

    /// Abre por um minuto o editor com dados de exemplo, para trabalhar nele sem ter uma telinha:
    /// `cargo test editor_de_exemplo -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn editor_de_exemplo() {
        use crate::{config::Local, weather::Weather};
        let Editor { app, port } = &Editor::open("exemplo");
        println!("http://127.0.0.1:{port}/");
        let local = Local { nome: "São Paulo".into(), regiao: "São Paulo, Brasil".into(), lat: -23.55, lon: -46.64 };
        app.change(|s| {
            s.cfg = Arc::new(Config { local: Some(local), porta: "nenhuma".into(), ..Config::default() });
            s.version += 1;
            s.cpu_name = "Ryzen 7 5700X".into();
            s.weather = Weather::pretend("nuvens", None).map(Arc::new);
        });
        std::thread::scope(|scope| {
            scope.spawn(|| app.draw_screen());
            for step in 0..3000u64 {
                app.change(|s| {
                    s.lcd = Ok("COM3".into());
                    if step % 50 == 0 {
                        let wave = |speed: f32, size: f32| (step as f32 / 50.0 * speed).sin() * size;
                        let mut sample = crate::data::tests::sample();
                        sample.cpu = Some(31.0 + wave(0.7, 11.0) + wave(1.9, 7.0));
                        sample.gpu.as_mut().unwrap().usage = Some(62.0 + wave(0.5, 14.0) + wave(1.7, 9.0));
                        (s.sample, s.reading) = (Arc::new(sample), s.reading + 1);
                    }
                });
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            app.change(|s| s.stop = true);
        });
    }
}
