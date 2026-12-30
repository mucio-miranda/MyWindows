//! O cérebro visto como rede: cada projeto, lista, parte de lista, item e anotação é um ponto.
//! Só lê o índice e a lista de projetos. Os posts guardados ficam de fora: o que vale deles está nas listas.
use crate::{agent, brain::{self, Note}, lists};
use serde::Serialize;
use std::{collections::HashMap, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind { Project, List, Part, Item, Note }

#[derive(Serialize)]
pub struct Dot { kind: Kind, name: String, about: String, link: String, /** Nota que se abre a partir do ponto. */ file: Option<PathBuf>, /** Posição do ponto da lista a que ele pertence. */ list: Option<usize> }
#[derive(Default, Serialize)]
pub struct Graph { dots: Vec<Dot>, ties: Vec<(usize, usize)> }

impl Graph {
    fn add(&mut self, dot: Dot, to: Option<usize>) -> usize {
        self.dots.push(dot);
        let at = self.dots.len() - 1;
        if let Some(to) = to { self.tie(to, at) }
        at
    }
    fn tie(&mut self, a: usize, b: usize) {
        if a != b && !self.ties.contains(&(a, b)) && !self.ties.contains(&(b, a)) { self.ties.push((a, b)) }
    }
}

/// Os projetos citados num texto. O nome mais longo vale primeiro: "Site Alfa" não conta também como "Alfa".
fn cited(text: &str, names: &[(String, usize)]) -> Vec<usize> {
    let words = |t: &str| format!(" {} ", t.split(|c: char| !c.is_alphanumeric()).map(agent::plain).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let mut text = words(text);
    let mut found = Vec::new();
    for (name, at) in names {
        let name = words(name);
        if name.trim().len() > 3 && text.contains(&name) { found.push(*at); text = text.replace(&name, " · ") }
    }
    found
}

/// `projects`: nome, assunto e, quando fica dentro de outro, o nome dele.
fn build(notes: Vec<Note>, mut projects: Vec<(String, String, Option<String>)>) -> Graph {
    // Um projeto que também tem uma pasta dentro de outro é o mesmo ponto, com o nome de fora.
    projects.sort_by_key(|(.., up)| up.is_some());
    let mut g = Graph::default();
    let mut by: HashMap<String, usize> = HashMap::new();
    for (name, about, _) in &projects {
        if by.contains_key(&agent::plain(name)) { continue }
        let at = g.add(Dot { kind: Kind::Project, name: name.clone(), about: about.clone(), link: String::new(), file: None, list: None }, None);
        by.insert(agent::plain(name), at);
    }
    for (name, _, up) in &projects { if let (Some(&a), Some(&b)) = (up.as_ref().and_then(|u| by.get(&agent::plain(u))), by.get(&agent::plain(name))) { g.tie(a, b) } }
    let mut names: Vec<(String, usize)> = projects.iter().filter_map(|(n, ..)| Some((n.clone(), *by.get(&agent::plain(n))?))).collect();
    names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    // "Alfa 2027" é parente de "Alfa".
    for (name, at) in &names { for to in cited(name, &names.iter().filter(|(_, x)| x != at).cloned().collect::<Vec<_>>()) { g.tie(to, *at) } }

    let (shelves, rest): (Vec<_>, Vec<_>) = notes.into_iter().partition(|n| n.head.get("tipo").is_some_and(|t| t == "lista"));
    for shelf in shelves {
        let (title, path) = (shelf.title.clone(), shelf.path.clone());
        let top = g.add(Dot { kind: Kind::List, name: title.clone(), about: shelf.about.clone(), link: String::new(), file: Some(path.clone()), list: None }, None);
        g.dots[top].list = Some(top);
        let mut parts: HashMap<String, usize> = HashMap::new();
        for item in lists::spread(vec![shelf]) {
            // Uma lista sem itens volta inteira: não vira item dela mesma.
            let Some(part) = item.group.strip_prefix(&format!("{title} > ")).map(str::to_string) else { continue };
            let up = *parts.entry(part.clone()).or_insert_with(|| g.add(Dot { kind: Kind::Part, name: part, about: String::new(), link: String::new(), file: Some(path.clone()), list: Some(top) }, Some(top)));
            let at = g.add(Dot { kind: Kind::Item, name: item.title, about: item.about, link: item.link, file: Some(path.clone()), list: Some(top) }, Some(up));
            for p in cited(&item.text, &names) { g.tie(p, at) }
        }
    }
    // Anotações: a ficha e a memória de cada projeto. O índice de uma memória só repete os nomes das outras.
    for n in rest {
        let file = n.path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        if n.head.contains_key("tipo") || ["memory", "readme", "skill"].contains(&file.as_str()) { continue }
        let mut to = cited(&n.place, &names);
        to.extend(by.get(&agent::plain(&n.title)));
        if to.is_empty() { to = cited(&format!("{} {}", n.title, n.group), &names) }
        if to.is_empty() { continue }
        let at = g.add(Dot { kind: Kind::Note, name: n.title, about: if n.about.is_empty() { n.group } else { n.about }, link: n.link, file: Some(n.path), list: None }, None);
        for p in to { g.tie(p, at) }
    }
    g
}

pub fn draw(dir: &Path) -> Graph { build(brain::index(dir), agent::listed(dir)) }

#[cfg(test)]
mod tests {
    use super::*;

    fn note(place: &str, title: &str, tipo: &str, text: &str) -> Note {
        let head = if tipo.is_empty() { Default::default() } else { [("tipo".to_string(), tipo.to_string())].into() };
        Note { path: format!("{title}.md").into(), place: place.into(), title: title.into(), text: text.into(), head, ..Default::default() }
    }

    #[test]
    fn ties_items_to_lists_and_projects() {
        let list = "## Vídeo\n| Nome | Para nós |\n|---|---|\n| [Corta](https://a.com/x) | Serve ao Site Alfa |\n## Ideias\n- **Uma:** vale para o Alfa\n";
        let g = build(vec![note("C", "Ferramentas", "lista", list), note("Memória Alfa", "Decisões", "", ""), note("Memória Alfa", "MEMORY", "", ""), note("C", "Um post", "ideia-dm", "Alfa")],
            vec![("ALFA".into(), "".into(), Some("Site Alfa".into())), ("Alfa".into(), "código".into(), None), ("Site Alfa".into(), "".into(), None), ("Beta".into(), "".into(), Some("Alfa".into()))]);
        let at = |n: &str| g.dots.iter().position(|d| d.name == n).unwrap_or_else(|| panic!("{n}"));
        let tied = |a: &str, b: &str| { let (a, b) = (at(a), at(b)); g.ties.contains(&(a, b)) || g.ties.contains(&(b, a)) };
        assert_eq!(g.dots.len(), 9);
        assert!(tied("Ferramentas", "Vídeo") && tied("Vídeo", "Corta") && tied("Ideias", "Uma"));
        assert!(tied("Site Alfa", "Corta") && !tied("Alfa", "Corta") && tied("Alfa", "Uma"));
        assert!(tied("Alfa", "Site Alfa") && tied("Alfa", "Beta") && tied("Alfa", "Decisões"));
        assert_eq!((g.dots[at("Corta")].link.as_str(), g.dots[at("Corta")].list), ("https://a.com/x", Some(at("Ferramentas"))));
        assert!(!g.dots.iter().any(|d| d.name == "Um post" || d.name == "MEMORY"));
    }
}
