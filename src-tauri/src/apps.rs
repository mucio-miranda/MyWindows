//! Menu de apps da ilha: a mesma lista do Iniciar, com os ícones do Windows.
use crate::island;
use serde::Serialize;
use std::{collections::{HashMap, HashSet}, mem::size_of, os::windows::process::CommandExt, process::Command, sync::Mutex, thread};
use tauri::WebviewWindow;
use windows::{
    core::{w, Interface, Result, GUID, HSTRING, PWSTR},
    Win32::{
        Foundation::{PROPERTYKEY, SIZE},
        Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS},
        System::{Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED}, Power::SetSuspendState},
        UI::{
            Shell::{
                BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName, IShellItemImageFactory, SHCreateItemInKnownFolder, SHGetKnownFolderItem,
                ShellExecuteW, KF_FLAG_DEFAULT, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};

#[derive(Clone, Serialize)]
pub struct Entry { pub id: String, pub name: String }

/// Identificador que um app declara para a barra de tarefas.
pub const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
/// Programa para onde um atalho aponta.
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };
/// Programa de cada app, em minúsculas, para reconhecer janelas que não dizem de quem são.
static PATHS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn property(item: &IShellItem, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let p = item.cast::<IShellItem2>().ok()?.GetString(key).ok()?;
        let text = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        text.filter(|t| !t.is_empty())
    }
}

pub fn by_id(id: &str) -> Option<Entry> {
    ALL.lock().unwrap().iter().find(|e| e.id.eq_ignore_ascii_case(id)).cloned()
}

pub fn named(name: &str) -> Option<Entry> {
    ALL.lock().unwrap().iter().find(|e| e.name.eq_ignore_ascii_case(name)).cloned()
}

pub fn by_path(path: &str) -> Option<Entry> {
    let id = PATHS.lock().unwrap().as_ref()?.get(&path.to_lowercase()).cloned()?;
    by_id(&id)
}

/// Só o que está nesta lista pode ser aberto pela tela.
static ALL: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// O Explorer exige um apartamento próprio por linha de execução.
fn shell<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        f()
    }).join().ok()
}

fn label(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe {
        let p: PWSTR = item.GetDisplayName(kind).ok()?;
        let text = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        text
    }
}

fn read() -> Result<Vec<Entry>> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let (mut list, mut names, mut paths) = (Vec::new(), HashSet::new(), HashMap::new());
        loop {
            let mut one = [None];
            if items.Next(&mut one, None).is_err() { break }
            let Some(item) = one[0].take() else { break };
            let (Some(name), Some(id)) = (label(&item, SIGDN_NORMALDISPLAY), label(&item, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            if useful(&name, &id) && names.insert(name.clone()) {
                // Atalhos com o mesmo programa: vale o primeiro.
                if let Some(path) = property(&item, &TARGET) { paths.entry(path.to_lowercase()).or_insert_with(|| id.clone()); }
                list.push(Entry { id, name })
            }
        }
        *PATHS.lock().unwrap() = Some(paths);
        list.sort_by_key(|e| e.name.to_lowercase());
        Ok(list)
    }
}

/// O Iniciar também lista sites, manuais e desinstaladores.
fn useful(name: &str, id: &str) -> bool {
    let (name, id) = (name.to_lowercase(), id.to_lowercase());
    !["uninstall", "desinstalar", "readme", "release notes"].iter().any(|w| name.contains(w))
        && ![".url", ".chm", ".txt", ".html", ".htm", ".pdf"].iter().any(|e| id.ends_with(e)) && !id.starts_with("http")
}

pub fn list() -> Vec<Entry> {
    let found = shell(|| read().unwrap_or_default()).unwrap_or_default();
    if !found.is_empty() { *ALL.lock().unwrap() = found.clone() }
    found
}

/// Nome de um app pelo identificador, para as notificações.
pub fn name(id: &str) -> Option<String> {
    if ALL.lock().unwrap().is_empty() { list(); }
    ALL.lock().unwrap().iter().find(|e| e.id.eq_ignore_ascii_case(id)).map(|e| e.name.clone())
}

fn only_sheet(window: &WebviewWindow) -> std::result::Result<(), String> {
    if window.label() == island::SHEET { Ok(()) } else { Err("indisponível nesta janela".into()) }
}

#[tauri::command]
pub async fn apps_list(window: WebviewWindow) -> std::result::Result<Vec<Entry>, String> {
    only_sheet(&window)?;
    Ok(list())
}

/// Largura e altura (u32) e os pixels RGBA do ícone.
fn icon(id: &str, size: i32) -> Option<Vec<u8>> {
    unsafe {
        let item: IShellItem = SHCreateItemInKnownFolder(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, &HSTRING::from(id)).or_else(|_| SHCreateItemFromParsingName(&HSTRING::from(id), None)).ok()?;
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let bitmap = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let (w, h) = (b.bmWidth, b.bmHeight);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4).max(0) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(bitmap.into());
        if lines != h || pixels.is_empty() { return None }
        let solid = pixels.chunks_exact(4).all(|p| p[3] == 0);
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
            // O Windows entrega a cor já multiplicada pela transparência.
            if solid { p[3] = 255 } else if p[3] > 0 { for i in 0..3 { p[i] = (p[i] as u32 * 255 / p[3] as u32).min(255) as u8 } }
        }
        let mut out: Vec<u8> = [w as u32, h as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
        out.extend(pixels);
        Some(out)
    }
}

#[tauri::command]
pub async fn app_icon(window: WebviewWindow, id: String) -> std::result::Result<tauri::ipc::Response, String> {
    if window.label() != island::ISLAND { only_sheet(&window)? }
    shell(move || icon(&id, 48)).flatten().map(tauri::ipc::Response::new).ok_or_else(|| "sem ícone".into())
}

#[tauri::command]
pub async fn app_open(window: WebviewWindow, id: String, admin: Option<bool>) -> std::result::Result<(), String> {
    only_sheet(&window)?;
    name(&id).ok_or("Esse app não está no computador.")?;
    let result = if admin == Some(true) { launch_admin(&id) } else { launch(&id) };
    island::sheet_close(tauri::Manager::app_handle(&window));
    result
}

/// Abre um app da lista ou, para quem não tem atalho, o próprio programa.
pub fn launch(id: &str) -> std::result::Result<(), String> {
    if run(id, false) > 32 { Ok(()) } else { Err("O Windows não abriu o app.".into()) }
}

/// Abre como administrador. Quem autoriza é a pessoa, na confirmação do próprio Windows.
pub fn launch_admin(id: &str) -> std::result::Result<(), String> {
    match run(id, true) {
        // 5 é a confirmação recusada: não é defeito.
        5 | 33.. => Ok(()),
        _ => Err("Esse app não abre como administrador.".into()),
    }
}

fn run(id: &str, admin: bool) -> isize {
    let what = if by_id(id).is_some() { format!("shell:AppsFolder\\{id}") } else { id.to_string() };
    shell(move || unsafe { ShellExecuteW(None, if admin { w!("runas") } else { w!("open") }, &HSTRING::from(what), None, None, SW_SHOWNORMAL).0 as isize }).unwrap_or(0)
}

/// Largura, altura e pixels do ícone de um app no tamanho pedido.
pub fn picture(id: &str, size: i32) -> Option<Vec<u8>> {
    let id = if id == "mywindows" { std::env::current_exe().ok()?.to_string_lossy().into_owned() } else { id.to_string() };
    shell(move || icon(&id, size)).flatten()
}

/// Apps fixados na barra do Windows, na ordem dela.
pub fn taskbar_pins() -> Vec<Entry> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband");
    // A ordem só existe neste valor: os nomes dos atalhos aparecem nele em sequência.
    let order = key.and_then(|k| k.get_raw_value("Favorites")).map(|v| v.bytes.to_vec()).unwrap_or_default();
    let Some(folder) = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar")) else { return vec![] };
    let links: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "lnk")).collect();
    shell(move || {
        let mut found: Vec<(usize, Entry)> = links.iter().filter_map(|link| {
            let stem = link.file_stem()?.to_string_lossy().into_owned();
            let bytes: Vec<u8> = link.file_name()?.to_string_lossy().encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            let at = order.windows(bytes.len()).position(|w| w == bytes).unwrap_or(usize::MAX);
            let item: Option<IShellItem> = unsafe { SHCreateItemFromParsingName(&HSTRING::from(link.as_os_str()), None) }.ok();
            let ask = |k| item.as_ref().and_then(|i| property(i, k));
            if stem == "MyWindows" { return Some((at, Entry { id: "mywindows".into(), name: stem })) }
            let entry = ask(&APP_ID).and_then(|id| by_id(&id)).or_else(|| ask(&TARGET).and_then(|p| by_path(&p)))
                .or_else(|| ALL.lock().unwrap().iter().find(|e| e.name.eq_ignore_ascii_case(&stem)).cloned())
                .or_else(|| ask(&TARGET).map(|id| Entry { id, name: stem.clone() }))?;
            Some((at, entry))
        }).collect();
        found.sort_by_key(|f| f.0);
        found.into_iter().map(|f| f.1).collect()
    }).unwrap_or_default()
}

/// Suspender, reiniciar e desligar. A tela pede uma segunda confirmação antes de chamar.
#[tauri::command]
pub async fn power(window: WebviewWindow, name: String) -> std::result::Result<(), String> {
    only_sheet(&window)?;
    let off = |flag: &str| Command::new("shutdown.exe").args([flag, "/t", "0"]).creation_flags(0x0800_0000).spawn().map(|_| ()).map_err(|e| e.to_string());
    match name.as_str() {
        "sleep" => { if unsafe { SetSuspendState(false, false, false) } { Ok(()) } else { Err("O Windows não deixou suspender.".into()) } }
        "restart" => off("/r"),
        "shutdown" => off("/s"),
        _ => Err("ação desconhecida".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_what_is_not_an_app() {
        assert!(useful("Google Chrome", "Chrome"));
        assert!(!useful("Desinstalar Jogo", "x") && !useful("Site do Jogo", "https://x.com") && !useful("Manual", "C:\\a\\manual.PDF"));
    }

    #[test]
    #[ignore]
    fn real_apps() {
        let all = list();
        let first = all[0].id.clone();
        println!("fixados: {:?}", taskbar_pins().iter().map(|e| e.name.clone()).collect::<Vec<_>>());
        println!("{} apps, ícone com {:?} bytes", all.len(), shell(move || icon(&first, 48)).flatten().map(|i| i.len()));
        assert!(all.len() > 10);
    }
}
