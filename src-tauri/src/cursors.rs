//! Troca os cursores do Windows e guarda os anteriores para devolver iguais.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}};
use tauri::{AppHandle, Manager};
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDCHANGE, SPI_SETCURSORS};
use winreg::{enums::*, RegKey, RegValue};

const KEY: &str = r"Control Panel\Cursors";
const ROLES: [&str; 17] = [
    "Arrow", "Help", "AppStarting", "Wait", "Crosshair", "IBeam", "NWPen", "No", "SizeNS", "SizeWE", "SizeNWSE", "SizeNESW", "SizeAll",
    "UpArrow", "Hand", "Pin", "Person",
];
/// Nome do esquema (valor padrão da chave) e origem dele, trocados junto com os cursores.
const EXTRA: [&str; 2] = ["", "Scheme Source"];

/// Valor do registro como está, com o tipo. `None` é valor que não existia.
type Saved = BTreeMap<String, Option<(u32, Vec<u8>)>>;

#[derive(Serialize, Deserialize)]
struct Backup { values: Saved }

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map(|d| d.join("cursors")).map_err(|e| e.to_string())
}

fn valid(style: &str) -> bool {
    !style.is_empty() && style.len() < 32 && style.chars().all(|c| c.is_ascii_lowercase())
}

fn file(role: &str) -> String {
    format!("{role}.{}", if matches!(role, "Wait" | "AppStarting") { "ani" } else { "cur" })
}

fn open(path: &str) -> Result<RegKey, String> {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(path, KEY_READ | KEY_WRITE).map_err(|e| e.to_string())
}

/// Estilo nosso em uso, lido do próprio Windows.
fn active(key: &RegKey, root: &Path) -> Option<String> {
    let arrow: String = key.get_value("Arrow").ok()?;
    let style = Path::new(&arrow).strip_prefix(root).ok()?.parent()?.to_str()?.to_string();
    valid(&style).then_some(style)
}

fn put(key: &RegKey, root: &Path, style: &str) -> Result<(), String> {
    let folder = root.join(style);
    if let Some(role) = ROLES.iter().find(|r| !folder.join(file(r)).is_file()) {
        return Err(format!("falta o cursor {role}"));
    }
    if active(key, root).is_none() {
        let values = ROLES.iter().chain(&EXTRA).map(|name| {
            let value = key.get_raw_value(name).ok().map(|v| (v.vtype as u32, v.bytes.to_vec()));
            (name.to_string(), value)
        });
        let backup = serde_json::to_string(&Backup { values: values.collect() }).map_err(|e| e.to_string())?;
        fs::write(root.join("original.json"), backup).map_err(|e| e.to_string())?;
    }
    for role in ROLES {
        key.set_value(role, &folder.join(file(role)).to_string_lossy().to_string()).map_err(|e| e.to_string())?;
    }
    key.set_value("", &format!("MyWindows {style}")).map_err(|e| e.to_string())?;
    key.set_value("Scheme Source", &1u32).map_err(|e| e.to_string())
}

fn restore(key: &RegKey, root: &Path) -> Result<(), String> {
    if active(key, root).is_none() {
        return Ok(());
    }
    let text = fs::read_to_string(root.join("original.json")).map_err(|e| format!("não achei os cursores anteriores: {e}"))?;
    let backup: Backup = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    for (name, value) in backup.values {
        match value {
            Some((kind, bytes)) => {
                let vtype = match kind { 2 => REG_EXPAND_SZ, 4 => REG_DWORD, _ => REG_SZ };
                key.set_raw_value(&name, &RegValue { bytes: bytes.into(), vtype }).map_err(|e| e.to_string())?;
            }
            None => { let _ = key.delete_value(&name); }
        }
    }
    Ok(())
}

fn reload() -> Result<(), String> {
    unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, SPIF_SENDCHANGE) }.map_err(|e| e.to_string())
}

pub fn only_panel(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == crate::widgets::PANEL { Ok(()) } else { Err("indisponível nesta janela".into()) }
}

/// Recebe um arquivo pronto. Nome e pasta saem de listas fixas, nunca de um caminho.
#[tauri::command]
pub async fn save_cursor(window: tauri::WebviewWindow, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    only_panel(&window)?;
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let (style, role) = (header("style"), header("role"));
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("conteúdo inválido".into()) };
    if !valid(&style) || !ROLES.contains(&role.as_str()) || !(bytes.starts_with(&[0, 0, 2, 0]) || bytes.starts_with(b"RIFF")) {
        return Err("cursor inválido".into());
    }
    let folder = dir(window.app_handle())?.join(style);
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    fs::write(folder.join(file(&role)), bytes).map_err(|e| e.to_string())
}

/// Estilo vazio devolve os cursores que estavam antes.
#[tauri::command]
pub async fn set_cursors(window: tauri::WebviewWindow, style: String) -> Result<(), String> {
    only_panel(&window)?;
    let (key, root) = (open(KEY)?, dir(window.app_handle())?);
    if style.is_empty() {
        restore(&key, &root)?;
    } else if valid(&style) {
        put(&key, &root, &style)?;
    } else {
        return Err("estilo inválido".into());
    }
    reload()
}

#[tauri::command]
pub async fn get_cursors(app: AppHandle) -> Result<String, String> {
    Ok(active(&open(KEY)?, &dir(&app)?).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Usa uma chave descartável, não os cursores de verdade.
    #[test]
    fn restores_exactly_what_was_there() {
        let path = r"Software\MyWindowsTeste";
        let root = std::env::temp_dir().join("mywindows-teste-cursores");
        for style in ["um", "dois"] {
            fs::create_dir_all(root.join(style)).unwrap();
            for role in ROLES { fs::write(root.join(style).join(file(role)), "x").unwrap(); }
        }
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path).unwrap();
        let expand = RegValue { bytes: "%SystemRoot%\\a.cur\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>().into(), vtype: REG_EXPAND_SZ };
        key.set_raw_value("Arrow", &expand).unwrap();
        key.set_value("IBeam", &"").unwrap();
        key.set_value("", &"Windows Predefinido").unwrap();
        key.set_value("Scheme Source", &2u32).unwrap();
        let all = |k: &RegKey| k.enum_values().map(|v| { let (n, v) = v.unwrap(); (n, v.vtype as u32, v.bytes.to_vec()) }).collect::<std::collections::BTreeSet<_>>();
        let before = all(&key);

        assert!(put(&key, &root, "tres").is_err());
        assert_eq!(all(&key), before);
        put(&key, &root, "um").unwrap();
        put(&key, &root, "dois").unwrap();
        assert_eq!(active(&key, &root).as_deref(), Some("dois"));
        restore(&key, &root).unwrap();
        let after = all(&key);
        RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(path).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(after, before);
    }
}
