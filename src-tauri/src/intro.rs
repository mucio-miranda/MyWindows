//! Abertura: segura tudo invisível até cada janela carregar, com o Sherex no meio da tela, e então solta o conjunto de uma vez.
use crate::{dock, game, island, live, widgets};
use std::{collections::HashSet, sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

pub const INTRO: &str = "intro";
/// Curto demais, o mascote só piscaria na tela.
const LEAST: Duration = Duration::from_millis(1400);
/// Se algo travar, o resto aparece assim mesmo.
const MOST: Duration = Duration::from_secs(8);

static DONE: AtomicBool = AtomicBool::new(false);
static READY: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn done() -> bool { DONE.load(Ordering::Relaxed) }

pub fn ready(label: &str) { READY.lock().unwrap().get_or_insert_default().insert(label.into()); }

/// A janela carregou. Responde se a abertura já passou, para ela aparecer na hora.
#[tauri::command]
pub fn intro_ready(window: WebviewWindow) -> bool {
    ready(window.label());
    done()
}

fn waits(label: &str) -> bool { label == island::ISLAND || dock::is(label) || label.starts_with(live::WALL) || !(widgets::floats(label) || label == INTRO) }

pub fn start(app: AppHandle) {
    let show = !game::on();
    if show { widgets::intro(&app) }
    thread::spawn(move || {
        let start = Instant::now();
        loop {
            thread::sleep(Duration::from_millis(50));
            let all = app.webview_windows();
            let seen = READY.lock().unwrap().clone().unwrap_or_default();
            let loaded = all.keys().filter(|l| waits(l)).all(|l| seen.contains(l));
            if loaded && (!show || start.elapsed() > LEAST) || start.elapsed() > MOST { break }
        }
        DONE.store(true, Ordering::Relaxed);
        let _ = app.emit("begin", ());
        thread::sleep(Duration::from_millis(1200));
        if let Some(w) = app.get_webview_window(INTRO) { let _ = w.destroy(); }
    });
}
