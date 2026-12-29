//! Uso do Claude. O token é lido do Claude Code, enviado só à Anthropic e nunca chega à tela.
//! Também nunca é renovado aqui: renovar invalidaria o login do Claude Code.

use crate::App;
use chrono::{DateTime, Datelike, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime},
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Default, Serialize)]
pub struct Usage {
    /// loading, ok, busy, expired, login, offline
    pub status: String,
    pub five_hour: Option<Limit>,
    pub week: Option<Limit>,
    pub month_tokens: u64,
    pub month_days: Vec<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Limit {
    pub utilization: f64,
    pub resets_at: Option<String>,
}

#[derive(Deserialize)]
struct Response {
    five_hour: Option<Limit>,
    seven_day: Option<Limit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    access_token: String,
    expires_at: i64,
    account_uuid: Option<String>,
}

/// Última leitura, guardada para um reinício não apagar os números nem repetir a consulta.
#[derive(Serialize, Deserialize)]
struct Last { at: i64, account: Option<String>, five_hour: Option<Limit>, week: Option<Limit> }

const EVERY: u64 = 120;
/// Até quando um valor guardado ainda conta como atual.
const FRESH: i64 = 15 * 60;

fn last_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("usage.json"))
}

fn load_last(path: &Path, account: &Option<String>) -> Option<Last> {
    let last: Last = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    (last.account == *account && last.at <= Utc::now().timestamp()).then_some(last)
}

/// Espera depois de uma recusa: começa em 1 minuto e dobra, até meia hora.
fn retry(refused: u32, asked: u64) -> u64 {
    (60u64 << refused.min(5)).max(asked).min(1800)
}

enum Failure { Login, Expired, Busy(u64), Offline }

fn claude_dir(app: &AppHandle) -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| app.path().home_dir().ok().map(|h| h.join(".claude")))
}

fn login(dir: &Path) -> Option<Login> {
    let text = fs::read_to_string(dir.join(".credentials.json")).ok()?;
    let mut json: serde_json::Value = serde_json::from_str(&text).ok()?;
    serde_json::from_value(json["claudeAiOauth"].take()).ok()
}

fn fetch(login: &Login) -> Result<Response, Failure> {
    if login.expires_at <= Utc::now().timestamp_millis() {
        return Err(Failure::Expired);
    }
    let reply = ureq::get("https://api.anthropic.com/api/oauth/usage")
        .timeout(Duration::from_secs(15))
        .set("Authorization", &format!("Bearer {}", login.access_token))
        .set("anthropic-beta", "oauth-2025-04-20")
        .set("User-Agent", "mywindows")
        .call();
    match reply {
        Ok(r) => r.into_json().map_err(|_| Failure::Offline),
        Err(ureq::Error::Status(401, _)) => Err(Failure::Expired),
        Err(ureq::Error::Status(429, r)) => Err(Failure::Busy(r.header("retry-after").and_then(|v| v.parse().ok()).unwrap_or(0))),
        Err(_) => Err(Failure::Offline),
    }
}

pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let mut month = Month::default();
        let path = last_path(&app);
        let mut account = claude_dir(&app).as_deref().and_then(login).and_then(|l| l.account_uuid);
        let (mut good, mut refused) = (0, 0);
        {
            let state = app.state::<App>();
            let mut usage = state.usage.lock().unwrap();
            usage.status = "loading".into();
            if let Some(last) = path.as_deref().and_then(|p| load_last(p, &account)) {
                good = last.at;
                (usage.five_hour, usage.week) = (last.five_hour, last.week);
                if Utc::now().timestamp() - good < FRESH { usage.status = "ok".into() }
            }
        }
        // Reinício logo após uma leitura: aproveita a guardada e espera a vez.
        let mut skip = EVERY.saturating_sub((Utc::now().timestamp() - good) as u64);
        loop {
            let mut wait = EVERY;
            let dir = claude_dir(&app);
            let login = dir.as_deref().and_then(login);
            let first = std::mem::take(&mut skip);
            if first > 0 { wait = first }
            let result = if first > 0 { None } else { Some(login.as_ref().ok_or(Failure::Login).and_then(fetch)) };
            let usage = {
                let state = app.state::<App>();
                let mut usage = state.usage.lock().unwrap();
                // Trocou de conta: os números antigos são de outra pessoa.
                let current = login.and_then(|l| l.account_uuid);
                if current != account {
                    account = current;
                    (usage.five_hour, usage.week) = (None, None);
                    good = 0;
                }
                match result {
                    None => {}
                    Some(Ok(r)) => {
                        (usage.status, usage.five_hour, usage.week) = ("ok".into(), r.five_hour, r.seven_day);
                        (good, refused) = (Utc::now().timestamp(), 0);
                        let last = Last { at: good, account: account.clone(), five_hour: usage.five_hour.clone(), week: usage.week.clone() };
                        if let (Some(p), Ok(text)) = (&path, serde_json::to_string(&last)) { let _ = fs::write(p, text); }
                    }
                    Some(Err(Failure::Busy(after))) => {
                        wait = retry(refused, after);
                        refused += 1;
                        if Utc::now().timestamp() - good >= FRESH { usage.status = "busy".into() }
                    }
                    Some(Err(Failure::Login)) => usage.status = "login".into(),
                    Some(Err(Failure::Expired)) => usage.status = "expired".into(),
                    Some(Err(Failure::Offline)) => usage.status = "offline".into(),
                }
                usage.clone()
            };
            let _ = app.emit("usage", usage);

            // A primeira leitura do mês pode demorar, por isso vem depois dos limites.
            if let Some(dir) = dir {
                month.scan(&dir.join("projects"), Local::now());
                let usage = {
                    let state = app.state::<App>();
                    let mut usage = state.usage.lock().unwrap();
                    (usage.month_tokens, usage.month_days) = month.totals();
                    usage.clone()
                };
                let _ = app.emit("usage", usage);
            }
            thread::sleep(Duration::from_secs(wait));
        }
    });
}

#[derive(Deserialize)]
struct Line { timestamp: DateTime<Utc>, message: Message }
#[derive(Deserialize)]
struct Message { id: String, usage: Tokens }
#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct Tokens { input_tokens: u64, output_tokens: u64, cache_creation_input_tokens: u64 }

/// Tokens do mês neste PC: entrada, saída e gravação de cache, sem as releituras de cache.
#[derive(Default)]
struct Month {
    key: (i32, u32),
    offsets: HashMap<PathBuf, u64>,
    /// Uma resposta aparece em várias linhas; vale a maior contagem de cada uma.
    messages: HashMap<String, (usize, u64)>,
}

impl Month {
    fn scan(&mut self, dir: &Path, now: DateTime<Local>) {
        let key = (now.year(), now.month());
        if key != self.key {
            *self = Self { key, ..Default::default() };
        }
        let start = Local.with_ymd_and_hms(key.0, key.1, 1, 0, 0, 0).earliest().map(SystemTime::from).unwrap_or(SystemTime::UNIX_EPOCH);
        self.walk(dir, start);
    }

    fn walk(&mut self, dir: &Path, start: SystemTime) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                self.walk(&path, start);
            } else if path.extension().is_some_and(|e| e == "jsonl") {
                if let Ok(meta) = entry.metadata() {
                    let seen = self.offsets.get(&path).copied().unwrap_or(0);
                    if meta.len() != seen && meta.modified().is_ok_and(|m| m >= start) {
                        let from = if meta.len() < seen { 0 } else { seen };
                        if let Ok(end) = self.read(&path, from) {
                            self.offsets.insert(path, end);
                        }
                    }
                }
            }
        }
    }

    fn read(&mut self, path: &Path, mut offset: u64) -> std::io::Result<u64> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut reader = BufReader::with_capacity(1 << 16, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let size = reader.read_until(b'\n', &mut line)?;
            // Linha ainda sendo escrita: fica para a próxima leitura.
            if size == 0 || line.last() != Some(&b'\n') {
                return Ok(offset);
            }
            offset += size as u64;
            self.add(&line);
        }
    }

    fn add(&mut self, line: &[u8]) {
        let Ok(Line { timestamp, message }) = serde_json::from_slice::<Line>(line) else { return };
        let day = timestamp.with_timezone(&Local);
        if (day.year(), day.month()) != self.key { return }
        let u = message.usage;
        let total = u.input_tokens + u.output_tokens + u.cache_creation_input_tokens;
        let entry = self.messages.entry(message.id).or_insert((day.day0() as usize, 0));
        entry.1 = entry.1.max(total);
    }

    fn totals(&self) -> (u64, Vec<u64>) {
        let mut days = vec![0; Local::now().day() as usize];
        for &(day, tokens) in self.messages.values() {
            if let Some(d) = days.get_mut(day) { *d += tokens }
        }
        (days.iter().sum(), days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_each_message_once_and_skips_other_months() {
        let now = Local::now();
        let mut month = Month { key: (now.year(), now.month()), ..Default::default() };
        let line = |id: &str, at: DateTime<Utc>, out: u64| {
            format!(r#"{{"timestamp":"{}","message":{{"id":"{id}","usage":{{"input_tokens":10,"output_tokens":{out},"cache_read_input_tokens":999}}}}}}"#, at.to_rfc3339())
        };
        let at = now.with_timezone(&Utc);
        month.add(line("a", at, 1).as_bytes());
        month.add(line("a", at, 40).as_bytes());
        month.add(line("b", at, 5).as_bytes());
        month.add(line("c", at - chrono::Duration::days(40), 500).as_bytes());
        month.add(br#"{"timestamp":"x","message":"texto"}"#);
        assert_eq!(month.totals().0, 65);
    }

    #[test]
    fn half_written_line_is_read_later() {
        let now = Local::now();
        let path = std::env::temp_dir().join(format!("mywindows-{}.jsonl", std::process::id()));
        let line = format!(r#"{{"timestamp":"{}","message":{{"id":"a","usage":{{"output_tokens":7}}}}}}"#, now.to_rfc3339());
        let mut month = Month { key: (now.year(), now.month()), ..Default::default() };
        fs::write(&path, &line).unwrap();
        let end = month.read(&path, 0).unwrap();
        assert_eq!((end, month.totals().0), (0, 0));
        fs::write(&path, format!("{line}\n")).unwrap();
        month.read(&path, end).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(month.totals().0, 7);
    }

    #[test]
    fn keeps_last_reading_for_the_same_account() {
        let path = std::env::temp_dir().join("mywindows-teste-uso.json");
        let last = Last { at: Utc::now().timestamp(), account: Some("a".into()), five_hour: Some(Limit { utilization: 19.0, resets_at: None }), week: None };
        fs::write(&path, serde_json::to_string(&last).unwrap()).unwrap();
        assert_eq!(load_last(&path, &Some("a".into())).unwrap().five_hour.unwrap().utilization, 19.0);
        assert!(load_last(&path, &Some("b".into())).is_none());
        fs::remove_file(&path).unwrap();
        assert!(load_last(&path, &Some("a".into())).is_none());
        assert_eq!([retry(0, 0), retry(1, 0), retry(0, 600), retry(9, 0), retry(0, 9999)], [60, 120, 600, 1800, 1800]);
    }
}
