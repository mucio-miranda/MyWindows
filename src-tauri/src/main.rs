#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ask;
mod behind;
mod claude;
mod config;
mod cursors;
mod wallpaper;
mod widgets;

use std::{collections::HashMap, sync::Mutex, thread, time::Duration};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, RunEvent, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;

pub struct App {
    pub config: Mutex<config::Config>,
    pub dirty: Mutex<bool>,
    pub usage: Mutex<claude::Usage>,
    /// Quanto cada widget subiu para caber na tela enquanto está aberto.
    pub lifted: Mutex<HashMap<String, i32>>,
}

#[tauri::command]
fn get_config(app: State<App>) -> config::Config {
    app.config.lock().unwrap().clone()
}

/// Aplica só os campos enviados, para uma janela não sobrescrever o que outra mudou.
#[tauri::command]
async fn update_config(handle: AppHandle, patch: serde_json::Value) -> Result<(), String> {
    let state = handle.state::<App>();
    let updated = {
        let mut current = state.config.lock().unwrap();
        *current = current.merged(patch)?;
        current.clone()
    };
    updated.save(&handle);
    widgets::sync(&handle);
    handle.emit("config", updated).map_err(|e| e.to_string())
}

/// Cria um widget e devolve o identificador dele.
#[tauri::command]
async fn add_widget(handle: AppHandle, kind: String, design: String) -> Result<String, String> {
    if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_lowercase()) {
        return Err("tipo inválido".into());
    }
    let id = handle.state::<App>().config.lock().unwrap().free_id(&kind);
    let widget = config::Widget::new(&kind, &design);
    update_config(handle, serde_json::json!({ "widgets": { &id: widget } })).await?;
    Ok(id)
}

#[tauri::command]
fn get_usage(app: State<App>) -> claude::Usage {
    app.usage.lock().unwrap().clone()
}

#[tauri::command]
async fn get_wallpapers() -> Result<Vec<wallpaper::Screen>, String> {
    wallpaper::screens().map_err(|e| e.to_string())
}

/// Recebe o índice do monitor, nunca um caminho: a tela não escolhe que arquivo ler.
#[tauri::command]
async fn read_wallpaper(index: usize) -> Result<tauri::ipc::Response, String> {
    let screens = wallpaper::screens().map_err(|e| e.to_string())?;
    let path = &screens.get(index).ok_or("monitor inexistente")?.path;
    std::fs::read(path).map(tauri::ipc::Response::new).map_err(|e| e.to_string())
}

/// O que está atrás de uma janela de ajustes. Só elas podem pedir, e só da própria área.
#[tauri::command]
async fn read_behind(window: tauri::WebviewWindow, force: bool) -> Result<tauri::ipc::Response, String> {
    if !widgets::floats(window.label()) {
        return Err("indisponível nesta janela".into());
    }
    let (p, s) = (window.outer_position(), window.outer_size());
    let (p, s) = (p.map_err(|e| e.to_string())?, s.map_err(|e| e.to_string())?);
    behind::capture(p.x, p.y, s.width as i32, s.height as i32, window.label(), force)
        .map(tauri::ipc::Response::new)
        .ok_or_else(|| "captura falhou".into())
}

#[tauri::command]
fn fit(window: tauri::WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    if !widgets::floats(window.label()) {
        widgets::lift(&window, height);
    }
    window.set_size(tauri::LogicalSize::new(width, height)).map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_panel(handle: AppHandle) {
    widgets::open_panel(&handle);
}

#[tauri::command]
async fn open_edit(window: tauri::WebviewWindow, id: String) {
    let app = window.app_handle();
    if app.state::<App>().config.lock().unwrap().widgets.contains_key(&id) {
        widgets::open_edit(app, &id);
    }
}

#[tauri::command]
fn close_window(window: tauri::WebviewWindow) {
    if widgets::floats(window.label()) {
        let _ = window.close();
    }
}

#[tauri::command]
fn get_autostart(handle: AppHandle) -> bool {
    handle.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(handle: AppHandle, enabled: bool) -> Result<(), String> {
    let auto = handle.autolaunch();
    if enabled { auto.enable() } else { auto.disable() }.map_err(|e| e.to_string())
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let app = app.clone();
            thread::spawn(move || widgets::open_panel(&app));
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_config, update_config, get_usage, get_wallpapers, read_wallpaper, read_behind,
            fit, add_widget, open_panel, open_edit, close_window, get_autostart, set_autostart,
            ask::ask, ask::ask_stop, ask::ask_clear, ask::ask_open, ask::open_link,
            cursors::save_cursor, cursors::set_cursors, cursors::get_cursors
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(App {
                config: Mutex::new(config::Config::load(&handle)),
                dirty: Mutex::new(false),
                usage: Mutex::new(claude::Usage::default()),
                lifted: Mutex::default(),
            });
            app.manage(ask::Talks::default());

            let panel = MenuItem::with_id(app, "panel", "Abrir painel", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Sair do MyWindows", true, None::<&str>)?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().ok_or("sem ícone")?.clone())
                .tooltip("MyWindows")
                .menu(&Menu::with_items(app, &[&panel, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "panel" => widgets::open_panel(app),
                    "quit" => {
                        let state = app.state::<App>();
                        state.config.lock().unwrap().save(app);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        widgets::open_panel(tray.app_handle());
                    }
                })
                .build(app)?;

            widgets::sync(&handle);
            claude::start(handle.clone());
            thread::spawn(move || watch(handle));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                ask::forget(window.app_handle(), window.label());
            }
            if let WindowEvent::Moved(pos) = event {
                let state = window.state::<App>();
                let lifted = state.lifted.lock().unwrap().get(window.label()).copied().unwrap_or(0);
                let mut config = state.config.lock().unwrap();
                if let Some(w) = config.widgets.get_mut(window.label()) {
                    (w.x, w.y) = (Some(pos.x), Some(pos.y + lifted));
                    *state.dirty.lock().unwrap() = true;
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("falha ao iniciar o MyWindows");

    app.run(|_, event| {
        // Fechar uma janela não encerra o app; só o "Sair" da bandeja encerra.
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
}

/// Salva posições, percebe troca de papel de parede e recria widgets se o Explorer reiniciar.
fn watch(app: AppHandle) {
    let mut last = wallpaper::signature();
    loop {
        thread::sleep(Duration::from_secs(5));
        let state = app.state::<App>();
        if std::mem::take(&mut *state.dirty.lock().unwrap()) {
            state.config.lock().unwrap().save(&app);
        }
        let now = wallpaper::signature();
        if now != last {
            last = now;
            let _ = app.emit("wallpaper", ());
        }
        widgets::sync(&app);
    }
}
