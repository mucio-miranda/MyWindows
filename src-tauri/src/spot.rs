//! Onde a ilha fica: em que monitor e em que ponto da largura dele. Arrastar muda os dois.
use crate::{config::Spot, island::{self, ISLAND}, App};
use std::{sync::atomic::{AtomicBool, Ordering}, thread, time::Duration};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use windows::Win32::{Foundation::POINT, UI::{Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON}, WindowsAndMessaging::GetCursorPos}};

pub type Monitor = (PhysicalPosition<i32>, PhysicalSize<u32>, f64);

static MOVING: AtomicBool = AtomicBool::new(false);
/// Perto do meio, a peça se encaixa nele.
const SNAP: f64 = 22.0;

/// Monitores, com o principal primeiro.
pub fn monitors(window: &WebviewWindow) -> Vec<Monitor> {
    let main = window.primary_monitor().ok().flatten().map(|m| *m.position());
    let mut list: Vec<Monitor> = window.available_monitors().unwrap_or_default().iter().map(|m| (*m.position(), *m.size(), m.scale_factor())).collect();
    list.sort_by_key(|m| Some(m.0) != main);
    list
}

pub fn of(app: &AppHandle) -> Spot { app.state::<App>().config.lock().unwrap().island.spot.clone() }

/// O monitor escolhido ou, se ele não estiver ligado, o principal.
pub fn choose(all: &[Monitor], spot: &Spot) -> Option<Monitor> {
    all.iter().find(|m| spot.screen == Some([m.0.x, m.0.y])).or(all.first()).copied()
}

/// Centro da peça na largura do monitor, sem deixar nenhuma ponta sair dele. `width` em pontos.
pub fn center((p, s, k): Monitor, at: f64, width: f64) -> i32 {
    let half = (width / 2.0 + 8.0) * k;
    let (low, high) = (half.min(s.width as f64 / 2.0), (s.width as f64 - half).max(s.width as f64 / 2.0));
    p.x + (at * s.width as f64).clamp(low, high).round() as i32
}

/// O mesmo na altura, sem passar do topo nem do fim da tela.
pub fn middle((p, s, k): Monitor, high: f64, height: f64) -> i32 {
    let half = ((height / 2.0 + 8.0) * k).min(s.height as f64 / 2.0);
    p.y + (high * s.height as f64).clamp(half, s.height as f64 - half).round() as i32
}

/// Segue o mouse enquanto o botão estiver pressionado e guarda o lugar no fim.
#[tauri::command]
pub fn drag_spot(window: WebviewWindow) -> Result<(), String> {
    if window.label() != ISLAND { return Err("indisponível nesta janela".into()) }
    if MOVING.swap(true, Ordering::Relaxed) { return Ok(()) }
    thread::spawn(move || {
        let app = window.app_handle();
        let (all, mut p) = (monitors(&window), POINT::default());
        let _ = unsafe { GetCursorPos(&mut p) };
        let size = window.outer_size().unwrap_or_default();
        let grab = window.outer_position().map_or(0, |o| o.x + size.width as i32 / 2 - p.x);
        let rise = window.outer_position().map_or(0, |o| o.y + size.height as i32 / 2 - p.y);
        while unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0 {
            let _ = unsafe { GetCursorPos(&mut p) };
            let side = app.state::<App>().config.lock().unwrap().island.design == "square";
            if let Some(m) = all.iter().find(|m| p.x >= m.0.x && p.x < m.0.x + m.1.width as i32 && p.y >= m.0.y && p.y < m.0.y + m.1.height as i32) {
                let mut spot = of(app);
                spot.screen = Some([m.0.x, m.0.y]);
                if side {
                    // Na lateral ela sobe e desce com o mouse e troca de lado ao passar do meio.
                    spot.right = p.x >= m.0.x + m.1.width as i32 / 2;
                    spot.high = ((p.y + rise - m.0.y) as f64 / m.1.height as f64).clamp(0.0, 1.0);
                } else {
                    let at = (p.x + grab - m.0.x) as f64 / m.1.width as f64;
                    spot.at = if (at - 0.5).abs() * (m.1.width as f64) < SNAP * m.2 { 0.5 } else { at.clamp(0.0, 1.0) };
                }
                app.state::<App>().config.lock().unwrap().island.spot = spot;
                island::settle(&window, *m);
            }
            thread::sleep(Duration::from_millis(8));
        }
        let next = app.state::<App>().config.lock().unwrap().clone();
        next.save(app);
        let _ = app.emit("config", next);
        MOVING.store(false, Ordering::Relaxed);
    });
    Ok(())
}

pub fn moving() -> bool { MOVING.load(Ordering::Relaxed) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_leaves_the_screen() {
        let m = (PhysicalPosition::new(-1920, 180), PhysicalSize::new(1920, 1080), 1.25);
        assert_eq!((center(m, 0.5, 400.0), center(m, 0.0, 400.0), center(m, 1.0, 400.0)), (-960, -1660, -260));
        // Mais larga que a tela, fica no meio.
        assert_eq!(center(m, 0.1, 3000.0), -960);
        assert_eq!((middle(m, 0.0, 400.0), middle(m, 0.5, 400.0)), (440, 720));
        let main = (PhysicalPosition::new(0, 0), PhysicalSize::new(2560, 1080), 1.0);
        assert_eq!(choose(&[main, m], &Spot { screen: Some([-1920, 180]), ..Default::default() }), Some(m));
        assert_eq!(choose(&[main], &Spot { screen: Some([-1920, 180]), ..Default::default() }), Some(main));
    }
}
