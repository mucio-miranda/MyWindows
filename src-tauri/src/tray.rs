//! Os ícones da bandeja dentro da nossa barra. Os programas os entregam à janela `Shell_TrayWnd`;
//! a nossa fica na frente da do Windows, guarda uma cópia e repassa tudo, para nada se perder ao sair.
use crate::{dock::mine, system};
use serde::Serialize;
use std::{mem::size_of, sync::{atomic::{AtomicBool, AtomicIsize, Ordering}, Mutex}, thread};
use tauri::{AppHandle, Emitter, WebviewWindow};
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP},
        System::{DataExchange::COPYDATASTRUCT, Threading::GetCurrentProcessId},
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW, GetCursorPos, GetIconInfo, GetMessageW,
            GetWindowThreadProcessId, IsWindow, PostMessageW, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW, SendNotifyMessageW, SetTimer, SetWindowPos,
            HICON, HWND_BROADCAST, HWND_TOPMOST, ICONINFO, MSG, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_ACTIVATEAPP, WM_CLOSE, WM_COMMAND,
            WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WM_USER, WNDCLASSW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

#[derive(Clone, PartialEq)]
struct Icon { hwnd: isize, id: u32, guid: Option<[u8; 16]>, callback: u32, version: u32, tip: String, hidden: bool, stamp: u32, picture: Vec<u8> }

#[derive(Serialize)]
pub struct Entry { key: String, tip: String, stamp: u32 }

static ICONS: Mutex<Vec<Icon>> = Mutex::new(Vec::new());
static CHANGED: AtomicBool = AtomicBool::new(false);
static HOST: AtomicIsize = AtomicIsize::new(0);

/// O que um programa pediu para a bandeja.
#[derive(Debug, PartialEq)]
struct Order { message: u32, hwnd: isize, id: u32, flags: u32, callback: u32, icon: isize, tip: String, state: u32, mask: u32, version: u32, guid: [u8; 16] }

/// O Windows manda sempre o formato de 32 bits, seja qual for o programa.
fn parse(b: &[u8]) -> Option<Order> {
    let n = |at: usize| b.get(at..at + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap()));
    if n(0)? != 0x3475_3423 { return None }
    let size = (n(8)? as usize + 8).min(b.len());
    // Programas antigos mandam menos campos; o que falta vale zero.
    let or = |at: usize| if at + 4 <= size { n(at).unwrap_or(0) } else { 0 };
    let text: Vec<u16> = b.get(32..288.min(size))?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    let mut guid = [0; 16];
    if size >= 960 { guid.copy_from_slice(&b[944..960]) }
    Some(Order {
        message: n(4)?, hwnd: n(12)? as i32 as isize, id: n(16)?, flags: n(20)?, callback: n(24)?, icon: n(28)? as i32 as isize,
        tip: String::from_utf16_lossy(&text), state: or(288), mask: or(292), version: or(808), guid,
    })
}

/// Guarda o pedido. `picture` lê o desenho do ícone, só quando ele mudou.
fn take(icons: &mut Vec<Icon>, o: Order, picture: impl Fn(isize) -> Option<Vec<u8>>) -> bool {
    const ADD: u32 = 0;
    const MODIFY: u32 = 1;
    const DELETE: u32 = 2;
    const VERSION: u32 = 4;
    let guid = (o.flags & 0x20 != 0).then_some(o.guid);
    let at = icons.iter().position(|i| match guid { Some(g) => i.guid == Some(g), None => i.hwnd == o.hwnd && i.id == o.id });
    match (o.message, at) {
        (DELETE, Some(n)) => { icons.remove(n); true }
        (VERSION, Some(n)) => { icons[n].version = o.version; true }
        (ADD | MODIFY, _) => {
            if o.message == MODIFY && at.is_none() { return false }
            let n = at.unwrap_or_else(|| {
                icons.push(Icon { hwnd: o.hwnd, id: o.id, guid, callback: 0, version: 0, tip: String::new(), hidden: false, stamp: 0, picture: vec![] });
                icons.len() - 1
            });
            let i = &mut icons[n];
            (i.hwnd, i.id) = (o.hwnd, o.id);
            if o.flags & 1 != 0 { i.callback = o.callback }
            if o.flags & 2 != 0 { if let Some(p) = picture(o.icon).filter(|p| *p != i.picture) { i.picture = p; i.stamp += 1 } }
            if o.flags & 4 != 0 { i.tip = o.tip }
            if o.flags & 8 != 0 && o.mask & 1 != 0 { i.hidden = o.state & 1 != 0 }
            true
        }
        _ => false,
    }
}

fn pixels(bitmap: HBITMAP) -> Option<(i32, i32, Vec<u8>)> {
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _)) == 0 || b.bmWidth > 256 || b.bmHeight > 512 { return None }
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: b.bmWidth, biHeight: -b.bmHeight, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut out = vec![0u8; (b.bmWidth * b.bmHeight * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bitmap, 0, b.bmHeight as u32, Some(out.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (lines > 0).then_some((b.bmWidth, b.bmHeight, out))
    }
}

/// Largura, altura e pixels RGBA de um ícone de outro programa.
fn picture(icon: isize) -> Option<Vec<u8>> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(HICON(icon as _), &mut info) }.ok()?;
    let (color, mask) = (pixels(info.hbmColor), pixels(info.hbmMask));
    unsafe { let _ = DeleteObject(info.hbmColor.into()); let _ = DeleteObject(info.hbmMask.into()); }
    let (w, h, mut p) = color?;
    // Ícones antigos não têm transparência própria; ela vem da máscara.
    if p.chunks_exact(4).all(|c| c[3] == 0) {
        let mask = mask.map(|m| m.2).unwrap_or_default();
        for (n, c) in p.chunks_exact_mut(4).enumerate() { c[3] = if mask.get(n * 4).is_some_and(|v| *v > 0) { 0 } else { 255 } }
    }
    for c in p.chunks_exact_mut(4) { c.swap(0, 2) }
    let mut out: Vec<u8> = [w as u32, h as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend(p);
    Some(out)
}

/// A barra do Windows, pulando a nossa janela de mesmo nome.
pub fn windows_bar() -> Option<HWND> {
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("Shell_TrayWnd"), None) } {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid != unsafe { GetCurrentProcessId() } { return Some(h) }
        last = Some(h);
    }
    None
}

fn forward(message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let mut out = 0usize;
    if let Some(h) = windows_bar() { unsafe { SendMessageTimeoutW(h, message, w, l, SMTO_ABORTIFHUNG, 1500, Some(&mut out)) }; }
    LRESULT(out as isize)
}

unsafe extern "system" fn host(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COPYDATA if l.0 != 0 => {
            let data = &*(l.0 as *const COPYDATASTRUCT);
            let mut ours = false;
            if data.dwData == 1 && !data.lpData.is_null() {
                if let Some(o) = parse(std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)) {
                    ours = take(&mut ICONS.lock().unwrap(), o, picture);
                    if ours { CHANGED.store(true, Ordering::Relaxed) }
                }
            }
            let there = forward(message, w, l);
            // Um ícone que a barra do Windows já tinha não é erro para nós.
            if ours { LRESULT(1) } else { there }
        }
        WM_TIMER => {
            // Ficar à frente da barra do Windows é o que faz os programas nos encontrarem primeiro.
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            LRESULT(0)
        }
        WM_CLOSE => { let _ = DestroyWindow(hwnd); LRESULT(0) }
        WM_DESTROY => { HOST.store(0, Ordering::Relaxed); LRESULT(0) }
        WM_ACTIVATEAPP | WM_COMMAND => forward(message, w, l),
        m if m >= WM_USER => forward(message, w, l),
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}

/// Liga ou desliga a nossa bandeja. Ao ligar, pede aos programas que apresentem os ícones de novo.
pub fn sync(on: bool) {
    let now = HOST.load(Ordering::Relaxed);
    if !on { if now > 0 { let _ = unsafe { PostMessageW(Some(HWND(now as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) }; } return }
    if now != 0 { return }
    HOST.store(-1, Ordering::Relaxed);
    thread::spawn(|| unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(host), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.lpszClassName, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) else { HOST.store(0, Ordering::Relaxed); return };
        HOST.store(hwnd.0 as isize, Ordering::Relaxed);
        if let Err(e) = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE) { eprintln!("bandeja atrás da do Windows: {e}") }
        SetTimer(Some(hwnd), 1, 1000, None);
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        let mut m = MSG::default();
        while HOST.load(Ordering::Relaxed) != 0 && GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
    });
}

/// Avisa a barra quando algo mudou e esquece ícones de programas que já fecharam.
pub fn tick(app: &AppHandle, clean: bool) {
    if clean {
        let mut all = ICONS.lock().unwrap();
        let before = all.len();
        all.retain(|i| unsafe { IsWindow(Some(HWND(i.hwnd as _))) }.as_bool());
        if all.len() != before { CHANGED.store(true, Ordering::Relaxed) }
    }
    if CHANGED.swap(false, Ordering::Relaxed) { let _ = app.emit("tray", ()); }
}

fn key(i: &Icon) -> String { format!("{}-{}", i.hwnd, i.id) }


#[tauri::command]
pub fn tray_items(window: WebviewWindow) -> Result<Vec<Entry>, String> {
    mine(&window)?;
    Ok(ICONS.lock().unwrap().iter().filter(|i| !i.hidden && !i.picture.is_empty()).map(|i| Entry { key: key(i), tip: i.tip.clone(), stamp: i.stamp }).collect())
}

#[tauri::command]
pub fn tray_icon(window: WebviewWindow, key: String) -> Result<tauri::ipc::Response, String> {
    mine(&window)?;
    ICONS.lock().unwrap().iter().find(|i| self::key(i) == key).map(|i| tauri::ipc::Response::new(i.picture.clone())).ok_or_else(|| "sem ícone".into())
}

/// Repassa o clique ao programa, do jeito que a versão dele espera.
fn clicks(version: u32, right: bool, double: bool) -> Vec<u32> {
    let mut all = if right { vec![WM_RBUTTONDOWN, WM_RBUTTONUP] } else if double { vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP] } else { vec![WM_LBUTTONDOWN, WM_LBUTTONUP] };
    if version >= 3 && !double { all.push(if right { WM_CONTEXTMENU } else { WM_USER }) }
    all
}

#[tauri::command]
pub async fn tray_click(window: WebviewWindow, key: String, right: bool, double: bool) -> Result<(), String> {
    mine(&window)?;
    let i = ICONS.lock().unwrap().iter().find(|i| self::key(i) == key).cloned().ok_or("esse ícone já saiu")?;
    let (hwnd, mut p, mut pid) = (HWND(i.hwnd as _), POINT::default(), 0);
    unsafe {
        let _ = GetCursorPos(&mut p);
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        // Sem isso o menu do programa abriria sem foco e não fecharia ao clicar fora.
        system::press(&[0xE8]);
        let _ = AllowSetForegroundWindow(pid);
        for event in clicks(i.version, right, double) {
            let (w, l) = if i.version >= 4 { ((p.x as u32 & 0xFFFF | (p.y as u32) << 16) as usize, (event | i.id << 16) as isize) } else { (i.id as usize, event as isize) };
            PostMessageW(Some(hwnd), i.callback, WPARAM(w), LPARAM(l)).map_err(|e| e.message())?;
        }
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    fn order(message: u32, hwnd: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 968];
        for (at, v) in [(0, 0x3475_3423u32), (4, message), (8, 956), (12, hwnd), (16, 7), (20, flags), (24, 0x8001), (28, 1), (808, 4)] { b[at..at + 4].copy_from_slice(&v.to_le_bytes()) }
        for (n, c) in tip.encode_utf16().enumerate() { b[32 + n * 2..34 + n * 2].copy_from_slice(&c.to_le_bytes()) }
        b
    }

    #[test]
    fn keeps_what_programs_ask() {
        let mut icons = vec![];
        let mut send = |m, h, f, t: &str| take(&mut icons, parse(&order(m, h, f, t)).unwrap(), |_| Some(vec![1]));
        assert!(!send(1, 50, 7, "antes de existir"));
        assert!(send(0, 50, 7, "Olá") && send(0, 60, 7, "Outro") && send(1, 50, 4, "Mudou") && send(4, 50, 0, "") && send(2, 60, 0, ""));
        assert!(parse(&[0; 40]).is_none());
        assert_eq!(icons.iter().map(|i| (i.hwnd, i.tip.as_str(), i.version, i.callback, i.stamp)).collect::<Vec<_>>(), [(50, "Mudou", 4, 0x8001, 1)]);
        assert_eq!((clicks(0, true, false).len(), clicks(4, true, false).len(), clicks(4, false, true)[0]), (2, 3, WM_LBUTTONDBLCLK));
    }
}
