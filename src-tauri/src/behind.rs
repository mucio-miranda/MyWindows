//! Imagem do que está atrás de uma janela. Fica só na memória, nunca vai para disco ou rede.

use std::{collections::{hash_map::DefaultHasher, BTreeMap}, ffi::c_void, hash::{Hash, Hasher}, mem::size_of, sync::Mutex};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
        SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    },
    UI::WindowsAndMessaging::{
        GetSystemMetrics, SetWindowDisplayAffinity, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, WDA_EXCLUDEFROMCAPTURE,
    },
};

/// Sobra em volta da janela, para o fundo continuar certo enquanto ela é arrastada.
const PAD: i32 = 160;

/// Último quadro enviado a cada janela.
static LAST: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

/// Tira a janela das capturas de tela; sem isso o vidro refletiria a si mesmo.
pub fn exclude(hwnd: *mut c_void) -> bool {
    unsafe { SetWindowDisplayAffinity(HWND(hwnd), WDA_EXCLUDEFROMCAPTURE).is_ok() }
}

/// Devolve x, y, largura e altura (i32) da área e os pixels RGBA em meia resolução.
/// Vazio quando nada mudou desde a última captura.
pub fn capture(x: i32, y: i32, width: i32, height: i32, label: &str, force: bool) -> Option<Vec<u8>> {
    unsafe {
        let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (left, top) = ((x - PAD).max(vx), (y - PAD).max(vy));
        let right = (x + width + PAD).min(vx + GetSystemMetrics(SM_CXVIRTUALSCREEN));
        let bottom = (y + height + PAD).min(vy + GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let (w, h) = ((right - left) / 2, (bottom - top) / 2);
        if w <= 0 || h <= 0 {
            return None;
        }

        let mut out = vec![0u8; 16 + (w * h * 4) as usize];
        for (slot, value) in out.chunks_exact_mut(4).zip([left, top, w * 2, h * 2]) {
            slot.copy_from_slice(&value.to_le_bytes());
        }

        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let previous = SelectObject(memory, bitmap.into());
        SetStretchBltMode(memory, HALFTONE);
        let copied = StretchBlt(memory, 0, 0, w, h, Some(screen), left, top, w * 2, h * 2, SRCCOPY).as_bool();
        SelectObject(memory, previous);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(memory, bitmap, 0, h as u32, Some(out[16..].as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        if !copied || lines != h {
            return None;
        }

        let mut hasher = DefaultHasher::new();
        out.hash(&mut hasher);
        let now = hasher.finish();
        if LAST.lock().unwrap().insert(label.into(), now) == Some(now) && !force {
            return Some(Vec::new());
        }
        for p in out[16..].chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Some(out)
    }
}
