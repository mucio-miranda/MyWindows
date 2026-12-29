//! A lixeira na barra. O desenho é o do Mac, baixado do projeto WinMac para a pasta de dados, nunca guardado neste repositório.
use crate::{game, dock::{mine, DOCK}, live};
use std::{fs, path::PathBuf, sync::Mutex, thread, time::{Duration, Instant, SystemTime}};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::{
    core::w,
    Win32::{
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        UI::{Shell::{SHEmptyRecycleBinW, SHQueryRecycleBinW, ShellExecuteW, SHQUERYRBINFO}, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

/// Versão exata, para o desenho não mudar sozinho.
const SOURCE: &str = "https://raw.githubusercontent.com/Asteski/WinMac/866ed95c20632795da8c6bcac4ae5038677bf8db/config/icons/macos_bin_";

fn count() -> i64 {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if unsafe { SHQueryRecycleBinW(None, &mut info) }.is_ok() { info.i64NumItems } else { 0 }
}

/// Quando algo entra ou sai, a pasta da lixeira daquele disco muda de data. Olhar a data custa quase nada; contar, não.
fn stamp() -> Vec<SystemTime> {
    ('A'..='Z').filter_map(|d| fs::read_dir(format!("{d}:\\$Recycle.Bin")).ok()).flatten().flatten()
        .filter_map(|f| f.metadata().ok()?.modified().ok()).collect()
}

/// Avisa a barra quando a quantidade muda. Sem a barra, dorme.
pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let (mut last, mut seen, mut then) = (-1, Vec::new(), Instant::now());
        loop {
            thread::sleep(Duration::from_millis(700));
            if app.get_webview_window(DOCK).is_none() || game::asleep(DOCK) { last = -1; continue }
            let now = stamp();
            if last >= 0 && now == seen && then.elapsed() < Duration::from_secs(60) { continue }
            (seen, then) = (now, Instant::now());
            let n = count();
            if n != last { last = n; let _ = app.emit("trash", n); }
        }
    });
}

#[tauri::command]
pub async fn trash_count(window: WebviewWindow) -> Result<i64, String> { mine(&window).map(|_| count()) }

/// O desenho de 128 pontos em cores plenas: largura, altura e pixels RGBA.
fn pixels(ico: &[u8]) -> Option<Vec<u8>> {
    let short = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?) as usize);
    let long = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?) as usize);
    let entry = (0..short(4)?).map(|i| 6 + i * 16).find(|e| ico.get(*e) == Some(&128) && short(e + 6) == Some(32))?;
    let at = long(entry + 12)?;
    let body = ico.get(at.checked_add(long(at)?)?..)?.get(..128 * 128 * 4)?;
    let mut out: Vec<u8> = [128u32, 128].iter().flat_map(|v| v.to_le_bytes()).collect();
    // O arquivo guarda as linhas de baixo para cima, em BGRA.
    for line in body.chunks_exact(128 * 4).rev() { for p in line.chunks_exact(4) { out.extend([p[2], p[1], p[0], p[3]]) } }
    Some(out)
}

#[tauri::command]
pub async fn trash_icon(window: WebviewWindow, full: bool) -> Result<tauri::ipc::Response, String> {
    mine(&window)?;
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let name = if full { "full" } else { "empty" };
    let path: PathBuf = window.app_handle().path().app_config_dir().map_err(|e| e.to_string())?.join("icons").join(format!("trash-{name}.ico"));
    let kept = fs::read(&path).ok().and_then(|b| pixels(&b));
    let out = match kept {
        Some(p) => p,
        None => {
            let bytes = live::get(&format!("{SOURCE}{name}_dark.ico"))?;
            let p = pixels(&bytes).ok_or("o desenho da lixeira veio diferente do esperado")?;
            live::keep(&path, &bytes)?;
            p
        }
    };
    Ok(tauri::ipc::Response::new(out))
}

/// `open` mostra a lixeira; `empty` pede ao Windows para esvaziar, com a confirmação dele.
#[tauri::command]
pub async fn trash_act(window: WebviewWindow, action: String) -> Result<(), String> {
    mine(&window)?;
    match action.as_str() {
        "open" => { unsafe { ShellExecuteW(None, w!("open"), w!("shell:RecycleBinFolder"), None, None, SW_SHOWNORMAL) }; }
        "empty" => {
            thread::spawn(|| unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let _ = SHEmptyRecycleBinW(None, None, 0);
            });
        }
        _ => return Err("ação desconhecida".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_right_picture_and_refuses_a_broken_file() {
        let mut ico = vec![0, 0, 1, 0, 1, 0, 128, 128, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0, 22, 0, 0, 0, 40, 0, 0, 0];
        ico.resize(22 + 40, 0);
        ico.extend([1, 2, 3, 4].repeat(128 * 128));
        let out = pixels(&ico).unwrap();
        assert_eq!((out.len(), &out[8..12]), (8 + 128 * 128 * 4, &[3u8, 2, 1, 4][..]));
        assert!(pixels(&ico[..500]).is_none());
        assert!(pixels(b"404: Not Found").is_none());
    }
}
