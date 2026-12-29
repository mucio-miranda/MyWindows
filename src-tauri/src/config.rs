use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, fs, path::PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: String,
    pub material: String,
    pub widgets: BTreeMap<String, Widget>,
}

/// Um widget na área de trabalho. Pode haver vários do mesmo tipo.
#[derive(Clone, Serialize, Deserialize)]
pub struct Widget {
    pub kind: String,
    pub design: String,
    /// Vazio segue o material escolhido no painel.
    #[serde(default)]
    pub material: Option<String>,
    /// Opções próprias do tipo; só a tela do widget conhece o conteúdo.
    #[serde(default)]
    pub options: Map<String, Value>,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
}

impl Widget {
    pub fn new(kind: &str, design: &str) -> Self {
        Self { kind: kind.into(), design: design.into(), material: None, options: Map::new(), x: None, y: None }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "glass".into(),
            material: "clear".into(),
            widgets: [("claude-1".into(), Widget::new("claude", "aneis")), ("crypto-1".into(), Widget::new("crypto", "destaque"))].into(),
        }
    }
}

impl Config {
    fn path(app: &AppHandle) -> Option<PathBuf> {
        app.path().app_config_dir().ok().map(|d| d.join("config.json"))
    }

    pub fn load(app: &AppHandle) -> Self {
        let Some(text) = Self::path(app).and_then(|p| fs::read_to_string(p).ok()) else { return Self::default() };
        serde_json::from_str(&text).ok().and_then(|v| serde_json::from_value(migrate(v)).ok()).unwrap_or_default()
    }

    pub fn save(&self, app: &AppHandle) {
        let Some(path) = Self::path(app) else { return };
        let result = (|| -> std::io::Result<()> {
            fs::create_dir_all(path.parent().unwrap())?;
            let temp = path.with_extension("tmp");
            fs::write(&temp, serde_json::to_string_pretty(self)?)?;
            fs::rename(temp, &path)
        })();
        if let Err(e) = result {
            eprintln!("não salvou a configuração: {e}");
        }
    }

    pub fn merged(&self, patch: Value) -> Result<Self, String> {
        let mut base = serde_json::to_value(self).map_err(|e| e.to_string())?;
        merge(&mut base, patch);
        serde_json::from_value(base).map_err(|e| e.to_string())
    }

    pub fn free_id(&self, kind: &str) -> String {
        (1..).map(|n| format!("{kind}-{n}")).find(|id| !self.widgets.contains_key(id)).unwrap()
    }
}

/// Campo nulo apaga; objeto mescla; o resto substitui.
fn merge(base: &mut Value, patch: Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                if value.is_null() {
                    base.remove(&key);
                } else {
                    merge(base.entry(key).or_insert(Value::Null), value);
                }
            }
        }
        (base, patch) => *base = patch,
    }
}

/// Na v0.1 havia um widget de cada tipo e as moedas eram globais.
fn migrate(mut config: Value) -> Value {
    let crypto = config["crypto"].take();
    if let Some(widgets) = config["widgets"].as_object_mut() {
        let old: Vec<String> = widgets.iter().filter(|(_, w)| w.get("kind").is_none()).map(|(id, _)| id.clone()).collect();
        for kind in old {
            let mut widget = widgets.remove(&kind).unwrap();
            if widget["visible"] == json!(false) {
                continue;
            }
            widget["kind"] = json!(kind);
            if kind == "crypto" && crypto.is_object() {
                widget["options"] = json!({ "coin": crypto["coins"][0], "coins": crypto["coins"], "currency": crypto["currency"] });
            }
            widgets.insert(format!("{kind}-1"), widget);
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_changes_one_widget_only() {
        let mut config = Config::default();
        config.widgets.insert("crypto-2".into(), Widget::new("crypto", "foco"));
        config.widgets.get_mut("crypto-1").unwrap().x = Some(-900);
        let next = config
            .merged(json!({ "widgets": { "crypto-1": { "design": "lista", "options": { "coins": ["ETH"] } } } }))
            .unwrap();
        assert_eq!((next.widgets["crypto-1"].design.as_str(), next.widgets["crypto-1"].x), ("lista", Some(-900)));
        assert_eq!(next.widgets["crypto-2"].design, "foco");
        assert!(next.widgets["crypto-2"].options.is_empty());
    }

    #[test]
    fn null_removes_and_ids_do_not_collide() {
        let next = Config::default().merged(json!({ "widgets": { "claude-1": null } })).unwrap();
        assert_eq!(next.widgets.keys().collect::<Vec<_>>(), ["crypto-1"]);
        assert_eq!((next.free_id("claude"), next.free_id("crypto")), ("claude-1".into(), "crypto-2".into()));
    }

    #[test]
    fn old_config_keeps_position_and_coins() {
        let old = json!({ "theme": "glass", "material": "dark", "crypto": { "coins": ["ETH", "BTC"], "currency": "USD" },
            "widgets": { "claude": { "design": "foco", "visible": false, "x": 1, "y": 2 }, "crypto": { "design": "foco", "visible": true, "x": 2154, "y": 27 } } });
        let config: Config = serde_json::from_value(migrate(old)).unwrap();
        assert_eq!(config.widgets.len(), 1);
        let w = &config.widgets["crypto-1"];
        assert_eq!((w.x, w.options["coin"].as_str(), w.options["currency"].as_str()), (Some(2154), Some("ETH"), Some("USD")));
        let again: Config = serde_json::from_value(migrate(serde_json::to_value(&config).unwrap())).unwrap();
        assert_eq!(again.widgets["crypto-1"].options, w.options);
    }
}
