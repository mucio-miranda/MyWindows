//! As listas do cérebro: guardar algo já catalogado, sem repetir, e achar cada item na busca.
//! São arquivos de texto na pasta `Listas` do lugar que o cérebro pode mudar. A versão anterior fica em `listas-antes`.
use crate::{agent, brain::{self, Note, Place}};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

const SHELF: &str = "Listas";
/// Colunas que dizem o que a coisa é, na ordem em que valem.
const ABOUT: [&str; 6] = ["oquefaz", "paraque", "oqueensina", "oquefica", "assunto", "oquee"];

struct List { name: String, path: PathBuf, place: Place, text: String }

fn read(path: &Path) -> Result<String, String> {
    fs::read(path).ok().and_then(|t| String::from_utf8(t).ok()).ok_or_else(|| "Não consegui ler as listas. Veja se a pasta do cérebro está disponível.".into())
}

fn lists(dir: &Path) -> Result<Vec<List>, String> {
    let place = brain::places(dir).into_iter().find(|p| p.gerencia).ok_or("O cérebro ainda não tem uma pasta que eu possa mudar.")?;
    let files = fs::read_dir(place.pasta.join(SHELF)).map_err(|_| "Não encontrei as listas. Veja se a pasta do cérebro está disponível.")?;
    let mut all = Vec::new();
    for path in files.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md"))) {
        all.push(List { name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), text: read(&path)?, place: place.clone(), path });
    }
    all.sort_by(|a, b| a.name.cmp(&b.name));
    if all.is_empty() { Err("Não há nenhuma lista no cérebro.".into()) } else { Ok(all) }
}

/// Nome, primeira linha e a linha depois da última de cada parte da lista.
fn sections(lines: &[&str]) -> Vec<(String, usize, usize)> {
    let starts: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.starts_with("## ")).map(|(i, _)| i).collect();
    starts.iter().enumerate().map(|(n, &i)| (lines[i][3..].trim().to_string(), i + 1, starts.get(n + 1).copied().unwrap_or(lines.len()))).collect()
}

fn cells(line: &str) -> Vec<&str> {
    let line = line.trim();
    line.strip_prefix('|').unwrap_or(line).trim_end_matches('|').split('|').map(str::trim).collect()
}

fn ruler(line: &str) -> bool { line.starts_with('|') && line.contains("---") && line.chars().all(|c| "|-: ".contains(c)) }

/// Uma linha só, sem o que quebraria a tabela ou o link.
fn tidy(text: &str, most: usize) -> String {
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else if c == '|' { '/' } else { c }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

fn address(text: &str) -> Result<String, String> {
    if text.is_empty() { return Ok(String::new()) }
    let whole = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
    let url = tauri::Url::parse(&whole).ok().filter(|u| ["http", "https"].contains(&u.scheme()) && u.username().is_empty() && u.password().is_none() && u.host_str().is_some_and(|h| h.contains('.')) && whole.len() < 1000);
    Ok(url.ok_or("O link não é de um site.")?.to_string().replace('(', "%28").replace(')', "%29").replace('|', "%7C"))
}

/// O mesmo endereço escrito de outro jeito: sem www, sem marcas de quem compartilhou e com o post do Instagram num formato só.
fn same(link: &str) -> Option<String> {
    let url = tauri::Url::parse(link).ok()?;
    let host = url.host_str()?.trim_start_matches("www.").to_lowercase();
    let mut path = url.path().trim_end_matches('/').trim_end_matches(".git").to_string();
    if host == "instagram.com" { path = path.replace("/reels/", "/p/").replace("/reel/", "/p/") }
    if host == "github.com" { path = path.to_lowercase() }
    let query: Vec<_> = url.query_pairs().filter(|(k, _)| !k.starts_with("utm_") && !["igsh", "igshid", "fbclid", "gclid", "si", "ref"].contains(&&**k)).map(|(k, v)| format!("{k}={v}")).collect();
    Some(format!("{host}{path}?{}", query.join("&")))
}

fn links(line: &str) -> impl Iterator<Item = &str> {
    line.split("](").skip(1).filter_map(|t| t.split(')').next()).filter(|l| l.starts_with("http"))
}

/// O nome do item, na primeira coluna ou no começo em negrito.
fn title(line: &str) -> Option<String> {
    let first = if line.starts_with('|') { cells(line).first()?.to_string() } else { line.strip_prefix("- ")?.strip_prefix("**")?.split("**").next()?.to_string() };
    Some(brain::clean(&first).trim_end_matches(':').to_string()).filter(|t| !t.is_empty())
}

struct Item { name: String, link: String, about: String, more: Vec<(String, String)> }

impl Item {
    fn row(&self, columns: &[&str]) -> String {
        let keys: Vec<String> = columns.iter().map(|c| agent::plain(c)).collect();
        let about = ABOUT.iter().find_map(|a| keys.iter().skip(1).position(|k| k.starts_with(*a))).map_or(1, |i| i + 1);
        let row: Vec<String> = keys.iter().enumerate().map(|(i, k)| {
            if i == 0 { return self.named() }
            if let Some((_, v)) = self.more.iter().find(|(name, _)| name == k) { return v.clone() }
            if i == about { self.about.clone() } else { String::new() }
        }).collect();
        format!("| {} |", row.join(" | "))
    }

    fn named(&self) -> String { if self.link.is_empty() { self.name.clone() } else { format!("[{}]({})", self.name, self.link) } }

    fn bullet(&self) -> String {
        let more: String = self.more.iter().filter(|(_, v)| !v.is_empty()).map(|(_, v)| format!(" {}{}", v, if v.ends_with(['.', '!', '?']) { "" } else { "." })).collect();
        let about = if self.about.is_empty() || more.is_empty() || self.about.ends_with(['.', '!', '?']) { self.about.clone() } else { format!("{}.", self.about) };
        if about.is_empty() && more.is_empty() { return format!("- **{}**", self.named()) }
        format!("- **{}:** {}", self.named(), (about + &more).trim_start())
    }
}

fn columns<'a>(lines: &[&'a str], from: usize, to: usize) -> Option<Vec<&'a str>> {
    (from + 1..to).rev().find(|&i| ruler(lines[i])).map(|i| cells(lines[i - 1]))
}

/// O texto da lista com o item no fim da parte certa. O resto sai igual, inclusive o fim de linha.
fn insert(text: &str, section: &str, fresh: bool, item: &Item) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let whole = text.replace("\r\n", "\n");
    let lines: Vec<&str> = whole.trim_end().split('\n').collect();
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    if fresh {
        out.extend([String::new(), format!("## {section}"), item.bullet()]);
    } else if let Some((_, from, to)) = sections(&lines).into_iter().find(|p| p.0 == section) {
        let table = columns(&lines, from, to);
        let last = |mine: &dyn Fn(&str) -> bool| (from..to).rev().find(|&i| mine(lines[i]));
        let at = if table.is_some() { last(&|l| l.starts_with('|')) } else { last(&|l| l.starts_with("- ") || l.starts_with("  ")) };
        let at = at.or_else(|| last(&|l| !l.trim().is_empty())).map_or(from, |i| i + 1);
        out.insert(at, table.map_or_else(|| item.bullet(), |c| item.row(&c)));
    }
    out.join(nl) + nl
}

/// Onde isso já está guardado, se estiver.
fn already(all: &[List], item: &Item) -> Option<String> {
    let (name, link) = (agent::plain(&item.name), same(&item.link));
    all.iter().find_map(|l| {
        let lines: Vec<&str> = l.text.lines().collect();
        sections(&lines).into_iter().find_map(|(part, from, to)| lines[from..to].iter().enumerate().find(|(i, line)| {
            let header = lines.get(from + i + 1).is_some_and(|n| ruler(n));
            !header && (title(line).is_some_and(|t| agent::plain(&t) == name) || link.is_some() && links(line).any(|k| same(k) == link))
        }).map(|(_, line)| format!("Já estava em {} > {part}: {}", l.name, brain::clean(line.trim_matches('|')))))
    })
}

fn options(all: &[List]) -> String {
    all.iter().map(|l| {
        let lines: Vec<&str> = l.text.lines().collect();
        let parts: Vec<_> = sections(&lines).into_iter().map(|(n, from, to)| match columns(&lines, from, to) { Some(c) => format!("{n} ({})", c[1..].join(", ")), None => n }).collect();
        format!("- {}: {}", l.name, parts.join("; "))
    }).collect::<Vec<_>>().join("\n")
}

/// Guarda um item: `lista`, `secao`, `nome`, `descricao`, `link`, `campos` por nome de coluna e `criar_secao`.
pub fn add(dir: &Path, a: &Value) -> Result<String, String> {
    let text = |k: &str, most| tidy(a[k].as_str().unwrap_or_default(), most);
    let all = lists(dir)?;
    let more = a["campos"].as_object().into_iter().flatten().map(|(k, v)| (agent::plain(k), tidy(v.as_str().unwrap_or(&v.to_string()), 400))).collect();
    let item = Item { name: text("nome", 120).replace(['[', ']', '*'], ""), link: address(&text("link", 1000))?, about: text("descricao", 500), more };
    if agent::plain(&item.name).is_empty() { return Err(format!("Faltou o nome. As listas e as partes delas, com as colunas:\n{}", options(&all))) }
    if let Some(there) = already(&all, &item) { return Ok(there) }
    let choose = |e: String| format!("{e} Escolha entre as listas e as partes delas:\n{}", options(&all));
    let wanted = text("lista", 120);
    if wanted.is_empty() { return Err(choose("Faltou dizer a lista.".into())) }
    let list = agent::pick(&all, |l| &l.name, &wanted).map_err(|e| choose(format!("Lista: {e}")))?;
    let lines: Vec<&str> = list.text.lines().collect();
    let parts: Vec<String> = sections(&lines).into_iter().map(|p| p.0).collect();
    let asked = text("secao", 80).trim_start_matches('#').trim().to_string();
    if asked.is_empty() { return Err(choose(format!("Faltou dizer a parte de {}.", list.name))) }
    let (part, fresh) = match agent::pick(&parts, |p| p, &asked) {
        Ok(p) => (p.clone(), false),
        Err(_) if a["criar_secao"] == true && !agent::plain(&asked).is_empty() && !parts.iter().any(|p| agent::plain(p) == agent::plain(&asked)) => (asked, true),
        Err(e) => return Err(choose(format!("Parte da lista: {e}"))),
    };
    let new = insert(&list.text, &part, fresh, &item);
    let shelf = dir.join("listas-antes");
    fs::create_dir_all(&shelf).and_then(|_| fs::write(shelf.join(format!("{}.md", list.name)), &list.text)).map_err(|e| e.to_string())?;
    // Quem mudou a lista neste meio-tempo não pode perder o que escreveu.
    if read(&list.path)? != list.text { return Err("A lista mudou enquanto eu guardava. Tente de novo.".into()) }
    let spare = list.path.with_extension("md.mywindows-tmp");
    if fs::write(&spare, &new).and_then(|_| fs::rename(&spare, &list.path)).is_err() { let _ = fs::remove_file(&spare); return Err("Não consegui gravar. Veja se a pasta do cérebro está disponível.".into()) }
    let _ = brain::again(dir, &list.path, &list.place);
    Ok(format!("Guardado em {} > {part}: {}.", list.name, item.name))
}

/// Cada linha de uma lista vira uma nota na busca. As que só apontam para outra nota ficam de fora: ela já é achada.
pub fn spread(notes: Vec<Note>) -> Vec<Note> {
    notes.into_iter().flat_map(|n| {
        if n.head.get("tipo").is_none_or(|t| t != "lista") { return vec![n] }
        let lines: Vec<&str> = n.text.lines().collect();
        let mut out: Vec<Note> = Vec::new();
        for (part, from, to) in sections(&lines) {
            let mut mine = false;
            for i in from..to {
                let line = lines[i];
                if line.starts_with("  ") && mine {
                    if let Some(last) = out.last_mut() { last.about += &format!(" {}", brain::clean(line.trim())); last.text += line }
                    continue;
                }
                mine = false;
                let row = line.starts_with('|');
                if !(row || line.starts_with("- ")) || ruler(line) || lines.get(i + 1).is_some_and(|l| ruler(l)) || line.starts_with("| [[") { continue }
                let all = brain::clean(line);
                let name = title(line).unwrap_or_else(|| all.chars().take(70).collect());
                let about = if row { cells(line)[1..].iter().filter(|c| !c.is_empty()).map(|c| brain::clean(c)).collect::<Vec<_>>().join(" · ") } else { all.strip_prefix(&name).unwrap_or(&all).trim_start_matches([':', ' ']).to_string() };
                let link = links(line).next().unwrap_or_default().to_string();
                out.push(Note { title: name, about, link, group: format!("{} > {part}", n.title), text: all, path: n.path.clone(), place: n.place.clone(), own: n.own, ..Default::default() });
                mine = true;
            }
        }
        if out.is_empty() { vec![n] } else { out }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TOOLS: &str = "---\r\ntipo: lista\r\n---\r\n# Ferramentas\r\n\r\n## Vídeo\r\n\r\n| Ferramenta | O que faz | Para nós | Situação |\r\n|---|---|---|---|\r\n| [Corta](https://github.com/A/corta) | Corta vídeo | Kit | Avaliar |\r\n\r\n## Ideias\r\n- **Uma:** boa\r\n  - detalhe\r\n\r\n## Fim\r\nTexto.\r\n";

    fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("listas-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("notas").join(SHELF)).unwrap();
        fs::write(dir.join("notas").join(SHELF).join("Ferramentas.md"), TOOLS).unwrap();
        fs::write(dir.join("cerebro.json"), json!([{ "nome": "C", "pasta": dir.join("notas"), "gerencia": true }]).to_string()).unwrap();
        brain::refresh(&dir).unwrap();
        dir
    }

    #[test]
    fn saves_in_the_right_place_and_changes_nothing_else() {
        let dir = place("guarda");
        let path = dir.join("notas").join(SHELF).join("Ferramentas.md");
        let said = add(&dir, &json!({ "lista": "ferramentas", "secao": "video", "nome": "Nova | x", "descricao": "Faz\nisso", "link": "nova.com/a(b)", "campos": { "Situação": "Testar", "Para nós": "Site" } })).unwrap();
        assert_eq!(said, "Guardado em Ferramentas > Vídeo: Nova / x.");
        let row = "| [Nova / x](https://nova.com/a%28b%29) | Faz isso | Site | Testar |\r\n";
        let one = TOOLS.replace("Kit | Avaliar |\r\n", &format!("Kit | Avaliar |\r\n{row}"));
        assert_eq!(fs::read_to_string(&path).unwrap(), one);
        assert_eq!(fs::read_to_string(dir.join("listas-antes/Ferramentas.md")).unwrap(), TOOLS);
        add(&dir, &json!({ "lista": "Ferramentas", "secao": "Ideias", "nome": "Outra", "descricao": "Serve" })).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), one.replace("  - detalhe\r\n", "  - detalhe\r\n- **Outra:** Serve\r\n"));
        assert!(brain::search(&dir, "nova site", 3, false).unwrap().contains("Link: https://nova.com"), "já aparece na busca");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn never_repeats_and_explains_what_is_missing() {
        let dir = place("repete");
        let path = dir.join("notas").join(SHELF).join("Ferramentas.md");
        for a in [json!({ "nome": "CORTA", "lista": "x" }), json!({ "nome": "Outro nome", "link": "http://www.github.com/a/Corta/?utm_source=x" }), json!({ "nome": "uma" })] {
            assert!(add(&dir, &a).unwrap().starts_with("Já estava em Ferramentas > "), "{a}");
        }
        assert!(add(&dir, &json!({ "nome": "N" })).unwrap_err().starts_with("Faltou dizer a lista."));
        assert!(add(&dir, &json!({ "nome": "N", "lista": "Ferramentas" })).unwrap_err().starts_with("Faltou dizer a parte"));
        assert!(add(&dir, &json!({ "nome": "N", "lista": "nada" })).unwrap_err().contains("Vídeo (O que faz, Para nós, Situação)"));
        assert!(add(&dir, &json!({ "nome": "N", "lista": "Ferramentas", "secao": "Música" })).unwrap_err().contains("Ideias"));
        assert!(add(&dir, &json!({ "nome": "N", "link": "javascript:alert(1)" })).is_err() && add(&dir, &json!({ "nome": " * " })).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), TOOLS);
        add(&dir, &json!({ "nome": "N", "lista": "Ferramentas", "secao": "Música", "criar_secao": true })).unwrap();
        assert!(fs::read_to_string(&path).unwrap().ends_with("Texto.\r\n\r\n## Música\r\n- **N**\r\n"));
        assert_eq!(same("https://www.instagram.com/reel/Ab1/?igsh=2"), same("https://instagram.com/p/Ab1"));
        assert_ne!(same("https://youtube.com/watch?v=a"), same("https://youtube.com/watch?v=b"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_the_item_and_not_the_whole_list() {
        let dir = place("busca");
        let got = brain::search(&dir, "cortar vídeo", 3, false).unwrap();
        assert!(got.contains("- Corta [C: Ferramentas > Vídeo]") && got.contains("Link: https://github.com/A/corta") && !got.contains("- Ferramentas ["), "{got}");
        assert!(brain::search(&dir, "detalhe", 3, false).unwrap().contains("- Uma ["));
        fs::remove_dir_all(&dir).unwrap();
    }
}
