//! A ilha no topo da tela: uma cápsula de vidro com o mascote do Claude e alguns atalhos,
//! e a conversa que abre embaixo dela. Recolhe para só o mascote quando um app chega perto.
use crate::{game, dock, notch::{self, Fit}, pet::{self, PET}, spot, system, widgets, App};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{sync::{atomic::{AtomicBool, Ordering}, Mutex, OnceLock}, thread, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS}, Gdi::{CreateRectRgn, SetWindowRgn}},
        System::Threading::GetCurrentProcessId,
        UI::Input::KeyboardAndMouse::{GetAsyncKeyState, RegisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_RBUTTON, VK_RWIN, VK_SPACE},
        UI::Shell::{DefSubclassProc, SetWindowSubclass},
        UI::WindowsAndMessaging::{
            WM_NCACTIVATE, WM_NCPAINT,
            IsZoomed, CallNextHookEx, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
            EnumWindows, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowTextLengthW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE, GWL_STYLE, MSG,
            SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
            WS_SYSMENU, WS_THICKFRAME, SW_HIDE, SW_SHOWNOACTIVATE, WM_HOTKEY, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
        },
    },
};

pub const ISLAND: &str = "island";
pub const AGENT: &str = "agent";
/// Folha que abre embaixo da ilha: controles, calendário, previsão, sistema ou ajustes.
pub const SHEET: &str = "sheet";
const SHEETS: [&str; 10] = ["sound", "controls", "calendar", "weather", "system", "settings", "apps", "notes", "media", "wifi"];
const SIZE: (f64, f64) = (860.0, 66.0);
/// Quadrada, na lateral.
const SQUARE: (f64, f64) = (204.0, 520.0);
const AGENT_SIZE: (f64, f64) = (428.0, 508.0);
const SHEET_SIZE: (f64, f64) = (398.0, 300.0);
const APPS_WIDTH: f64 = 588.0;
/// Recolhida há mais tempo que isso, a folha libera a memória.
const SHEET_REST: Duration = Duration::from_secs(120);

/// Caixa em pontos, a partir do canto da janela da ilha.
#[derive(Clone, Copy, Default, Deserialize)]
pub struct Area { x: f64, y: f64, w: f64, h: f64 }

/// O que a tela da ilha está mostrando agora.
#[derive(Clone, Copy, Default, Deserialize)]
pub struct Shape {
    now: Area,
    /// Lugar da cápsula aberta: é ele que os apps não podem invadir.
    wide: Area,
    /// Folga em volta para a sombra.
    pad: f64,
    /// Centro do mascote.
    face: (f64, f64),
}

static SHAPE: Mutex<Option<Shape>> = Mutex::new(None);
/// A conversa ainda está carregando e deve começar ouvindo.
static TALK: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Value> = Mutex::new(Value::Null);
static SHEET_CLOSED: Mutex<Option<Instant>> = Mutex::new(None);

pub fn own(label: &str) -> bool {
    [ISLAND, AGENT, SHEET, PET].contains(&label)
}

/// Guarda um dado da ilha e avisa a tela só quando ele muda.
pub fn set(app: &AppHandle, key: &str, value: Value) {
    let mut state = STATE.lock().unwrap();
    if !state.is_object() { *state = json!({}) }
    if state[key] == value { return }
    state[key] = value.clone();
    drop(state);
    let change = json!({ key: value });
    let _ = app.emit_to(SHEET, "island", &change);
    let _ = app.emit_to(ISLAND, "island", change);
}

pub fn state(key: &str) -> Value { STATE.lock().unwrap()[key].clone() }

/// Encaixe no topo do app que está por cima, quando há um.
static FIT: Mutex<Option<Fit>> = Mutex::new(None);

fn square(app: &AppHandle) -> bool { app.state::<App>().config.lock().unwrap().island.design == "square" }

/// Canto e tamanho da janela para a ilha ficar no lugar escolhido.
fn place(app: &AppHandle, m: spot::Monitor, shape: Area) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let (spot, (p, s, k)) = (spot::of(app), m);
    let size = if square(app) { SQUARE } else { SIZE };
    let px = PhysicalSize::new((size.0 * k) as u32, (size.1 * k) as u32);
    let at = if square(app) {
        PhysicalPosition::new(if spot.right { p.x + s.width as i32 - px.width as i32 } else { p.x }, spot::middle(m, spot.high, shape.h) - px.height as i32 / 2)
    } else {
        PhysicalPosition::new(spot::center(m, spot.at, shape.w) - px.width as i32 / 2, p.y)
    };
    (at, px)
}

pub fn settle(window: &WebviewWindow, m: spot::Monitor) {
    let Some(shape) = *SHAPE.lock().unwrap() else { return };
    let app = window.app_handle();
    let (mut home, size) = place(app, m, shape.wide);
    set(app, "right", json!(spot::of(app).right));
    // Levada com o mouse, ela esquece o encaixe e procura outro perto do lugar novo.
    if spot::moving() { *FIT.lock().unwrap() = None }
    let fit = *FIT.lock().unwrap();
    if let Some(f) = fit.filter(|_| !spot::moving()) { home.x = f.center - size.width as i32 / 2 }
    if window.outer_size().ok() != Some(size) { let _ = window.set_size(size); }
    let Ok(now) = window.outer_position() else { return };
    if now == home { return }
    // Encaixar ou soltar é um deslize curto; mudar de monitor ou de lado, não.
    if !spot::moving() && now.y == home.y && fit != *SLID.lock().unwrap() {
        for i in 1..14 {
            let t = 1.0 - (1.0 - i as f64 / 14.0).powi(3);
            let _ = window.set_position(PhysicalPosition::new(now.x + ((home.x - now.x) as f64 * t) as i32, home.y));
            thread::sleep(Duration::from_millis(14));
        }
    }
    *SLID.lock().unwrap() = fit;
    let _ = window.set_position(home);
}
static SLID: Mutex<Option<Fit>> = Mutex::new(None);

/// Procura onde encaixar. `None` volta para o lugar escolhido.
fn adapt(app: &AppHandle, window: &WebviewWindow, m: spot::Monitor, screen: RECT, wide: Area, covered: bool) {
    let on = { let c = app.state::<App>(); let c = c.config.lock().unwrap(); c.island.mode == "fit" && c.island.design != "square" };
    let now = *FIT.lock().unwrap();
    let next = if on && covered { notch::find(screen, spot::center(m, spot::of(app).at, wide.w), wide.w, m.2, now) } else { None };
    if next == now { return }
    *FIT.lock().unwrap() = next;
    set(app, "room", json!(next.map_or(0.0, |f| f.room.floor())));
    settle(window, m);
}

/// Conta ao mascote o que a conversa está fazendo.
pub fn mood(app: &AppHandle, label: &str, mood: &str) {
    if label == AGENT {
        *MOOD.lock().unwrap() = if mood == "done" { "idle" } else { mood }.into();
        faces(app, "mood", json!(mood));
    }
}
static MOOD: Mutex<String> = Mutex::new(String::new());

pub fn face(label: &str) -> bool { [ISLAND, PET].contains(&label) }

/// Mostra um problema na conversa, que é onde a pessoa pode ler com calma.
pub fn complain(app: &AppHandle, text: &str) {
    let fresh = app.get_webview_window(AGENT).is_none();
    open(app);
    if fresh { thread::sleep(Duration::from_millis(1500)) }
    let _ = app.emit_to(AGENT, "voice", json!({ "error": text }));
}

pub fn feeling() -> String { Some(MOOD.lock().unwrap().clone()).filter(|m| !m.is_empty()).unwrap_or("idle".into()) }

/// O mascote é o mesmo na ilha e fora dela: os dois ouvem tudo.
pub fn faces(app: &AppHandle, event: &str, value: Value) {
    for label in [ISLAND, PET] { let _ = app.emit_to(label, event, value.clone()); }
}

fn on_screen(a: Area, origin: PhysicalPosition<i32>, k: f64, pad: f64) -> RECT {
    let at = |v: f64| (v * k).round() as i32;
    RECT { left: origin.x + at(a.x - pad), top: origin.y + at(a.y - pad), right: origin.x + at(a.x + a.w + pad), bottom: origin.y + at(a.y + a.h + pad) }
}

/// Área visível da ilha na tela: x, y, largura e altura.
pub fn area(window: &WebviewWindow) -> Option<(i32, i32, i32, i32)> {
    let shape = (*SHAPE.lock().unwrap())?;
    let r = on_screen(shape.now, window.outer_position().ok()?, window.scale_factor().ok()?, 0.0);
    Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
}

/// A janela é maior que a cápsula. O recorte devolve o resto aos apps que estão embaixo.
#[tauri::command]
pub fn island_shape(window: WebviewWindow, shape: Shape) -> Result<(), String> {
    if window.label() != ISLAND { return Err("indisponível nesta janela".into()) }
    let k = window.scale_factor().map_err(|e| e.to_string())?;
    let r = on_screen(shape.now, PhysicalPosition::new(0, 0), k, shape.pad);
    *SHAPE.lock().unwrap() = Some(shape);
    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    unsafe { SetWindowRgn(HWND(hwnd.0 as _), Some(CreateRectRgn(r.left.max(0), r.top.max(0), r.right, r.bottom)), true) };
    Ok(())
}

#[tauri::command]
pub fn island_state() -> Value {
    STATE.lock().unwrap().clone()
}

/// Um clique ou giro da roda em um item da ilha.
#[tauri::command]
pub async fn island_act(window: WebviewWindow, name: String, amount: i32) -> Result<(), String> {
    if ![ISLAND, SHEET].contains(&window.label()) { return Err("indisponível nesta janela".into()) }
    system::act(window.app_handle(), &name, amount)
}

/// Folha aberta agora, se houver.
pub fn sheet() -> Option<String> {
    STATE.lock().unwrap()["sheet"].as_str().map(String::from)
}

/// Abre a folha embaixo do botão clicado, em `x`; pedir a mesma de novo fecha.
#[tauri::command]
pub async fn sheet_open(window: WebviewWindow, view: String, x: f64) -> Result<(), String> {
    if !([ISLAND, SHEET].contains(&window.label()) || dock::is(window.label())) || !SHEETS.contains(&view.as_str()) { return Err("folha desconhecida".into()) }
    let app = window.app_handle();
    if window.label() == SHEET { return open_sheet(app, &view, None) }
    open_sheet(app, &view, Some((&window, x)))
}

/// De onde a folha saiu, quando o tamanho dela muda o lugar.
#[derive(Clone, Copy)]
enum Anchor {
    /// Sobe da barra: ponto do meio e a linha em que se apoia.
    Up(i32, i32),
    /// Ao lado da ilha quadrada: a borda dela, se está à direita da tela, e a altura do meio.
    Side(i32, bool, i32),
}
static ANCHOR: Mutex<Option<Anchor>> = Mutex::new(None);

/// Tamanho novo da folha: aberta pela barra, ela cresce para cima; pela lateral, para os dois lados.
pub fn sheet_fit(window: &WebviewWindow) {
    let (Some(anchor), Ok(size), Ok(now)) = (*ANCHOR.lock().unwrap(), window.outer_size(), window.outer_position()) else { return };
    let next = match anchor {
        Anchor::Up(x, floor) => PhysicalPosition::new(inside(window, x, size.width as i32), floor - size.height as i32),
        Anchor::Side(edge, right, y) => beside(window, edge, right, y, size),
    };
    if now != next { let _ = window.set_position(next); }
}

/// Canto esquerdo de uma janela centrada em `x`, sem sair do monitor onde `x` está.
fn inside(window: &WebviewWindow, x: i32, width: i32) -> i32 {
    let all = spot::monitors(window);
    let Some((p, s, _)) = all.iter().find(|m| x >= m.0.x && x < m.0.x + m.1.width as i32).or(all.first()).copied() else { return x - width / 2 };
    (x - width / 2).clamp(p.x, (p.x + s.width as i32 - width).max(p.x))
}

/// Lugar de uma janela ao lado da ilha quadrada, inteira dentro da tela.
fn beside(window: &WebviewWindow, edge: i32, right: bool, y: i32, size: PhysicalSize<u32>) -> PhysicalPosition<i32> {
    let (w, h) = (size.width as i32, size.height as i32);
    let all = spot::monitors(window);
    let top = all.iter().find(|m| edge >= m.0.x && edge < m.0.x + m.1.width as i32).map_or(y - h / 2, |(p, s, _)| (y - h / 2).clamp(p.y, (p.y + s.height as i32 - h).max(p.y)));
    PhysicalPosition::new(if right { edge - w } else { edge }, top)
}

/// A borda livre da ilha quadrada e a altura do meio dela.
fn flank(app: &AppHandle, island: &WebviewWindow) -> Option<(i32, bool, i32)> {
    let shape = (*SHAPE.lock().unwrap())?;
    let r = on_screen(shape.wide, island.outer_position().ok()?, island.scale_factor().ok()?, 0.0);
    let right = spot::of(app).right;
    Some((if right { r.left + 6 } else { r.right - 6 }, right, (r.top + r.bottom) / 2))
}

/// Sem `from`, a folha troca de assunto sem sair do lugar.
fn open_sheet(app: &AppHandle, view: &str, from: Option<(&WebviewWindow, f64)>) -> Result<(), String> {
    if sheet().as_deref() == Some(view) { sheet_close(app); return Ok(()) }
    if app.get_webview_window(SHEET).is_none() { widgets::hidden(app, SHEET, SHEET_SIZE) }
    let sheet = app.get_webview_window(SHEET).ok_or("a folha não abriu")?;
    if let Some((window, x)) = from {
        let below = dock::is(window.label());
        let edges = if below { dock::area(window) } else { area(window) };
        let (Some((_, y, _, h)), Ok(p), Ok(k)) = (edges, window.outer_position(), window.scale_factor()) else { return Err("a barra ainda não tem forma".into()) };
        let (x, gap) = (p.x + (x * k) as i32, (6.0 * k) as i32);
        if below {
            *ANCHOR.lock().unwrap() = Some(Anchor::Up(x, dock::top(window).unwrap_or(y) + gap));
            sheet_fit(&sheet);
        } else if let Some((edge, right, y)) = square(app).then(|| flank(app, window)).flatten() {
            *ANCHOR.lock().unwrap() = Some(Anchor::Side(edge, right, y));
            sheet_fit(&sheet);
        } else {
            *ANCHOR.lock().unwrap() = None;
            let width = (if view == "apps" { APPS_WIDTH } else { SHEET_SIZE.0 } * k) as i32;
            let _ = sheet.set_position(PhysicalPosition::new(inside(window, x, width), y + h - gap));
        }
    }
    set(app, "sheet", json!(view));
    Ok(())
}

/// A folha já desenhou o conteúdo e pode aparecer, sem piscar o anterior.
#[tauri::command]
pub fn sheet_ready(window: WebviewWindow) {
    if window.label() != SHEET || sheet().is_none() { return }
    if window.is_visible().unwrap_or(false) { return }
    if let Ok(hwnd) = window.hwnd() { show(HWND(hwnd.0 as _), true, false) }
    let _ = window.set_focus();
}

pub fn sheet_close(app: &AppHandle) {
    set(app, "sheet", Value::Null);
    *SHEET_CLOSED.lock().unwrap() = Some(Instant::now());
    if let Some(Ok(hwnd)) = app.get_webview_window(SHEET).map(|w| w.hwnd()) { show(HWND(hwnd.0 as _), false, false) }
}

/// Clicar fora fecha a folha. Na própria ilha quem decide é o botão clicado.
pub fn sheet_blur(app: &AppHandle) {
    if sheet().is_some() && STATE.lock().unwrap()["hover"] != json!(true) { sheet_close(app) }
}

/// Um clique em qualquer outro lugar fecha o que a ilha abriu, mesmo que a janela não tenha recebido o foco.
fn click_away(app: &AppHandle, p: POINT, armed: &mut bool) {
    let open: Vec<_> = [SHEET, AGENT].into_iter().filter_map(|l| app.get_webview_window(l)).filter(|w| w.is_visible().unwrap_or(false)).collect();
    if open.is_empty() { *armed = false; return }
    let clicked = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().fold(false, |any, k| unsafe { GetAsyncKeyState(k.0 as i32) } != 0 || any);
    // A primeira leitura ainda pode trazer o clique que abriu a janela.
    if !std::mem::replace(armed, true) || !clicked { return }
    for w in open {
        let (Ok(at), Ok(size), Ok(k)) = (w.outer_position(), w.outer_size(), w.scale_factor()) else { continue };
        let edge = (14.0 * k) as i32;
        let inside = p.x >= at.x + edge && p.x < at.x + size.width as i32 - edge && p.y >= at.y + edge && p.y < at.y + size.height as i32 - edge;
        if inside { continue }
        if w.label() == SHEET { sheet_close(app) } else { hide(app) }
    }
}

struct Search { place: RECT, screen: RECT, front: HWND, covered: bool, full: bool }

fn meet(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Peças do próprio Windows: área de trabalho, barra, menu iniciar e troca de janelas.
pub fn shell(hwnd: HWND) -> bool {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
    ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"]
        .contains(&String::from_utf16_lossy(&name[..n]).as_str())
}

/// Só conta janela de app de verdade: nem as nossas, nem a área de trabalho, a barra, camadas e avisos.
unsafe extern "system" fn each(hwnd: HWND, search: LPARAM) -> BOOL {
    let s = &mut *(search.0 as *mut Search);
    let next = BOOL(1);
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 { return next }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let layer = (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT).0 as isize;
    if pid == GetCurrentProcessId() || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & layer != 0 { return next }
    if shell(hwnd) { return next }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
    let mut r = RECT::default();
    if cloaked != 0 || DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, 16).is_err() { return next }
    s.covered |= meet(&r, &s.place);
    let whole = r.left <= s.screen.left && r.top <= s.screen.top && r.right >= s.screen.right && r.bottom >= s.screen.bottom;
    // Maximizada ainda tem barra de título; vídeo, jogo e apresentação em tela cheia, não.
    s.full |= hwnd == s.front && whole && !IsZoomed(hwnd).as_bool() && GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0;
    next
}

/// Ctrl+Shift+Espaço: abre a conversa já ouvindo, de qualquer programa.
fn hotkey(app: AppHandle) {
    let _ = APP.set(app.clone());
    thread::spawn(move || unsafe {
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), None, 0).is_err() { eprintln!("a tecla Windows continua com o Windows") }
        if RegisterHotKey(None, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_SPACE.0 as u32).is_err() {
            eprintln!("outro programa já usa Ctrl+Shift+Espaço");
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_HOTKEY && enabled(&app) { talk(&app) }
        }
    });
}

static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_ALONE: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Só repara na tecla Windows apertada sozinha. Nenhuma outra tecla é lida ou guardada.
unsafe extern "system" fn keys(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(data.0 as *const KBDLLHOOKSTRUCT);
        let down = message.0 as u32 == WM_KEYDOWN || message.0 as u32 == WM_SYSKEYDOWN;
        if !k.flags.contains(LLKHF_INJECTED) {
            if k.vkCode == VK_LWIN.0 as u32 || k.vkCode == VK_RWIN.0 as u32 {
                if down {
                    if !WIN_DOWN.swap(true, Ordering::Relaxed) { WIN_ALONE.store(true, Ordering::Relaxed) }
                } else {
                    WIN_DOWN.store(false, Ordering::Relaxed);
                    if let Some(app) = APP.get().filter(|a| WIN_ALONE.load(Ordering::Relaxed) && takes_win(a)) {
                        // Uma tecla sem função no meio faz o Windows não abrir o Iniciar dele.
                        system::press(&[0xE8]);
                        let app = app.clone();
                        thread::spawn(move || { let _ = open_sheet(&app, "apps", app.get_webview_window(ISLAND).as_ref().map(|w| (w, SIZE.0 / 2.0))); });
                    }
                }
            } else if down { WIN_ALONE.store(false, Ordering::Relaxed) }
        }
    }
    CallNextHookEx(None, code, message, data)
}

/// Em tela cheia, ou com a ilha desligada, a tecla continua sendo do Windows.
fn takes_win(app: &AppHandle) -> bool {
    let on = app.state::<App>().config.try_lock().is_ok_and(|c| c.island.enabled && c.island.win_key);
    on && STATE.try_lock().is_ok_and(|s| s["full"] != json!(true))
}

fn enabled(app: &AppHandle) -> bool {
    app.state::<App>().config.lock().unwrap().island.enabled
}

fn talk(app: &AppHandle) {
    if app.get_webview_window(AGENT).is_none() { TALK.store(true, Ordering::Relaxed) }
    open(app);
    let _ = app.emit_to(AGENT, "talk", ());
}

/// Acompanha o cursor e as janelas dos apps enquanto a ilha estiver ligada.
pub fn start(app: AppHandle) {
    hotkey(app.clone());
    system::start(app.clone());
    thread::spawn(move || {
        let (mut turn, mut shown, mut look, mut armed) = (0u32, false, (0, 0), false);
        let (mut known, mut screens, mut side) = (None, Vec::new(), square(&app));
        loop {
            thread::sleep(Duration::from_millis(50));
            let over = pet::tick(&app);
            if game::asleep(ISLAND) { thread::sleep(Duration::from_millis(200)); continue }
            let window = if enabled(&app) { app.get_webview_window(ISLAND) } else { None };
            // Sem a primeira forma, a tela da ilha ainda está carregando.
            let (Some(window), Some(shape)) = (window, *SHAPE.lock().unwrap()) else { shown = false; known = None; continue };
            // Cada pergunta à janela acorda a thread principal, então o lugar dela fica guardado por um instante.
            if known.is_none() || spot::moving() || turn % 10 == 0 {
                known = window.outer_position().ok().zip(window.scale_factor().ok()).zip(window.hwnd().ok().map(|h| h.0 as isize));
            }
            if screens.is_empty() || turn % 40 == 0 { screens = spot::monitors(&window) }
            let Some(((origin, k), hwnd)) = known else { continue };
            let hwnd = HWND(hwnd as _);
            if turn % 4 == 0 {
                let Some(m) = spot::choose(&screens, &spot::of(&app)) else { screens.clear(); continue };
                let (p, s) = (m.0, m.1);
                let turned = std::mem::replace(&mut side, square(&app)) != side;
                if !spot::moving() && (turned || turn % 20 == 0) { settle(&window, m); }
                let home = place(&app, m, shape.wide).0;
                let screen = RECT { left: p.x, top: p.y, right: p.x + s.width as i32, bottom: p.y + s.height as i32 };
                let mut search = Search { place: on_screen(shape.wide, home, k, 0.0), screen, front: unsafe { GetForegroundWindow() }, covered: false, full: false };
                let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut search as *mut _ as isize)) };
                let rest = SHEET_CLOSED.lock().unwrap().is_some_and(|t| t.elapsed() > SHEET_REST);
                if rest && sheet().is_none() {
                    *SHEET_CLOSED.lock().unwrap() = None;
                    if let Some(w) = app.get_webview_window(SHEET) { let _ = w.destroy(); }
                }
                set(&app, "covered", json!(search.covered));
                set(&app, "full", json!(search.full));
                if !spot::moving() && !search.full && (turn % 12 == 0 || !search.covered) { adapt(&app, &window, m, screen, shape.wide, search.covered) }
                if shown == search.full { shown = !search.full; show(hwnd, shown, true); }
            }
            turn = turn.wrapping_add(1);
            let mut p = POINT::default();
            if unsafe { GetCursorPos(&mut p) }.is_err() { continue }
            if !shown { if pet::out() && !over { click_away(&app, p, &mut armed) } continue }
            let r = on_screen(shape.now, origin, k, 0.0);
            let hover = p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
            set(&app, "hover", json!(hover));
            // Na ilha quem decide é o botão clicado.
            if hover || over { armed = false } else { click_away(&app, p, &mut armed) }
            let next = gaze(p.x - origin.x - (shape.face.0 * k) as i32, p.y - origin.y - (shape.face.1 * k) as i32);
            if next != look {
                look = next;
                let _ = app.emit_to(ISLAND, "look", json!([next.0, next.1]));
            }
        }
    });
}

/// Para onde os olhos apontam, de -20 a 20 em cada eixo. Perto do mascote o olhar é mais sutil.
pub fn gaze(dx: i32, dy: i32) -> (i32, i32) {
    let far = (dx as f64).hypot(dy as f64).max(1.0);
    let reach = (far / 90.0).min(1.0) * 20.0;
    ((dx as f64 / far * reach).round() as i32, (dy as f64 / far * reach).round() as i32)
}

/// Janela de ferramenta, fora do Alt+Tab. Com `quiet`, clicar nela não tira o foco do app em uso.
/// Mostrar pelo Windows, e não pelo Tauri, preserva esse estilo.
pub fn show(hwnd: HWND, on: bool, quiet: bool) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let extra = if quiet { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE } else { WS_EX_TOOLWINDOW };
        let tool = (style | extra.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        if tool != style { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, tool); }
        // Sem moldura, a janela também pode ser mais estreita que o mínimo do Windows.
        let frame = (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 as isize;
        let plain = GetWindowLongPtrW(hwnd, GWL_STYLE);
        if quiet && plain & frame != 0 {
            SetWindowLongPtrW(hwnd, GWL_STYLE, plain & !frame | WS_POPUP.0 as isize);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let _ = ShowWindow(hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

/// Em janela recortada, o Windows pinta a barra de título antiga atrás do vidro ao ativá-la.
/// A ilha responde que já cuidou disso, e nada é pintado.
unsafe extern "system" fn bare(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match message {
        WM_NCACTIVATE => LRESULT(1),
        WM_NCPAINT => LRESULT(0),
        _ => DefSubclassProc(hwnd, message, w, l),
    }
}

pub fn strip(w: &WebviewWindow) {
    let own = w.clone();
    let _ = w.run_on_main_thread(move || if let Ok(h) = own.hwnd() { let _ = unsafe { SetWindowSubclass(HWND(h.0 as _), Some(bare), 1, 0) }; });
}

/// A conversa só ocupa memória depois do primeiro clique.
fn open(app: &AppHandle) {
    present(app);
    if let Some(w) = app.get_webview_window(AGENT) { let _ = w.set_focus(); }
}

/// Mostra a conversa sem tirar o foco de quem está com ele.
pub fn present(app: &AppHandle) {
    if sheet().is_some() { sheet_close(app) }
    if app.get_webview_window(AGENT).is_none() { widgets::hidden(app, AGENT, AGENT_SIZE) }
    let Some(window) = app.get_webview_window(AGENT) else { return };
    seat(app, &window);
    if let Ok(hwnd) = window.hwnd() { show(HWND(hwnd.0 as _), true, false) }
    faces(app, "open", json!(true));
}

/// Põe a conversa ao lado do mascote solto ou junto da ilha.
fn seat(app: &AppHandle, window: &WebviewWindow) {
    if let (Some(island), Ok(size)) = (app.get_webview_window(ISLAND), window.outer_size()) {
        if let Some(at) = pet::seat(size) { let _ = window.set_position(at); return }
        if let (Some((_, y, _, h)), Ok(p), Ok(s)) = (area(&island), island.outer_position(), island.outer_size()) {
            let k = island.scale_factor().unwrap_or(1.0);
            let at = square(app).then(|| flank(app, &island)).flatten().map(|(edge, right, y)| beside(&island, edge, right, y, size));
            let _ = window.set_position(at.unwrap_or_else(|| PhysicalPosition::new(inside(&island, p.x + s.width as i32 / 2, size.width as i32), y + h - (6.0 * k) as i32)));
        }
    }
}

/// O mascote mudou de lugar: a conversa aberta vai junto.
pub fn follow(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(AGENT).filter(|w| w.is_visible().unwrap_or(false)) { seat(app, &w) }
}

pub fn hide(app: &AppHandle) {
    if let Some(Ok(hwnd)) = app.get_webview_window(AGENT).map(|w| w.hwnd()) { show(HWND(hwnd.0 as _), false, false) }
    faces(app, "open", json!(false));
}

/// Clique no mascote abre ou recolhe a conversa.
#[tauri::command]
pub async fn agent_open(window: WebviewWindow) -> Result<(), String> {
    if !face(window.label()) { return Err("indisponível nesta janela".into()) }
    let app = window.app_handle();
    let visible = app.get_webview_window(AGENT).is_some_and(|w| w.is_visible().unwrap_or(false));
    if visible { hide(app) } else { open(app) }
    Ok(())
}

/// A tela da conversa avisa que carregou e recebe se deve começar ouvindo.
#[tauri::command]
pub fn agent_ready(window: WebviewWindow) -> bool {
    window.label() == AGENT && TALK.swap(false, Ordering::Relaxed)
}

/// Abre ou fecha as janelas da ilha conforme a configuração.
pub fn sync(app: &AppHandle) {
    let on = enabled(app);
    if on && app.get_webview_window(ISLAND).is_none() {
        *SHAPE.lock().unwrap() = None;
        widgets::hidden(app, ISLAND, SIZE);
        if let Some(w) = app.get_webview_window(ISLAND) { strip(&w) }
    }
    pet::sync(app, on);
    if !on {
        for w in [ISLAND, AGENT, SHEET].iter().filter_map(|l| app.get_webview_window(l)) { let _ = w.destroy(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eyes_follow_the_cursor() {
        assert_eq!((gaze(900, 0), gaze(-900, 0), gaze(0, 500)), ((20, 0), (-20, 0), (0, 20)));
        assert_eq!(gaze(0, 0), (0, 0));
        assert!(gaze(30, 0).0 < 10 && gaze(300, 300) == (14, 14));
    }

    #[test]
    fn window_beside_the_island_does_not_cover_it() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let place = on_screen(Area { x: 100.0, y: 8.0, w: 400.0, h: 40.0 }, PhysicalPosition::new(850, 0), 1.25, 0.0);
        assert_eq!((place.left, place.top, place.right, place.bottom), (975, 10, 1475, 60));
        assert!(meet(&r(0, 0, 2560, 1440), &place));
        assert!(!meet(&r(0, 60, 2560, 1440), &place) && !meet(&r(0, 0, 975, 1440), &place));
    }
}
