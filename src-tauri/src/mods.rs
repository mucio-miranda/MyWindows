//! Mods do Windhawk, pela linha de comando oficial dele (versão 2.0 em diante).
//! Ler não exige nada; mudar exige administrador, então o Windows pede confirmação.
//! Só programas de "Arquivos de Programas" e do sistema são elevados, nunca este app.
use crate::cursors::only_panel;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{env, os::windows::process::CommandExt, path::PathBuf, process::{Command, Stdio}};
use tauri::WebviewWindow;
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
        UI::{
            Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
};

const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Install(String),
    Remove(String),
    Update(String),
    Enable(String),
    Disable(String),
    Set(String, Map<String, Value>),
}

fn program() -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os("ProgramFiles")?).join(r"Windhawk\windhawk-cli.exe");
    path.is_file().then_some(path)
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.len() < 100 && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Só o que não tem significado para o cmd: nada de espaço, aspas, & | < > ^ ou %.
fn is_plain(s: &str) -> bool {
    s.len() < 200 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.#[]".contains(c))
}

/// Traduz as mudanças para argumentos, recusando qualquer texto fora do esperado.
fn arguments(changes: &[Change]) -> Result<Vec<String>, String> {
    changes.iter().map(|change| {
        let (id, text) = match change {
            Change::Install(id) => (id, format!("mod install {id}")),
            Change::Remove(id) => (id, format!("mod remove {id} --yes")),
            Change::Update(id) => (id, format!("mod update {id}")),
            Change::Enable(id) => (id, format!("mod enable {id}")),
            Change::Disable(id) => (id, format!("mod disable {id}")),
            Change::Set(id, values) => {
                let pairs = values.iter().map(|(key, value)| {
                    let value = match value {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        Value::Bool(b) => b.to_string(),
                        _ => return Err("valor inválido".to_string()),
                    };
                    if key.is_empty() || key.starts_with('-') || !is_plain(key) || !is_plain(&value) { return Err("ajuste inválido".into()) }
                    Ok(format!("{key}={value}"))
                }).collect::<Result<Vec<_>, _>>()?;
                if pairs.is_empty() { return Err("nenhum ajuste".into()) }
                (id, format!("mod settings set {id} {}", pairs.join(" ")))
            }
        };
        if is_id(id) { Ok(text) } else { Err("mod inválido".into()) }
    }).collect()
}

fn read(args: &[&str]) -> Result<Value, String> {
    let program = program().ok_or("missing")?;
    let out = Command::new(program).args(args).arg("--json").stdin(Stdio::null()).creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
    let reply: Value = serde_json::from_slice(&out.stdout).map_err(|_| "O Windhawk não respondeu como esperado.".to_string())?;
    if reply["success"] == true { Ok(reply["data"].clone()) } else { Err(reply["error"]["message"].as_str().unwrap_or("erro no Windhawk").into()) }
}

/// Mods instalados e os ajustes de cada um. "missing" quando não há Windhawk 2.
#[tauri::command]
pub async fn get_mods(window: WebviewWindow) -> Result<Value, String> {
    only_panel(&window)?;
    let list = read(&["mod", "list"])?;
    let mods = list["mods"].as_array().cloned().unwrap_or_default().into_iter().map(|m| {
        let id = m["id"].as_str().unwrap_or_default();
        let settings = read(&["mod", "settings", "get", id]).map(|d| d["settings"].clone()).unwrap_or_default();
        json!({ "id": id, "name": m["name"], "description": m["description"], "enabled": m["enabled"], "update": m["updateAvailable"], "settings": settings })
    });
    Ok(mods.collect())
}

/// Catálogo oficial, só com mods já revisados.
#[tauri::command]
pub async fn get_catalog(window: WebviewWindow) -> Result<Value, String> {
    only_panel(&window)?;
    let list = read(&["repo", "list", "--no-external"])?;
    Ok(list["mods"].as_array().cloned().unwrap_or_default().iter().map(|m| {
        json!({ "id": m["id"], "name": m["metadata"]["name"], "description": m["metadata"]["description"], "users": m["details"]["users"], "rating": m["details"]["rating"] })
    }).collect())
}

/// Aplica tudo com um único pedido de administrador.
#[tauri::command]
pub async fn change_mods(window: WebviewWindow, changes: Vec<Change>) -> Result<(), String> {
    only_panel(&window)?;
    let list = arguments(&changes)?;
    let cli = program().ok_or("missing")?;
    let (file, args) = match list.as_slice() {
        [] => return Ok(()),
        // Uma mudança só: o Windows mostra o nome do próprio Windhawk no pedido.
        [one] => (cli, one.clone()),
        many => {
            let root = env::var_os("SystemRoot").ok_or("pasta do Windows não encontrada")?;
            let steps: Vec<_> = many.iter().map(|a| format!("\"{}\" {a}", cli.display())).collect();
            (PathBuf::from(root).join(r"System32\cmd.exe"), format!("/d /s /c \"{}\"", steps.join(" && ")))
        }
    };
    if args.len() > 7000 { return Err("mudanças demais de uma vez".into()) }
    match elevated(&file, &args)? {
        0 => Ok(()),
        code => Err(format!("O Windhawk recusou a mudança (código {code}).")),
    }
}

fn elevated(file: &std::path::Path, args: &str) -> Result<u32, String> {
    let (file, args) = (HSTRING::from(file.as_os_str()), HSTRING::from(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(if e.code() == ERROR_CANCELLED.to_hresult() { "cancelled".into() } else { e.to_string() });
        }
        let mut code = 1;
        WaitForSingleObject(info.hProcess, INFINITE);
        let read = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        read.map_err(|e| e.to_string())?;
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(v: Value) -> Result<Vec<String>, String> {
        arguments(&serde_json::from_value::<Vec<Change>>(v).unwrap())
    }

    #[test]
    fn builds_commands_and_refuses_injection() {
        let ok = parse(json!([{ "enable": "windows-animations" }, { "set": ["windows-animations", { "a.b[0]": "genie", "c": 360, "d": false }] }])).unwrap();
        assert_eq!(ok, ["mod enable windows-animations", "mod settings set windows-animations a.b[0]=genie c=360 d=false"]);
        for bad in ["x & calc", "--file", "a\"b", "", "..\\x", "a%PATH%"] {
            assert!(parse(json!([{ "install": bad }])).is_err(), "{bad}");
        }
        for bad in ["a b", "x&calc", "a|b", "\"", "%x%", "^", ">f", "a\nb"] {
            assert!(parse(json!([{ "set": ["m", { "k": bad }] }])).is_err(), "{bad}");
            assert!(parse(json!([{ "set": ["m", { bad: "v" }] }])).is_err(), "{bad}");
        }
        assert!(parse(json!([{ "set": ["m", {}] }])).is_err());
    }
}
