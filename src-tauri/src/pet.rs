//! O Sherex fora da ilha: uma janela pequena só com ele, que existe enquanto ele estiver solto.
//! Arrastar o mascote tira ele de casa; soltar em cima da ilha devolve. A conversa fica ao lado dele.
use crate::{call, game, island::{self, AGENT, ISLAND}, spot::{self, Monitor}, widgets, App};
use serde_json::{json, Value};
use std::{sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::Duration};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use windows::Win32::{Foundation::{HWND, POINT, RECT}, UI::{Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON}, WindowsAndMessaging::{GetCursorPos, GetWindowRect, IsWindowVisible, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER}}};

pub const PET: &str = "pet";
/// Lado da janela, em pontos.
const SIDE: f64 = 92.0;
/// Quanto antes da borda da ilha soltar já conta como entregar em casa.
const DOOR: f64 = 36.0;

/// Onde ele está agora: o centro, em pixels, e o monitor. Vazio quando está em casa.
static AT: Mutex<Option<((i32, i32), Monitor)>> = Mutex::new(None);
static HELD: AtomicBool = AtomicBool::new(false);
/// A página dele já desenhou e a janela pode aparecer.
static READY: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static UNREAD: AtomicBool = AtomicBool::new(false);
static LOOK: Mutex<(i32, i32)> = Mutex::new((0, 0));
/// Lado em que a conversa está: verdadeiro é à direita dele.
static RIGHT: Mutex<Option<bool>> = Mutex::new(None);

pub fn out() -> bool { AT.lock().unwrap().is_some() }

/// O monitor onde o ponto está ou, se ele não existe mais, o principal.
fn screen(all: &[Monitor], (x, y): (i32, i32)) -> Option<Monitor> {
    all.iter().find(|(p, s, _)| x >= p.x && x < p.x + s.width as i32 && y >= p.y && y < p.y + s.height as i32).or(all.first()).copied()
}

/// O centro mais perto do pedido que deixa ele inteiro na tela.
fn keep((x, y): (i32, i32), (p, s, k): Monitor) -> (i32, i32) {
    let half = (SIDE / 2.0 * k) as i32;
    (x.clamp(p.x + half, p.x + s.width as i32 - half), y.clamp(p.y + half, p.y + s.height as i32 - half))
}

/// Canto da conversa ao lado dele. Ela só troca de lado quando não cabe mais onde está.
fn beside((x, y): (i32, i32), (p, s, k): Monitor, size: PhysicalSize<u32>, was: Option<bool>) -> (PhysicalPosition<i32>, bool) {
    let (w, h, gap) = (size.width as i32, size.height as i32, (SIDE * 0.4 * k) as i32);
    let (left, right) = (x - gap - w >= p.x, x + gap + w <= p.x + s.width as i32);
    let side = match was {
        Some(true) if right => true,
        Some(false) if left => false,
        _ => x < p.x + s.width as i32 / 2,
    };
    let at = if side { x + gap } else { x - gap - w };
    (PhysicalPosition::new(at.clamp(p.x, (p.x + s.width as i32 - w).max(p.x)), (y - h / 2).clamp(p.y, (p.y + s.height as i32 - h).max(p.y))), side)
}

/// Lugar da conversa quando ele está solto.
pub fn seat(size: PhysicalSize<u32>) -> Option<PhysicalPosition<i32>> {
    let (at, m) = (*AT.lock().unwrap())?;
    let mut side = RIGHT.lock().unwrap();
    let (place, right) = beside(at, m, size, *side);
    *side = Some(right);
    Some(place)
}

/// Move direto pelo Windows. Pelo Tauri, cada pergunta espera a thread principal e o arraste se atrasa.
fn slide(h: HWND, x: i32, y: i32) {
    let _ = unsafe { SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// A janela nasce com moldura e, por isso, mais larga que o pedido. O tamanho certo só vale depois que ela sai.
fn frame(pet: HWND, (x, y): (i32, i32), m: Monitor) {
    let half = (SIDE / 2.0 * m.2) as i32;
    let _ = unsafe { SetWindowPos(pet, None, x - half, y - half, half * 2, half * 2, SWP_NOZORDER | SWP_NOACTIVATE) };
}

fn handle(app: &AppHandle, label: &str) -> Option<HWND> {
    app.get_webview_window(label)?.hwnd().ok().map(|h| HWND(h.0 as _))
}

fn put(pet: HWND, all: &[Monitor], center: (i32, i32)) {
    let Some(m) = screen(all, center) else { return };
    let at = keep(center, m);
    *AT.lock().unwrap() = Some((at, m));
    frame(pet, at, m);
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    if app.get_webview_window(PET).is_none() {
        READY.store(false, Ordering::Relaxed);
        HIDDEN.store(false, Ordering::Relaxed);
        widgets::hidden(app, PET, (SIDE, SIDE));
        if let Some(w) = app.get_webview_window(PET) { island::strip(&w) }
    }
    app.get_webview_window(PET)
}

fn veil(pet: &WebviewWindow, on: bool) {
    if let Ok(h) = pet.hwnd() { island::show(HWND(h.0 as _), !on, true) }
}

fn save(app: &AppHandle, place: Option<[i32; 2]>) {
    let next = { let state = app.state::<App>(); let mut c = state.config.lock().unwrap(); c.island.out = place; c.clone() };
    next.save(app);
    let _ = app.emit("config", next);
}

/// A ilha só esvazia quando ele já está visível do lado de fora.
fn appear(app: &AppHandle, pet: &WebviewWindow) {
    veil(pet, false);
    let at = *AT.lock().unwrap();
    if let (Some(h), Some((at, m))) = (handle(app, PET), at) { frame(h, at, m) }
    island::set(app, "out", json!(true));
    island::follow(app);
}

/// Fecha a janela dele, o que também devolve a memória.
fn leave(app: &AppHandle) {
    *AT.lock().unwrap() = None;
    *RIGHT.lock().unwrap() = None;
    island::set(app, "out", json!(false));
    if let Some(w) = app.get_webview_window(PET) { let _ = w.destroy(); }
}

fn home(app: &AppHandle) {
    leave(app);
    save(app, None);
    island::follow(app);
}

/// O ponto está em cima da ilha, ou quase.
fn door(app: &AppHandle, p: POINT) -> bool {
    let Some(w) = app.get_webview_window(ISLAND) else { return false };
    let (Some((x, y, width, h)), Ok(k)) = (island::area(&w), w.scale_factor()) else { return false };
    let edge = (DOOR * k) as i32;
    p.x >= x - edge && p.x < x + width + edge && p.y >= y - edge && p.y < y + h + edge
}

/// Segue o mouse enquanto o botão estiver pressionado. `grip` vai do ponto em que foi pego até o centro dele.
/// No fim ele fica onde foi solto ou volta para casa.
#[tauri::command]
pub async fn pet_grab(window: WebviewWindow, unread: bool, grip: (f64, f64)) -> Result<(), String> {
    if ![ISLAND, PET].contains(&window.label()) { return Err("indisponível nesta janela".into()) }
    if HELD.swap(true, Ordering::Relaxed) { return Ok(()) }
    UNREAD.store(unread, Ordering::Relaxed);
    thread::spawn(move || {
        let app = window.app_handle();
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let k = window.scale_factor().unwrap_or(1.0);
        let grab = ((grip.0 * k) as i32, (grip.1 * k) as i32);
        let Some(pet) = self::window(app) else { HELD.store(false, Ordering::Relaxed); return };
        let all = spot::monitors(&pet);
        let (Some(body), chat) = (handle(app, PET), handle(app, AGENT)) else { HELD.store(false, Ordering::Relaxed); return };
        let mut seen = window.label() == PET;
        let (mut last, mut turn) = (None, 0u32);
        let carry = |p: POINT, chat_too: bool| {
            put(body, &all, (p.x + grab.0, p.y + grab.1));
            let mut r = RECT::default();
            let Some(chat) = chat.filter(|&h| chat_too && unsafe { IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() }) else { return };
            if let Some(at) = seat(PhysicalSize::new((r.right - r.left) as u32, (r.bottom - r.top) as u32)) { slide(chat, at.x, at.y) }
        };
        let _ = app.emit_to(PET, "held", true);
        while unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0 {
            let _ = unsafe { GetCursorPos(&mut p) };
            if last.replace((p.x, p.y)) != Some((p.x, p.y)) { carry(p, seen) }
            if !seen && READY.load(Ordering::Relaxed) { seen = true; appear(app, &pet) }
            if turn % 8 == 0 { island::set(app, "near", json!(door(app, p))) }
            turn += 1;
            thread::sleep(Duration::from_millis(8));
        }
        // O último passo pode ter ficado para trás do mouse.
        let _ = unsafe { GetCursorPos(&mut p) };
        carry(p, seen);
        let back = door(app, p);
        island::set(app, "near", json!(false));
        let _ = app.emit_to(PET, "held", false);
        HELD.store(false, Ordering::Relaxed);
        if back { home(app) } else {
            save(app, AT.lock().unwrap().map(|((x, y), _)| [x, y]));
            // Solto antes de a página carregar, ele aparece por aqui ou pelo aviso dela.
            if !seen && READY.load(Ordering::Relaxed) { appear(app, &pet) }
        }
    });
    Ok(())
}

/// Clique no lugar vazio da ilha.
#[tauri::command]
pub async fn pet_home(window: WebviewWindow) -> Result<(), String> {
    if window.label() != ISLAND { return Err("indisponível nesta janela".into()) }
    if !HELD.load(Ordering::Relaxed) { home(window.app_handle()) }
    Ok(())
}

/// A página dele desenhou: recebe o que o mascote da ilha já sabia e aparece.
#[tauri::command]
pub async fn pet_ready(window: WebviewWindow) -> Result<Value, String> {
    if window.label() != PET { return Err("indisponível nesta janela".into()) }
    let app = window.app_handle();
    READY.store(true, Ordering::Relaxed);
    let held = HELD.load(Ordering::Relaxed);
    if !held && out() { appear(app, &window) }
    let open = app.get_webview_window(AGENT).is_some_and(|w| w.is_visible().unwrap_or(false));
    Ok(json!({ "mood": island::feeling(), "call": call::state(), "open": open, "unread": UNREAD.swap(false, Ordering::Relaxed), "held": held }))
}

/// Olhos, tela cheia e mouse. Responde se o mouse está sobre ele.
pub fn tick(app: &AppHandle) -> bool {
    let Some(((x, y), (p, s, k))) = *AT.lock().unwrap() else { return false };
    if !READY.load(Ordering::Relaxed) { return false }
    let full = game::taken().is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom && p.x == r.left && s.width as i32 == r.right - r.left);
    if full != HIDDEN.swap(full, Ordering::Relaxed) {
        if let Some(w) = app.get_webview_window(PET) { veil(&w, full) }
    }
    let mut m = POINT::default();
    if full || unsafe { GetCursorPos(&mut m) }.is_err() { return false }
    let next = island::gaze(m.x - x, m.y - y);
    if std::mem::replace(&mut *LOOK.lock().unwrap(), next) != next { let _ = app.emit_to(PET, "look", json!([next.0, next.1])); }
    let half = (SIDE / 2.0 * k) as i32;
    (m.x - x).abs() < half && (m.y - y).abs() < half
}

/// Deixa ele solto ou em casa, conforme a configuração.
pub fn sync(app: &AppHandle, on: bool) {
    if HELD.load(Ordering::Relaxed) { return }
    let place = app.state::<App>().config.lock().unwrap().island.out.filter(|_| on);
    match place {
        Some([x, y]) if !out() => if let (Some(pet), Some(body)) = (window(app), handle(app, PET)) { put(body, &spot::monitors(&pet), (x, y)) },
        None if out() => leave(app),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Monitor = (PhysicalPosition::new(0, 0), PhysicalSize::new(2560, 1080), 1.0);
    const NOTEBOOK: Monitor = (PhysicalPosition::new(-1920, 180), PhysicalSize::new(1920, 1080), 1.25);

    #[test]
    fn stays_whole_on_a_screen_that_exists() {
        assert_eq!(keep((-500, 5000), NOTEBOOK), (-500, 1203));
        assert_eq!(screen(&[MAIN, NOTEBOOK], (-500, 600)), Some(NOTEBOOK));
        // O monitor do notebook foi desligado: ele vai para o principal.
        assert_eq!(screen(&[MAIN], (-500, 600)).map(|m| keep((-500, 600), m)), Some((46, 600)));
    }

    #[test]
    fn talk_stays_beside_and_inside() {
        let size = PhysicalSize::new(428, 508);
        assert_eq!(beside((300, 540), MAIN, size, None), (PhysicalPosition::new(336, 286), true));
        assert_eq!(beside((2500, 1060), MAIN, size, None), (PhysicalPosition::new(2036, 572), false));
        // Passar do meio não troca o lado; encostar na borda, sim.
        assert!(beside((1500, 540), MAIN, size, Some(true)).1);
        assert!(!beside((2400, 540), MAIN, size, Some(true)).1);
    }
}
