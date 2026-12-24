//! Quem está na call do Discord, pela conexão que o próprio aplicativo oferece no PC.
//!
//! O Discord só atende aplicativos cadastrados. Por isso cada pessoa cria o seu, de graça, e o
//! programa guarda só o número dele. A autorização usa PKCE, que dispensa a senha do aplicativo.

use crate::app::App;
use crate::draw::icon_png;
use crate::img::Img;
use crate::{http, system};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows_sys::Win32::System::Pipes::PeekNamedPipe;

/// Endereço cadastrado no aplicativo do Discord. Ninguém abre essa página: ela só identifica.
pub const REDIRECT: &str = "http://127.0.0.1";
const SCOPES: [&str; 3] = ["identify", "rpc", "rpc.voice.read"];
const CHANNEL_EVENTS: [&str; 5] =
    ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];
/// Mensagem maior que isto não vem do Discord.
const LARGEST: u32 = 4 * 1024 * 1024;

#[derive(Clone, Default, PartialEq)]
pub struct Call {
    pub channel: String,
    pub people: Vec<Person>,
}

#[derive(Clone, Default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub picture: Option<Arc<Img>>,
    pub muted: bool,
    pub deaf: bool,
    pub speaking: bool,
}

impl PartialEq for Person {
    fn eq(&self, other: &Self) -> bool {
        let words = |p: &Person| (p.id.clone(), p.name.clone(), p.muted, p.deaf, p.speaking);
        // Da foto basta saber se é a mesma, sem comparar ponto por ponto.
        let picture = |p: &Person| p.picture.as_ref().map(Arc::as_ptr);
        words(self) == words(other) && picture(self) == picture(other)
    }
}

impl Call {
    /// Uma call de mentira, para ver no editor como a tela fica.
    pub fn pretend(speaking: usize) -> Call {
        let names = ["Você", "Ana Clara", "Bruno", "Duda", "Rafa M."];
        let people = names.iter().enumerate().map(|(i, name)| Person {
            id: format!("{}", i * 7 + 3),
            name: (*name).into(),
            picture: None,
            muted: i == 2,
            deaf: i == 4,
            speaking: i == speaking % 5 && i != 2 && i != 4,
        });
        Call { channel: "Sala dos amigos".into(), people: people.collect() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    /// Nenhum aplicativo cadastrado.
    #[default]
    Off,
    /// O Discord não está aberto neste PC.
    Closed,
    /// Falta clicar em "Conectar".
    NeedsPermission,
    /// Um pedido está aberto na janela do Discord.
    Asking,
    Connected,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub stage: Stage,
    /// Nome da conta conectada.
    pub user: String,
    pub error: String,
    /// O usuário clicou em "Conectar" e ainda não foi atendido.
    pub wanted: bool,
}

/// Por que a conversa com o Discord parou.
#[derive(Debug, PartialEq)]
enum Stop {
    /// Fechado, reiniciado ou sem resposta: tenta de novo sozinho.
    Lost,
    /// Precisa do usuário.
    Refused(String),
    /// O programa vai fechar ou o aplicativo cadastrado mudou.
    Changed,
}

impl From<std::io::Error> for Stop {
    fn from(_: std::io::Error) -> Self {
        Stop::Lost
    }
}

/// Troca um código ou uma renovação pela chave de acesso. Nos testes, é de mentira.
type Exchange<'a> = &'a dyn Fn(&[(&str, &str)]) -> Result<(u32, Vec<u8>), String>;

fn real_exchange(fields: &[(&str, &str)]) -> Result<(u32, Vec<u8>), String> {
    http::post_form("https://discord.com/api/oauth2/token", fields)
}

/// A conversa com o Discord: mensagens em JSON, cada uma com tipo e tamanho na frente.
struct Rpc {
    pipe: File,
    count: u64,
}

impl Rpc {
    fn open(name: &str) -> Option<Rpc> {
        let open = |i: u32| OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\{name}-{i}")).ok();
        (0..10).find_map(open).map(|pipe| Rpc { pipe, count: 0 })
    }

    fn write(&mut self, kind: u32, message: &Value) -> Result<(), Stop> {
        let body = message.to_string().into_bytes();
        let mut frame = Vec::with_capacity(body.len() + 8);
        frame.extend_from_slice(&kind.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        Ok(self.pipe.write_all(&frame)?)
    }

    /// A próxima mensagem, se já chegou inteira. Não espera.
    fn read(&mut self) -> Result<Option<Value>, Stop> {
        loop {
            let mut head = [0u8; 8];
            let (mut got, mut waiting) = (0, 0);
            let ok = unsafe {
                PeekNamedPipe(
                    self.pipe.as_raw_handle(),
                    head.as_mut_ptr().cast(),
                    8,
                    &mut got,
                    &mut waiting,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(Stop::Lost);
            }
            if got < 8 {
                return Ok(None);
            }
            let part = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
            let (kind, length) = (part(0), part(4));
            if length > LARGEST {
                return Err(Stop::Lost);
            }
            self.pipe.read_exact(&mut head)?;
            let mut body = vec![0u8; length as usize];
            self.pipe.read_exact(&mut body)?;
            let message: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            match kind {
                1 => return Ok(Some(message)),
                // O Discord encerrou e diz por quê: número errado, por exemplo.
                2 => {
                    return Err(match message["code"].as_i64() {
                        Some(4000) => Stop::Refused("O Discord não reconheceu o número do aplicativo.".into()),
                        _ => Stop::Lost,
                    })
                }
                3 => self.write(4, &message)?,
                _ => {}
            }
        }
    }

    fn send(&mut self, command: &str, event: Option<&str>, args: Value) -> Result<String, Stop> {
        self.count += 1;
        let nonce = self.count.to_string();
        let mut message = json!({ "cmd": command, "args": args, "nonce": nonce });
        if let Some(event) = event {
            message["evt"] = event.into();
        }
        self.write(1, &message)?;
        Ok(nonce)
    }
}

struct Session<'a> {
    app: &'a App,
    app_id: String,
    rpc: Rpc,
    exchange: Exchange<'a>,
    /// Avisos que chegaram enquanto se esperava uma resposta.
    later: Vec<Value>,
    channel: Option<String>,
    call: Call,
    /// O Discord aceitou a autorização.
    connected: bool,
    faces: Faces,
}

/// Fotos de perfil, baixadas uma vez e em paralelo para não atrasar a conversa.
#[derive(Clone, Default)]
struct Faces(Arc<Mutex<HashMap<String, Option<Arc<Img>>>>>);

impl Faces {
    fn get(&self, user: &Value) -> Option<Arc<Img>> {
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        let (id, hash) = (user["id"].as_str()?, user["avatar"].as_str()?);
        if !digits(id) || !digits(hash) {
            return None;
        }
        let key = format!("{id}/{hash}");
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = known.get(&key) {
            return found.clone();
        }
        known.insert(key.clone(), None);
        let faces = self.clone();
        std::thread::spawn(move || {
            let url = format!("https://cdn.discordapp.com/avatars/{key}.png?size=128");
            let image = http::get(&url).ok().and_then(|png| Pixmap::decode_png(&png).ok());
            if let Some(pix) = image {
                let image = Arc::new(Img::from_pixmap(&pix));
                faces.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key, Some(image));
            }
        });
        None
    }
}

fn token_file(app: &App) -> std::path::PathBuf {
    app.folder.join("discord.bin")
}

/// Apaga a autorização guardada neste PC.
pub fn forget(app: &App) {
    let _ = std::fs::remove_file(token_file(app));
    app.change(|s| {
        s.discord = Status::default();
        s.call = None;
        s.call_version += 1;
    });
}

/// Acompanha a call enquanto o programa estiver aberto.
pub fn follow(app: &App) {
    follow_at(app, "discord-ipc", &real_exchange, Duration::from_secs(4));
}

fn follow_at(app: &App, pipe: &str, exchange: Exchange, pause: Duration) {
    let faces = Faces::default();
    loop {
        let now = app.now();
        if now.stop {
            return;
        }
        let id = now.cfg.discord.clone();
        let stop = if id.is_empty() {
            app.change(|s| s.discord = Status::default());
            None
        } else if let Some(rpc) = Rpc::open(pipe) {
            let mut session = Session {
                app,
                app_id: id.clone(),
                rpc,
                exchange,
                later: Vec::new(),
                channel: None,
                call: Call::default(),
                connected: false,
                faces: faces.clone(),
            };
            Some(session.run())
        } else {
            app.change(|s| s.discord.stage = Stage::Closed);
            None
        };
        app.change(|s| {
            if s.call.take().is_some() {
                s.call_version += 1;
            }
        });
        let changed = |s: &crate::app::State| s.stop || s.cfg.discord != id;
        match stop {
            Some(Stop::Refused(error)) => {
                app.change(|s| {
                    s.discord = Status { stage: Stage::NeedsPermission, error, ..Status::default() }
                });
                // Só tenta de novo quando o usuário pedir: cada pedido abre uma janela no Discord.
                app.wait(Instant::now() + Duration::from_secs(24 * 3600), |s| changed(s) || s.discord.wanted);
            }
            Some(Stop::Changed) => {}
            Some(Stop::Lost) | None => {
                app.wait(Instant::now() + pause, |s| changed(s) || (s.discord.wanted && !id.is_empty()));
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

impl Session<'_> {
    fn run(&mut self) -> Stop {
        match self.talk() {
            Ok(never) => match never {},
            Err(stop) => stop,
        }
    }

    fn talk(&mut self) -> Result<std::convert::Infallible, Stop> {
        self.rpc.write(0, &json!({ "v": 1, "client_id": self.app_id }))?;
        self.expect(Duration::from_secs(15), |m| m["evt"] == "READY")?;
        self.sign_in()?;
        self.ask("SUBSCRIBE", Some("VOICE_CHANNEL_SELECT"), json!({}))?;
        self.load_channel()?;
        loop {
            self.check()?;
            let message = match self.later.is_empty() {
                false => Some(self.later.remove(0)),
                true => self.rpc.read()?,
            };
            match message {
                Some(message) => self.notice(&message)?,
                None => {
                    self.publish();
                    // Em uma call, a resposta de quem fala tem de ser rápida.
                    let nap = if self.channel.is_some() { 40 } else { 200 };
                    std::thread::sleep(Duration::from_millis(nap));
                }
            }
        }
    }

    /// Para se o programa fechar, o aplicativo cadastrado mudar ou o usuário desconectar.
    fn check(&self) -> Result<(), Stop> {
        let now = self.app.now();
        let forgotten = self.connected && now.discord.stage != Stage::Connected;
        if now.stop || now.cfg.discord != self.app_id || forgotten {
            return Err(Stop::Changed);
        }
        Ok(())
    }

    fn expect(&mut self, limit: Duration, wanted: impl Fn(&Value) -> bool) -> Result<Value, Stop> {
        let end = Instant::now() + limit;
        loop {
            match self.rpc.read()? {
                Some(message) if wanted(&message) => return Ok(message),
                Some(message) => self.later.push(message),
                None if Instant::now() > end => return Err(Stop::Lost),
                None => {
                    self.check()?;
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }

    /// Faz um pedido e espera a resposta. `Ok(Err)` é uma recusa do Discord, com o motivo.
    fn request(&mut self, command: &str, event: Option<&str>, args: Value, limit: Duration) -> Result<Result<Value, String>, Stop> {
        let nonce = self.rpc.send(command, event, args)?;
        let mut answer = self.expect(limit, |m| m["nonce"] == nonce.as_str())?;
        let data = answer["data"].take();
        if answer["evt"] == "ERROR" {
            return Ok(Err(data["message"].as_str().unwrap_or("motivo desconhecido").to_string()));
        }
        Ok(Ok(data))
    }

    fn ask(&mut self, command: &str, event: Option<&str>, args: Value) -> Result<Value, Stop> {
        self.request(command, event, args, Duration::from_secs(15))?
            .map_err(|e| Stop::Refused(format!("O Discord recusou um pedido: {e}")))
    }

    fn sign_in(&mut self) -> Result<(), Stop> {
        let saved = std::fs::read(token_file(self.app)).ok().and_then(|data| system::unprotect(&data));
        let saved: Value = saved.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or(Value::Null);
        // A autorização vale só para o aplicativo em que foi dada.
        if saved["app"] == self.app_id.as_str() {
            if let Some(token) = saved["access_token"].as_str() {
                if self.authenticate(token)? {
                    return Ok(());
                }
            }
            if let Some(refresh) = saved["refresh_token"].as_str() {
                let fields = [("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", &self.app_id)];
                match (self.exchange)(&fields) {
                    Err(_) => return Err(Stop::Lost), // sem internet: tenta de novo depois
                    Ok((200, answer)) => {
                        let token = self.keep(&answer)?;
                        if self.authenticate(&token)? {
                            return Ok(());
                        }
                    }
                    Ok(_) => {}
                }
            }
        }
        if !self.app.now().discord.wanted {
            return Err(Stop::Refused(String::new()));
        }
        self.ask_permission()
    }

    /// Abre no Discord o pedido de permissão e troca a resposta pela chave de acesso.
    fn ask_permission(&mut self) -> Result<(), Stop> {
        self.app.change(|s| s.discord = Status { stage: Stage::Asking, ..Status::default() });
        let verifier = system::random_text(64);
        let args = json!({
            "client_id": self.app_id,
            "scopes": SCOPES,
            "code_challenge": base64url(&system::sha256(verifier.as_bytes())),
            "code_challenge_method": "S256",
        });
        let answer = self.request("AUTHORIZE", None, args, Duration::from_secs(180))?;
        let data = answer.map_err(|e| Stop::Refused(explain(&e)))?;
        let code = data["code"].as_str().unwrap_or_default();
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", &verifier),
            ("client_id", &self.app_id),
        ];
        let (status, answer) = (self.exchange)(&fields).map_err(|e| Stop::Refused(format!("Discord: {e}")))?;
        if status != 200 {
            let error: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
            return Err(Stop::Refused(explain(error["error"].as_str().unwrap_or("sem explicação"))));
        }
        let token = self.keep(&answer)?;
        if self.authenticate(&token)? { Ok(()) } else { Err(Stop::Refused("O Discord não aceitou a autorização.".into())) }
    }

    /// Guarda a autorização, cifrada com a conta do Windows, e devolve a chave de acesso.
    fn keep(&self, answer: &[u8]) -> Result<String, Stop> {
        let broken = || Stop::Refused("O Discord respondeu de um jeito inesperado.".into());
        let answer: Value = serde_json::from_slice(answer).map_err(|_| broken())?;
        let token = answer["access_token"].as_str().ok_or_else(broken)?.to_string();
        let saved = json!({
            "app": self.app_id,
            "access_token": token,
            "refresh_token": answer["refresh_token"],
        });
        if let Some(data) = system::protect(saved.to_string().as_bytes()) {
            let _ = std::fs::write(token_file(self.app), data);
        }
        Ok(token)
    }

    fn authenticate(&mut self, token: &str) -> Result<bool, Stop> {
        let args = json!({ "access_token": token });
        let Ok(data) = self.request("AUTHENTICATE", None, args, Duration::from_secs(15))? else { return Ok(false) };
        let user = display_name(&data["user"]);
        self.app.change(|s| s.discord = Status { stage: Stage::Connected, user, ..Status::default() });
        self.connected = true;
        Ok(true)
    }

    /// Descobre em que canal o usuário está e passa a acompanhar quem entra, sai e fala.
    fn load_channel(&mut self) -> Result<(), Stop> {
        if let Some(old) = self.channel.take() {
            for event in CHANNEL_EVENTS {
                self.rpc.send("UNSUBSCRIBE", Some(event), json!({ "channel_id": old }))?;
            }
        }
        self.call = Call::default();
        let channel = self.ask("GET_SELECTED_VOICE_CHANNEL", None, json!({}))?;
        let Some(id) = channel["id"].as_str() else { return Ok(()) };
        self.call.channel = match channel["name"].as_str() {
            Some(name) if !name.is_empty() => name.into(),
            _ => "Chamada".into(), // conversa particular não tem nome
        };
        for person in channel["voice_states"].as_array().into_iter().flatten() {
            self.update(person);
        }
        for event in CHANNEL_EVENTS {
            self.ask("SUBSCRIBE", Some(event), json!({ "channel_id": id }))?;
        }
        self.channel = Some(id.into());
        Ok(())
    }

    fn update(&mut self, state: &Value) {
        let user = &state["user"];
        let Some(id) = user["id"].as_str() else { return };
        let flag = |names: [&str; 2]| names.iter().any(|name| state["voice_state"][*name] == true);
        let nick = state["nick"].as_str().filter(|n| !n.is_empty());
        let person = Person {
            id: id.into(),
            name: nick.map_or_else(|| display_name(user), String::from),
            picture: self.faces.get(user),
            muted: flag(["mute", "self_mute"]),
            deaf: flag(["deaf", "self_deaf"]),
            speaking: false,
        };
        match self.call.people.iter_mut().find(|p| p.id == id) {
            Some(known) => *known = Person { speaking: known.speaking && !person.muted, ..person },
            None => self.call.people.push(person),
        }
    }

    fn notice(&mut self, message: &Value) -> Result<(), Stop> {
        let data = &message["data"];
        let event = message["evt"].as_str().unwrap_or_default();
        match event {
            "VOICE_CHANNEL_SELECT" => self.load_channel()?,
            "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => self.update(data),
            "VOICE_STATE_DELETE" => {
                self.call.people.retain(|p| data["user"]["id"] != p.id.as_str());
            }
            "SPEAKING_START" | "SPEAKING_STOP" => {
                let who = data["user_id"].as_str().unwrap_or_default();
                if let Some(person) = self.call.people.iter_mut().find(|p| p.id == who) {
                    person.speaking = event == "SPEAKING_START";
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Mostra a call na telinha, se algo mudou.
    fn publish(&mut self) {
        let known = self.faces.0.lock().unwrap_or_else(PoisonError::into_inner);
        for person in self.call.people.iter_mut().filter(|p| p.picture.is_none()) {
            let mine = |(key, _): &(&String, &Option<Arc<Img>>)| key.split('/').next() == Some(&person.id);
            person.picture = known.iter().find(mine).and_then(|(_, image)| image.clone());
        }
        drop(known);
        let call = self.channel.is_some().then_some(&self.call);
        if self.app.now().call.as_deref() != call {
            let call = call.cloned().map(Arc::new);
            self.app.change(|s| {
                s.call = call;
                s.call_version += 1;
            });
        }
    }
}

fn display_name(user: &Value) -> String {
    let name = |key: &str| user[key].as_str().filter(|n| !n.is_empty()).map(String::from);
    name("global_name").or_else(|| name("username")).unwrap_or_else(|| "Alguém".into())
}

/// Traduz os erros que o usuário consegue resolver.
fn explain(error: &str) -> String {
    let lower = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["denied", "cancel"]) {
        "O pedido foi recusado no Discord. Clique em \"Conectar\" e, na janela dele, em \"Autorizar\".".into()
    } else if has(&["invalid_client", "unauthorized"]) {
        "Ligue a opção \"Public Client\" na página OAuth2 do seu aplicativo.".into()
    } else if has(&["redirect"]) {
        format!("Cadastre {REDIRECT} em \"Redirects\", na página OAuth2 do seu aplicativo.")
    } else if has(&["scope", "whitelist", "tester"]) {
        "O Discord só libera isto para o dono e os testadores do aplicativo. Inclua sua conta em \"App Testers\".".into()
    } else {
        format!("O Discord recusou: {error}")
    }
}

fn base64url(data: &[u8]) -> String {
    const SYMBOLS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let bits = chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(SYMBOLS[(bits >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// Ícone sugerido para o aplicativo do usuário no Discord.
pub fn app_icon() -> Vec<u8> {
    icon_png(512)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::CreateNamedPipeW;

    /// O lado do Discord, de mentira, com as respostas que a documentação dele descreve.
    struct FakeDiscord(File);

    impl FakeDiscord {
        fn open(name: &str) -> Self {
            let name = crate::metrics::wide(&format!(r"\\.\pipe\{name}-0"));
            let handle = unsafe {
                CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX, 0, 1, 65536, 65536, 0, std::ptr::null())
            };
            assert_ne!(handle, INVALID_HANDLE_VALUE);
            FakeDiscord(unsafe { File::from_raw_handle(handle) })
        }

        /// Espera o programa se conectar: antes disso, espiar a conexão dá erro.
        fn wait(&self) {
            use std::ptr::null_mut;
            let pipe = self.0.as_raw_handle();
            let end = Instant::now() + Duration::from_secs(8);
            while unsafe { PeekNamedPipe(pipe, null_mut(), 0, null_mut(), null_mut(), null_mut()) } == 0 {
                assert!(Instant::now() < end, "o programa não se conectou");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn read(&mut self) -> (u32, Value) {
            let mut head = [0u8; 8];
            self.0.read_exact(&mut head).unwrap();
            let kind = u32::from_le_bytes(head[..4].try_into().unwrap());
            let mut body = vec![0u8; u32::from_le_bytes(head[4..].try_into().unwrap()) as usize];
            self.0.read_exact(&mut body).unwrap();
            (kind, serde_json::from_slice(&body).unwrap())
        }

        fn write(&mut self, kind: u32, message: Value) {
            let body = message.to_string();
            let mut frame = [kind.to_le_bytes(), (body.len() as u32).to_le_bytes()].concat();
            frame.extend_from_slice(body.as_bytes());
            self.0.write_all(&frame).unwrap();
        }

        /// Espera um pedido, confere qual é e responde.
        fn answer(&mut self, command: &str, event: Option<&str>, data: Value) -> Value {
            let (kind, request) = self.read();
            assert_eq!((kind, request["cmd"].as_str()), (1, Some(command)), "{request}");
            assert_eq!(request["evt"].as_str(), event, "{request}");
            self.write(1, json!({ "cmd": command, "data": data, "evt": null, "nonce": request["nonce"] }));
            request
        }

        fn refuse(&mut self, command: &str, message: &str) {
            let (_, request) = self.read();
            assert_eq!(request["cmd"], command);
            let data = json!({ "code": 4009, "message": message });
            self.write(1, json!({ "cmd": command, "data": data, "evt": "ERROR", "nonce": request["nonce"] }));
        }

        fn event(&mut self, event: &str, data: Value) {
            self.write(1, json!({ "cmd": "DISPATCH", "data": data, "evt": event }));
        }

        fn hello(&mut self) {
            let (kind, hello) = self.read();
            assert_eq!((kind, hello), (0, json!({ "v": 1, "client_id": "123" })));
            self.event("READY", json!({ "v": 1 }));
        }
    }

    fn app(name: &str) -> App {
        let folder = std::env::temp_dir().join(format!("telinha-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        App::new(folder, Config { discord: "123".into(), ..Config::default() })
    }

    fn person(id: &str, name: &str, mute: bool) -> Value {
        json!({
            "user": { "id": id, "username": name, "avatar": null },
            "nick": if id == "2" { "Apelido" } else { "" },
            "voice_state": { "mute": false, "deaf": false, "self_mute": mute, "self_deaf": false },
        })
    }

    fn until(app: &App, what: &str, ready: impl Fn(&crate::app::State) -> bool) {
        assert!(app.wait(Instant::now() + Duration::from_secs(8), ready), "não aconteceu: {what}");
    }

    #[test]
    fn autoriza_acompanha_a_call_e_guarda_a_chave_cifrada() {
        let app = app("call");
        let name = format!("telinha-teste-a-{}", std::process::id());
        let mut discord = FakeDiscord::open(&name);
        let exchange = |fields: &[(&str, &str)]| {
            let field = |name: &str| fields.iter().find(|(n, _)| *n == name).map(|(_, v)| *v).unwrap();
            assert_eq!((field("code"), field("redirect_uri")), ("codigo", REDIRECT));
            assert!(field("code_verifier").len() >= 43 && fields.iter().all(|(n, _)| *n != "client_secret"));
            Ok((200, br#"{"access_token":"chave-secreta","refresh_token":"renova"}"#.to_vec()))
        };
        std::thread::scope(|scope| {
            scope.spawn(|| follow_at(&app, &name, &exchange, Duration::from_millis(200)));
            discord.wait();
            discord.hello();
            // Sem autorização guardada, não pede nada ao Discord até o usuário clicar.
            until(&app, "esperar o clique", |s| s.discord.stage == Stage::NeedsPermission);
            drop(discord);
            let mut discord = FakeDiscord::open(&name);
            app.change(|s| s.discord.wanted = true);
            discord.wait();
            discord.hello();
            let asked = discord.answer("AUTHORIZE", None, json!({ "code": "codigo" }));
            assert_eq!(asked["args"]["code_challenge"].as_str().unwrap().len(), 43);
            let signed = discord.answer("AUTHENTICATE", None, json!({ "user": { "id": "1", "username": "bia", "global_name": "Bia" } }));
            assert_eq!(signed["args"]["access_token"], "chave-secreta");
            discord.answer("SUBSCRIBE", Some("VOICE_CHANNEL_SELECT"), json!({}));
            let people = json!([person("1", "bia", false), person("2", "ana", true)]);
            discord.answer("GET_SELECTED_VOICE_CHANNEL", None, json!({ "id": "77", "name": "Geral", "voice_states": people }));
            for event in CHANNEL_EVENTS {
                let request = discord.answer("SUBSCRIBE", Some(event), json!({}));
                assert_eq!(request["args"]["channel_id"], "77");
            }
            until(&app, "entrar na call", |s| s.call.is_some());
            let call = app.now().call.unwrap();
            assert_eq!(call.channel, "Geral");
            let seen: Vec<_> = call.people.iter().map(|p| (p.name.as_str(), p.muted)).collect();
            assert_eq!(seen, [("bia", false), ("Apelido", true)]);
            assert_eq!(app.now().discord.user, "Bia");

            discord.event("SPEAKING_START", json!({ "user_id": "1" }));
            until(&app, "falar", |s| s.call.as_ref().is_some_and(|c| c.people[0].speaking));
            discord.write(3, json!({ "oi": 1 }));
            assert_eq!(discord.read(), (4, json!({ "oi": 1 })), "responde ao teste de conexão");
            discord.event("VOICE_STATE_UPDATE", person("1", "bia", true));
            until(&app, "se calar", |s| s.call.as_ref().is_some_and(|c| c.people[0].muted && !c.people[0].speaking));
            discord.event("VOICE_STATE_CREATE", person("3", "bia", false));
            until(&app, "bia entrar", |s| s.call.as_ref().is_some_and(|c| c.people.len() == 3));
            discord.event("VOICE_STATE_DELETE", person("2", "ana", true));
            until(&app, "ana sair", |s| s.call.as_ref().is_some_and(|c| c.people.len() == 2));

            discord.event("VOICE_CHANNEL_SELECT", json!({ "channel_id": null }));
            for _ in CHANNEL_EVENTS {
                assert_eq!(discord.read().1["cmd"], "UNSUBSCRIBE");
            }
            discord.answer("GET_SELECTED_VOICE_CHANNEL", None, Value::Null);
            until(&app, "sair da call", |s| s.call.is_none());

            let saved = std::fs::read(token_file(&app)).unwrap();
            assert!(!String::from_utf8_lossy(&saved).contains("chave-secreta"), "a chave ficou legível");
            app.change(|s| s.stop = true);
        });
        std::fs::remove_dir_all(&app.folder).unwrap();
    }

    #[test]
    fn renova_a_chave_vencida_e_volta_quando_o_discord_reinicia() {
        let app = app("renova");
        let name = format!("telinha-teste-b-{}", std::process::id());
        let saved = br#"{"app":"123","access_token":"velha","refresh_token":"renova"}"#;
        std::fs::write(token_file(&app), system::protect(saved).unwrap()).unwrap();
        let exchange = |fields: &[(&str, &str)]| {
            assert_eq!(fields[..2], [("grant_type", "refresh_token"), ("refresh_token", "renova")]);
            Ok((200, br#"{"access_token":"nova","refresh_token":"outra"}"#.to_vec()))
        };
        let mut discord = FakeDiscord::open(&name);
        std::thread::scope(|scope| {
            scope.spawn(|| follow_at(&app, &name, &exchange, Duration::from_millis(200)));
            discord.wait();
            discord.hello();
            discord.refuse("AUTHENTICATE", "Invalid token");
            let user = json!({ "user": { "id": "1", "username": "bia" } });
            let signed = discord.answer("AUTHENTICATE", None, user.clone());
            assert_eq!(signed["args"]["access_token"], "nova");
            discord.answer("SUBSCRIBE", Some("VOICE_CHANNEL_SELECT"), json!({}));
            let call = json!({ "id": "77", "name": "", "voice_states": [person("1", "bia", false)] });
            discord.answer("GET_SELECTED_VOICE_CHANNEL", None, call);
            for event in CHANNEL_EVENTS {
                discord.answer("SUBSCRIBE", Some(event), json!({}));
            }
            until(&app, "entrar na call", |s| s.call.as_ref().is_some_and(|c| c.channel == "Chamada"));

            drop(discord); // o Discord foi fechado
            until(&app, "a call sumir", |s| s.call.is_none());
            until(&app, "notar que fechou", |s| s.discord.stage == Stage::Closed);
            let mut discord = FakeDiscord::open(&name);
            discord.wait();
            discord.hello();
            let signed = discord.answer("AUTHENTICATE", None, user);
            assert_eq!(signed["args"]["access_token"], "nova", "guardou a chave renovada");
            discord.answer("SUBSCRIBE", Some("VOICE_CHANNEL_SELECT"), json!({}));
            discord.answer("GET_SELECTED_VOICE_CHANNEL", None, Value::Null);

            forget(&app); // o usuário clicou em "Desconectar deste PC", fora de uma call
            assert!(!token_file(&app).exists());
            drop(discord);
            let mut discord = FakeDiscord::open(&name);
            discord.wait();
            discord.hello();
            until(&app, "pedir autorização de novo", |s| s.discord.stage == Stage::NeedsPermission);
            app.change(|s| s.stop = true);
        });
        std::fs::remove_dir_all(&app.folder).unwrap();
    }

    /// Com o Discord aberto neste PC: `cargo test discord_de_verdade -- --ignored`.
    #[test]
    #[ignore]
    fn discord_de_verdade_recusa_um_numero_inventado() {
        let app = app("discord-real");
        std::thread::scope(|scope| {
            scope.spawn(|| follow(&app));
            app.wait(Instant::now() + Duration::from_secs(10), |s| !s.discord.error.is_empty());
            app.change(|s| s.stop = true);
        });
        let Status { stage, error, .. } = app.now().discord.clone();
        assert_eq!((stage, error.as_str()), (Stage::NeedsPermission, "O Discord não reconheceu o número do aplicativo."));
    }

    /// Com internet: `cargo test discord_de_verdade -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn discord_de_verdade_atende_pela_internet() {
        // Com valores inventados, o servidor recusa e explica. É assim que se vê que ele entendeu.
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", "inventado"),
            ("redirect_uri", REDIRECT),
            ("code_verifier", "inventado"),
            ("client_id", "123"),
        ];
        let (status, answer) = real_exchange(&fields).unwrap();
        println!("troca da chave: {status} {}", String::from_utf8_lossy(&answer));
        assert!((400..500).contains(&status));
        assert!(serde_json::from_slice::<Value>(&answer).unwrap().is_object());
        let picture = http::get("https://cdn.discordapp.com/embed/avatars/0.png?size=128").unwrap();
        let picture = Pixmap::decode_png(&picture).unwrap();
        println!("foto de perfil: {} x {}", picture.width(), picture.height());
    }

    #[test]
    fn explica_o_que_falta_no_aplicativo_do_usuario() {
        for (error, hint) in [
            ("invalid_client", "Public Client"),
            ("Invalid OAuth2 redirect_uri", REDIRECT),
            ("Invalid scope", "App Testers"),
            ("User denied", "recusado"),
            ("outro", "outro"),
        ] {
            assert!(explain(error).contains(hint), "{error}: {}", explain(error));
        }
    }

    #[test]
    fn codifica_como_o_exemplo_do_pkce() {
        // Exemplo do anexo B da RFC 7636.
        let challenge = base64url(&system::sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(base64url(b"a"), "YQ");
    }
}
