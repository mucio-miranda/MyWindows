//! A barra do MyWindows: uma cápsula de vidro com os apps fixados e os abertos, no lugar da barra do Windows.
//! Esta parte sabe quais janelas existem e o que fazer com elas; o desenho fica em `src/dock`.
use crate::{game, apps, config, island, spot::{self, Monitor}, system, tray, widgets, App};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::{BTreeMap, HashMap}, mem::size_of, sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::Duration};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use windows::{
    core::{w, BOOL, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_CLOAKED,
                DWMWA_EXTENDED_FRAME_BOUNDS, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
            },
            Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR},
        },
        System::Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::{
            Accessibility::{SetWinEventHook, HWINEVENTHOOK},
            Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumWindows, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongPtrW,
                GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW, RegisterClassW,
                RegisterShellHookWindow, RegisterWindowMessageW, SetForegroundWindow, ShowWindowAsync, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, MSG, SC_CLOSE,
                SC_MINIMIZE, SW_RESTORE, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT, WM_SYSCOMMAND, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
};

pub const DOCK: &str = "dock";
/// Altura da janela, com espaço para a ampliação, o menu e as prévias.
const HEIGHT: f64 = 380.0;
const WIDTH: f64 = 1500.0;
/// O próprio MyWindows: abre o painel.
const SELF: &str = "mywindows";

#[derive(Clone, PartialEq, Serialize)]
struct Item { id: String, name: String, pinned: bool, windows: Vec<isize>, active: bool, calls: bool }

#[derive(Clone, Copy, Deserialize)]
pub struct Area { x: f64, y: f64, w: f64, h: f64 }

static ITEMS: Mutex<Vec<Item>> = Mutex::new(Vec::new());
/// Janelas pedindo atenção.
static CALLS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static DIRTY: AtomicBool = AtomicBool::new(true);

/// O que cada barra sabe de si. Há uma por monitor.
#[derive(Default)]
struct Place {
    /// A cápsula em repouso, em pontos dentro da janela.
    pill: Option<Area>,
    /// Tudo que está visível agora: cápsula ampliada, menu e prévias.
    shown: Option<Area>,
    thumbs: Vec<isize>,
    /// Janela por cima, tela cheia.
    over: (bool, bool),
    /// O último aviso enviado: os dois acima e o mouse na borda.
    told: Option<(bool, bool, bool)>,
}
static PLACES: Mutex<BTreeMap<String, Place>> = Mutex::new(BTreeMap::new());

fn place<T>(label: &str, f: impl FnOnce(&mut Place) -> T) -> T { f(PLACES.lock().unwrap().entry(label.into()).or_default()) }

/// A do monitor principal é `dock`; as outras, `dock-1`, `dock-2`...
fn label(n: usize) -> String { if n == 0 { DOCK.into() } else { format!("{DOCK}-{n}") } }
pub fn is(label: &str) -> bool { label.strip_prefix(DOCK).is_some_and(|n| n.is_empty() || n.starts_with('-')) }

fn settings(app: &AppHandle) -> config::Dock { app.state::<App>().config.lock().unwrap().dock.clone() }

pub fn title(hwnd: HWND) -> String {
    unsafe {
        let mut buffer = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buffer) as usize;
        String::from_utf16_lossy(&buffer[..n])
    }
}

fn frame(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32) }.ok().map(|_| r)
}

/// As mesmas regras da barra do Windows: janela principal, visível e com título.
fn belongs(hwnd: HWND) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 { return false }
        let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if style & WS_EX_APPWINDOW.0 == 0 && (owned || style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0) { return false }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        cloaked == 0
    }
}

unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
    if belongs(hwnd) { (*(out.0 as *mut Vec<isize>)).push(hwnd.0 as isize) }
    BOOL(1)
}

pub fn exe(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut buffer, mut n) = ([0u16; 1024], 1024u32);
        let done = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut n);
        let _ = CloseHandle(process);
        done.ok().map(|_| String::from_utf16_lossy(&buffer[..n as usize]))
    }
}

/// Janelas abertas de um programa, pelo nome dele sem `.exe`.
pub fn windows_of(stem: &str) -> Vec<isize> {
    let mut all: Vec<isize> = Vec::new();
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) };
    all.retain(|h| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(HWND(*h as _), Some(&mut pid)) };
        exe(pid).is_some_and(|p| p.to_lowercase().ends_with(&format!("\\{stem}.exe")))
    });
    all
}

/// Minimiza as janelas do programa; diz se havia alguma.
pub fn minimize(stem: &str) -> bool {
    let all = windows_of(stem);
    all.iter().for_each(|h| tell(HWND(*h as _), SC_MINIMIZE));
    !all.is_empty()
}

/// De que app é a janela: o identificador que ela declara ou, sem ele, o programa.
fn owner(hwnd: HWND) -> Option<(String, String)> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == unsafe { GetCurrentProcessId() } { return Some((SELF.into(), "MyWindows".into())) }
    let declared = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) }.ok()
        .and_then(|s| unsafe { s.GetValue(&apps::APP_ID) }.ok()).map(|v| v.to_string()).filter(|s| !s.is_empty());
    if let Some(e) = declared.as_ref().and_then(|id| apps::by_id(id)) { return Some((e.id, e.name)) }
    let path = exe(pid)?;
    // As pastas não dizem de quem são, e o atalho delas não aponta para um programa.
    if path.to_lowercase().ends_with(r"\windows\explorer.exe") {
        if let Some(e) = apps::by_id("Microsoft.Windows.Explorer") { return Some((e.id, e.name)) }
    }
    if let Some(e) = apps::by_path(&path) { return Some((e.id, e.name)) }
    let name = path.rsplit('\\').next().unwrap_or(&path).trim_end_matches(".exe").to_string();
    Some((path, name))
}

/// Junta fixados e abertos, na ordem em que aparecem na barra.
fn arrange(pins: &[(String, String)], open: Vec<(isize, String, String)>, front: isize, calls: &[isize], before: &[Item]) -> Vec<Item> {
    let mut items: Vec<Item> = pins.iter().map(|(id, name)| Item { id: id.clone(), name: name.clone(), pinned: true, windows: vec![], active: false, calls: false }).collect();
    // Quem já estava na barra mantém o lugar; app novo entra no fim.
    for old in before.iter().filter(|i| !i.pinned || !pins.iter().any(|p| p.0 == i.id)) {
        if open.iter().any(|o| o.1 == old.id) && !items.iter().any(|i| i.id == old.id) {
            items.push(Item { pinned: false, windows: vec![], active: false, calls: false, ..old.clone() });
        }
    }
    for (hwnd, id, name) in open {
        let at = items.iter().position(|i| i.id == id).unwrap_or_else(|| {
            items.push(Item { id, name, pinned: false, windows: vec![], active: false, calls: false });
            items.len() - 1
        });
        let item = &mut items[at];
        item.windows.push(hwnd);
        item.active |= hwnd == front;
        item.calls |= calls.contains(&hwnd);
    }
    for i in &mut items { i.windows.sort() }
    items
}

fn refresh(app: &AppHandle, owners: &mut HashMap<isize, (String, String)>) {
    let mut all: Vec<isize> = Vec::new();
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) };
    // Do próprio app só entram o painel, o cérebro e as janelas de ajustes.
    let own: Vec<isize> = app.webview_windows().iter().filter(|(l, _)| !l.starts_with("edit-") && *l != "panel" && *l != "brain").filter_map(|(_, w)| w.hwnd().ok().map(|h| h.0 as isize)).collect();
    all.retain(|h| !own.contains(h));
    owners.retain(|h, _| all.contains(h));
    let open: Vec<_> = all.into_iter().filter_map(|h| {
        if !owners.contains_key(&h) { owners.insert(h, owner(HWND(h as _))?); }
        owners.get(&h).map(|(id, name)| (h, id.clone(), name.clone()))
    }).collect();
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let calls = { let mut c = CALLS.lock().unwrap(); c.retain(|h| *h != front && open.iter().any(|o| o.0 == *h)); c.clone() };
    let pins: Vec<_> = settings(app).pins.unwrap_or_default().into_iter().map(|id| { let name = name(&id); (id, name) }).collect();
    let mut items = ITEMS.lock().unwrap();
    let next = arrange(&pins, open, front, &calls, &items);
    if *items == next { return }
    *items = next.clone();
    drop(items);
    let _ = app.emit("dock", next);
}

fn name(id: &str) -> String {
    if id == SELF { return "MyWindows".into() }
    apps::name(id).unwrap_or_else(|| id.rsplit('\\').next().unwrap_or(id).trim_end_matches(".exe").to_string())
}

/// Na primeira vez, a barra começa com os mesmos apps fixados na do Windows, na mesma ordem.
fn first_pins(app: &AppHandle) {
    if settings(app).pins.is_some() { return }
    let mut pins: Vec<String> = apps::taskbar_pins().into_iter().map(|e| if e.name == "MyWindows" { SELF.into() } else { e.id }).collect();
    pins.dedup();
    let next = { let state = app.state::<App>(); let mut c = state.config.lock().unwrap(); c.dock.pins = Some(pins); c.clone() };
    next.save(app);
    let _ = app.emit("config", next);
}

unsafe extern "system" fn changed(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == 0 && child == 0 && !hwnd.is_invalid() { DIRTY.store(true, Ordering::Relaxed) }
}

static SHELL_MESSAGE: Mutex<u32> = Mutex::new(0);

/// O Windows conta aqui quando uma janela pisca na barra.
unsafe extern "system" fn heard(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    const FLASH: usize = 0x8006;
    if message == *SHELL_MESSAGE.lock().unwrap() && w.0 == FLASH && l.0 != GetForegroundWindow().0 as isize {
        let mut calls = CALLS.lock().unwrap();
        if !calls.contains(&l.0) { calls.push(l.0) }
        DIRTY.store(true, Ordering::Relaxed);
    }
    DefWindowProcW(hwnd, message, w, l)
}

fn listen() {
    thread::spawn(|| unsafe {
        // Primeiro plano, minimizar, e janelas que surgem, somem ou mudam de área de trabalho.
        for (from, to) in [(0x3, 0x3), (0x16, 0x17), (0x8001, 0x8003), (0x8017, 0x8018)] {
            SetWinEventHook(from, to, None, Some(changed), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        let class = WNDCLASSW { lpfnWndProc: Some(heard), lpszClassName: w!("MyWindowsDock"), ..Default::default() };
        RegisterClassW(&class);
        if let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) {
            *SHELL_MESSAGE.lock().unwrap() = RegisterWindowMessageW(w!("SHELLHOOK"));
            let _ = RegisterShellHookWindow(hwnd);
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
    });
}

struct Over { place: RECT, screen: RECT, front: isize, covered: bool, full: bool }

unsafe extern "system" fn over(hwnd: HWND, out: LPARAM) -> BOOL {
    let s = &mut *(out.0 as *mut Over);
    if IsIconic(hwnd).as_bool() || !belongs(hwnd) { return BOOL(1) }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let Some(r) = frame(hwnd).filter(|_| pid != GetCurrentProcessId()) else { return BOOL(1) };
    s.covered |= r.left < s.place.right && s.place.left < r.right && r.top < s.place.bottom && s.place.top < r.bottom;
    let whole = r.left <= s.screen.left && r.top <= s.screen.top && r.right >= s.screen.right && r.bottom >= s.screen.bottom;
    s.full |= hwnd.0 as isize == s.front && whole && !IsZoomed(hwnd).as_bool() && GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0;
    BOOL(1)
}

fn close(app: &AppHandle, from: usize) {
    for (name, w) in app.webview_windows() {
        if is(&name) && (from == 0 || (0..from).all(|n| label(n) != name)) {
            let _ = w.destroy();
            PLACES.lock().unwrap().remove(&name);
        }
    }
}

/// Abre ou fecha a barra conforme a configuração. As dos outros monitores vêm em seguida, em `start`.
pub fn sync(app: &AppHandle) {
    match (settings(app).enabled, app.get_webview_window(DOCK)) {
        (true, None) => widgets::hidden(app, DOCK, (WIDTH, HEIGHT)),
        (false, _) => close(app, 0),
        _ => {}
    }
    DIRTY.store(true, Ordering::Relaxed);
}

pub fn start(app: AppHandle) {
    listen();
    thread::spawn(move || {
        let (mut owners, mut turn, mut ready, mut stands) = (HashMap::new(), 0u32, false, Vec::new());
        loop {
            thread::sleep(Duration::from_millis(50));
            if game::on() { thread::sleep(Duration::from_millis(150)) }
            let on = settings(&app).enabled;
            if !on { close(&app, 0) }
            let Some(main) = app.get_webview_window(DOCK).filter(|_| on) else { tray::sync(false); ready = false; stands.clear(); thread::sleep(Duration::from_millis(250)); continue };
            if !ready { tray::sync(true); apps::list(); first_pins(&app); ITEMS.lock().unwrap().clear(); owners.clear(); DIRTY.store(true, Ordering::Relaxed); ready = true; }
            if DIRTY.swap(false, Ordering::Relaxed) { refresh(&app, &mut owners) }
            turn = turn.wrapping_add(1);
            let screens = monitors(&main, turn);
            if screens.is_empty() { continue }
            // Monitor ligado ou desligado: uma barra a mais ou a menos.
            let changed = stands != screens;
            if changed {
                close(&app, screens.len());
                for n in 1..screens.len() { if app.get_webview_window(&label(n)).is_none() { widgets::hidden(&app, &label(n), (WIDTH, HEIGHT)) } }
                stands = screens.clone();
            }
            tray::tick(&app, turn % 100 == 0);
            let mut p = POINT::default();
            if unsafe { GetCursorPos(&mut p) }.is_err() { continue }
            for (n, m) in screens.into_iter().enumerate() {
                let name = label(n);
                if game::asleep(&name) { continue }
                let Some(window) = app.get_webview_window(&name) else { continue };
                if changed || turn % 10 == 0 { settle(&window, m) }
                watch(&window, &name, m, p, turn % 4 == 0);
            }
        }
    });
}

/// Conta à barra de um monitor se há janela por cima, tela cheia ou o mouse na borda.
fn watch(window: &WebviewWindow, name: &str, m: Monitor, p: POINT, look: bool) {
    let Some(pill) = place(name, |b| b.pill) else { return };
    let (origin, k) = (home(m).0, m.2);
    let px = |v: f64| (v * k).round() as i32;
    let r = RECT { left: origin.x + px(pill.x), top: origin.y + px(pill.y), right: origin.x + px(pill.x + pill.w), bottom: m.0.y + m.1.height as i32 };
    if look {
        let screen = RECT { left: m.0.x, top: m.0.y, right: m.0.x + m.1.width as i32, bottom: r.bottom };
        let mut o = Over { place: r, screen, front: unsafe { GetForegroundWindow() }.0 as isize, covered: false, full: false };
        let _ = unsafe { EnumWindows(Some(over), LPARAM(&mut o as *mut _ as isize)) };
        place(name, |b| b.over = (o.covered, o.full));
    }
    let near = p.x >= r.left && p.x < r.right && p.y >= r.bottom - 3 && p.y < r.bottom;
    let news = place(name, |b| { let next = (b.over.0, b.over.1, near); (b.told != Some(next)).then(|| { b.told = Some(next); next }) });
    if let Some((covered, full, near)) = news { let _ = window.emit_to(name, "dock-place", json!({ "covered": covered, "full": full, "near": near })); }
}

static SCREENS: Mutex<Vec<Monitor>> = Mutex::new(Vec::new());

/// Conferidos a cada dois segundos.
fn monitors(window: &WebviewWindow, turn: u32) -> Vec<Monitor> {
    let mut all = SCREENS.lock().unwrap();
    if all.is_empty() || turn % 40 == 0 { *all = spot::monitors(window) }
    all.clone()
}

/// Lugar e tamanho da janela da barra em um monitor: embaixo, no meio.
fn home(m: Monitor) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let (p, s, k) = m;
    let size = PhysicalSize::new(((WIDTH * k) as u32).min(s.width), ((HEIGHT * k) as u32).min(s.height));
    (PhysicalPosition::new(p.x + (s.width - size.width) as i32 / 2, p.y + (s.height - size.height) as i32), size)
}

fn settle(window: &WebviewWindow, monitor: Monitor) {
    let (p, s) = home(monitor);
    if window.outer_position().ok() != Some(p) { let _ = window.set_position(p); }
    if window.outer_size().ok() != Some(s) { let _ = window.set_size(s); }
}

pub fn mine(window: &WebviewWindow) -> Result<(), String> {
    if is(window.label()) { Ok(()) } else { Err("indisponível nesta janela".into()) }
}

#[tauri::command]
pub fn dock_items(window: WebviewWindow) -> Result<serde_json::Value, String> {
    mine(&window)?;
    place(window.label(), |b| b.told = None);
    Ok(json!(*ITEMS.lock().unwrap()))
}

/// Partes da janela que são da barra: a cápsula e, quando aberto, o que está acima dela.
/// O resto deixa o clique passar. `pill` é a cápsula em repouso.
#[tauri::command]
pub fn dock_shape(window: WebviewWindow, pill: Area, areas: Vec<Area>) -> Result<(), String> {
    mine(&window)?;
    let k = window.scale_factor().map_err(|e| e.to_string())?;
    let hwnd = HWND(window.hwnd().map_err(|e| e.to_string())?.0 as _);
    let at = |v: f64| (v * k).round() as i32;
    let shown = areas.iter().copied().reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Area { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
    });
    let first = place(window.label(), |b| { b.shown = shown; b.pill.replace(pill).is_none() });
    unsafe {
        let whole = CreateRectRgn(0, 0, 0, 0);
        for a in areas {
            let part = CreateRectRgn(at(a.x), at(a.y), at(a.x + a.w), at(a.y + a.h));
            CombineRgn(Some(whole), Some(whole), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        SetWindowRgn(hwnd, Some(whole), true);
    }
    if first { island::show(hwnd, true, true) }
    Ok(())
}

/// Área visível da barra na tela, para ler o que está atrás dela.
pub fn area(window: &WebviewWindow) -> Option<(i32, i32, i32, i32)> {
    let (a, k, p) = (place(window.label(), |b| b.shown)?, window.scale_factor().ok()?, window.outer_position().ok()?);
    let at = |v: f64| (v * k).round() as i32;
    Some((p.x + at(a.x), p.y + at(a.y), at(a.w), at(a.h)))
}

/// Linha de cima da cápsula em repouso, onde as folhas se apoiam.
pub fn top(window: &WebviewWindow) -> Option<i32> {
    Some(window.outer_position().ok()?.y + (place(window.label(), |b| b.pill)?.y * window.scale_factor().ok()?).round() as i32)
}

fn front(hwnd: HWND) {
    unsafe {
        // Uma tecla sem função conta como uso nosso, e só assim o Windows deixa trazer outra janela à frente.
        system::press(&[0xE8]);
        if IsIconic(hwnd).as_bool() { let _ = ShowWindowAsync(hwnd, SW_RESTORE); }
        let _ = SetForegroundWindow(hwnd);
    }
}

fn tell(hwnd: HWND, command: u32) {
    let _ = unsafe { PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) };
}

#[tauri::command]
pub async fn dock_act(window: WebviewWindow, id: String, action: String, target: Option<isize>) -> Result<(), String> {
    mine(&window)?;
    let app = window.app_handle();
    let item = ITEMS.lock().unwrap().iter().find(|i| i.id == id).cloned();
    // Só mexe em janelas que a própria barra listou.
    let one = target.filter(|t| item.as_ref().is_some_and(|i| i.windows.contains(t))).map(|h| HWND(h as _)).filter(|h| unsafe { IsWindow(Some(*h)) }.as_bool());
    let windows: Vec<HWND> = item.iter().flat_map(|i| i.windows.iter().map(|h| HWND(*h as _))).collect();
    let now = unsafe { GetForegroundWindow() };
    match action.as_str() {
        "show" => front(one.ok_or("essa janela já fechou")?),
        "close" => match one { Some(h) => tell(h, SC_CLOSE), None => windows.iter().for_each(|h| tell(*h, SC_CLOSE)) },
        "click" if !windows.is_empty() => match windows.iter().position(|h| *h == now) {
            Some(_) if windows.len() == 1 => tell(now, SC_MINIMIZE),
            // Com várias janelas, cada clique passa para a próxima.
            Some(n) => front(windows[(n + 1) % windows.len()]),
            None => front(windows.iter().copied().find(|h| !unsafe { IsIconic(*h) }.as_bool()).unwrap_or(windows[0])),
        },
        "click" | "new" if id == SELF => widgets::open_panel(app),
        // Durante a chamada a janela do Claude está transparente e fora da barra: o clique a mostra.
        "click" | "new" if id.to_lowercase().contains("claude_pzs8sxrjxfjjc") && crate::call::reveal() => {}
        "click" | "new" => {
            let pinned = settings(app).pins.is_some_and(|p| p.contains(&id));
            if item.is_none() && !pinned { return Err("esse app não está na barra".into()) }
            apps::launch(&id)?
        }
        "admin" if id != SELF => {
            let pinned = settings(app).pins.is_some_and(|p| p.contains(&id));
            if item.is_none() && !pinned { return Err("esse app não está na barra".into()) }
            apps::launch_admin(&id)?
        }
        _ => return Err("ação desconhecida".into()),
    }
    DIRTY.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub async fn dock_icon(window: WebviewWindow, id: String, size: i32) -> Result<tauri::ipc::Response, String> {
    mine(&window)?;
    apps::picture(&id, size.clamp(16, 256)).map(tauri::ipc::Response::new).ok_or_else(|| "sem ícone".into())
}

#[derive(Serialize)]
pub struct Shot { id: isize, title: String, w: i32, h: i32 }

/// Título e proporção das janelas de um app, para montar as prévias.
#[tauri::command]
pub async fn dock_windows(window: WebviewWindow, id: String) -> Result<Vec<Shot>, String> {
    mine(&window)?;
    let all = ITEMS.lock().unwrap().iter().find(|i| i.id == id).map(|i| i.windows.clone()).unwrap_or_default();
    Ok(all.into_iter().map(|h| {
        let r = frame(HWND(h as _)).unwrap_or_default();
        let (w, h2) = (r.right - r.left, r.bottom - r.top);
        Shot { id: h, title: title(HWND(h as _)), w: w.max(160), h: h2.max(90) }
    }).collect())
}

#[derive(Deserialize)]
pub struct Slot { id: isize, area: Area }

/// O próprio Windows desenha as janelas ao vivo nestes lugares. Lista vazia apaga todas.
#[tauri::command]
pub fn dock_preview(window: WebviewWindow, slots: Vec<Slot>) -> Result<(), String> {
    mine(&window)?;
    let (k, dest) = (window.scale_factor().map_err(|e| e.to_string())?, HWND(window.hwnd().map_err(|e| e.to_string())?.0 as _));
    let known: Vec<isize> = ITEMS.lock().unwrap().iter().flat_map(|i| i.windows.clone()).collect();
    let mut thumbs = place(window.label(), |b| std::mem::take(&mut b.thumbs));
    unsafe {
        for t in thumbs.drain(..) { let _ = DwmUnregisterThumbnail(t); }
        for s in slots.iter().filter(|s| known.contains(&s.id)) {
            let Ok(t) = DwmRegisterThumbnail(dest, HWND(s.id as _)) else { continue };
            // Cabe inteira no espaço, sem esticar.
            let (mut l, mut tp, mut w, mut h) = (s.area.x * k, s.area.y * k, s.area.w * k, s.area.h * k);
            if let Ok(size) = DwmQueryThumbnailSourceSize(t) {
                if size.cx > 0 && size.cy > 0 {
                    let f = (w / size.cx as f64).min(h / size.cy as f64);
                    let (nw, nh) = (size.cx as f64 * f, size.cy as f64 * f);
                    l += (w - nw) / 2.0; tp += (h - nh) / 2.0; w = nw; h = nh;
                }
            }
            let at = RECT { left: l.round() as i32, top: tp.round() as i32, right: (l + w).round() as i32, bottom: (tp + h).round() as i32 };
            let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY, rcDestination: at, opacity: 255, fVisible: BOOL(1), ..Default::default() };
            let _ = DwmUpdateThumbnailProperties(t, &p);
            thumbs.push(t);
        }
    }
    place(window.label(), |b| b.thumbs = thumbs);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(id: &str) -> (String, String) { (id.into(), id.to_uppercase()) }
    fn open(h: isize, id: &str) -> (isize, String, String) { (h, id.into(), id.to_uppercase()) }

    #[test]
    fn pinned_first_then_open_in_order_of_arrival() {
        let one = arrange(&[pin("a"), pin("b")], vec![open(9, "c"), open(5, "b"), open(3, "b")], 5, &[9], &[]);
        assert_eq!(one.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!((one[1].windows.clone(), one[1].active, one[2].calls, one[0].windows.len()), (vec![3, 5], true, true, 0));
        // Um app novo na frente de todos não empurra quem já estava na barra.
        let two = arrange(&[pin("a"), pin("b")], vec![open(12, "d"), open(9, "c")], 12, &[], &one);
        assert_eq!(two.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
        // Desafixar um app aberto o mantém entre os abertos; fechado, ele sai.
        let three = arrange(&[pin("a")], vec![open(5, "b")], 0, &[], &two);
        assert_eq!(three.iter().map(|i| (i.id.as_str(), i.pinned)).collect::<Vec<_>>(), [("a", true), ("b", false)]);
    }

    #[test]
    fn one_bar_for_each_monitor() {
        assert_eq!([label(0), label(1)], ["dock", "dock-1"]);
        assert!(is("dock") && is("dock-1") && !is("docker") && !is("island"));
    }

    #[test]
    fn sits_at_the_bottom_middle_of_any_monitor() {
        let (p, s) = home((PhysicalPosition::new(-1920, 180), PhysicalSize::new(1920, 1080), 1.25));
        assert_eq!((p.x, p.y, s.width, s.height), (-1898, 785, 1875, 475));
    }
}
