//! Pergunta rápida: conversa com o Claude Code instalado, usando o login que ele já tem.
use crate::{agent, island, App};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    env,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

const NO_WINDOW: u32 = 0x0800_0000;
const STYLE: &str = "Você está respondendo num widget pequeno na área de trabalho. Seja curto e direto, no idioma da pergunta. \
Pode usar negrito, listas e código; não use títulos nem tabelas. Só pesquise na web quando a resposta depender de algo atual.";

#[derive(Default)]
struct Talk {
    session: Option<String>,
    child: Option<Child>,
    /// Muda a cada pergunta ou limpeza, para ignorar a saída de um processo antigo.
    turn: u64,
}

#[derive(Default)]
pub struct Talks(Mutex<HashMap<String, Talk>>);

fn home() -> Result<PathBuf, String> {
    env::var_os("USERPROFILE").map(PathBuf::from).ok_or_else(|| "pasta do usuário não encontrada".into())
}

pub fn program() -> Result<PathBuf, String> {
    let native = home()?.join(".local/bin/claude.exe");
    let path = env::var_os("PATH").unwrap_or_default();
    std::iter::once(native)
        .chain(env::split_paths(&path).map(|d| d.join("claude.exe")))
        .find(|p| p.is_file())
        .ok_or_else(|| "O Claude Code não foi encontrado neste computador.".into())
}

/// Sem as variáveis de uma sessão do Claude Code que porventura tenha aberto o app.
pub fn command(program: PathBuf) -> Result<Command, String> {
    let mut c = Command::new(program);
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().to_uppercase().starts_with("CLAUDE") {
            c.env_remove(key);
        }
    }
    c.current_dir(home()?).creation_flags(NO_WINDOW);
    Ok(c)
}

pub fn is_session(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

pub fn check(window: &WebviewWindow) -> Result<String, String> {
    let label = window.label().to_string();
    if label == island::AGENT { return Ok(label) }
    let app = window.state::<App>();
    let known = app.config.lock().unwrap().widgets.get(&label).is_some_and(|w| w.kind == "ask");
    known.then_some(label).ok_or_else(|| "indisponível nesta janela".into())
}

#[derive(Debug, PartialEq)]
enum Step {
    Session(String),
    Text(String),
    Search,
    Act,
    End(Option<String>),
}

fn read(line: &str) -> Option<Step> {
    let v: Value = serde_json::from_str(line).ok()?;
    match v["type"].as_str()? {
        "system" if v["subtype"] == "init" => v["session_id"].as_str().filter(|s| is_session(s)).map(|s| Step::Session(s.into())),
        "stream_event" => {
            let e = &v["event"];
            if e["delta"]["type"] == "text_delta" {
                return e["delta"]["text"].as_str().map(|t| Step::Text(t.into()));
            }
            let block = e["content_block"]["type"].as_str()?;
            // Texto novo depois de uma pesquisa começa em outro parágrafo.
            match block {
                "tool_use" if e["content_block"]["name"].as_str().is_some_and(|n| n.starts_with(agent::TOOLS)) => Some(Step::Act),
                "tool_use" | "server_tool_use" => Some(Step::Search),
                "text" => Some(Step::Text("\n\n".into())),
                _ => None,
            }
        }
        "result" => {
            let failed = v["is_error"] == true || v["subtype"].as_str().is_some_and(|s| s != "success");
            Some(Step::End(failed.then(|| v["result"].as_str().unwrap_or("O Claude não conseguiu responder.").to_string())))
        }
        _ => None,
    }
}

#[tauri::command]
pub async fn ask(window: WebviewWindow, text: String, model: String) -> Result<(), String> {
    let label = check(&window)?;
    let text = text.trim().to_string();
    if text.is_empty() || text.len() > 20_000 {
        return Err("Pergunta vazia ou longa demais.".into());
    }
    let model = if label == island::AGENT { agent::MODEL.to_string() } else { model };
    if model != agent::MODEL && !["haiku", "sonnet", "opus"].contains(&model.as_str()) {
        return Err("modelo inválido".into());
    }
    let app = window.app_handle().clone();
    let (turn, mut child) = {
        let talks = app.state::<Talks>();
        let mut talks = talks.0.lock().unwrap();
        let talk = talks.entry(label.clone()).or_default();
        if talk.child.is_some() {
            return Err("O Claude ainda está respondendo.".into());
        }
        let mut c = command(program()?)?;
        // Só pesquisa na web: sem arquivos, comandos, hooks ou conectores. O agente da ilha tem ainda as ferramentas dele.
        c.args(["-p", "--strict-mcp-config", "--tools", "WebSearch"]);
        if label == island::AGENT {
            let [who, tools] = agent::prepare(&app, STYLE).ok_or("Não consegui preparar o Sherex.")?;
            c.env(agent::CHAT, "1").current_dir(who.parent().unwrap()).args(["--setting-sources", "", "--disable-slash-commands", "--allowedTools", "WebSearch", agent::TOOLS]);
            c.arg("--append-system-prompt-file").arg(who).arg("--mcp-config").arg(tools);
        } else {
            c.args(["--safe-mode", "--allowedTools", "WebSearch", "--append-system-prompt", STYLE]);
        }
        c.args(["--permission-prompts", "none", "--system-prompt-snapshot", "off", "--effort", "low", "--model", &model])
            .args(["--output-format", "stream-json", "--include-partial-messages", "--verbose"]);
        if let Some(id) = &talk.session {
            c.args(["--resume", id]);
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        talk.turn += 1;
        talk.child = Some(child);
        (talk.turn, pipes)
    };
    island::mood(&app, &label, "thinking");
    thread::spawn(move || {
        let errors = child.2.take().map(|mut e| thread::spawn(move || { let mut s = String::new(); let _ = e.read_to_string(&mut s); s }));
        if let Some(mut input) = child.0.take() {
            let _ = input.write_all(text.as_bytes());
        }
        let mut end: Option<Option<String>> = None;
        for line in BufReader::new(child.1.take().unwrap()).lines().map_while(Result::ok) {
            let Some(step) = read(&line) else { continue };
            if !current(&app, &label, turn) {
                return;
            }
            match step {
                Step::Session(id) => {
                    if let Some(t) = app.state::<Talks>().0.lock().unwrap().get_mut(&label) { t.session = Some(id) }
                }
                Step::Text(t) => send(&app, &label, json!({ "type": "text", "text": t })),
                Step::Search => send(&app, &label, json!({ "type": "search" })),
                Step::Act => send(&app, &label, json!({ "type": "act" })),
                Step::End(e) => end = Some(e),
            }
        }
        if !current(&app, &label, turn) {
            return;
        }
        let child = app.state::<Talks>().0.lock().unwrap().get_mut(&label).and_then(|t| t.child.take());
        if let Some(mut c) = child { let _ = c.wait(); }
        let error = end.unwrap_or_else(|| {
            let text = errors.and_then(|e| e.join().ok()).unwrap_or_default();
            Some(text.lines().find(|l| !l.trim().is_empty()).unwrap_or("A resposta foi interrompida.").chars().take(300).collect())
        });
        send(&app, &label, json!({ "type": "end", "error": error }));
    });
    Ok(())
}

fn current(app: &AppHandle, label: &str, turn: u64) -> bool {
    app.state::<Talks>().0.lock().unwrap().get(label).is_some_and(|t| t.turn == turn)
}

fn send(app: &AppHandle, label: &str, step: Value) {
    let mood = match step["type"].as_str() { Some("text") => "talking", Some("end") => "done", _ => "thinking" };
    island::mood(app, label, mood);
    let _ = app.emit_to(label, "ask", step);
}

fn stop(talk: &mut Talk) {
    talk.turn += 1;
    if let Some(mut child) = talk.child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Interrompe a resposta; a conversa continua valendo.
#[tauri::command]
pub async fn ask_stop(window: WebviewWindow) -> Result<(), String> {
    let label = check(&window)?;
    if let Some(talk) = window.state::<Talks>().0.lock().unwrap().get_mut(&label) { stop(talk) }
    island::mood(window.app_handle(), &label, "idle");
    Ok(())
}

/// Esquece a conversa no widget. Ela continua no histórico do Claude Code.
pub fn forget(app: &AppHandle, label: &str) {
    if let Some(talk) = app.state::<Talks>().0.lock().unwrap().get_mut(label) {
        stop(talk);
        talk.session = None;
    }
}

#[tauri::command]
pub async fn ask_clear(window: WebviewWindow) -> Result<(), String> {
    forget(window.app_handle(), &check(&window)?);
    Ok(())
}

/// "start" abre uma janela no terminal padrão. O app do Claude também exige um terminal, que se fecha sozinho.
fn launch(dir: &Path, session: &str, desktop: bool) -> Result<(), String> {
    let (size, extra) = if desktop { ("/min ", " --desktop") } else { ("", "") };
    command("cmd.exe".into())?
        .current_dir(dir)
        .raw_arg(format!("/d /c start \"Claude\" {size}\"{}\" --resume {session}{extra}", program()?.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Abre a sessão no app do Claude. `session` já passou por `is_session`.
pub fn desktop(dir: &Path, session: &str) -> Result<(), String> { launch(dir, session, true) }

/// Abre a mesma conversa no terminal ou no app do Claude, já com todas as ferramentas.
#[tauri::command]
pub async fn ask_open(window: WebviewWindow, desktop: bool) -> Result<(), String> {
    let label = check(&window)?;
    let session = {
        let talks = window.state::<Talks>();
        let talks = talks.0.lock().unwrap();
        let talk = talks.get(&label).ok_or("Ainda não há conversa.")?;
        if talk.child.is_some() {
            return Err("Espere a resposta terminar.".into());
        }
        talk.session.clone().ok_or("Ainda não há conversa.")?
    };
    if label == island::AGENT && !desktop {
        let dir = agent::folder(window.app_handle()).ok_or("pasta do Sherex não encontrada")?;
        agent::terminal("Sherex", &dir, &["--resume", &session])?;
        forget(window.app_handle(), &label);
        return Ok(());
    }
    launch(&home()?, &session, desktop)?;
    forget(window.app_handle(), &label);
    Ok(())
}

fn is_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && url.len() < 2000 && !url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"')
}

/// Abre uma fonte citada na resposta no navegador padrão. Só endereços da web.
#[tauri::command]
pub async fn open_link(window: WebviewWindow, url: String) -> Result<(), String> {
    use windows::{core::{w, HSTRING}, Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}};
    if ![crate::widgets::PANEL, crate::widgets::BRAIN].contains(&window.label()) { check(&window)?; }
    if !is_web(&url) {
        return Err("endereço inválido".into());
    }
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_stream() {
        let id = "1e421006-c83e-435b-8839-00356251e103";
        assert_eq!(read(&json!({"type":"system","subtype":"init","session_id":id}).to_string()), Some(Step::Session(id.into())));
        assert_eq!(read(r#"{"type":"system","subtype":"init","session_id":"x & calc"}"#), None);
        assert_eq!(read(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"oi"}}}"#), Some(Step::Text("oi".into())));
        assert_eq!(read(r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use"}}}"#), Some(Step::Search));
        assert_eq!(read(r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"mcp__sherex__abrir_app"}}}"#), Some(Step::Act));
        assert_eq!(read(r#"{"type":"result","subtype":"success","is_error":false,"result":"oi"}"#), Some(Step::End(None)));
        assert_eq!(read(r#"{"type":"result","subtype":"success","is_error":true,"result":"limite"}"#), Some(Step::End(Some("limite".into()))));
        assert_eq!(read("lixo"), None);
        assert!(is_web("https://nodejs.org/en?a=1&b=2"));
        assert!(!is_web("file:///C:/x.exe") && !is_web("C:\\x.exe") && !is_web("https://a b"));
    }
}
