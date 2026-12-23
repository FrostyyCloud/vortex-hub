//! Jogos já instalados que estão na biblioteca local do Hydra.
//! O banco dele é copiado e lido a partir da cópia: o original nunca é aberto nem alterado.
//! Catálogo e downloads continuam só no Hydra.
use super::Ctx;
use crate::core::paths::{env_dir, paths};
use crate::core::types::{Detected, ImageSet, LaunchSpec};
use crate::core::win::{self, is_dir, is_file, parent};
use anyhow::{anyhow, Result};
use rusty_leveldb::{LdbIterator, Options, DB};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn db_dir() -> PathBuf {
    env_dir("APPDATA").join("hydralauncher\\hydra-db")
}

pub fn available() -> bool {
    is_dir(db_dir())
}

pub fn exe() -> Option<String> {
    let def = env_dir("LOCALAPPDATA").join("Programs\\Hydra\\Hydra.exe");
    let un = win::uninstall_entries();
    let other = un.iter().find(|u| u.get("DisplayName").to_lowercase().starts_with("hydra")).map(|u| Path::new(&u.dir("InstallLocation")).join("Hydra.exe"));
    [Some(def), other].into_iter().flatten().find(|p| is_file(p)).map(win::s)
}

struct Snapshot(PathBuf);
impl Snapshot {
    fn take() -> Result<Self> {
        let s = Snapshot(paths().cache.join("hydra-snapshot"));
        let _ = std::fs::remove_dir_all(&s.0);
        std::fs::create_dir_all(&s.0)?;
        for e in std::fs::read_dir(db_dir())?.flatten() {
            if e.file_type()?.is_file() && e.file_name() != "LOCK" {
                std::fs::copy(e.path(), s.0.join(e.file_name()))?;
            }
        }
        Ok(s)
    }
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read_library() -> Result<(Vec<Value>, HashMap<String, String>)> {
    let snap = Snapshot::take()?;
    let opt = Options { create_if_missing: false, ..Default::default() };
    let mut db = DB::open(&snap.0, opt).map_err(|e| anyhow!("banco do Hydra ilegível: {e:?}"))?;
    let mut it = db.new_iter().map_err(|e| anyhow!("{e:?}"))?;
    let (mut games, mut covers) = (vec![], HashMap::new());
    const GAMES: &[u8] = b"!games!";
    const ASSETS: &[u8] = b"!gameShopAssets!";
    for prefix in [GAMES, ASSETS] {
        it.seek(prefix);
        while let Some((k, v)) = it.current().filter(|(k, _)| k.starts_with(prefix)) {
            if let Ok(j) = serde_json::from_slice::<Value>(&v) {
                if prefix == GAMES {
                    games.push(j);
                } else if let Some(u) = https(&j["coverImageUrl"]).or_else(|| https(&j["libraryImageUrl"])) {
                    covers.insert(String::from_utf8_lossy(&k[prefix.len()..]).into_owned(), u);
                }
            }
            if !it.advance() {
                break;
            }
        }
    }
    drop(it);
    let _ = db.close();
    Ok((games, covers))
}

fn https(v: &Value) -> Option<String> {
    v.as_str().filter(|u| u.starts_with("https://")).map(Into::into)
}

fn local(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let p = s.strip_prefix("local:").or_else(|| s.strip_prefix("file:///")).unwrap_or(s);
    is_file(p).then(|| p.to_string())
}

/// O caminho salvo fica desatualizado quando a pasta do jogo é renomeada: procura o mesmo
/// executável, com a mesma estrutura interna, nas pastas irmãs.
fn relocate(stored: &str) -> Option<String> {
    let path = Path::new(stored);
    for renamed in path.ancestors().skip(1).take(3) {
        let Some(up) = renamed.parent().filter(|p| p.parent().is_some()) else { break };
        let rest = path.strip_prefix(renamed).ok()?;
        if let Some(f) = win::list(up).into_iter().take(300).map(|n| up.join(n).join(rest)).find(|p| is_file(p)) {
            return Some(win::s(f));
        }
    }
    None
}

pub fn scan(_: &Ctx) -> Result<Vec<Detected>> {
    let (games, covers) = read_library()?;
    let build = |g: &Value| -> Option<Detected> {
        let saved = g["executablePath"].as_str().filter(|e| e.to_lowercase().ends_with(".exe"))?.replace('/', "\\");
        if g["isDeleted"] == true {
            return None;
        }
        let exe = if is_file(&saved) { saved } else { relocate(&saved)? };
        let dir = parent(&exe);
        let c = win::find_exes(&dir, 2, 80);
        let (shop, object) = (g["shop"].as_str()?, g["objectId"].as_str()?);
        let key = format!("{shop}:{object}");
        let played = (g["playTimeInMilliseconds"].as_f64().unwrap_or(0.0) / 1000.0).round() as i64;
        Some(Detected {
            platform: "hydra",
            name: g["title"].as_str()?.into(),
            launch: Some(LaunchSpec::exe(&exe, Some(&dir))),
            process_names: win::process_names(&c, Some(&exe)),
            steam_app_id: (shop == "steam").then(|| object.parse().ok()).flatten(),
            size_bytes: g["installedSizeInBytes"].as_i64().filter(|n| *n > 0),
            local: ImageSet {
                hero: local(&g["customHeroImageUrl"]),
                logo: local(&g["customLogoImageUrl"]),
                cover: local(&g["customCoverImageUrl"]),
                icon: local(&g["customIconUrl"]),
            },
            remote: ImageSet {
                hero: https(&g["libraryHeroImageUrl"]),
                logo: https(&g["logoImageUrl"]),
                cover: covers.get(&key).cloned(),
                icon: https(&g["iconUrl"]),
            },
            playtime_sec: played,
            last_played: g["lastTimePlayed"].as_str().and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok()).map(|d| d.timestamp_millis()),
            favorite: g["favorite"] == true,
            extra: json!({ "hydraPlaytimeSec": played }).as_object().cloned().unwrap_or_default(),
            id: key,
            executable: Some(exe),
            install_dir: Some(dir),
            ..Default::default()
        })
    };
    Ok(games.iter().filter_map(build).collect())
}
