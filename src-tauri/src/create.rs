//! Projeto novo: a pasta com guia, ideia, git local e ficha, pronta para a primeira sessão.
//! Os tipos ficam em `novo-projeto.json`, na pasta de dados do Sherex. Nada que já existe é trocado.
use crate::agent;
use chrono::Local;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, env, fs, os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command};

const NO_WINDOW: u32 = 0x0800_0000;
const IDEA: &str = "documentos/ideia.md";

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Kind {
    /// O que é, para o Sherex escolher o tipo certo.
    sobre: String,
    /// Subpasta de projetos parecidos, como `Sites`.
    grupo: String,
    pastas: Vec<String>,
    /// Qual das pastas guarda o código e ganha um git local.
    git: String,
    onde_salva: String,
    conferir: String,
    cuidado: String,
    /// Skills que não servem a este tipo e ficam fora da lista das sessões.
    skills_fora: Vec<String>,
    /// Este tipo nasce por outro caminho: o que fazer no lugar.
    encaminhar: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Model { pasta: PathBuf, fichas: PathBuf, regras: Vec<String>, tipos: BTreeMap<String, Kind> }

fn model(dir: &Path) -> Result<Model, String> {
    let mut m: Model = match fs::read_to_string(dir.join("novo-projeto.json")) {
        Ok(t) => serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("O arquivo novo-projeto.json tem um erro: {e}."))?,
        Err(_) => Model::default(),
    };
    if m.pasta.as_os_str().is_empty() { m.pasta = PathBuf::from(env::var_os("USERPROFILE").ok_or("Não achei a pasta da pessoa.")?).join("Documents").join("Projetos") }
    if m.tipos.is_empty() {
        let dirs = |d: &[&str]| d.iter().map(|s| s.to_string()).collect();
        m.tipos.insert("código".into(), Kind { sobre: "site, app ou script".into(), pastas: dirs(&["codigo", "material", "documentos"]), git: "codigo".into(), ..Default::default() });
        m.tipos.insert("conteúdo".into(), Kind { sobre: "texto, arte, vídeo ou estudo".into(), pastas: dirs(&["material", "documentos"]), ..Default::default() });
    }
    Ok(m)
}

/// Os tipos, para a descrição da ferramenta.
pub fn kinds(dir: &Path) -> Vec<(String, String)> { model(dir).map(|m| m.tipos.into_iter().map(|(k, v)| (k, v.sobre)).collect()).unwrap_or_default() }

/// Um nome de pasta que o Windows aceita, escrito como a pessoa disse.
fn folder(name: &str) -> Result<String, String> {
    let name: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect::<String>();
    let name = name.trim_matches(['.', ' ', '_']).to_string();
    let base = name.split('.').next().unwrap_or_default().trim().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&&*base) || base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.ends_with(|c: char| c.is_ascii_digit());
    if agent::plain(&name).is_empty() || device { Err("Esse nome não serve para uma pasta.".into()) } else { Ok(name) }
}

fn line(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ") }

fn guide(name: &str, about: &str, kind: &Kind, rules: &[String]) -> String {
    let mut t = format!("# {name}\n\n{about}\n\n**Antes de começar:** leia `{IDEA}`, a ideia como foi contada.\n\n## Onde salva\n");
    if !kind.onde_salva.is_empty() { t += &format!("- {}\n", kind.onde_salva) }
    for p in &kind.pastas {
        t += &match p.as_str() {
            "codigo" => "- Código: `codigo`, com git só neste computador até haver ok para publicar.\n".to_string(),
            "material" => "- Arte, foto, vídeo e rascunho: `material/AAAA-MM-DD nome`, fora do git.\n".into(),
            "documentos" => "- Ideia, plano, pesquisa e decisão: `documentos`.\n".into(),
            other => format!("- `{other}`\n"),
        };
    }
    t += &format!("\n## Conferir\n{}\n", if kind.conferir.is_empty() { "Ainda não definido. Preencher quando houver o que testar." } else { &kind.conferir });
    if !kind.cuidado.is_empty() || !rules.is_empty() {
        t += "\n## Regras\n";
        for r in rules.iter().chain(Some(&kind.cuidado).filter(|c| !c.is_empty())) { t += &format!("- {r}\n") }
    }
    t
}

fn card(name: &str, about: &str, kind: &Kind, place: &Path) -> String {
    let saves = if kind.onde_salva.is_empty() { "no PC, nas pastas do projeto. O guia diz o que vai em cada uma." } else { &kind.onde_salva };
    format!("# {name}\n\n**O que é:** {about}\n**Pasta:** `{}`.\n**Onde salva:** {saves}\n**Onde trabalhar:** terminal, nessa pasta.\n**Leia antes:** `CLAUDE.md` e `{IDEA}`.\n**Como está:** criado em {}, ainda no plano.\n", place.display(), Local::now().format("%d/%m/%Y"))
}

fn fill(at: &Path, name: &str, about: &str, idea: &str, kind: &Kind, rules: &[String]) -> std::io::Result<()> {
    for p in kind.pastas.iter().map(String::as_str).chain(["documentos"]) { fs::create_dir_all(at.join(p))? }
    fs::write(at.join("CLAUDE.md"), guide(name, about, kind, rules))?;
    fs::write(at.join(IDEA), format!("# A ideia\n\nContada em {}.\n\n{}\n", Local::now().format("%d/%m/%Y"), idea.trim()))?;
    if !kind.skills_fora.is_empty() {
        let off: BTreeMap<_, _> = kind.skills_fora.iter().map(|s| (s, "off")).collect();
        fs::create_dir_all(at.join(".claude"))?;
        fs::write(at.join(".claude/settings.json"), serde_json::to_string_pretty(&json!({ "skillOverrides": off })).unwrap_or_default() + "\n")?;
    }
    if !kind.git.is_empty() { fs::write(at.join(&kind.git).join(".gitignore"), "node_modules/\ndist/\n.env*\n!.env.example\n*.log\n.claude/settings.local.json\n")? }
    Ok(())
}

pub struct Made { pub name: String, pub place: PathBuf, pub said: String }

/// Cria o projeto: `nome`, `tipo`, `sobre` em uma frase e `ideia` por inteiro.
pub fn make(dir: &Path, a: &Value) -> Result<Made, String> {
    let text = |k: &str| a[k].as_str().unwrap_or_default().trim().to_string();
    let m = model(dir)?;
    let kinds: Vec<_> = m.tipos.iter().collect();
    let (_, kind) = agent::pick(&kinds, |k| k.0.as_str(), &text("tipo")).map_err(|_| format!("Escolha o tipo: {}.", m.tipos.iter().map(|(k, v)| format!("{k} ({})", v.sobre)).collect::<Vec<_>>().join(", ")))?;
    if !kind.encaminhar.is_empty() { return Err(format!("Este tipo não nasce por aqui. {}", kind.encaminhar)) }
    let (name, about, idea) = (folder(&text("nome"))?, line(&text("sobre")), text("ideia"));
    if about.is_empty() || idea.is_empty() { return Err("Falta dizer o que é o projeto: `sobre` em uma frase e `ideia` com tudo o que a pessoa explicou.".into()) }
    let inside = |p: &str| !p.is_empty() && Path::new(p).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    if !kind.pastas.iter().chain([&kind.grupo, &kind.git]).all(|p| p.is_empty() || inside(p)) || !kind.git.is_empty() && !kind.pastas.contains(&kind.git) { return Err("O arquivo novo-projeto.json tem uma pasta que não vale.".into()) }
    if let Some(p) = agent::known(dir, &name) { return Err(format!("Já existe um projeto com esse nome, em {}.", p.display())) }
    let shelf = m.pasta.join(&kind.grupo);
    let place = shelf.join(&name);
    if place.exists() { return Err(format!("A pasta {} já existe. Não mexi nela.", place.display())) }
    // Nasce com outro nome e só aparece inteira.
    let part = shelf.join(format!(".novo-{}", std::process::id()));
    fs::create_dir_all(&shelf).and_then(|_| fs::create_dir(&part)).map_err(|e| format!("Não consegui criar a pasta: {e}."))?;
    if let Err(e) = fill(&part, &name, &about, &idea, kind, &m.regras).and_then(|_| fs::rename(&part, &place)) {
        let _ = fs::remove_dir_all(&part);
        return Err(format!("Não consegui criar a pasta: {e}."));
    }
    let mut missing = Vec::new();
    if !kind.git.is_empty() && !Command::new("git").args(["init", "-q", "-b", "main"]).current_dir(place.join(&kind.git)).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success()) { missing.push("o git") }
    if !m.fichas.as_os_str().is_empty() {
        let path = m.fichas.join(format!("{}.md", name.to_lowercase().replace(' ', "-")));
        let new = fs::File::options().write(true).create_new(true).open(&path).and_then(|mut f| std::io::Write::write_all(&mut f, card(&name, &about, kind, &place).as_bytes()));
        if new.is_err() { missing.push("a ficha") }
    }
    if agent::enlist(dir, &name, &place, &about).is_err() { missing.push("a entrada na lista de projetos") }
    let said = format!("{name} criado em {}.{}", place.display(), if missing.is_empty() { String::new() } else { format!(" Faltou {}.", missing.join(" e ")) });
    Ok(Made { name, place, said })
}

/// O começo do trabalho, para a primeira sessão do projeto.
pub fn start(name: &str) -> String {
    format!("Projeto novo: {name}. Leia o CLAUDE.md e {IDEA}.\n\n1. Procure no cérebro (skill `cerebro`, se existir) ferramentas, referências e projetos parecidos que ajudem.\n2. Escreva um plano curto em documentos/plano.md: o que fica pronto primeiro, as etapas e o que ainda falta decidir.\n3. Mostre o plano e espere o ok antes de construir. Nada público, pago ou enviado a alguém sem ok.\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("projeto-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("fichas")).unwrap();
        fs::write(dir.join("projetos.json"), "[{\"nome\":\"Antigo\",\"pasta\":\"C:\\\\antigo\"}]").unwrap();
        fs::write(dir.join("novo-projeto.json"), json!({ "pasta": dir.join("Projetos"), "fichas": dir.join("fichas"), "regras": ["Uma regra."], "tipos": {
            "site": { "sobre": "página", "grupo": "Sites", "pastas": ["codigo", "material"], "git": "codigo", "skills_fora": ["x"], "cuidado": "Outra." },
            "cliente": { "sobre": "da agência", "encaminhar": "Use a outra skill." }, "ruim": { "pastas": ["../fora"] } } }).to_string()).unwrap();
        dir
    }
    fn ask(name: &str, kind: &str) -> Value { json!({ "nome": name, "tipo": kind, "sobre": "Um site\nde teste", "ideia": "Tudo o que foi dito." }) }

    #[test]
    fn makes_a_whole_project_once() {
        let dir = data("cria");
        let made = make(&dir, &ask("Padaria: São João", "site")).unwrap();
        let at = dir.join("Projetos/Sites/Padaria São João");
        assert_eq!((made.name.as_str(), &made.place), ("Padaria São João", &at));
        let read = |p: &str| fs::read_to_string(at.join(p)).unwrap();
        assert!(read("CLAUDE.md").contains("Um site de teste") && read("CLAUDE.md").contains("- Uma regra.\n- Outra.\n") && read(IDEA).contains("Tudo o que foi dito."));
        assert!(read(".claude/settings.json").contains("\"x\": \"off\"") && read("codigo/.gitignore").contains(".env") && at.join("material").is_dir());
        assert!(at.join("codigo/.git").is_dir(), "{}", made.said);
        assert!(fs::read_to_string(dir.join("fichas/padaria-são-joão.md")).unwrap().contains("ainda no plano"));
        assert_eq!(agent::known(&dir, "padaria sao joao"), Some(at.clone()));
        assert!(agent::known(&dir, "Antigo").is_some(), "os outros continuam na lista");
        assert!(make(&dir, &ask("padaria sao joao", "site")).is_err());
        assert_eq!(fs::read_dir(dir.join("Projetos/Sites")).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_what_it_should_not_touch() {
        let dir = data("recusa");
        fs::create_dir_all(dir.join("Projetos/Sites/Feito")).unwrap();
        for (name, kind, why) in [("Feito", "site", "já existe"), ("Antigo", "site", "Já existe"), ("Novo", "cliente", "outra skill"), ("Novo", "nada", "Escolha o tipo"), ("Novo", "ruim", "não vale"), ("..", "site", "não serve"), ("con", "site", "não serve")] {
            assert!(make(&dir, &ask(name, kind)).err().unwrap().contains(why), "{name} {kind}");
        }
        assert!(make(&dir, &json!({ "nome": "Novo", "tipo": "site" })).err().unwrap().contains("Falta dizer"));
        assert_eq!(fs::read_dir(dir.join("Projetos/Sites/Feito")).unwrap().count(), 0);
        assert_eq!(folder("..\\..\\fora").unwrap(), "fora");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn works_without_settings() {
        let dir = env::temp_dir().join("sem-configuracao");
        assert_eq!(kinds(&dir).len(), 2);
    }
}
