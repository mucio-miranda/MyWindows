//! As playlists, a fila e as músicas curtidas da pessoa, pela API do Spotify. Cada um usa o próprio app gratuito do Spotify for Developers.
//! A autorização é por PKCE, sem segredo guardado; o acesso fica cifrado para esta conta do Windows e só vai ao Spotify.
use crate::{agent, apps, island::{self, SHEET}, system, widgets};
use chrono::{DateTime, Local, Months, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicU32, Ordering}, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::{BCryptGenRandom, BCryptHash, CryptProtectData, CryptUnprotectData, BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

const SCOPES: &str = "user-read-playback-state user-modify-playback-state playlist-read-private playlist-read-collaborative user-library-read user-library-modify";
const API: &str = "https://api.spotify.com/v1";
const TOKEN: &str = "https://accounts.spotify.com/api/token";
const AGAIN: &str = "O Spotify não está conectado. A pessoa precisa conectar em Painel > Sherex > Spotify.";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Login { client: String, since: i64, refresh: String, access: String, until: i64, scope: String }

/// O DPAPI do Windows: outro usuário ou outro computador não consegue abrir.
fn crypt(data: &[u8], lock: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as _ };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if lock { CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
        else { CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }.ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(bytes)
    }
}

fn file(dir: &Path) -> PathBuf { dir.join("spotify.bin") }

impl Login {
    fn read(dir: &Path) -> Option<Self> { serde_json::from_slice(&crypt(&fs::read(file(dir)).ok()?, false)?).ok() }

    fn save(&self, dir: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).ok().and_then(|b| crypt(&b, true)).ok_or("O Windows não cifrou o acesso.")?;
        // Troca de uma vez: o Sherex conversa por outro processo e lê o mesmo arquivo.
        let new = dir.join(format!("spotify-{}.tmp", std::process::id()));
        fs::write(&new, bytes).and_then(|_| fs::rename(&new, file(dir))).map_err(|e| e.to_string())
    }

    fn take(&mut self, v: &Value) -> Result<(), String> {
        self.access = v["access_token"].as_str().ok_or("O Spotify respondeu algo inesperado.")?.into();
        self.until = Utc::now().timestamp() + v["expires_in"].as_i64().unwrap_or(3600) - 60;
        // Quando vem um novo, o anterior deixa de valer.
        if let Some(r) = v["refresh_token"].as_str() { self.refresh = r.into() }
        if let Some(s) = v["scope"].as_str() { self.scope = s.into() }
        Ok(())
    }

    /// Autorizações antigas não incluíam as músicas curtidas.
    fn library(&self) -> bool { ["user-library-read", "user-library-modify"].iter().all(|s| self.scope.split(' ').any(|x| x == *s)) }

    fn renew(&mut self, dir: &Path) -> Result<(), String> {
        // O outro processo pode ter renovado antes, e o acesso antigo já não vale.
        let newer = |me: &Self| Login::read(dir).filter(|l| l.refresh != me.refresh || l.access != me.access && l.until > Utc::now().timestamp());
        if let Some(l) = newer(self) { *self = l; if self.until > Utc::now().timestamp() { return Ok(()) } }
        match ureq::post(TOKEN).timeout(Duration::from_secs(15)).send_form(&[("grant_type", "refresh_token"), ("refresh_token", &self.refresh), ("client_id", &self.client)]) {
            Ok(r) => { self.take(&r.into_json().map_err(|e| e.to_string())?)?; self.save(dir) }
            Err(ureq::Error::Status(_, r)) => {
                // Passados os 6 meses, ou se a pessoa tirou a permissão no site.
                let over = r.into_json::<Value>().is_ok_and(|v| v["error"] == "invalid_grant");
                if let Some(l) = newer(self).filter(|_| over) { *self = l; return Ok(()) }
                if over { let _ = fs::remove_file(file(dir)); }
                Err(if over { AGAIN } else { "O Spotify recusou o acesso." }.into())
            }
            Err(_) => Err("Sem resposta do Spotify. Confira a internet.".into()),
        }
    }
}

#[derive(Clone, Serialize)]
struct List { name: String, uri: String, image: Option<String> }

/// As imagens vêm da maior para a menor.
fn small(images: &Value) -> Option<String> { images.as_array()?.last()?["url"].as_str().map(String::from) }

struct Spotify<'a> { dir: &'a Path, login: Login }

impl<'a> Spotify<'a> {
    fn open(dir: &'a Path) -> Result<Self, String> { Ok(Self { dir, login: Login::read(dir).ok_or(AGAIN)? }) }

    fn call(&mut self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        for again in [true, false] {
            if self.login.until <= Utc::now().timestamp() { self.login.renew(self.dir)? }
            let ask = ureq::request(method, &format!("{API}{}{path}", if path.starts_with("/search") { "" } else { "/me" })).timeout(Duration::from_secs(15)).set("Authorization", &format!("Bearer {}", self.login.access));
            let reply = match &body { Some(b) => ask.send_json(b), None if method == "GET" => ask.call(), None => ask.set("Content-Length", "0").call() };
            return match reply {
                Ok(r) => Ok(r.into_json().unwrap_or(Value::Null)),
                Err(ureq::Error::Status(401, _)) if again => { self.login.until = 0; continue }
                Err(ureq::Error::Status(403, r)) => Err(refused(&r.into_string().unwrap_or_default()).into()),
                Err(ureq::Error::Status(404, _)) => Err("O Spotify não encontrou onde tocar. Abra o app dele e tente de novo.".into()),
                Err(ureq::Error::Status(429, _)) => Err("O Spotify pediu para esperar um pouco antes de tentar de novo.".into()),
                Err(ureq::Error::Status(n, _)) => Err(format!("O Spotify respondeu com erro {n}.")),
                Err(_) => Err("Sem resposta do Spotify. Confira a internet.".into()),
            };
        }
        Err(AGAIN.into())
    }

    fn playlists(&mut self) -> Result<Vec<List>, String> {
        let mut all = Vec::new();
        for page in 0..10 {
            let v = self.call("GET", &format!("/playlists?limit=50&offset={}", page * 50), None)?;
            all.extend(v["items"].as_array().into_iter().flatten().filter_map(|p| Some(List { name: p["name"].as_str()?.trim().into(), uri: p["uri"].as_str()?.into(), image: small(&p["images"]) })));
            if v["next"].is_null() { break }
        }
        Ok(all)
    }

    /// O Spotify deste computador; se não estiver aberto, abre e espera ele se apresentar.
    fn device(&mut self) -> Result<String, String> {
        let here = env::var("COMPUTERNAME").unwrap_or_default();
        let start = Instant::now();
        let mut woke = false;
        loop {
            let v = self.call("GET", "/player/devices", None)?;
            if let Some(id) = choose(&v, &here, woke && start.elapsed() > Duration::from_secs(12)) { return Ok(id) }
            if start.elapsed() > Duration::from_secs(16) { return Err("O Spotify deste computador não apareceu. Abra o app dele e tente de novo.".into()) }
            if !woke { woke = true; apps::list(); system::wake_player(); }
            thread::sleep(Duration::from_millis(900));
        }
    }
}

/// Quem tem mais de uma conta conecta fácil a errada, então a mensagem aponta para isso.
fn refused(why: &str) -> &'static str {
    if why.to_lowercase().contains("premium") { "A conta do Spotify conectada, ou a que criou o app no site deles, não tem Premium ativo. Se a pessoa tem outra conta com Premium, é ela que precisa criar o app e ser conectada em Painel > Sherex." }
    else { "O Spotify não permitiu isso agora." }
}

/// Este computador primeiro. Um celular ou caixa só serve no fim da espera, e só se já estiver em uso.
fn choose(v: &Value, here: &str, any: bool) -> Option<String> {
    let all: Vec<_> = v["devices"].as_array().into_iter().flatten().filter(|d| d["is_restricted"] != true && d["id"].is_string()).collect();
    let own = all.iter().find(|d| d["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(here)));
    own.or_else(|| all.iter().find(|d| any && d["is_active"] == true)).and_then(|d| d["id"].as_str()).map(String::from)
}

/// Um resultado da busca: como dizer, o que tocar e, numa música, por qual faixa do álbum começar.
#[derive(Debug, PartialEq)]
struct Hit { name: String, label: String, context: String, first: Option<String> }

/// Os resultados, com os de nome igual ao pedido na frente. A ordem do Spotify, por relevância, decide o resto.
fn hits(v: &Value, kind: &str, wanted: &str) -> Vec<Hit> {
    let mut all: Vec<_> = v[format!("{kind}s")]["items"].as_array().into_iter().flatten().filter_map(|x| {
        let (name, uri) = (x["name"].as_str()?.to_string(), x["uri"].as_str()?.to_string());
        let by = x["artists"][0]["name"].as_str().map(|a| format!(", de {a}")).unwrap_or_default();
        // Dentro do álbum, a reprodução segue depois da música pedida.
        let (context, first) = if kind == "track" { (x["album"]["uri"].as_str()?.to_string(), Some(uri)) } else { (uri, None) };
        Some(Hit { label: format!("{name}{by}"), name, context, first })
    }).collect();
    all.sort_by_key(|h| agent::plain(&h.name) != agent::plain(wanted));
    all
}

fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Toca um artista, uma música, um álbum ou uma playlist da pessoa.
pub fn play(dir: &Path, kind: &str, name: &str, by: &str, shuffle: Option<bool>) -> Result<String, String> {
    if name.is_empty() && kind != "curtidas" { return Err("Faltou o nome.".into()) }
    let mut s = Spotify::open(dir)?;
    let (said, body, others) = if kind == "curtidas" {
        let me = s.call("GET", "", None)?;
        ("as músicas curtidas".into(), json!({ "context_uri": format!("spotify:user:{}:collection", me["id"].as_str().ok_or("O Spotify respondeu algo inesperado.")?) }), String::new())
    } else if kind == "playlist" {
        let all = s.playlists()?;
        let List { name: found, uri, .. } = agent::pick(&all, |p| &p.name, name).map_err(|e| format!("{e} Playlists da pessoa: {}. Se o nome for de banda, música ou álbum, tente de novo com o tipo certo.", all.iter().take(60).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        (format!("a playlist {found}"), json!({ "context_uri": uri }), String::new())
    } else {
        let what = match kind { "artista" => "artist", "musica" => "track", "album" => "album", _ => return Err("Tipo desconhecido.".into()) };
        let query = if by.is_empty() || what == "artist" { name.to_string() } else { format!("{name} {by}") };
        let found = hits(&s.call("GET", &format!("/search?type={what}&limit=5&q={}", encode(&query)), None)?, what, name);
        let mut found = found.into_iter();
        let hit = found.next().ok_or("O Spotify não achou nada com esse nome. Talvez a transcrição tenha errado: tente o nome mais provável.")?;
        let body = match &hit.first { Some(t) => json!({ "context_uri": hit.context, "offset": { "uri": t } }), None => json!({ "context_uri": hit.context }) };
        (hit.label, body, format!(" Outros resultados: {}.", found.map(|h| h.label).collect::<Vec<_>>().join("; ")))
    };
    let device = s.device()?;
    s.call("PUT", &format!("/player/play?device_id={device}"), Some(body))?;
    // Tocar já é o pedido feito; se só o aleatório falhar, a música continua.
    let mixed = shuffle.is_none_or(|on| s.call("PUT", &format!("/player/shuffle?state={on}&device_id={device}"), None).is_ok());
    Ok(format!("Tocando {said}.{}{others}", if mixed { "" } else { " Não consegui mudar o modo aleatório." }))
}

// O player da ilha

static SEEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
static LISTS: Mutex<Option<(Vec<List>, Instant)>> = Mutex::new(None);

/// O que a tela mostra de uma música ou episódio.
fn track(v: &Value) -> Value {
    let names: Vec<_> = v["artists"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect();
    let by = if names.is_empty() { v["show"]["name"].as_str().unwrap_or("").into() } else { names.join(", ") };
    json!({ "uri": v["uri"], "title": v["name"], "by": by, "image": small(&v["album"]["images"]).or_else(|| small(&v["images"])) })
}

/// De onde a música está vindo, quando dá para dizer.
fn origin(p: &Value, lists: &[List]) -> Option<String> {
    let c = &p["context"];
    let uri = c["uri"].as_str()?;
    if uri.ends_with(":collection") { return Some("Músicas curtidas".into()) }
    if c["type"] == "album" { return p["item"]["album"]["name"].as_str().map(String::from) }
    lists.iter().find(|l| l.uri == uri).map(|l| l.name.clone())
}

fn look(dir: &Path) -> Result<Value, String> {
    let mut s = Spotify::open(dir)?;
    let p = s.call("GET", "/player?additional_types=track,episode", None)?;
    let (library, uri) = (s.login.library(), p["item"]["uri"].as_str().unwrap_or(""));
    let kept = LISTS.lock().unwrap().clone().filter(|(_, at)| at.elapsed() < Duration::from_secs(300));
    // A primeira pergunta já renovou o acesso, se era preciso; as outras vão juntas.
    let other = || Spotify { dir, login: s.login.clone() };
    let (queue, lists, liked) = thread::scope(|t| {
        let queue = t.spawn(|| other().call("GET", "/player/queue", None).unwrap_or_default());
        let lists = t.spawn(|| kept.map(|(l, _)| l).or_else(|| {
            let l = other().playlists().ok()?;
            *LISTS.lock().unwrap() = Some((l.clone(), Instant::now()));
            Some(l)
        }));
        let liked = if library && uri.starts_with("spotify:track:") { other().call("GET", &format!("/library/contains?uris={uri}"), None).ok().and_then(|v| v[0].as_bool()) } else { None };
        (queue.join().unwrap_or_default(), lists.join().ok().flatten().unwrap_or_default(), liked)
    });
    // Em algumas reproduções, o próprio Spotify não deixa mudar o modo.
    let locked = |k: &str| p["actions"]["disallows"][k] == true;
    Ok(json!({
        "fixed": { "shuffle": locked("toggling_shuffle"), "repeat": locked("toggling_repeat_context") },
        "library": library, "liked": liked, "title": p["item"]["name"], "shuffle": p["shuffle_state"], "repeat": p["repeat_state"], "context": p["context"]["uri"], "from": origin(&p, &lists),
        "next": queue["queue"].as_array().into_iter().flatten().take(12).map(track).collect::<Vec<_>>(), "lists": lists,
    }))
}

/// `title` é a música que o Windows diz estar tocando. A resposta da internet às vezes ainda é da anterior.
fn refresh(app: &AppHandle, title: String) {
    if BUSY.swap(true, Ordering::Relaxed) { return }
    let app = app.clone();
    thread::spawn(move || {
        let Some(dir) = agent::folder(&app) else { BUSY.store(false, Ordering::Relaxed); return };
        for turn in 0..4 {
            match look(&dir) {
                Ok(v) => {
                    let same = v["title"] == title.as_str();
                    if !same && !title.is_empty() && turn < 3 { thread::sleep(Duration::from_millis(700)); continue }
                    if same && v["library"] == true { island::set(&app, "liked", v["liked"].clone()) }
                    island::set(&app, "spot", v);
                }
                Err(e) => island::set(&app, "spot", json!({ "problem": e })),
            }
            break;
        }
        BUSY.store(false, Ordering::Relaxed);
    });
}

/// Com o player aberto, mantém a fila e o coração em dia. Responde se a conta cuida do coração.
pub fn tend(app: &AppHandle, title: &str, opened: bool) -> bool {
    let Some(login) = agent::folder(app).and_then(|d| Login::read(&d)) else { island::set(app, "spot", Value::Null); return false };
    if island::state("spot").is_null() { island::set(app, "spot", json!({ "loading": true })) }
    let mut seen = SEEN.lock().unwrap();
    let due = opened || seen.as_ref().is_none_or(|(t, at)| t != title || at.elapsed() > Duration::from_secs(6));
    if due && !BUSY.load(Ordering::Relaxed) {
        *seen = Some((title.into(), Instant::now()));
        refresh(app, title.into());
    }
    login.library()
}

/// Salva ou tira a música atual. Vazio quando a conta não pode responder por ela.
pub fn like(app: &AppHandle, want: bool, title: &str) -> Option<bool> {
    let dir = agent::folder(app)?;
    let mut s = Spotify::open(&dir).ok().filter(|s| s.login.library())?;
    for _ in 0..4 {
        let p = s.call("GET", "/player", None).ok()?;
        // Só mexe quando os dois lados falam da mesma música.
        if p["item"]["name"] == title {
            let uri = p["item"]["uri"].as_str().filter(|u| u.starts_with("spotify:track:"))?;
            s.call(if want { "PUT" } else { "DELETE" }, &format!("/library?uris={uri}"), None).ok()?;
            return Some(want);
        }
        thread::sleep(Duration::from_millis(600));
    }
    None
}

fn uri(text: &str) -> bool { text.starts_with("spotify:") && text.len() < 200 && text.chars().all(|c| c.is_ascii_alphanumeric() || ":_-.%".contains(c)) }

/// Botões do player da ilha: aleatório, repetição, uma playlist ou uma música da fila.
#[tauri::command]
pub async fn spotify_act(window: WebviewWindow, name: String, value: String, from: Option<String>, uris: Vec<String>) -> Result<(), String> {
    if window.label() != SHEET { return Err("indisponível nesta janela".into()) }
    let app = window.app_handle();
    let dir = agent::folder(app).ok_or("pasta do Sherex não encontrada")?;
    let mut s = Spotify::open(&dir)?;
    match (name.as_str(), value.as_str()) {
        ("shuffle", "true" | "false") => s.call("PUT", &format!("/player/shuffle?state={value}"), None)?,
        ("repeat", "off" | "context" | "track") => s.call("PUT", &format!("/player/repeat?state={value}"), None)?,
        ("list" | "song", v) if uri(v) && from.iter().chain(&uris).all(|u| uri(u)) => {
            let body = match from { _ if name == "list" => json!({ "context_uri": v }), Some(c) => json!({ "context_uri": c, "offset": { "uri": v } }), None => json!({ "uris": uris }) };
            let device = s.device()?;
            s.call("PUT", &format!("/player/play?device_id={device}"), Some(body))?
        }
        _ => return Err("ação desconhecida".into()),
    };
    // O Spotify leva um instante para contar a mudança.
    thread::sleep(Duration::from_millis(350));
    // Uma leitura que já estava a caminho ainda conta o estado antigo.
    for _ in 0..30 { if !BUSY.load(Ordering::Relaxed) { break } thread::sleep(Duration::from_millis(100)) }
    refresh(app, String::new());
    Ok(())
}

// Conectar, pelo painel

fn random() -> Result<String, String> {
    let mut bytes = [0u8; 48];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| e.message())?;
    Ok(url64(&bytes))
}

fn hash(text: &str) -> Result<String, String> {
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, text.as_bytes(), &mut out) }.ok().map_err(|e| e.message())?;
    Ok(url64(&out))
}

/// Base64 para endereços, sem preenchimento.
fn url64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    bytes.chunks(3).flat_map(|c| {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..=c.len()).map(move |i| LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char)
    }).collect()
}

/// O que o navegador trouxe de volta: o código ou o motivo de não ter vindo.
fn returned(request: &str, state: &str) -> Option<Result<String, String>> {
    let query = request.strip_prefix("GET /callback?")?.split(' ').next()?;
    let field = |k: &str| query.split('&').find_map(|p| p.split_once('=').filter(|(n, _)| *n == k).map(|(_, v)| v.to_string()));
    // Sem o segredo desta tentativa, o pedido veio de outra página: ignora.
    if field("state")? != state { return None }
    Some(match field("code") {
        Some(c) if !c.is_empty() && c.chars().all(|c| c.is_ascii_alphanumeric() || "-_.~%".contains(c)) => Ok(c),
        _ => Err("A autorização foi recusada no Spotify.".into()),
    })
}

static TRY: AtomicU32 = AtomicU32::new(0);

fn connect(dir: &Path, client: &str, turn: u32) -> Result<(), String> {
    let door = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    door.set_nonblocking(true).map_err(|e| e.to_string())?;
    let back = format!("http://127.0.0.1:{}/callback", door.local_addr().map_err(|e| e.to_string())?.port());
    let (verifier, state) = (random()?, random()?);
    let url = format!("https://accounts.spotify.com/authorize?client_id={client}&response_type=code&redirect_uri={}&state={state}&scope={}&code_challenge_method=S256&code_challenge={}",
        back.replace(':', "%3A").replace('/', "%2F"), SCOPES.replace(' ', "%20"), hash(&verifier)?);
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    let start = Instant::now();
    let code = loop {
        if TRY.load(Ordering::Relaxed) != turn { return Err("Outra tentativa começou.".into()) }
        if start.elapsed() > Duration::from_secs(300) { return Err("Passou o tempo de autorizar no navegador. Tente de novo.".into()) }
        let Ok((mut call, _)) = door.accept() else { thread::sleep(Duration::from_millis(150)); continue };
        let _ = (call.set_nonblocking(false), call.set_read_timeout(Some(Duration::from_secs(3))));
        let mut text = [0u8; 8192];
        let n = call.read(&mut text).unwrap_or(0);
        let Some(result) = returned(&String::from_utf8_lossy(&text[..n]), &state) else { let _ = call.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); continue };
        let page = format!("<!doctype html><meta charset=utf-8><title>MyWindows</title><body style=\"font:18px system-ui;display:grid;place-items:center;height:90vh\">{}", if result.is_ok() { "Autorizado. Pode fechar esta aba e voltar ao MyWindows." } else { "Não autorizado. Volte ao MyWindows para tentar de novo." });
        let _ = call.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
        break result?;
    };
    let code = code.replace("%2F", "/").replace("%3D", "=").replace("%2B", "+");
    let reply = ureq::post(TOKEN).timeout(Duration::from_secs(20))
        .send_form(&[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &back), ("client_id", client), ("code_verifier", &verifier)])
        .map_err(|_| "O Spotify não confirmou a autorização. Confira o Client ID.".to_string())?;
    let mut login = Login { client: client.into(), since: Utc::now().timestamp(), ..Default::default() };
    login.take(&reply.into_json().map_err(|e| e.to_string())?)?;
    login.save(dir)
}

fn panel(window: &WebviewWindow) -> Result<PathBuf, String> {
    if window.label() != widgets::PANEL { return Err("indisponível nesta janela".into()) }
    agent::folder(window.app_handle()).ok_or_else(|| "pasta do Sherex não encontrada".into())
}

/// Até quando a autorização vale, que são 6 meses; vazio sem conexão. O acesso em si nunca vai para a tela.
#[tauri::command]
pub async fn spotify_until(window: WebviewWindow) -> Result<Option<String>, String> {
    let login = Login::read(&panel(&window)?);
    Ok(login.and_then(|l| DateTime::from_timestamp(l.since, 0)?.with_timezone(&Local).checked_add_months(Months::new(6))).map(|d| d.format("%d/%m/%Y").to_string()))
}

#[tauri::command]
pub async fn spotify_connect(window: WebviewWindow, client: String) -> Result<(), String> {
    // Pela ilha, só renova a permissão do app que a pessoa já cadastrou.
    let (dir, client) = if window.label() == SHEET {
        let dir = agent::folder(window.app_handle()).ok_or("pasta do Sherex não encontrada")?;
        let client = Login::read(&dir).ok_or(AGAIN)?.client;
        (dir, client)
    } else { (panel(&window)?, client.trim().to_string()) };
    if client.len() != 32 || !client.chars().all(|c| c.is_ascii_hexdigit()) { return Err("O Client ID tem 32 letras e números. Copie do painel do Spotify.".into()) }
    let turn = TRY.fetch_add(1, Ordering::Relaxed) + 1;
    let app: AppHandle = window.app_handle().clone();
    thread::spawn(move || {
        let done = connect(&dir, &client, turn);
        if TRY.load(Ordering::Relaxed) != turn { return }
        *SEEN.lock().unwrap() = None;
        for label in [widgets::PANEL, SHEET] { let _ = app.emit_to(label, "spotify", done.as_ref().err()); }
    });
    Ok(())
}

#[tauri::command]
pub async fn spotify_forget(window: WebviewWindow) -> Result<(), String> {
    TRY.fetch_add(1, Ordering::Relaxed);
    fs::remove_file(file(&panel(&window)?)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_asked_name_comes_first() {
        let v = json!({ "artists": { "items": [{ "name": "Geese Howard", "uri": "spotify:artist:1" }, { "name": "Geese", "uri": "spotify:artist:2" }] },
            "tracks": { "items": [{ "name": "Taxes", "uri": "spotify:track:3", "artists": [{ "name": "Geese" }], "album": { "uri": "spotify:album:4" } }] } });
        assert_eq!(hits(&v, "artist", "geese")[0].context, "spotify:artist:2");
        assert_eq!(hits(&v, "track", "taxes"), [Hit { name: "Taxes".into(), label: "Taxes, de Geese".into(), context: "spotify:album:4".into(), first: Some("spotify:track:3".into()) }]);
        assert_eq!(encode("São & x"), "S%C3%A3o%20%26%20x");
    }

    #[test]
    fn pkce_matches_the_standard() {
        // Exemplo do anexo B da RFC 7636.
        assert_eq!(hash("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let (a, b) = (random().unwrap(), random().unwrap());
        assert!(a.len() == 64 && a != b);
    }

    #[test]
    fn only_this_attempt_comes_back() {
        assert_eq!(returned("GET /callback?code=AB-_1&state=x HTTP/1.1", "x"), Some(Ok("AB-_1".into())));
        assert_eq!(returned("GET /callback?code=AB&state=outro HTTP/1.1", "x"), None);
        assert_eq!(returned("GET /favicon.ico HTTP/1.1", "x"), None);
        assert!(returned("GET /callback?error=access_denied&state=x HTTP/1.1", "x").unwrap().is_err());
        assert!(returned("GET /callback?code=<b>&state=x HTTP/1.1", "x").unwrap().is_err());
    }

    #[test]
    fn login_is_stored_encrypted() {
        let dir = env::temp_dir().join(format!("mywindows-spotify-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Login { refresh: "segredo-de-teste".into(), ..Default::default() }.save(&dir).unwrap();
        let raw = fs::read(file(&dir)).unwrap();
        let back = Login::read(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"segredo") && back.refresh == "segredo-de-teste");
        assert!(Login::read(&dir).is_none());
    }

    #[test]
    fn tells_where_the_song_comes_from() {
        let lists = [List { name: "Foco".into(), uri: "spotify:playlist:1".into(), image: None }];
        let p = |kind: &str, uri: &str| json!({ "context": { "type": kind, "uri": uri }, "item": { "album": { "name": "Disco" } } });
        assert_eq!(origin(&p("playlist", "spotify:playlist:1"), &lists).as_deref(), Some("Foco"));
        assert_eq!(origin(&p("playlist", "spotify:playlist:2"), &lists), None);
        assert_eq!(origin(&p("album", "spotify:album:1"), &lists).as_deref(), Some("Disco"));
        assert_eq!(origin(&json!({ "context": null }), &lists), None);
        assert!(uri("spotify:track:4cOdK2wGLETKBW3PvgPWqT") && !uri("spotify:track:1&x=2") && !uri("https://a"));
    }

    #[test]
    fn old_permission_does_not_answer_for_the_heart() {
        let old: Login = serde_json::from_value(json!({ "client": "a", "since": 1, "refresh": "b", "access": "c", "until": 2 })).unwrap();
        assert!(!old.library() && Login { scope: SCOPES.into(), ..old }.library());
    }

    #[test]
    fn tells_the_wrong_account_apart() {
        assert!(refused("Active premium subscription required for the owner of the app.").contains("outra conta"));
        assert!(!refused("Player command failed: Restriction violated").contains("Premium"));
    }

    #[test]
    fn prefers_this_computer() {
        let v = json!({ "devices": [{ "id": "cel", "name": "Celular", "is_active": true }, { "id": "pc", "name": "Meu-PC", "is_active": false }] });
        assert_eq!((choose(&v, "MEU-PC", false), choose(&v, "OUTRO", false), choose(&v, "OUTRO", true)), (Some("pc".into()), None, Some("cel".into())));
    }
}
