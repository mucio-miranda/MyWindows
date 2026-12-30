//! A tela do cérebro: mostra as notas do índice, guarda a decisão no cabeçalho da nota e tira notas de vista.
//! Só as pastas marcadas com `"gerencia": true` em `cerebro.json` podem mudar. Nada é apagado: remover move para `_apagados`.
use crate::{agent, brain::{self, Note, Place}, graph, widgets};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::Mutex,
    thread,
};
use tauri::{AppHandle, Manager, WebviewWindow};
use windows::{core::{w, HSTRING}, Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}};

const TRASH: &str = "_apagados";
const LATER: &str = "a definir";
const STATES: [&str; 7] = ["nova", "revisada", "referencia", "aprovada", "adiada", "em-uso", "descartada"];
const GOALS: [&str; 6] = ["pauta", "ferramenta", "referencia-visual", "formato-e-conteudo", "concorrente", "melhoria"];

#[derive(Serialize)]
pub struct Spot { name: String, manages: bool, count: usize }
#[derive(Serialize)]
pub struct Shelf { places: Vec<Spot>, notes: Vec<Card> }
#[derive(Serialize)]
pub struct Card { id: PathBuf, place: String, folder: String, title: String, about: String, group: String, link: String, head: HashMap<String, String>, pics: usize, read: bool }
#[derive(Deserialize)]
pub struct Change { state: Option<String>, goal: Option<String>, projects: Option<Vec<String>>, themes: Option<Vec<String>> }
#[derive(Clone, Serialize, Deserialize)]
pub struct Moved { from: PathBuf, to: PathBuf }

fn data(window: &WebviewWindow) -> Result<PathBuf, String> {
    if window.label() != widgets::BRAIN { return Err("indisponível nesta janela".into()) }
    agent::folder(window.app_handle()).ok_or_else(|| "sem pasta de dados".into())
}

fn card(n: Note, places: &[Place]) -> Card {
    let root = places.iter().find(|p| p.nome == n.place).map(|p| p.pasta.as_path());
    let folder = root.and_then(|r| n.path.parent()?.strip_prefix(r).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    Card { folder, place: n.place, title: n.title, about: n.about, group: n.group, link: n.link, head: n.head.into_iter().collect(), pics: n.pics.len(), read: n.read, id: n.path }
}

/// A tela só fala de notas que estão no índice: nunca escolhe um caminho qualquer do computador.
fn known(dir: &Path, id: &Path) -> Result<Note, String> {
    brain::index(dir).into_iter().find(|n| n.path == id).ok_or_else(|| "Essa nota não está mais no cérebro.".into())
}

fn owner(places: &[Place], id: &Path) -> Result<Place, String> {
    let place = places.iter().find(|p| id.starts_with(&p.pasta)).ok_or("Essa nota não está mais no cérebro.")?;
    if !place.gerencia { return Err(format!("As notas de \"{}\" são só para leitura aqui.", place.nome)) }
    Ok(place.clone())
}

/// Nomes sem repetição e sem o que quebraria o cabeçalho.
fn names(list: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for p in list {
        let name: String = p.chars().map(|c| if c.is_control() || ",:#\"'[]{}".contains(c) { ' ' } else { c }).collect();
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
        if !name.is_empty() && name.to_lowercase() != LATER && !out.iter().any(|o| o.to_lowercase() == name.to_lowercase()) { out.push(name) }
    }
    out.join(", ")
}

/// Troca só as linhas pedidas do cabeçalho. O resto do texto sai igual, inclusive o fim de linha.
fn stamp(text: &str, set: &[(&str, String)]) -> String {
    let (bom, text) = text.strip_prefix('\u{feff}').map_or(("", text), |t| ("\u{feff}", t));
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let open = format!("---{nl}");
    let split = text.strip_prefix(&open).and_then(|t| t.split_once(&format!("{nl}---")));
    let Some((head, rest)) = split else {
        let head: String = set.iter().map(|(k, v)| format!("{k}: {v}{nl}")).collect();
        return format!("{bom}{open}{head}---{nl}{text}");
    };
    let mut lines: Vec<String> = head.split(nl).map(String::from).collect();
    for (k, v) in set {
        let line = format!("{k}: {v}");
        match lines.iter().position(|l| l.strip_prefix(k).is_some_and(|r| r.starts_with(':'))) { Some(i) => lines[i] = line, None => lines.push(line) }
    }
    format!("{bom}{open}{}{nl}---{rest}", lines.join(nl))
}

/// Uma de cada vez: duas mudanças juntas perderiam uma delas no índice.
static WRITING: Mutex<()> = Mutex::new(());

fn edit(dir: &Path, ids: &[PathBuf], change: &Change) -> Result<Vec<Card>, String> {
    let mut set: Vec<(&str, String)> = Vec::new();
    if let Some(s) = &change.state {
        if !STATES.contains(&s.as_str()) { return Err("situação desconhecida".into()) }
        set.push(("status", s.clone()));
        set.push(("decidido", chrono::Local::now().format("%Y-%m-%d").to_string()));
    }
    if let Some(g) = &change.goal {
        if !GOALS.contains(&g.as_str()) { return Err("destino desconhecido".into()) }
        set.push(("destino", g.clone()));
    }
    if let Some(p) = &change.projects { set.push(("projeto", Some(names(p)).filter(|n| !n.is_empty()).unwrap_or_else(|| LATER.into()))) }
    if let Some(t) = &change.themes { set.push(("tema", names(t))) }
    if set.is_empty() { return Err("Nada para mudar.".into()) }
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let places = brain::places(dir);
    let mut all = brain::index(dir);
    let mut jobs = Vec::new();
    for id in ids {
        if !all.iter().any(|n| n.path == *id) { return Err("Essa nota não está mais no cérebro.".into()) }
        jobs.push((id.clone(), owner(&places, id)?));
    }
    // Numa pasta na nuvem cada nota demora; em paralelo a espera é uma só.
    let (queue, done, failed) = (Mutex::new(jobs), Mutex::new(Vec::new()), Mutex::new(0));
    thread::scope(|s| for _ in 0..brain::HANDS.min(ids.len()) {
        s.spawn(|| loop {
            let Some((id, place)) = queue.lock().unwrap().pop() else { break };
            let saved = (|| {
                let text = String::from_utf8(fs::read(&id).ok()?).ok()?;
                let part = id.with_extension("md.mywindows-tmp");
                if fs::write(&part, stamp(&text, &set)).and_then(|_| fs::rename(&part, &id)).is_err() { let _ = fs::remove_file(&part); return None }
                brain::read(&id, &place, brain::mark(&fs::metadata(&id).ok()?))
            })();
            match saved { Some(n) => done.lock().unwrap().push(n), None => *failed.lock().unwrap() += 1 }
        });
    });
    let (done, failed) = (done.into_inner().unwrap(), failed.into_inner().unwrap());
    if !done.is_empty() {
        for n in &done { if let Some(old) = all.iter_mut().find(|o| o.path == n.path) { *old = n.clone() } }
        brain::save(dir, &all)?;
    }
    if done.is_empty() && failed > 0 { return Err("Não consegui gravar. Veja se a pasta do cérebro está disponível.".into()) }
    Ok(done.into_iter().map(|n| card(n, &places)).collect())
}

/// Move sem escrever por cima: se já existe um com o nome, ganha um número.
fn shift(from: &Path, to: &Path) -> std::io::Result<PathBuf> {
    let (stem, end) = (to.file_stem().unwrap_or_default().to_string_lossy(), to.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    let mut free = to.to_path_buf();
    for i in 2.. { if !free.exists() { break } free = to.with_file_name(format!("{stem} ({i}){end}")); }
    if let Some(up) = free.parent() { fs::create_dir_all(up)? }
    fs::rename(from, &free)?;
    Ok(free)
}

fn remove(dir: &Path, ids: &[PathBuf]) -> Result<Vec<Moved>, String> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let places = brain::places(dir);
    let mut all = brain::index(dir);
    let mut moved = Vec::new();
    for id in ids {
        let place = owner(&places, id)?;
        if !all.iter().any(|n| n.path == *id) { return Err("Essa nota não está mais no cérebro.".into()) }
        let inside = id.strip_prefix(&place.pasta).map_err(|e| e.to_string())?;
        match shift(id, &place.pasta.join(TRASH).join(inside)) {
            Ok(to) => { moved.push(Moved { from: id.clone(), to }); all.retain(|n| n.path != *id) }
            Err(_) if !moved.is_empty() => break,
            Err(_) => return Err("Não consegui mover. Veja se a pasta do cérebro está disponível.".into()),
        }
    }
    brain::save(dir, &all)?;
    Ok(moved)
}

fn restore(dir: &Path, moved: &[Moved]) -> Result<(), String> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let places = brain::places(dir);
    let mut all = brain::index(dir);
    for m in moved {
        let place = owner(&places, &m.from)?;
        let straight = |p: &Path| !p.components().any(|c| c == Component::ParentDir);
        if !m.to.starts_with(place.pasta.join(TRASH)) || !straight(&m.to) || !straight(&m.from) { return Err("Essa nota não saiu daqui.".into()) }
        if m.from.exists() { return Err("Já existe uma nota com esse nome no lugar antigo.".into()) }
        fs::rename(&m.to, &m.from).map_err(|_| "Não consegui trazer de volta. Ela está em _apagados, na pasta do cérebro.")?;
        if let Some(n) = fs::metadata(&m.from).ok().and_then(|f| brain::read(&m.from, &place, brain::mark(&f))) { all.push(n) }
    }
    brain::save(dir, &all)
}

fn body(text: &str) -> &str {
    let text = text.trim_start_matches('\u{feff}');
    if !text.starts_with("---") { return text }
    text.splitn(3, "---").nth(2).unwrap_or(text).trim_start()
}

/// Onde está cada imagem de uma pasta. As notas citam só o nome, como no Obsidian.
fn pictures(root: &Path) -> HashMap<String, PathBuf> {
    fn walk(dir: &Path, all: &mut HashMap<String, PathBuf>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') || name == TRASH { continue }
            if e.file_type().is_ok_and(|t| t.is_dir()) { walk(&e.path(), all) }
            else if [".jpg", ".jpeg", ".png", ".webp", ".gif"].iter().any(|x| name.ends_with(x)) { all.insert(name, e.path()); }
        }
    }
    let mut all = HashMap::new();
    walk(root, &mut all);
    all
}

static PICTURES: Mutex<Option<HashMap<PathBuf, HashMap<String, PathBuf>>>> = Mutex::new(None);

fn picture(place: &Place, name: &str) -> Option<PathBuf> {
    let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    all.get_or_insert_with(HashMap::new).entry(place.pasta.clone()).or_insert_with(|| pictures(&place.pasta)).get(&name.to_lowercase()).cloned()
}

fn shelf(dir: &Path) -> Shelf {
    let (places, notes) = (brain::places(dir), brain::index(dir));
    Shelf {
        places: places.iter().map(|p| Spot { name: p.nome.clone(), manages: p.gerencia, count: notes.iter().filter(|n| n.place == p.nome).count() }).collect(),
        notes: notes.into_iter().map(|n| card(n, &places)).collect(),
    }
}

#[tauri::command]
pub async fn brain_notes(window: WebviewWindow, fresh: bool) -> Result<Shelf, String> {
    let dir = data(&window)?;
    if fresh {
        PICTURES.lock().unwrap_or_else(|e| e.into_inner()).take();
        brain::refresh(&dir)?;
    }
    Ok(shelf(&dir))
}

#[tauri::command]
pub async fn brain_graph(window: WebviewWindow) -> Result<graph::Graph, String> { Ok(graph::draw(&data(&window)?)) }

#[tauri::command]
pub async fn brain_note(window: WebviewWindow, id: PathBuf) -> Result<String, String> {
    known(&data(&window)?, &id)?;
    let text = fs::read(&id).map_err(|_| "Não consegui abrir a nota. Veja se a pasta do cérebro está disponível.")?;
    Ok(body(&String::from_utf8_lossy(&text)).into())
}

#[tauri::command]
pub async fn brain_picture(window: WebviewWindow, id: PathBuf, at: usize) -> Result<tauri::ipc::Response, String> {
    let dir = data(&window)?;
    let note = known(&dir, &id)?;
    let place = brain::places(&dir).into_iter().find(|p| p.nome == note.place).ok_or("pasta desconhecida")?;
    let file = note.pics.get(at).and_then(|n| picture(&place, n)).ok_or("sem imagem")?;
    fs::read(file).map(tauri::ipc::Response::new).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn brain_edit(window: WebviewWindow, ids: Vec<PathBuf>, change: Change) -> Result<Vec<Card>, String> { edit(&data(&window)?, &ids, &change) }

#[tauri::command]
pub async fn brain_remove(window: WebviewWindow, ids: Vec<PathBuf>) -> Result<Vec<Moved>, String> { remove(&data(&window)?, &ids) }

#[tauri::command]
pub async fn brain_restore(window: WebviewWindow, moved: Vec<Moved>) -> Result<(), String> { restore(&data(&window)?, &moved) }

/// Abre a nota no programa de texto do computador.
#[tauri::command]
pub async fn brain_file(window: WebviewWindow, id: PathBuf) -> Result<(), String> {
    known(&data(&window)?, &id)?;
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(id.as_os_str()), None, None, SW_SHOWNORMAL) };
    Ok(())
}

#[tauri::command]
pub async fn brain_open(app: AppHandle) { widgets::open_brain(&app) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_only_the_asked_lines() {
        let set = [("status", "aprovada".to_string()), ("projeto", "A, B".to_string())];
        assert_eq!(stamp("---\ntipo: x\nstatus: nova\n---\n# T\n---\nfim\n", &set), "---\ntipo: x\nstatus: aprovada\nprojeto: A, B\n---\n# T\n---\nfim\n");
        assert_eq!(stamp("---\r\nstatus: nova\r\n---\r\nx\r\n", &set), "---\r\nstatus: aprovada\r\nprojeto: A, B\r\n---\r\nx\r\n");
        assert_eq!(stamp("# T\n", &set[..1]), "---\nstatus: aprovada\n---\n# T\n");
        assert_eq!(names(&["Um".into(), " um ".into(), "Dois\nstatus: x".into(), "a definir".into()]), "Um, Dois status x");
    }

    #[test]
    fn edits_removes_and_brings_back() {
        let dir = std::env::temp_dir().join(format!("cerebro-tela-{}", std::process::id()));
        let (mine, other) = (dir.join("notas"), dir.join("outras"));
        fs::create_dir_all(mine.join("ideias")).unwrap();
        fs::create_dir_all(mine.join("_anexos")).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(mine.join("_anexos/1_0.jpg"), "img").unwrap();
        let (a, b) = (mine.join("ideias").join("a.md"), other.join("b.md"));
        let first = "---\nstatus: nova\nprojeto: a definir\n---\n# Um\n![[1_0.jpg|320]]\n## O que é\nUma coisa.\n";
        fs::write(&a, first).unwrap();
        fs::write(&b, "# Outra\n").unwrap();
        fs::write(dir.join("cerebro.json"), serde_json::json!([{ "nome": "C", "pasta": mine, "gerencia": true }, { "nome": "D", "pasta": other }]).to_string()).unwrap();
        brain::refresh(&dir).unwrap();
        let all = shelf(&dir);
        let one = all.notes.iter().find(|n| n.id == a).unwrap();
        assert_eq!((one.folder.as_str(), one.pics, one.read, one.head["status"].as_str()), ("ideias", 1, true, "nova"));
        assert!(picture(&brain::places(&dir)[0], "1_0.JPG").is_some());

        let to = |p: &[&str]| Change { state: None, goal: None, projects: Some(p.iter().map(|s| s.to_string()).collect()), themes: None };
        let done = edit(&dir, &[a.clone()], &to(&["KC", "F"])).unwrap();
        assert_eq!(done[0].head["projeto"], "KC, F");
        assert_eq!(fs::read_to_string(&a).unwrap(), first.replace("a definir", "KC, F"));
        let theme = |t: &[&str]| Change { state: None, goal: None, projects: Some(vec![]), themes: Some(t.iter().map(|s| s.to_string()).collect()) };
        let done = edit(&dir, &[a.clone()], &theme(&["Roupa"])).unwrap();
        assert_eq!((&*done[0].head["projeto"], &*done[0].head["tema"]), (LATER, "Roupa"));
        assert!(!edit(&dir, &[a.clone()], &theme(&[])).unwrap()[0].head.contains_key("tema"));
        assert!(edit(&dir, &[b.clone()], &to(&["X"])).is_err() && fs::read_to_string(&b).unwrap() == "# Outra\n");
        assert!(edit(&dir, &[dir.join("cerebro.json")], &to(&["X"])).is_err());

        let gone = remove(&dir, &[a.clone()]).unwrap();
        assert!(!a.exists() && gone[0].to.starts_with(mine.join(TRASH)) && shelf(&dir).notes.len() == 1);
        assert!(remove(&dir, &[b.clone()]).is_err() && b.exists());
        restore(&dir, &gone).unwrap();
        assert!(a.exists() && shelf(&dir).notes.len() == 2);
        // Depois de mudar pela tela, o vigia não tem nada para reler.
        let before = brain::index(&dir);
        brain::refresh(&dir).unwrap();
        assert!(brain::index(&dir).iter().all(|n| before.contains(n)));
        fs::remove_dir_all(&dir).unwrap();
    }
}
