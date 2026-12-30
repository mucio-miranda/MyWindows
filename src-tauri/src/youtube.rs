//! Tocar no YouTube em um pedido só: busca, escolhe e dá play na aba do YouTube que já está aberta, sem cadastro nem chave.
use crate::{apps, browser, system};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, PartialEq)]
struct Hit { title: String, link: String }

/// O primeiro valor com essa chave, em qualquer profundidade.
fn first<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key).or_else(|| m.values().find_map(|x| first(x, key))),
        Value::Array(l) => l.iter().find_map(|x| first(x, key)),
        _ => None,
    }
}

fn hit(kind: &str, v: &Value) -> Option<Hit> {
    let good = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let (title, video, list) = if kind == "videoRenderer" {
        (v["title"]["runs"][0]["text"].as_str()?, v["videoId"].as_str()?, None)
    } else {
        let title = v["metadata"]["lockupMetadataViewModel"]["title"]["content"].as_str()?;
        match v["contentType"].as_str()? {
            "LOCKUP_CONTENT_TYPE_PLAYLIST" => (title, first(v, "watchEndpoint")?["videoId"].as_str()?, Some(v["contentId"].as_str()?)),
            "LOCKUP_CONTENT_TYPE_VIDEO" => (title, v["contentId"].as_str()?, None),
            _ => return None,
        }
    };
    if !good(video) || !list.is_none_or(good) { return None }
    Some(Hit { title: title.into(), link: format!("https://www.youtube.com/watch?v={video}{}", list.map(|l| format!("&list={l}")).unwrap_or_default()) })
}

/// Os resultados na ordem da página, sem os anúncios.
fn collect(v: &Value, out: &mut Vec<Hit>) {
    match v {
        Value::Object(m) => for (k, x) in m {
            if k == "videoRenderer" || k == "lockupViewModel" { out.extend(hit(k, x)) } else if !k.starts_with("ad") { collect(x, out) }
        },
        Value::Array(l) => l.iter().for_each(|x| collect(x, out)),
        _ => {}
    }
}

fn read(page: &str) -> Vec<Hit> {
    const MARK: &str = "var ytInitialData = ";
    let mut out = Vec::new();
    let data = page.find(MARK).and_then(|i| serde_json::Deserializer::from_str(&page[i + MARK.len()..]).into_iter::<Value>().next()?.ok());
    if let Some(v) = data { collect(&v, &mut out) }
    out
}

fn search(text: &str, list: bool) -> Result<Vec<Hit>, String> {
    let page = ureq::get("https://www.youtube.com/results").timeout(Duration::from_secs(12)).set("User-Agent", "Mozilla/5.0 MyWindows").set("Accept-Language", "pt-BR")
        .query("search_query", text).query("sp", if list { "EgIQAw==" } else { "EgIQAQ==" })
        .call().and_then(|r| r.into_string().map_err(Into::into)).map_err(|_| "O YouTube não respondeu à busca.")?;
    let all = read(&page);
    if all.is_empty() { Err(format!("O YouTube não achou nada para \"{text}\".")) } else { Ok(all) }
}

/// Se o nome da aba é de um vídeo ou busca do YouTube. O Studio e o Music ficam de fora.
fn ours(tab: &str) -> bool {
    let rest = tab.rsplit_once(" - YouTube").map(|(_, r)| r).or_else(|| tab.strip_prefix("YouTube"));
    rest.is_some_and(|r| r.is_empty() || r.starts_with(" - "))
}

/// Leva a aba do YouTube já aberta ao endereço. Falso quando não há uma ou ela não obedeceu.
fn reuse(link: &str) -> bool {
    let playing = system::browser_title().unwrap_or_default();
    let best = browser::tabs().into_iter().filter(|t| ours(&t.name)).max_by_key(|t| (!playing.is_empty() && t.name.contains(&playing), t.on));
    best.is_some_and(|t| t.go(link).unwrap_or(false))
}

/// Toca o resultado escolhido e conta quais eram os outros, para um "bota a segunda" depois.
pub fn play(text: &str, list: bool, choice: usize) -> Result<String, String> {
    if text.is_empty() { return Err("Faltou o que buscar no YouTube.".into()) }
    let all = search(text, list)?;
    let one = all.get(choice.max(1) - 1).ok_or_else(|| format!("A busca só trouxe {} resultados.", all.len()))?;
    system::hold("spotify");
    if !reuse(&one.link) {
        system::hold("navegador");
        apps::launch(&one.link)?;
    }
    let rest: Vec<_> = all.iter().take(6).enumerate().map(|(i, h)| format!("{}. {}", i + 1, h.title)).collect();
    Ok(format!("Tocando no YouTube: {}. Resultados dessa busca, só para se a pessoa pedir outro: {}.", one.title, rest.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_results_and_skips_ads() {
        let page = r#"<script>var ytInitialData = {"a":[{"adSlotRenderer":{"videoRenderer":{"videoId":"ad1","title":{"runs":[{"text":"Anúncio"}]}}}},
            {"lockupViewModel":{"contentId":"PL1","contentType":"LOCKUP_CONTENT_TYPE_PLAYLIST","metadata":{"lockupMetadataViewModel":{"title":{"content":"Rock"}}},"x":{"watchEndpoint":{"videoId":"v1"}}}},
            {"videoRenderer":{"videoId":"v2","title":{"runs":[{"text":"Clipe"}]}}},{"videoRenderer":{"videoId":"v&x=1","title":{"runs":[{"text":"Ruim"}]}}}]};</script>"#;
        assert_eq!(read(page), [Hit { title: "Rock".into(), link: "https://www.youtube.com/watch?v=v1&list=PL1".into() }, Hit { title: "Clipe".into(), link: "https://www.youtube.com/watch?v=v2".into() }]);
        assert!(read("nada").is_empty());
    }

    #[test]
    fn knows_youtube_tabs() {
        for t in ["YouTube", "Rock - YouTube", "Rock - YouTube - Reproduzindo áudio"] { assert!(ours(t), "{t}") }
        for t in ["Canal - YouTube Studio", "YouTube Music", "Como baixar do YouTube - Google", "Gmail"] { assert!(!ours(t), "{t}") }
    }

    #[test]
    #[ignore = "usa a internet"]
    fn real_search() {
        for (t, l) in [("prog for indie assholes", true), ("geese taxes", false)] { let all = search(t, l).unwrap(); println!("{} {:?}", all.len(), &all[..2]) }
    }
}
