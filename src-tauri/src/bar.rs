//! Com a barra do MyWindows ligada, a do Windows fica escondida e os programas maximizados ocupam a tela toda.
//! Um vigia devolve a do Windows se o app morrer.
use crate::App;
use crate::tray;
use std::{mem::size_of, os::windows::process::CommandExt, process::Command, thread, time::Duration};
use tauri::{AppHandle, Manager};
use windows::{
    core::{w, BOOL},
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE},
        UI::{
            Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA},
            WindowsAndMessaging::{
                EnumWindows, FindWindowExW, GetWindowRect, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos, SystemParametersInfoW, SPI_SETWORKAREA,
                SPIF_SENDCHANGE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
            },
        },
    },
};

/// Com o ocultar automático do Windows ligado, a barra dele reapareceria ao encostar na borda.
fn stay() {
    let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    if unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) } as u32 & ABS_AUTOHIDE == 0 { return }
    data.lParam = LPARAM(0);
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}

fn info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut m) }.as_bool().then_some(m)
}

unsafe extern "system" fn list(monitor: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
    if let Some(m) = info(monitor) { (*(out.0 as *mut Vec<MONITORINFO>)).push(m) }
    BOOL(1)
}

fn monitors() -> Vec<MONITORINFO> {
    let mut all = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(list), LPARAM(&mut all as *mut _ as isize)) };
    all
}

/// Entrega a tela inteira aos programas. Devolve se algo mudou.
/// Sem avisar o sistema: ao receber o aviso, a barra reserva o espaço dela de novo.
fn fill() -> bool {
    let mut changed = false;
    for m in monitors().iter().filter(|m| m.rcWork != m.rcMonitor) {
        let mut all = m.rcMonitor;
        changed |= unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut all as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.is_ok();
    }
    changed
}

/// Novo tamanho de uma janela maximizada que ainda para antes do fim da tela.
fn stretched(r: RECT, screen: RECT) -> Option<RECT> {
    let edge = screen.left - r.left;
    (edge >= 0 && r.right >= screen.right && r.bottom < screen.bottom).then_some(RECT { bottom: screen.bottom + edge, ..r })
}

/// Quem já estava maximizado não percebe a mudança sozinho.
unsafe extern "system" fn stretch(hwnd: HWND, _: LPARAM) -> BOOL {
    let mut r = RECT::default();
    if IsWindowVisible(hwnd).as_bool() && IsZoomed(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && GetWindowRect(hwnd, &mut r).is_ok() {
        if let Some(n) = info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)).and_then(|m| stretched(r, m.rcMonitor)) {
            let _ = SetWindowPos(hwnd, None, n.left, n.top, n.right - n.left, n.bottom - n.top, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
        }
    }
    BOOL(1)
}

/// Com o aviso, a barra volta a reservar o espaço dela. O aviso só sai se a área mudar de fato,
/// por isso ela perde 1 px antes.
fn restore() {
    for m in monitors() {
        let (mut less, mut all) = (RECT { bottom: m.rcMonitor.bottom - 1, ..m.rcMonitor }, m.rcMonitor);
        unsafe {
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut less as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut all as *mut _ as _), SPIF_SENDCHANGE);
        }
    }
}

fn ours(app: &AppHandle) -> bool { app.state::<App>().config.lock().unwrap().dock.enabled }

/// As barras do Windows, uma por monitor.
fn bars() -> Vec<HWND> {
    let (mut all, mut last): (Vec<_>, _) = (tray::windows_bar().into_iter().collect(), None);
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) } { all.push(h); last = Some(h); }
    all
}

fn show(on: bool) {
    for h in bars() {
        unsafe { if IsWindowVisible(h).as_bool() != on { let _ = ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }); } }
    }
}

/// Um processo mínimo que espera o MyWindows terminar e devolve a barra do Windows, mesmo em uma queda.
pub fn guard(pid: u32) {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        WaitForSingleObject(process, INFINITE);
        let _ = CloseHandle(process);
    }
    show(true);
    restore();
}

fn watch() {
    let Ok(exe) = std::env::current_exe() else { return };
    let started = Command::new(exe).args(["--guard", &std::process::id().to_string()]).creation_flags(0x0800_0000).spawn();
    if let Err(e) = started { eprintln!("sem vigia da barra: {e}") }
}

pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let (mut last, mut turn, mut watched) = (false, 0u32, false);
        // Sobra de uma queda antiga: sem a nossa barra, a do Windows precisa estar visível.
        if !ours(&app) { show(true) }
        loop {
            let now = ours(&app);
            if now {
                if !watched { watch(); watched = true }
                show(false);
                // O próprio Windows pode ter mudado o ocultar; confere de tempos em tempos.
                if !last || turn % 5 == 0 { stay() }
                if fill() || !last { let _ = unsafe { EnumWindows(Some(stretch), LPARAM(0)) }; }
            } else if last {
                show(true);
                restore();
            }
            last = now;
            turn = turn.wrapping_add(1);
            thread::sleep(Duration::from_secs(1));
        }
    });
}

/// Ao sair, a barra volta a funcionar como no Windows.
pub fn stop(app: &AppHandle) {
    if ours(app) { show(true); restore() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretches_only_what_stops_short() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let screen = r(0, 0, 2560, 1080);
        assert_eq!(stretched(r(-8, -8, 2568, 1040), screen), Some(r(-8, -8, 2568, 1088)));
        assert_eq!(stretched(r(-8, -8, 2568, 1088), screen), None);
        assert_eq!(stretched(r(100, 0, 900, 700), screen), None);
        assert_eq!(stretched(r(-1929, 171, 9, 1209), r(-1920, 180, 0, 1260)), Some(r(-1929, 171, 9, 1269)));
    }
}
