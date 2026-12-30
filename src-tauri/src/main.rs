#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod apps;
mod ask;
mod bar;
mod brain;
mod graph;
mod vault;
mod browser;
mod behind;
mod call;
mod claude;
mod config;
mod create;
mod cursors;
mod dock;
mod game;
mod intro;
mod island;
mod lists;
mod live;
mod mods;
mod notch;
mod notes;
mod pet;
mod playlist;
mod spot;
mod spotify;
mod system;
mod trash;
mod tray;
mod voice;
mod wallpaper;
mod widgets;
mod youtube;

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
async fn get_wallpapers(app: AppHandle) -> Result<Vec<wallpaper::Screen>, String> {
    live::screens(&app).map_err(|e| e.to_string())
}

/// Recebe o índice do monitor, nunca um caminho: a tela não escolhe que arquivo ler.
#[tauri::command]
async fn read_wallpaper(app: AppHandle, index: usize) -> Result<tauri::ipc::Response, String> {
    let screens = live::screens(&app).map_err(|e| e.to_string())?;
    let path = &screens.get(index).ok_or("monitor inexistente")?.path;
    std::fs::read(path).map(tauri::ipc::Response::new).map_err(|e| e.to_string())
}

/// O que está atrás de uma janela de ajustes. Só elas podem pedir, e só da própria área.
#[tauri::command]
async fn read_behind(window: tauri::WebviewWindow, force: bool) -> Result<tauri::ipc::Response, String> {
    if !widgets::floats(window.label()) {
        return Err("indisponível nesta janela".into());
    }
    // Minimizada, não há nada atrás para mostrar.
    if window.is_minimized().unwrap_or(false) { return Ok(tauri::ipc::Response::new(Vec::new())) }
    let (p, s) = (window.outer_position(), window.outer_size());
    let (p, s) = (p.map_err(|e| e.to_string())?, s.map_err(|e| e.to_string())?);
    // A ilha não se move, então basta a cápsula e uma folga pequena.
    let (x, y, w, h, pad) = if window.label() == island::ISLAND {
        let (x, y, w, h) = island::area(&window).ok_or("a ilha ainda não tem forma")?;
        (x, y, w, h, 40)
    } else if dock::is(window.label()) {
        let (x, y, w, h) = dock::area(&window).ok_or("a barra ainda não tem forma")?;
        (x, y, w, h, 60)
    } else { (p.x, p.y, s.width as i32, s.height as i32, 160) };
    behind::capture((x, y, w, h), pad, window.label(), force)
        .map(tauri::ipc::Response::new)
        .ok_or_else(|| "captura falhou".into())
}

#[tauri::command]
fn fit(window: tauri::WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    if !widgets::floats(window.label()) {
        widgets::lift(&window, height);
    }
    window.set_size(tauri::LogicalSize::new(width, height)).map_err(|e| e.to_string())?;
    if window.label() == island::SHEET { island::sheet_fit(&window) }
    Ok(())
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
    // A conversa do agente continua viva enquanto ele está recolhido.
    if window.label() == island::AGENT {
        return island::hide(window.app_handle());
    }
    if window.label() == island::SHEET {
        return island::sheet_close(window.app_handle());
    }
    if widgets::floats(window.label()) && window.label() != island::ISLAND && window.label() != pet::PET && !dock::is(window.label()) {
        let _ = window.close();
    }
}

#[tauri::command]
fn full_window(window: tauri::WebviewWindow) -> Result<bool, String> {
    if ![widgets::PANEL, widgets::BRAIN].contains(&window.label()) { return Err("indisponível nesta janela".into()) }
    widgets::full(&window).map_err(|e| e.to_string())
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
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, pid] = args.as_slice() {
        if flag == "--guard" { return bar::guard(pid.parse().unwrap_or_default()) }
        if flag == "--sherex" { return agent::serve(pid.as_ref()) }
    }
    if let [_, flag, dir, words @ ..] = args.as_slice() {
        if flag == "--cerebro" { return brain::command(dir.as_ref(), words) }
        if ["--guardar", "--projeto"].contains(&flag.as_str()) { return agent::command(dir.as_ref(), flag == "--projeto", words) }
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let app = app.clone();
            thread::spawn(move || widgets::open_panel(&app));
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .register_uri_scheme_protocol("wall", |context, request| live::serve(context.app_handle(), request))
        .invoke_handler(|call| {
            // A página de um fundo é código de fora: não chama nada do app.
            if call.message.webview_ref().label().starts_with(live::WALL) { return false }
            let run: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
            get_config, update_config, get_usage, get_wallpapers, read_wallpaper, read_behind,
            fit, add_widget, open_panel, open_edit, close_window, full_window, get_autostart, set_autostart,
            ask::ask, ask::ask_stop, ask::ask_clear, ask::ask_open, ask::open_link,
            cursors::save_cursor, cursors::set_cursors, cursors::get_cursors,
            mods::get_mods, mods::get_catalog, mods::change_mods,
            island::agent_open, agent::agent_speech, island::agent_ready, island::island_shape, island::island_state, island::island_act, island::sheet_open, island::sheet_ready, system::find_city, system::media_cover, system::pick_output, system::join_wifi,
            apps::apps_list, apps::app_icon, apps::app_open, apps::power, notes::notes_list, dock::dock_items, dock::dock_shape, dock::dock_act, dock::dock_icon, dock::dock_windows, dock::dock_preview, trash::trash_count, trash::trash_icon, trash::trash_act, tray::tray_items, tray::tray_icon, tray::tray_click, spot::drag_spot, call::call_toggle, call::call_now, call::call_show, call::call_answer, call::call_say, intro::intro_ready, vault::brain_open, vault::brain_notes, vault::brain_graph, vault::brain_note, vault::brain_picture, vault::brain_edit, vault::brain_remove, vault::brain_restore, vault::brain_file, pet::pet_grab, pet::pet_home, pet::pet_ready, live::live_list, live::live_picture, live::live_download, live::live_photo, live::live_own, voice::voice_ready, voice::voice_start, voice::voice_stop, playlist::spotify_until, playlist::spotify_connect, playlist::spotify_forget, playlist::spotify_act
            ];
            run(call)
        })
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(App {
                config: Mutex::new(config::Config::load(&handle)),
                dirty: Mutex::new(false),
                usage: Mutex::new(claude::Usage::default()),
                lifted: Mutex::default(),
            });
            app.manage(ask::Talks::default());
            app.manage(voice::Voice::default());

            let panel = MenuItem::with_id(app, "panel", "Abrir painel", true, None::<&str>)?;
            let brain = MenuItem::with_id(app, "brain", "Abrir o cérebro", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Sair do MyWindows", true, None::<&str>)?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().ok_or("sem ícone")?.clone())
                .tooltip("MyWindows")
                .menu(&Menu::with_items(app, &[&panel, &brain, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "panel" => widgets::open_panel(app),
                    "brain" => widgets::open_brain(app),
                    "quit" => {
                        let state = app.state::<App>();
                        state.config.lock().unwrap().save(app);
                        bar::stop(app);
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
            intro::start(handle.clone());
            island::start(handle.clone());
            bar::start(handle.clone());
            dock::start(handle.clone());
            live::start(handle.clone());
            trash::start(handle.clone());
            game::start(handle.clone());
            claude::start(handle.clone());
            agent::start(handle.clone());
            brain::start(handle.clone());
            call::start(handle.clone());
            thread::spawn(move || watch(handle));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                ask::forget(window.app_handle(), window.label());
                widgets::forget_full(window.label());
            }
            if let WindowEvent::Focused(on) = event { widgets::full_focus(window, *on) }
            if matches!(event, WindowEvent::Focused(false)) && window.label() == island::SHEET {
                island::sheet_blur(window.app_handle());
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
        voice::rest(&app);
    }
}
