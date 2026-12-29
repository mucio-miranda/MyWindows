//! Imagem do que está atrás de uma janela. Fica só na memória, nunca vai para disco ou rede.

use std::{collections::BTreeMap, ffi::c_void, mem::size_of, sync::Mutex};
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

/// Lado, em pixels da captura, do bloco comparado entre um quadro e outro.
const BLOCK: usize = 16;

/// Último quadro enviado a cada janela, resumido, com o lugar dele.
type Sketch = ([i32; 4], Vec<[u8; 3]>);

/// Cor média de cada bloco. O vidro desfoca tudo, então o que não muda um bloco não muda o vidro:
/// uma gota de chuva no fundo animado, por exemplo.
fn sketch(pixels: &[u8], w: usize) -> Vec<[u8; 3]> {
    let (columns, rows) = (w.div_ceil(BLOCK), (pixels.len() / 4 / w).div_ceil(BLOCK));
    let mut sums = vec![[0u32; 4]; columns * rows];
    for (y, line) in pixels.chunks_exact(w * 4).enumerate() {
        for (x, p) in line.chunks_exact(4).enumerate() {
            let s = &mut sums[y / BLOCK * columns + x / BLOCK];
            for i in 0..3 { s[i] += p[i] as u32 }
            s[3] += 1;
        }
    }
    sums.iter().map(|s| [0, 1, 2].map(|i| (s[i] / s[3].max(1)) as u8)).collect()
}

fn alike(a: &Sketch, b: &Sketch) -> bool {
    a.0 == b.0 && a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(a, b)| (0..3).all(|i| a[i].abs_diff(b[i]) <= 4))
}

static LAST: Mutex<BTreeMap<String, Sketch>> = Mutex::new(BTreeMap::new());

/// Tira a janela das capturas de tela; sem isso o vidro refletiria a si mesmo.
pub fn exclude(hwnd: *mut c_void) -> bool {
    // Só para testes: deixa fotografar a janela como ela aparece.
    if std::env::var_os("MYWINDOWS_VISIBLE").is_some() { return true }
    unsafe { SetWindowDisplayAffinity(HWND(hwnd), WDA_EXCLUDEFROMCAPTURE).is_ok() }
}

/// Devolve x, y, largura e altura (i32) da área e os pixels RGBA em meia resolução.
/// `pad` é a sobra em volta, para o fundo continuar certo enquanto a janela é arrastada.
/// Vazio quando nada mudou desde a última captura.
pub fn capture((x, y, width, height): (i32, i32, i32, i32), pad: i32, label: &str, force: bool) -> Option<Vec<u8>> {
    unsafe {
        let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (left, top) = ((x - pad).max(vx), (y - pad).max(vy));
        let right = (x + width + pad).min(vx + GetSystemMetrics(SM_CXVIRTUALSCREEN));
        let bottom = (y + height + pad).min(vy + GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let (w, h) = ((right - left) / 2, (bottom - top) / 2);
        if w <= 0 || h <= 0 {
            return None;
        }

        let mut out: Vec<u8> = [left, top, w * 2, h * 2].iter().flat_map(|v| v.to_le_bytes()).collect();
        out.extend(pixels(left, top, w * 2, h * 2, w, h)?);

        let now = ([left, top, w, h], sketch(&out[16..], w as usize));
        let mut last = LAST.lock().unwrap();
        // Compara com o último enviado, não com o último visto: mudanças lentas também chegam.
        if !force && last.get(label).is_some_and(|l| alike(l, &now)) { return Some(Vec::new()) }
        last.insert(label.into(), now);
        drop(last);
        for p in out[16..].chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Some(out)
    }
}

/// Pixels BGRA de uma área da tela, reduzidos para `w` por `h`.
pub fn pixels(left: i32, top: i32, width: i32, height: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let mut out = vec![0u8; (w * h * 4) as usize];
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let previous = SelectObject(memory, bitmap.into());
        SetStretchBltMode(memory, HALFTONE);
        let copied = StretchBlt(memory, 0, 0, w, h, Some(screen), left, top, width, height, SRCCOPY).as_bool();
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
        let lines = GetDIBits(memory, bitmap, 0, h as u32, Some(out.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        (copied && lines == h).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_is_not_a_new_picture() {
        let picture = vec![100u8; 40 * 20 * 4];
        let at = |p: &[u8]| ([0, 0, 40, 20], sketch(p, 40));
        let (mut drop, mut window) = (picture.clone(), picture.clone());
        drop[..12].fill(200);
        window[..40 * 8 * 4].fill(200);
        assert_eq!(at(&picture).1.len(), 6);
        assert!(alike(&at(&picture), &at(&drop)));
        assert!(!alike(&at(&picture), &at(&window)));
        assert!(!alike(&at(&picture), &([1, 0, 40, 20], sketch(&picture, 40))));
    }
}
