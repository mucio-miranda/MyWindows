//! Modo jogo: com um app em tela cheia na frente, param os fundos animados e o que a ilha e a barra cobertas conferem o tempo todo.
//! As páginas cobertas não são suspensas: paradas, já quase não gastam.

use crate::{dock, island, App};
use std::{collections::BTreeSet, mem::size_of, sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::Duration};
use tauri::{AppHandle, Manager, WebviewWindow};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsZoomed, GWL_STYLE, WS_CAPTION},
};

const STEP: Duration = Duration::from_millis(250);
/// Passos seguidos em tela cheia antes de dormir. Uma troca rápida de janela não conta.
const CALM: u32 = 12;

static ON: AtomicBool = AtomicBool::new(false);
static ASLEEP: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Há um app em tela cheia e o descanso começou.
pub fn on() -> bool { ON.load(Ordering::Relaxed) }

pub fn asleep(label: &str) -> bool { ASLEEP.lock().unwrap().contains(label) }

fn whole(r: &RECT, screen: &RECT) -> bool {
    r.left <= screen.left && r.top <= screen.top && r.right >= screen.right && r.bottom >= screen.bottom
}

/// O monitor tomado por um app em tela cheia. Janela maximizada tem barra de título e não conta.
pub fn taken() -> Option<RECT> {
    unsafe {
        let front: HWND = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(front, Some(&mut pid));
        if front.is_invalid() || pid == std::process::id() || island::shell(front) || IsZoomed(front).as_bool() { return None }
        if GetWindowLongPtrW(front, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 { return None }
        let (mut r, mut m) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        GetWindowRect(front, &mut r).ok()?;
        if !GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() { return None }
        whole(&r, &m.rcMonitor).then_some(m.rcMonitor)
    }
}

fn inside(w: &WebviewWindow, r: &RECT) -> bool {
    let (Ok(p), Ok(s)) = (w.outer_position(), w.outer_size()) else { return false };
    let (x, y) = (p.x + s.width as i32 / 2, p.y + s.height as i32 / 2);
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn enter(app: &AppHandle, screen: &RECT) {
    *ASLEEP.lock().unwrap() = app.webview_windows().into_iter().filter(|(l, w)| (l == island::ISLAND || dock::is(l)) && inside(w, screen)).map(|(l, _)| l).collect();
    ON.store(true, Ordering::Relaxed);
}

fn leave() {
    ASLEEP.lock().unwrap().clear();
    ON.store(false, Ordering::Relaxed);
}

pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let (mut calm, mut place) = (0, None);
        loop {
            thread::sleep(STEP);
            let allowed = app.state::<App>().config.lock().unwrap().rest;
            let now = if allowed { taken() } else { None };
            if on() && now != place { leave(); calm = 0 }
            calm = if now.is_some() && now == place { calm + 1 } else { 0 };
            place = now;
            if let Some(screen) = now.filter(|_| calm == CALM && !on()) { enter(&app, &screen) }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_screen_counts() {
        let screen = RECT { left: -1920, top: 180, right: 0, bottom: 1260 };
        assert!(whole(&screen, &screen));
        assert!(whole(&RECT { left: -1928, top: 172, right: 8, bottom: 1268 }, &screen));
        assert!(!whole(&RECT { bottom: 1212, ..screen }, &screen));
        assert!(!whole(&RECT { left: 0, top: 0, right: 2560, bottom: 1080 }, &screen));
    }
}
