//! Fundos animados. Cada um é um projeto de outra pessoa, baixado da fonte dela para a pasta de dados do app,
//! nunca guardado neste repositório. A biblioteca entende os fundos web feitos para o Lively Wallpaper.
use crate::{game, config, intro, wallpaper::{self, Screen}, App};
use serde::Serialize;
use std::{collections::HashMap, fs, io::Read, os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command, sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::Duration};
use tauri::{http::{Request, Response}, AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::{
    core::{w, BOOL},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::{Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS}, Gdi::ScreenToClient},
        System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED},
        UI::{Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH}, WindowsAndMessaging::{
            EnumWindows, GetLayeredWindowAttributes, FindWindowExW, FindWindowW, GetParent, GetWindowLongPtrW, IsIconic, IsWindowVisible, SendMessageTimeoutW, SetLayeredWindowAttributes,
            SetParent, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, HWND_BOTTOM, LWA_ALPHA, SMTO_NORMAL, SWP_NOACTIVATE, SWP_SHOWWINDOW, WS_CHILD, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
        }},
    },
};

pub const WALL: &str = "_wall-";
/// Além dos modos do Windows: preenche pelo centro, com a folga de 6% que a chuva usa.
const LIVE: i32 = 6;

struct Scene {
    id: &'static str, name: &'static str, about: &'static str, author: &'static str, license: &'static str, source: &'static str,
    /// Versão exata: o autor pode mudar o projeto sem que o nosso mude junto.
    archive: &'static str,
}

const SCENES: [Scene; 1] = [Scene {
    id: "rain", name: "Janela com chuva", about: "Gotas escorrendo no vidro, com a cidade à noite do outro lado.",
    author: "Rainy Window, de rocksdanister, sobre Heartfelt, de Martijn Steinrucken.",
    license: "CC BY-NC-SA 3.0, só para uso pessoal", source: "https://github.com/rocksdanister/rain",
    archive: "https://codeload.github.com/rocksdanister/rain/zip/55d90619c2ba0cfc68c81f6b39f8d2dc64e8072b",
}];

struct Photo { id: &'static str, name: &'static str, author: &'static str, key: &'static str }

/// Fotos do Unsplash, de uso livre, baixadas só quando aparecem no painel.
const PHOTOS: [Photo; 5] = [
    Photo { id: "city", name: "Metrópole", author: "Himmel S", key: "1757705759617-ff88e68fe5af" },
    Photo { id: "tokyo", name: "Tóquio molhada", author: "Valentin Beauvais", key: "1601042879364-f3947d3f9c16" },
    Photo { id: "chongqing", name: "Neon em Chongqing", author: "Steven Li", key: "1786475319007-b7df335650fb" },
    Photo { id: "towers", name: "Torres", author: "Nat", key: "1672872476232-da16b45c9001" },
    Photo { id: "harbor", name: "Hong Kong", author: "Natalya Letunova", key: "1513622790541-eaa84d356909" },
];
/// Começo do nome da imagem que a pessoa escolheu do próprio computador.
const OWN: &str = "own-";

#[derive(Serialize)]
pub struct Card { id: &'static str, name: &'static str, about: &'static str, author: &'static str, license: &'static str, source: &'static str, ready: bool }

#[derive(Serialize)]
pub struct Shelf { scenes: Vec<Card>, photos: Vec<Frame>, own: Option<String> }

#[derive(Serialize)]
pub struct Frame { id: &'static str, name: &'static str, author: &'static str }

fn scene(id: &str) -> Option<&'static Scene> { SCENES.iter().find(|s| s.id == id) }

fn root(app: &AppHandle) -> Option<PathBuf> { Some(app.path().app_config_dir().ok()?.join("backgrounds")) }

fn ready(app: &AppHandle, s: &Scene) -> bool { root(app).is_some_and(|r| r.join(s.id).join("index.html").is_file()) }

fn images(app: &AppHandle) -> Option<PathBuf> { Some(root(app)?.join("images")) }

/// Nome do arquivo de uma imagem. O nome vem da configuração, então nada além do que o app cria é aceito.
fn file(id: &str) -> Option<String> {
    if PHOTOS.iter().any(|p| p.id == id) { return Some(format!("{id}.jpg")) }
    let (number, kind) = id.strip_prefix(OWN)?.split_once('.')?;
    (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) && KINDS.contains(&kind)).then(|| id.into())
}
const KINDS: [&str; 3] = ["jpg", "jpeg", "png"];

fn picture(app: &AppHandle, live: &config::Live) -> Option<PathBuf> {
    let dir = images(app)?;
    [live.image.as_str(), PHOTOS[0].id].iter().filter_map(|id| Some(dir.join(file(id)?))).find(|p| p.is_file())
}

fn chosen(app: &AppHandle) -> config::Live { app.state::<App>().config.lock().unwrap().live.clone() }

/// Os papéis de parede como aparecem agora, para o vidro refratar o que está mesmo na tela.
pub fn screens(app: &AppHandle) -> windows::core::Result<Vec<Screen>> {
    let mut all = wallpaper::screens()?;
    if let Some(p) = Some(chosen(app)).filter(|l| scene(&l.scene).is_some_and(|s| ready(app, s))).and_then(|l| picture(app, &l)) {
        for s in &mut all { s.path = p.to_string_lossy().into_owned(); s.position = LIVE; }
    }
    Ok(all)
}

#[tauri::command]
pub fn live_list(app: AppHandle) -> Shelf {
    Shelf {
        scenes: SCENES.iter().map(|s| Card { id: s.id, name: s.name, about: s.about, author: s.author, license: s.license, source: s.source, ready: ready(&app, s) }).collect(),
        photos: PHOTOS.iter().map(|p| Frame { id: p.id, name: p.name, author: p.author }).collect(),
        own: own(&app),
    }
}

fn own(app: &AppHandle) -> Option<String> {
    fs::read_dir(images(app)?).ok()?.flatten().filter_map(|f| f.file_name().into_string().ok()).filter(|n| n.starts_with(OWN) && file(n).is_some()).max()
}

pub fn keep(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::create_dir_all(path.parent().ok_or("sem pasta")?).map_err(|e| e.to_string())?;
    let part = path.with_extension("part");
    fs::write(&part, bytes).and_then(|_| fs::rename(&part, path)).map_err(|e| e.to_string())
}

fn photo(app: &AppHandle, id: &str, small: bool) -> Result<PathBuf, String> {
    let dir = images(app).ok_or("sem pasta de dados")?;
    let name = file(id).ok_or("imagem desconhecida")?;
    let known = PHOTOS.iter().find(|p| p.id == id);
    let path = dir.join(if small && known.is_some() { format!("small-{name}") } else { name });
    if let (Some(p), false) = (known, path.is_file()) {
        keep(&path, &get(&format!("https://images.unsplash.com/photo-{}?w={}&q=85&fm=jpg", p.key, if small { 480 } else { 2880 }))?)?;
    }
    Ok(path)
}

/// Miniatura de uma imagem, para o painel.
#[tauri::command]
pub async fn live_picture(app: AppHandle, id: String) -> Result<tauri::ipc::Response, String> {
    fs::read(photo(&app, &id, true)?).map(tauri::ipc::Response::new).map_err(|e| e.to_string())
}

/// Deixa pronta uma imagem da coleção, baixando se for preciso.
#[tauri::command]
pub async fn live_photo(app: AppHandle, id: String) -> Result<(), String> { photo(&app, &id, false).map(|_| ()) }

/// Abre a janela do Windows para escolher uma imagem do computador e guarda uma cópia. Nada se a pessoa desistir.
#[tauri::command]
pub async fn live_own(window: WebviewWindow) -> Result<Option<String>, String> {
    if window.label() != crate::widgets::PANEL { return Err("indisponível nesta janela".into()) }
    let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let Some(from) = thread::spawn(move || unsafe { ask(HWND(owner as _)) }).join().map_err(|_| "a janela de escolha falhou")? else { return Ok(None) };
    let kind = from.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !KINDS.contains(&kind.as_str()) { return Err("Escolha uma imagem JPG ou PNG.".into()) }
    let bytes = fs::read(&from).map_err(|e| e.to_string())?;
    if bytes.len() > 60 << 20 { return Err("Essa imagem passa de 60 MB. Escolha uma menor.".into()) }
    let app = window.app_handle();
    let (dir, before) = (images(app).ok_or("sem pasta de dados")?, own(app));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let name = format!("{OWN}{now}.{kind}");
    keep(&dir.join(&name), &bytes)?;
    // Só a cópia anterior sai; o arquivo da pessoa nunca é tocado.
    if let Some(old) = before { let _ = fs::remove_file(dir.join(old)); }
    Ok(Some(name))
}

unsafe fn ask(owner: HWND) -> Option<PathBuf> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
    dialog.SetTitle(w!("Imagem para o fundo")).ok()?;
    dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Imagens"), pszSpec: w!("*.jpg;*.jpeg;*.png") }]).ok()?;
    dialog.Show(Some(owner)).ok()?;
    let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let path = name.to_string().ok();
    CoTaskMemFree(Some(name.0 as _));
    path.map(PathBuf::from)
}

pub fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(90)).user_agent("MyWindows").build();
    let answer = agent.get(url).call().map_err(|e| format!("Não deu para baixar: {e}"))?;
    answer.into_reader().take(60 << 20).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Baixa o projeto e a foto, monta numa pasta à parte e só então a coloca no lugar.
#[tauri::command]
pub async fn live_download(app: AppHandle, id: String) -> Result<(), String> {
    static BUSY: Mutex<()> = Mutex::new(());
    let _one = BUSY.try_lock().map_err(|_| "Já está baixando.")?;
    let s = scene(&id).ok_or("fundo desconhecido")?;
    if ready(&app, s) { return Ok(()) }
    let root = root(&app).ok_or("sem pasta de dados")?;
    let (part, last) = (root.join(format!("{id}.part")), root.join(&id));
    let text = |e: std::io::Error| e.to_string();
    for old in [&part, &last] { if old.exists() { fs::remove_dir_all(old).map_err(text)? } }
    fs::create_dir_all(&part).map_err(text)?;
    let (code, first) = thread::scope(|t| { let first = t.spawn(|| photo(&app, PHOTOS[0].id, false)); (get(s.archive), first.join().unwrap_or_else(|_| Err("a foto não baixou".into()))) });
    first?;
    let zip = root.join(format!("{id}.zip"));
    fs::write(&zip, code?).map_err(text)?;
    // O próprio Windows traz este extrator, que recusa caminhos para fora da pasta.
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\tar.exe");
    let done = Command::new(tar).arg("-xf").arg(&zip).args(["--strip-components", "1", "-C"]).arg(&part).creation_flags(0x0800_0000).status().map_err(text)?;
    let _ = fs::remove_file(&zip);
    if !done.success() { return Err("O arquivo baixado veio com problema.".into()) }
    fs::rename(&part, &last).map_err(text)
}

/// Entrega só arquivos da pasta dos fundos, e proíbe a página de falar com a internet.
pub fn serve(app: &AppHandle, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let file = || {
        let root = root(app)?.canonicalize().ok()?;
        let path = root.join(request.uri().path().trim_start_matches('/')).canonicalize().ok()?;
        if !path.starts_with(&root) { return None }
        // A cena sempre abre com a imagem de fábrica do projeto. No lugar dela vai a foto escolhida, senão a outra pisca na tela.
        let path = if ["rain/media/image.webp", "rain/assets/temp_background.webp"].iter().any(|p| path.ends_with(p)) { picture(app, &chosen(app)).unwrap_or(path) } else { path };
        let kind = match path.extension()?.to_str()?.to_lowercase().as_str() {
            "html" => "text/html", "js" | "mjs" => "text/javascript", "css" => "text/css", "json" => "application/json", "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png", "webp" => "image/webp", "svg" => "image/svg+xml", "webm" => "video/webm", "mp4" => "video/mp4", "wasm" => "application/wasm", _ => "text/plain",
        };
        Some((kind, fs::read(path).ok()?))
    };
    let (status, kind, body) = file().map_or((404, "text/plain", vec![]), |(k, b)| (200, k, b));
    Response::builder().status(status).header("Content-Type", kind)
        .header("Content-Security-Policy", "default-src 'self' 'unsafe-inline' blob: data:; connect-src 'self' blob: data:")
        .body(body).unwrap()
}

/// Tudo o que a página desenha sai em até 30 quadros por segundo, num passo só. Descansar segura os quadros da página, seja qual for o fundo, sem perder o ponto em que ela parou.
const START: &str = r#"(() => {
  const next = window.requestAnimationFrame.bind(window), held = [], last = {}; let rest = false, due = false, then = 0
  const draw = now => { due = false; if (rest) return; then = performance.now(); for (const f of held.splice(0)) f(now) }
  const plan = () => { if (due || rest || !held.length) return; due = true; setTimeout(() => next(draw), Math.max(0, 30 - performance.now() + then)) }
  window.requestAnimationFrame = f => { held.push(f); plan(); return held.length }
  window.__rest = on => { rest = on; plan() }
  window.__set = all => { const go = () => { if (typeof livelyPropertyListener !== 'function' || !window.__ready) return setTimeout(go, 100); for (const [k, v] of all) if (last[k] !== v) livelyPropertyListener(k, last[k] = v) }; go() }
  document.addEventListener('sceneLoaded', () => { window.__ready = true; setTimeout(() => next(() => next(() => { document.title = 'pronto' })), 900) })
  // A foto parada cobre a cena até ela estar no lugar, e então se dissolve.
  let photo
  window.__still = src => document.addEventListener('DOMContentLoaded', () => { photo = document.createElement('div'); photo.style.cssText = 'position:fixed;inset:0;z-index:2147483647;transition:opacity .9s;background:center/cover url(' + JSON.stringify(src) + ')'; document.body.append(photo) })
  window.__reveal = () => { if (!photo) return; photo.style.opacity = 0; setTimeout(() => photo.remove(), 1000) }
})()"#;

fn media(app: &AppHandle, live: &config::Live) -> String {
    picture(app, live).and_then(|p| Some(format!("../images/{}", p.file_name()?.to_str()?))).unwrap_or_else(|| "media/image.webp".into())
}

fn settings(app: &AppHandle, live: &config::Live) -> String {
    let image = media(app, live);
    let all = serde_json::json!([["debug", false], ["fpsLock", false], ["mediaSelect", image], ["rainIntensity", live.amount], ["rainSpeed", 25], ["brightness", 85], ["blurIntensity", 35], ["lightningChk", live.lightning]]);
    format!("window.__set({all})")
}

unsafe fn under_icons(hwnd: HWND, r: &RECT) -> bool {
    let Ok(desktop) = FindWindowW(w!("Progman"), None) else { return false };
    // Pede ao Windows que separe os ícones do papel de parede.
    SendMessageTimeoutW(desktop, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
    let icons = FindWindowExW(Some(desktop), None, w!("SHELLDLL_DefView"), None).ok();
    // Nas versões antigas os ícones moram em outra janela, e o lugar certo é a irmã logo depois dela.
    let home = if icons.is_some() { desktop } else {
        let (mut last, mut found) = (None, None);
        while let Ok(h) = FindWindowExW(None, last, w!("WorkerW"), None) {
            if FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok() { found = FindWindowExW(None, Some(h), w!("WorkerW"), None).ok(); }
            last = Some(h);
        }
        found.unwrap_or(desktop)
    };
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_POPUP.0 as isize) | WS_CHILD.0 as isize);
    if SetParent(hwnd, Some(home)).is_err() { return false }
    let mut p = POINT { x: r.left, y: r.top };
    let _ = ScreenToClient(home, &mut p);
    // Logo atrás dos ícones e à frente do papel de parede comum.
    let placed = SetWindowPos(hwnd, icons, p.x, p.y, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW).is_ok();
    // Só aparece já no lugar.
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
    placed
}

/// Do tamanho do monitor, atrás de tudo e transparente, para a cena se desenhar antes de entrar no lugar.
unsafe fn prepare(hwnd: HWND, r: &RECT) {
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT).0 as isize);
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
    let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

/// Ainda está se desenhando?
fn waiting(hwnd: HWND) -> bool {
    let mut alpha = 255u8;
    let _ = unsafe { GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), None) };
    alpha == 0
}

fn appear(w: &WebviewWindow, r: &RECT) {
    let Ok(hwnd) = w.hwnd().map(|h| HWND(h.0 as _)) else { return };
    if !waiting(hwnd) { return }
    if !unsafe { under_icons(hwnd, r) } { eprintln!("o fundo não coube atrás dos ícones") }
    intro::ready(w.label());
    MOVED.store(true, Ordering::Relaxed);
    thread::sleep(Duration::from_millis(150));
    let _ = w.eval("window.__reveal && window.__reveal()");
}

/// O papel de parede do Windows vira a foto da cena: é ele que aparece ao ligar e enquanto o app abre. Sem cena, volta o da pessoa.
fn still(app: &AppHandle, image: Option<PathBuf>) {
    static LAST: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last.as_ref() == Some(&image) { return }
    let Some(note) = root(app).map(|r| r.join("windows.json")) else { return };
    let kept = fs::read(&note).ok().and_then(|b| serde_json::from_slice::<wallpaper::Kept>(&b).ok());
    let ok = match (&image, kept) {
        (Some(p), kept) => match wallpaper::replace(p) {
            // Só o que era da pessoa é guardado, nunca uma foto nossa.
            Ok(Some(was)) if kept.is_none() => serde_json::to_vec(&was).is_ok_and(|b| keep(&note, &b).is_ok()) || { let _ = wallpaper::restore(&was); false },
            Ok(_) => true,
            Err(_) => false,
        },
        (None, Some(was)) => wallpaper::restore(&was).is_ok() && fs::remove_file(&note).is_ok(),
        _ => true,
    };
    if ok { *last = Some(image) } else { eprintln!("o papel de parede do Windows não mudou") }
}

static OPEN: Mutex<Option<(String, String)>> = Mutex::new(None);
static MOVED: AtomicBool = AtomicBool::new(false);

/// Deixa um fundo por monitor, igual à configuração. Refaz tudo se os monitores ou o Explorer mudarem.
pub fn sync(app: &AppHandle) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let live = chosen(app);
    let scene = scene(&live.scene).filter(|s| ready(app, s));
    still(app, scene.and_then(|_| picture(app, &live)));
    let screens = if scene.is_some() { wallpaper::screens().unwrap_or_default() } else { vec![] };
    let place = scene.map(|s| format!("{}{:?}", s.id, screens.iter().map(|s| (s.x, s.y, s.width, s.height)).collect::<Vec<_>>()));
    let set = scene.map(|_| settings(app, &live)).unwrap_or_default();
    let walls: Vec<_> = app.webview_windows().into_iter().filter(|(l, _)| l.starts_with(WALL)).collect();
    let alive = walls.iter().all(|(_, w)| w.hwnd().is_ok_and(|h| waiting(HWND(h.0 as _)) || unsafe { GetParent(HWND(h.0 as _)) }.is_ok()));
    let mut open = OPEN.lock().unwrap();
    if open.as_ref().map(|o| &o.0) == place.as_ref() && alive && walls.len() == screens.len() {
        if let Some(o) = open.as_mut().filter(|o| o.1 != set) {
            for (_, w) in &walls { let _ = w.eval(&set); }
            o.1 = set;
            let _ = app.emit("wallpaper", ());
        }
        return
    }
    for (_, w) in walls { let _ = w.destroy(); }
    let had = open.take().is_some();
    if let (Some(s), Some(place)) = (scene, place) {
        for (i, m) in screens.iter().enumerate() {
            let r = RECT { left: m.x, top: m.y, right: m.x + m.width, bottom: m.y + m.height };
            let Ok(url) = format!("wall://localhost/{}/index.html", s.id).parse() else { return };
            let made = WebviewWindowBuilder::new(app, format!("{WALL}{i}"), WebviewUrl::CustomProtocol(url)).title("MyWindows fundo")
                .decorations(false).shadow(false).resizable(false).skip_taskbar(true).focused(false).visible(false)
                .inner_size(320.0, 180.0).initialization_script(format!("{START};window.__still({});{set}", serde_json::json!(media(app, &live))))
                .on_document_title_changed(move |w, title| if title == "pronto" { thread::spawn(move || appear(&w, &r)); }).build();
            let Ok(w) = made else { eprintln!("o fundo não abriu"); continue };
            // Uma cena que não avisa que está pronta aparece mesmo assim.
            let late = w.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(10));
                appear(&late, &r);
            });
            if let Ok(h) = w.hwnd() { unsafe { prepare(HWND(h.0 as _), &r) } }
        }
        *open = Some((place, set));
        MOVED.store(true, Ordering::Relaxed);
    }
    if had || open.is_some() { let _ = app.emit("wallpaper", ()); }
}

struct Cover { place: RECT, full: bool }

unsafe extern "system" fn covers(hwnd: HWND, out: LPARAM) -> BOOL {
    let c = &mut *(out.0 as *mut Cover);
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW).0 as isize != 0 { return BOOL(1) }
    let (mut r, mut cloaked) = (RECT::default(), 0u32);
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 || DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, 16).is_err() { return BOOL(1) }
    // Um app maximizado pode deixar uns poucos pontos de folga.
    let near = 12;
    c.full = r.left <= c.place.left + near && r.top <= c.place.top + near && r.right >= c.place.right - near && r.bottom >= c.place.bottom - near;
    BOOL(!c.full as i32)
}

/// Fundo totalmente coberto não desenha: nada de gastar GPU com o que ninguém vê.
pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let mut resting: HashMap<String, bool> = HashMap::new();
        for turn in 0u64.. {
            thread::sleep(Duration::from_millis(500));
            // De tempos em tempos repete o aviso, para a página que ainda estava carregando.
            if MOVED.swap(false, Ordering::Relaxed) || turn % 8 == 0 { resting.clear() }
            for (label, w) in app.webview_windows().into_iter().filter(|(l, _)| l.starts_with(WALL)) {
                let (Ok(p), Ok(s)) = (w.outer_position(), w.outer_size()) else { continue };
                let mut c = Cover { place: RECT { left: p.x, top: p.y, right: p.x + s.width as i32, bottom: p.y + s.height as i32 }, full: false };
                let _ = unsafe { EnumWindows(Some(covers), LPARAM(&mut c as *mut _ as isize)) };
                // Com um jogo em um monitor, o fundo do outro continua à vista, mas parado.
                c.full |= game::on();
                if resting.insert(label, c.full) != Some(c.full) { let _ = w.eval(format!("window.__rest && window.__rest({})", c.full)); }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_file_names() {
        assert_eq!(file("tokyo").as_deref(), Some("tokyo.jpg"));
        assert_eq!(file("own-123.png").as_deref(), Some("own-123.png"));
        for bad in ["", "own-", "own-.png", "own-1.exe", "own-../a.png", "own-1.png/../../x.png", "..\\config.json"] { assert_eq!(file(bad), None, "{bad}"); }
    }
}
