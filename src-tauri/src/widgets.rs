use crate::{dock, live, behind, intro, island, App};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::{
    core::w,
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{FindWindowW, SetWindowLongPtrW, GWLP_HWNDPARENT},
    },
};

pub const PANEL: &str = "panel";
const EDIT: &str = "edit-";
const EDIT_WIDTH: f64 = 388.0;

/// Janelas de ajuste: flutuam sobre os apps e somem das capturas de tela.
pub fn floats(label: &str) -> bool {
    label == PANEL || dock::is(label) || island::own(label) || label.starts_with(EDIT)
}

/// Deixa as janelas abertas iguais à configuração.
pub fn sync(app: &AppHandle) {
    // O vigia também passa por aqui; dois ao mesmo tempo criariam a mesma janela em dobro.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let widgets = app.state::<App>().config.lock().unwrap().widgets.clone();
    for (label, window) in app.webview_windows() {
        let id = label.strip_prefix(EDIT).unwrap_or(&label);
        if label != PANEL && label != intro::INTRO && !dock::is(&label) && !label.starts_with(live::WALL) && !island::own(&label) && !widgets.contains_key(id) {
            let _ = window.destroy();
        }
    }
    for (id, widget) in &widgets {
        if app.get_webview_window(id).is_none() {
            if let Err(e) = create(app, id, widget.x.zip(widget.y)) {
                eprintln!("não abriu o widget {id}: {e}");
            }
        }
    }
    island::sync(app);
    dock::sync(app);
    live::sync(app);
}

fn base<'a>(app: &'a AppHandle, id: &str, title: &str) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    WebviewWindowBuilder::new(app, id, WebviewUrl::App("index.html".into()))
        .title(title)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .visible(false)
}

/// Janelas da ilha e da conversa: nascem escondidas e ficam por cima dos apps, fora das capturas de tela.
pub fn hidden(app: &AppHandle, label: &str, size: (f64, f64)) {
    let result = base(app, label, "Claude").inner_size(size.0, size.1).skip_taskbar(true).always_on_top(true).focused(false).build();
    match result {
        Ok(w) => if !w.hwnd().is_ok_and(|h| behind::exclude(h.0 as _)) { eprintln!("{label} não saiu da captura de tela") },
        Err(e) => eprintln!("não abriu {label}: {e}"),
    }
}

/// O mascote da abertura, no meio da tela principal. Os cliques passam por ele.
pub fn intro(app: &AppHandle) {
    let made = base(app, intro::INTRO, "MyWindows").inner_size(320.0, 380.0).center().skip_taskbar(true).always_on_top(true).focused(false).build()
        .and_then(|w| { w.set_ignore_cursor_events(true)?; w.show() });
    if let Err(e) = made { eprintln!("a abertura não apareceu: {e}") }
}

fn create(app: &AppHandle, id: &str, saved: Option<(i32, i32)>) -> tauri::Result<()> {
    let window = base(app, id, &format!("MyWindows {id}"))
        .inner_size(378.0, 192.0)
        .skip_taskbar(true)
        .always_on_bottom(true)
        .focused(false)
        .build()?;
    let place = saved.filter(|&(x, y)| on_screen(&window, x, y)).or_else(|| free_spot(app, &window));
    if let Some((x, y)) = place {
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    pin_to_desktop(&window);
    window.show()
}

/// Um widget que cresce sobe o quanto faltar na tela e volta ao lugar quando encolhe.
pub fn lift(window: &WebviewWindow, height: f64) {
    let (Ok(p), Ok(Some(m))) = (window.outer_position(), window.current_monitor()) else { return };
    let area = m.work_area();
    let bottom = area.position.y + area.size.height as i32;
    let state = window.state::<App>();
    let mut all = state.lifted.lock().unwrap();
    let before = all.get(window.label()).copied().unwrap_or(0);
    let place = p.y + before;
    let tall = (height * m.scale_factor()) as i32;
    // Encolhido, fica onde a pessoa pôs, mesmo encostado na barra de tarefas.
    let after = if tall < (300.0 * m.scale_factor()) as i32 { 0 } else { (place + tall - bottom).clamp(0, (place - area.position.y).max(0)) };
    if after != before {
        all.insert(window.label().into(), after);
        drop(all);
        let _ = window.set_position(PhysicalPosition::new(p.x, place - after));
    }
}

fn on_screen(window: &WebviewWindow, x: i32, y: i32) -> bool {
    window.available_monitors().unwrap_or_default().iter().any(|m| {
        let (p, s) = (m.position(), m.size());
        x + 80 > p.x && x + 80 < p.x + s.width as i32 && y + 40 > p.y && y + 40 < p.y + s.height as i32
    })
}

type Rect = (PhysicalPosition<i32>, PhysicalSize<u32>);

fn overlaps((a, s): Rect, (b, t): Rect) -> bool {
    a.x < b.x + t.width as i32 && b.x < a.x + s.width as i32 && a.y < b.y + t.height as i32 && b.y < a.y + s.height as i32
}

/// Primeiro lugar livre do monitor principal: de cima para baixo, a partir da direita.
fn free_spot(app: &AppHandle, window: &WebviewWindow) -> Option<(i32, i32)> {
    let m = window.primary_monitor().ok()??;
    let (k, origin, screen, size) = (m.scale_factor(), *m.position(), *m.size(), window.outer_size().ok()?);
    let taken: Vec<Rect> = app
        .webview_windows()
        .iter()
        .filter(|(label, _)| !floats(label) && *label != window.label())
        .filter_map(|(_, w)| Some((w.outer_position().ok()?, w.outer_size().ok()?)))
        .collect();
    let (gap, step) = ((24.0 * k) as i32, (48.0 * k) as i32);
    let mut x = origin.x + screen.width as i32 - size.width as i32 - gap;
    let corner = (x, origin.y + gap);
    while x >= origin.x {
        let mut y = origin.y + gap;
        while y + size.height as i32 + 2 * gap <= origin.y + screen.height as i32 {
            if !taken.iter().any(|&t| overlaps((PhysicalPosition::new(x, y), size), t)) {
                return Some((x, y));
            }
            y += step;
        }
        x -= step;
    }
    Some(corner)
}

/// A área de trabalho vira dona da janela, então "mostrar área de trabalho" não esconde o widget.
fn pin_to_desktop(window: &WebviewWindow) {
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            if let Ok(desktop) = FindWindowW(w!("Progman"), None) {
                SetWindowLongPtrW(HWND(hwnd.0 as _), GWLP_HWNDPARENT, desktop.0 as isize);
            }
        }
    }
}

fn float(app: &AppHandle, label: &str, title: &str, size: (f64, f64), place: Option<(i32, i32)>) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    let result = base(app, label, title).inner_size(size.0, size.1).center().build().and_then(|w| {
        if !behind::exclude(w.hwnd()?.0 as _) {
            eprintln!("{label} não saiu da captura de tela");
        }
        if let Some((x, y)) = place {
            w.set_position(PhysicalPosition::new(x, y))?;
        }
        w.show()?;
        w.set_focus()
    });
    if let Err(e) = result {
        eprintln!("não abriu {label}: {e}");
    }
}

pub fn open_panel(app: &AppHandle) {
    float(app, PANEL, "MyWindows", (788.0, 588.0), None);
}

/// Abre ao lado do widget, do lado em que couber.
pub fn open_edit(app: &AppHandle, id: &str) {
    let place = app.get_webview_window(id).and_then(|w| {
        let (p, s, m) = (w.outer_position().ok()?, w.outer_size().ok()?, w.current_monitor().ok()??);
        let width = (EDIT_WIDTH * m.scale_factor()) as i32;
        let (left, right) = (m.position().x, m.position().x + m.size().width as i32);
        let after = p.x + s.width as i32;
        let x = if after + width <= right { after } else { (p.x - width).max(left) };
        let lowest = m.position().y + m.size().height as i32 - (640.0 * m.scale_factor()) as i32;
        Some((x, p.y.min(lowest).max(m.position().y)))
    });
    float(app, &format!("{EDIT}{id}"), "Ajustes do widget", (EDIT_WIDTH, 420.0), place);
}
