//! Notificações da ilha, lidas do banco local do Windows em modo de leitura.
//! Nada sai do computador e nada é gravado: só o número da última já vista.
use crate::{apps, island};
use serde::Serialize;
use std::{ffi::{c_char, c_int, c_void, CString}, path::PathBuf, ptr::null_mut};
use tauri::WebviewWindow;

// O SQLite que já vem com o Windows.
#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "C" {
    fn sqlite3_open_v2(path: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, n: c_int, out: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(s: *mut c_void) -> c_int;
    fn sqlite3_column_int64(s: *mut c_void, i: c_int) -> i64;
    fn sqlite3_column_blob(s: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(s: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_finalize(s: *mut c_void) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
}

#[derive(Serialize)]
pub struct Note { id: i64, app: String, name: String, title: String, body: String, at: i64 }

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft/Windows/Notifications/wpndatabase.db")).filter(|p| p.exists())
}

fn query(sql: &str, mut row: impl FnMut(*mut c_void)) -> Option<()> {
    const READ_ONLY: c_int = 1;
    const ROW: c_int = 100;
    let (file, sql) = (CString::new(path()?.to_str()?).ok()?, CString::new(sql).ok()?);
    unsafe {
        let (mut db, mut s) = (null_mut(), null_mut());
        let mut ok = sqlite3_open_v2(file.as_ptr(), &mut db, READ_ONLY, null_mut()) == 0;
        if ok {
            sqlite3_busy_timeout(db, 300);
            ok = sqlite3_prepare_v2(db, sql.as_ptr(), -1, &mut s, null_mut()) == 0;
            while ok && sqlite3_step(s) == ROW { row(s) }
            sqlite3_finalize(s);
        }
        sqlite3_close(db);
        ok.then_some(())
    }
}

fn text(s: *mut c_void, i: c_int) -> String {
    unsafe {
        let (p, n) = (sqlite3_column_blob(s, i), sqlite3_column_bytes(s, i));
        if p.is_null() || n <= 0 { return String::new() }
        String::from_utf8_lossy(std::slice::from_raw_parts(p, n as usize)).into_owned()
    }
}

/// Quantas chegaram depois da última vista.
pub fn fresh(seen: i64, cleared: i64) -> Option<i64> {
    let mut n = 0;
    query(&format!("SELECT COUNT(*) FROM Notification WHERE Type='toast' AND Id > {}", seen.max(cleared)), |s| n = unsafe { sqlite3_column_int64(s, 0) })?;
    Some(n)
}

/// Os textos do aviso, na ordem: o primeiro é o título.
fn texts(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<text") {
        rest = &rest[at + 5..];
        // `<texto>` não é `<text>`.
        if !rest.starts_with([' ', '>', '/', '\n', '\r', '\t']) { continue }
        let Some(end) = rest.find('>') else { break };
        if rest[..end].ends_with('/') { rest = &rest[end..]; continue }
        let Some(close) = rest[end..].find("</text>") else { break };
        let body = &rest[end + 1..end + close];
        let body = body.trim().strip_prefix("<![CDATA[").and_then(|b| b.strip_suffix("]]>")).map(String::from).unwrap_or_else(|| plain(body));
        if !body.trim().is_empty() { out.push(body.trim().into()) }
        rest = &rest[end + close..];
    }
    out
}

fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        rest = &rest[at..];
        let end = rest.find(';').filter(|&e| e < 12);
        let found = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''),
            n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        });
        match (found, end) { (Some(c), Some(e)) => { out.push(c); rest = &rest[e + 1..] } _ => { out.push('&'); rest = &rest[1..] } }
    }
    out + rest
}

fn read(cleared: i64) -> Option<Vec<Note>> {
    let mut list = Vec::new();
    query(&format!("SELECT n.Id, h.PrimaryId, n.Payload, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
        WHERE n.Type='toast' AND n.Id > {cleared} ORDER BY n.ArrivalTime DESC LIMIT 40"), |s| {
        let mut words = texts(&text(s, 2)).into_iter();
        let Some(title) = words.next() else { return };
        // De 100 ns desde 1601 para milissegundos desde 1970.
        let at = unsafe { sqlite3_column_int64(s, 3) } / 10_000 - 11_644_473_600_000;
        list.push(Note { id: unsafe { sqlite3_column_int64(s, 0) }, app: text(s, 1), name: String::new(), title, body: words.collect::<Vec<_>>().join("\n"), at });
    })?;
    for n in &mut list { n.name = apps::name(&n.app).unwrap_or_else(|| n.app.split(['!', '_']).next().unwrap_or("").rsplit(['.', '\\']).next().unwrap_or("").into()) }
    Some(list)
}

#[tauri::command]
pub async fn notes_list(window: WebviewWindow, cleared: i64) -> Result<Vec<Note>, String> {
    if window.label() != island::SHEET { return Err("indisponível nesta janela".into()) }
    read(cleared).ok_or_else(|| "Não consegui ler as notificações do Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_words_of_a_toast() {
        let xml = r#"<toast><visual><binding template="ToastGeneric"><text hint-maxLines="1">Ana &amp; Bia</text><text/><text><![CDATA[a < b]]></text><textual>x</textual></binding></visual></toast>"#;
        assert_eq!(texts(xml), ["Ana & Bia", "a < b"]);
        assert_eq!(plain("caf&#233; &x; & &#x1F600;"), "café &x; & 😀");
    }

    #[test]
    #[ignore]
    fn real_notes() {
        let list = read(0).unwrap();
        println!("{} notificações, {} com nome de app, novas {:?}", list.len(), list.iter().filter(|n| !n.name.is_empty()).count(), fresh(0, 0));
    }
}
