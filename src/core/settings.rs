//! Preferências do usuário. Só entram chaves conhecidas, com o tipo e a faixa corretos.
use super::{db, images};
use anyhow::Result;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub language: String,
    /// Visual do app: new, classic ou mixed.
    pub look: String,
    pub surface: String,
    pub accent: String,
    /// Deixa a cor de destaque acompanhar a arte do jogo em foco.
    pub accent_from_art: bool,
    pub glass_blur: i64,
    pub glass_opacity: i64,
    pub bg_image: Option<String>,
    pub bg_mode: String,
    pub bg_dim: i64,
    pub bg_blur: i64,
    /// Escurece fundos claros o suficiente para o texto continuar legível.
    pub bg_auto_contrast: bool,
    pub grain: bool,
    pub effects: i64,
    pub reduce_motion: bool,
    pub card_size: i64,
    pub card_radius: i64,
    pub card_style: String,
    pub show_card_titles: bool,
    pub enabled_platforms: BTreeMap<String, bool>,
    pub custom_folders: Vec<String>,
    pub scan_on_startup: bool,
    pub auto_rescan_minutes: i64,
    pub scan_drives_for_game_folders: bool,
    pub show_account_games: bool,
    pub steam_grid_db_key: String,
    pub auto_fetch_art: bool,
    pub auto_fetch_meta: bool,
    pub minimize_on_launch: bool,
    pub restore_after_exit: bool,
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    pub global_launch_args: BTreeMap<String, String>,
    pub update_feed_url: String,
    pub check_updates_on_startup: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        serde_json::from_value(defaults()).expect("padrões válidos")
    }
}

fn defaults() -> Value {
    json!({
        "language": "pt-BR", "look": "mixed", "surface": "frosted", "accent": "#7c8cff", "accentFromArt": true,
        "glassBlur": 60, "glassOpacity": 55, "bgImage": null, "bgMode": "art", "bgDim": 62, "bgBlur": 55,
        "bgAutoContrast": true, "grain": true, "effects": 70, "reduceMotion": false,
        "cardSize": 190, "cardRadius": 12, "cardStyle": "cover", "showCardTitles": false,
        "enabledPlatforms": {}, "customFolders": [], "scanOnStartup": true, "autoRescanMinutes": 30,
        "scanDrivesForGameFolders": true, "showAccountGames": true, "steamGridDbKey": "",
        "autoFetchArt": true, "autoFetchMeta": true, "minimizeOnLaunch": true, "restoreAfterExit": true,
        "closeToTray": false, "startWithWindows": false, "globalLaunchArgs": {}, "updateFeedUrl": "",
        "checkUpdatesOnStartup": false
    })
}

static CURRENT: RwLock<Option<AppSettings>> = RwLock::new(None);

pub fn get() -> AppSettings {
    if let Some(s) = CURRENT.read().as_ref() {
        return s.clone();
    }
    let saved = db::kv_get::<Map<String, Value>>("settings").unwrap_or_default();
    let s = merge(&AppSettings::default(), &saved);
    *CURRENT.write() = Some(s.clone());
    s
}

fn same_type(def: &Value, v: &Value) -> bool {
    match def {
        Value::Null => v.is_null() || v.is_string(),
        Value::Bool(_) => v.is_boolean(),
        Value::Number(_) => v.is_number(),
        Value::String(_) => v.is_string(),
        Value::Array(_) => v.is_array(),
        Value::Object(_) => v.is_object(),
    }
}

/// Aplica `patch` sobre `base`, descartando valores desconhecidos ou inválidos.
pub fn merge(base: &AppSettings, patch: &Map<String, Value>) -> AppSettings {
    let defs = defaults();
    let mut cur = match serde_json::to_value(base) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    };
    for (k, v) in patch {
        let Some(def) = defs.get(k) else { continue };
        if !same_type(def, v) {
            continue;
        }
        let v = match k.as_str() {
            "glassBlur" | "glassOpacity" | "bgDim" | "bgBlur" | "effects" => clamp(v, 0, 100),
            "cardSize" => clamp(v, 130, 320),
            "cardRadius" => clamp(v, 0, 28),
            "autoRescanMinutes" => clamp(v, 0, 1440),
            "accent" if !is_hex(v.as_str().unwrap_or("")) => continue,
            "language" if !one_of(v, &["pt-BR", "en"]) => continue,
            "look" if !one_of(v, &["new", "classic", "mixed"]) => continue,
            "surface" if !one_of(v, &["frosted", "liquid", "opaque"]) => continue,
            "bgMode" if !one_of(v, &["art", "image", "gradient"]) => continue,
            "cardStyle" if !one_of(v, &["cover", "banner"]) => continue,
            // Só imagens servidas pelo próprio app podem virar fundo.
            "bgImage" => match v.as_str() {
                None => Value::Null,
                Some(s) => match images::stored(s) {
                    Some(u) => Value::String(u),
                    None => continue,
                },
            },
            "customFolders" => Value::Array(v.as_array().into_iter().flatten().filter(|x| x.is_string()).take(64).cloned().collect()),
            "enabledPlatforms" => Value::Object(v.as_object().into_iter().flatten().filter(|(_, x)| x.is_boolean()).map(|(a, b)| (a.clone(), b.clone())).collect()),
            "globalLaunchArgs" => Value::Object(v.as_object().into_iter().flatten().filter(|(_, x)| x.is_string()).map(|(a, b)| (a.clone(), b.clone())).collect()),
            _ => v.clone(),
        };
        cur.insert(k.clone(), v);
    }
    serde_json::from_value(Value::Object(cur)).unwrap_or_else(|_| base.clone())
}

fn clamp(v: &Value, lo: i64, hi: i64) -> Value {
    json!((v.as_f64().unwrap_or(lo as f64).round() as i64).clamp(lo, hi))
}

fn one_of(v: &Value, opts: &[&str]) -> bool {
    v.as_str().is_some_and(|s| opts.contains(&s))
}

fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn set(patch: &Map<String, Value>) -> Result<AppSettings> {
    let prev = get();
    let next = merge(&prev, patch);
    db::kv_set("settings", &next)?;
    *CURRENT.write() = Some(next.clone());
    if next.start_with_windows != prev.start_with_windows {
        super::win::set_autostart(next.start_with_windows);
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_wrong_type_and_out_of_range() {
        let p = json!({"bgDim": 900, "accent": "red", "language": 3, "hack": true, "cardSize": 200.4, "bgImage": "http://evil/x.png"});
        let s = merge(&AppSettings::default(), p.as_object().unwrap());
        assert_eq!(s.bg_dim, 100);
        assert_eq!(s.accent, "#7c8cff");
        assert_eq!(s.language, "pt-BR");
        assert_eq!(s.card_size, 200);
        assert_eq!(s.bg_image, None);
    }
}
