//! Epic Games: launcher antigo (manifestos em ProgramData) e launcher novo (eglv2).
//! Só lê biblioteca, catálogo e tempo de jogo em cache. A pasta de autenticação nunca é aberta.
use super::Ctx;
use crate::core::paths::env_dir;
use crate::core::types::{Detected, ImageSet, LaunchSpec};
use crate::core::win::{self, base, is_dir, HKCU, HKLM};
use anyhow::Result;
use base64::{prelude::BASE64_STANDARD, Engine};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub fn safe_id(s: &str) -> bool {
    (1..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn manifests_dir() -> Option<PathBuf> {
    let reg = win::reg_value(HKLM, "SOFTWARE\\WOW6432Node\\Epic Games\\EpicGamesLauncher", "AppDataPath").map(|p| PathBuf::from(p).join("Manifests"));
    let def = env_dir("ProgramData").join("Epic\\EpicGamesLauncher\\Data\\Manifests");
    reg.into_iter().chain([def]).find(|p| is_dir(p))
}

fn v2_dir() -> Option<PathBuf> {
    let reg = win::reg_value(HKCU, "Software\\Epic Games\\EpicGamesLauncher", "AppDataPath").map(PathBuf::from);
    let def = env_dir("LOCALAPPDATA").join("com.epicgames.eglv2");
    reg.into_iter().chain([def]).find(|p| win::s(p).to_lowercase().contains("eglv2") && is_dir(p))
}

pub fn available() -> bool {
    manifests_dir().is_some() || v2_dir().is_some()
}

/// Pastas onde o launcher novo instala jogos: a configurada nele e as padrões.
fn install_roots() -> Vec<PathBuf> {
    fn find(v: &Value, out: &mut Vec<PathBuf>) {
        for (k, v) in v.as_object().into_iter().flatten() {
            match v {
                Value::String(s) if k == "defaultInstallDir" => out.push(s.into()),
                Value::Object(_) => find(v, out),
                _ => {}
            }
        }
    }
    let mut v = vec![];
    if let Some(j) = v2_dir().and_then(|d| win::read_json(d.join("settings\\app-settings.json")).ok()) {
        find(&j, &mut v);
    }
    v.extend([env_dir("USERPROFILE").join("Epic Games"), env_dir("ProgramFiles").join("Epic Games")]);
    let mut seen = HashSet::new();
    v.retain(|p| is_dir(p) && seen.insert(crate::core::paths::path_key(p)));
    v
}

struct Egstore {
    app: String,
    ns: String,
    item: String,
    complete: bool,
}

/// `.egstore/*.mancpn` identifica o jogo; arquivos em `Pending` indicam download incompleto.
fn egstore(game: &Path) -> Option<Egstore> {
    let eg = game.join(".egstore");
    let complete = win::list(eg.join("Pending")).is_empty();
    win::list(&eg).iter().filter(|f| f.to_lowercase().ends_with(".mancpn")).find_map(|f| {
        let m = win::read_json(eg.join(f)).ok()?;
        let t = |k: &str| m[k].as_str().unwrap_or("").to_string();
        Some(Egstore { app: t("AppName"), ns: t("CatalogNamespace"), item: t("CatalogItemId"), complete }).filter(|e| !e.app.is_empty())
    })
}

fn v2_installed() -> Vec<(PathBuf, Egstore)> {
    install_roots().iter().flat_map(|r| win::list(r).into_iter().map(|n| r.join(n)).collect::<Vec<_>>()).filter_map(|d| egstore(&d).map(|e| (d, e))).collect()
}

/// Protocolo oficial: inicia o jogo sem abrir a loja.
fn launch_uri(ns: &str, item: &str, app: &str) -> Option<LaunchSpec> {
    [ns, item, app].iter().all(|s| safe_id(s)).then(|| LaunchSpec::Uri { uri: format!("com.epicgames.launcher://apps/{ns}%3A{item}%3A{app}?action=launch&silent=true") })
}

fn ids(ns: &str, item: &str) -> Map<String, Value> {
    json!({ "catalogNamespace": ns, "catalogItemId": item }).as_object().cloned().unwrap_or_default()
}

pub fn scan(ctx: &Ctx) -> Result<Vec<Detected>> {
    let (v1, v2) = (manifests_dir(), v2_dir());
    let accounts = v2.as_deref().map(read_accounts).unwrap_or_default();
    let mut out: Vec<Detected> = v1.as_deref().map(installed_v1).unwrap_or_default();
    for (dir, e) in v2_installed() {
        if !e.complete || out.iter().any(|g| g.id == e.app) {
            continue;
        }
        let folder = base(&dir);
        let c = win::find_exes(&dir, 3, 150);
        let exe = win::pick_exe(&c, &folder, &folder);
        out.push(Detected {
            platform: "epic",
            name: accounts.titles.get(&e.app).cloned().unwrap_or(folder),
            launch: launch_uri(&e.ns, &e.item, &e.app).or_else(|| exe.as_deref().map(|x| LaunchSpec::exe(x, None))),
            process_names: win::process_names(&c, exe.as_deref()),
            executable: exe,
            install_dir: Some(win::s(&dir)),
            extra: ids(&e.ns, &e.item),
            id: e.app,
            ..Default::default()
        });
    }
    for g in &mut out {
        g.playtime_sec = accounts.playtime.get(&g.id).copied().unwrap_or(0);
    }
    if ctx.settings.show_account_games {
        let mut seen: HashSet<String> = out.iter().map(|g| g.id.clone()).collect();
        let mut owned = accounts.games;
        owned.extend(v1.as_deref().map(owned_v1).unwrap_or_default());
        out.extend(owned.into_iter().filter(|g| seen.insert(g.id.clone())));
    }
    Ok(out)
}

fn installed_v1(dir: &Path) -> Vec<Detected> {
    let read = |f: &String| -> Option<Detected> {
        let m = win::read_json(dir.join(f)).ok()?;
        let t = |k: &str| m[k].as_str().unwrap_or("");
        let (app, root) = (t("AppName"), t("InstallLocation").replace('/', "\\"));
        if m["bIsIncompleteInstall"] == true || app.is_empty() || !is_dir(&root) {
            return None;
        }
        // Complementos e programas instalados pelo launcher ficam de fora.
        let main = t("MainGameAppName");
        let cats: Vec<String> = m["AppCategories"].as_array().into_iter().flatten().filter_map(|c| Some(c.as_str()?.to_lowercase())).collect();
        let has = |c: &str| cats.iter().any(|x| x == c);
        if (!main.is_empty() && main != app) || (has("applications") && !has("games")) {
            return None;
        }
        let exe = Some(win::s(Path::new(&root).join(t("LaunchExecutable").replace('/', "\\")))).filter(|e| win::is_file(e));
        let c = win::find_exes(&root, 3, 150);
        let mut extra = ids(t("CatalogNamespace"), t("CatalogItemId"));
        extra.insert("version".into(), m["AppVersionString"].clone());
        Some(Detected {
            platform: "epic",
            id: app.into(),
            name: if t("DisplayName").is_empty() { app.into() } else { t("DisplayName").into() },
            launch: launch_uri(t("CatalogNamespace"), t("CatalogItemId"), app),
            process_names: win::process_names(&c, exe.as_deref()),
            executable: exe,
            install_dir: Some(root),
            size_bytes: m["InstallSize"].as_i64().filter(|n| *n > 0),
            extra,
            ..Default::default()
        })
    };
    win::list(dir).iter().filter(|f| f.to_lowercase().ends_with(".item")).filter_map(read).collect()
}

// ---------------- Conta ----------------

fn owned(id: &str, title: &str, ns: &str, item: &str, cat: &Value) -> Detected {
    let img = |types: &[&str]| {
        types.iter().find_map(|t| {
            let k = cat["keyImages"].as_array()?.iter().find(|k| k["type"] == *t)?;
            k["url"].as_str().filter(|u| u.starts_with("https://")).map(str::to_string)
        })
    };
    Detected {
        platform: "epic",
        id: id.into(),
        name: title.trim().into(),
        account_only: true,
        remote: ImageSet {
            cover: img(&["DieselGameBoxTall", "OfferImageTall", "Thumbnail"]),
            hero: img(&["DieselGameBox", "OfferImageWide", "DieselStoreFrontWide"]),
            logo: img(&["DieselGameBoxLogo"]),
            icon: None,
        },
        extra: ids(ns, item),
        ..Default::default()
    }
}

/// Jogo de verdade: nem complemento, nem programa.
fn is_game(cat: &Value) -> bool {
    let has = |c: &str| cat["categories"].as_array().into_iter().flatten().any(|x| x["path"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(c)));
    cat["mainGameItem"].is_null() && has("games") && !has("addons") && !has("digitalextras") && !has("software")
}

/// Launcher antigo: catálogo em cache (JSON em base64).
fn owned_v1(manifests: &Path) -> Vec<Detected> {
    let read = || -> Result<Vec<Value>> {
        let t = win::read_text(manifests.with_file_name("Catalog").join("catcache.bin"))?;
        Ok(serde_json::from_slice(&BASE64_STANDARD.decode(t.trim())?)?)
    };
    let pick = |it: &Value| {
        let rel = it["releaseInfo"].as_array()?.iter().find(|r| r["platform"].as_array().is_none_or(|p| p.iter().any(|x| x == "Windows")))?;
        let (app, ns, id) = (rel["appId"].as_str()?, it["namespace"].as_str()?, it["id"].as_str()?);
        (is_game(it) && [app, ns, id].iter().all(|s| safe_id(s))).then(|| owned(app, it["title"].as_str().unwrap_or(app), ns, id, it))
    };
    read().unwrap_or_default().iter().filter_map(pick).collect()
}

#[derive(Default)]
struct Accounts {
    games: Vec<Detected>,
    titles: HashMap<String, String>,
    playtime: HashMap<String, i64>,
}

/// Launcher novo: biblioteca, tempo de jogo e catálogo em cache.
fn read_accounts(v2: &Path) -> Accounts {
    static NOT_GAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(modding kit|sdk|editor|dedicated server)\b").unwrap());
    let prod = v2.join("cache\\prod");
    let catalog = win::read_json(prod.join("catalog-cache.json")).unwrap_or_default();
    let mut a = Accounts::default();
    for acc in win::list(prod.join("account")).into_iter().filter(|n| safe_id(n)) {
        let dir = prod.join("account").join(acc);
        for p in win::read_json(dir.join("playtime-cache.json")).unwrap_or_default()["items"].as_array().into_iter().flatten() {
            if let (Some(id), Some(t)) = (p["artifactId"].as_str(), p["totalTime"].as_i64()) {
                let e = a.playtime.entry(id.into()).or_default();
                *e = t.max(*e);
            }
        }
        for it in win::read_json(dir.join("library-cache.json")).unwrap_or_default()["items"].as_array().into_iter().flatten() {
            let t = |k: &str| it["appId"][k].as_str().unwrap_or("");
            let (app, ns, id, title) = (t("appName"), t("namespaceId"), t("itemId"), it["title"].as_str().unwrap_or(""));
            if it["recordType"] != "APPLICATION" || title.is_empty() || ![app, ns, id].iter().all(|s| safe_id(s)) {
                continue;
            }
            a.titles.insert(app.into(), title.trim().into());
            // Sem catálogo não dá para saber o tipo: entra.
            let cat = &catalog["items"][id]["item"];
            if it["owned"] == false || NOT_GAME.is_match(title) || (!cat.is_null() && !is_game(cat)) {
                continue;
            }
            let mut g = owned(app, title, ns, id, cat);
            g.playtime_sec = a.playtime.get(app).copied().unwrap_or(0);
            a.games.push(g);
        }
    }
    a
}

// ---------------- Downloads ----------------

pub fn is_installed(app: &str) -> bool {
    v2_installed().iter().any(|(_, e)| e.app == app && e.complete)
        || manifests_dir().is_some_and(|d| {
            let m = |f: &String| win::read_json(d.join(f)).is_ok_and(|m| m["AppName"] == app && m["bIsIncompleteInstall"] != true);
            win::list(&d).iter().filter(|f| f.to_lowercase().ends_with(".item")).any(m)
        })
}

/// Pasta de um jogo em download, encontrada pelo nome.
pub fn download_dir(title: &str) -> Option<PathBuf> {
    let want = win::norm(title);
    if want.len() < 3 {
        return None;
    }
    install_roots().iter().flat_map(|r| win::list(r).into_iter().map(|n| r.join(n)).collect::<Vec<_>>()).find(|d| win::norm(&base(d)).starts_with(&want) && is_dir(d.join(".egstore")))
}
