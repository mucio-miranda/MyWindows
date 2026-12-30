use serde::{Deserialize, Serialize};
use std::path::Path;
use windows::{
    core::{Result, HSTRING, PCWSTR, PWSTR},
    Win32::{
        System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED},
        UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DESKTOP_WALLPAPER_POSITION, DWPOS_FILL},
    },
};

#[derive(Serialize)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub path: String,
    /// 0 centro, 1 lado a lado, 2 esticar, 3 ajustar, 4 preencher, 5 estender
    pub position: i32,
    pub color: [u8; 3],
}

unsafe fn take(text: PWSTR) -> String {
    let value = text.to_string().unwrap_or_default();
    CoTaskMemFree(Some(text.0 as _));
    value
}

pub fn screens() -> Result<Vec<Screen>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let position = desktop.GetPosition()?.0;
        let color = desktop.GetBackgroundColor()?.0;
        let mut list = Vec::new();
        for i in 0..desktop.GetMonitorDevicePathCount()? {
            let id = desktop.GetMonitorDevicePathAt(i)?;
            let key = PCWSTR(id.0);
            // Monitores já desconectados continuam na lista, mas sem área.
            if let Ok(r) = desktop.GetMonitorRECT(key) {
                if r.right > r.left {
                    let path = desktop.GetWallpaper(key).map(|p| take(p)).unwrap_or_default();
                    list.push(Screen {
                        x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top, path, position,
                        color: [color as u8, (color >> 8) as u8, (color >> 16) as u8],
                    });
                }
            }
            CoTaskMemFree(Some(id.0 as _));
        }
        Ok(list)
    }
}

/// O papel de parede que a pessoa usava no Windows, para devolver.
#[derive(Serialize, Deserialize)]
pub struct Kept { position: i32, each: Vec<(String, String)> }

/// Põe a imagem em todos os monitores e devolve o que estava neles. Nada, se ela já estiver lá.
pub fn replace(image: &Path) -> Result<Option<Kept>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let mut kept = Kept { position: desktop.GetPosition()?.0, each: Vec::new() };
        for i in 0..desktop.GetMonitorDevicePathCount()? {
            let id = take(desktop.GetMonitorDevicePathAt(i)?);
            let before = desktop.GetWallpaper(&HSTRING::from(&id)).map(|p| take(p)).unwrap_or_default();
            kept.each.push((id, before));
        }
        let new = image.to_string_lossy();
        if kept.each.iter().all(|(_, p)| p.eq_ignore_ascii_case(&new)) { return Ok(None) }
        desktop.SetPosition(DWPOS_FILL)?;
        desktop.SetWallpaper(PCWSTR::null(), &HSTRING::from(image))?;
        Ok(Some(kept))
    }
}

pub fn restore(kept: &Kept) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        desktop.SetPosition(DESKTOP_WALLPAPER_POSITION(kept.position))?;
        for (id, path) in kept.each.iter().filter(|(_, p)| !p.is_empty()) { desktop.SetWallpaper(&HSTRING::from(id), &HSTRING::from(path))? }
        Ok(())
    }
}

pub fn signature() -> String {
    screens().unwrap_or_default().iter().map(|s| {
        let changed = std::fs::metadata(&s.path).and_then(|m| m.modified()).ok();
        format!("{},{},{},{},{},{},{:?},{:?};", s.x, s.y, s.width, s.height, s.path, s.position, s.color, changed)
    }).collect()
}
