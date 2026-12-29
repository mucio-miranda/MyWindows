use serde::Serialize;
use windows::{
    core::{Result, PCWSTR, PWSTR},
    Win32::{
        System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED},
        UI::Shell::{DesktopWallpaper, IDesktopWallpaper},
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

pub fn signature() -> String {
    screens().unwrap_or_default().iter().map(|s| {
        let changed = std::fs::metadata(&s.path).and_then(|m| m.modified()).ok();
        format!("{},{},{},{},{},{},{:?},{:?};", s.x, s.y, s.width, s.height, s.path, s.position, s.color, changed)
    }).collect()
}
