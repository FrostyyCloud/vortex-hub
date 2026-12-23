//! Backup em um único arquivo, no mesmo formato da versão 1.
//! A chave do SteamGridDB nunca é exportada.
use super::db::{all, one, run, tx};
use super::types::GameSettings;
use super::{images, now, settings, updates::VERSION};
use anyhow::{bail, Result};
use base64::{prelude::BASE64_STANDARD, Engine};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const FORMAT: &str = "vortex-hub-backup";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    format: String,
    version: u32,
    #[serde(default)]
    app_version: String,
    #[serde(default)]
    exported_at: String,
    #[serde(default)]
    settings: Map<String, Value>,
    #[serde(default)]
    categories: Vec<Cat>,
    #[serde(default)]
    games: Vec<Item>,
    #[serde(default)]
    images: Vec<Img>,
}

#[derive(Serialize, Deserialize)]
struct Cat {
    name: String,
    #[serde(default)]
    position: i64,
    #[serde(default)]
    games: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    key: String,
    name: String,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    launch_args: String,
    #[serde(default)]
    settings: String,
    steam_app_id: Option<i64>,
    #[serde(default)]
    playtime_sec: i64,
    last_played: Option<i64>,
    #[serde(default)]
    sessions: Vec<(i64, i64, i64)>,
}

#[derive(Serialize, Deserialize)]
struct Img {
    key: String,
    kind: String,
    #[serde(default)]
    ext: String,
    data: String,
}

pub fn export(file: &Path) -> Result<()> {
    let mut sessions: HashMap<i64, Vec<(i64, i64, i64)>> = HashMap::new();
    for (id, s) in all("SELECT game_id, started_at, ended_at, duration_sec FROM sessions", [], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))? {
        sessions.entry(id).or_default().push(s);
    }
    let mut keys: HashMap<i64, String> = HashMap::new();
    let games = all(
        "SELECT id, platform || '|' || platform_game_id, name, favorite, hidden, launch_args, settings_json, steam_app_id, playtime_sec, last_played FROM games",
        [],
        |r| {
            let (id, key): (i64, String) = (r.get(0)?, r.get(1)?);
            keys.insert(id, key.clone());
            Ok(Item {
                key,
                name: r.get(2)?,
                favorite: r.get(3)?,
                hidden: r.get(4)?,
                launch_args: r.get(5)?,
                settings: r.get(6)?,
                steam_app_id: r.get(7)?,
                playtime_sec: r.get(8)?,
                last_played: r.get(9)?,
                sessions: sessions.remove(&id).unwrap_or_default(),
            })
        },
    )?;
    let links = all("SELECT category_id, game_id FROM category_games ORDER BY position", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
    let categories = all("SELECT id, name, position FROM categories", [], |r| {
        let id: i64 = r.get(0)?;
        let games = links.iter().filter(|l| l.0 == id).filter_map(|l| keys.get(&l.1).cloned()).collect();
        Ok(Cat { name: r.get(1)?, position: r.get(2)?, games })
    })?;
    let images = all("SELECT game_id, kind, path FROM images WHERE active = 1 AND source = 'custom'", [], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?
    .into_iter()
    .filter_map(|(id, kind, path)| {
        let ext = Path::new(&path).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        Some(Img { key: keys.get(&id)?.clone(), kind, ext, data: BASE64_STANDARD.encode(std::fs::read(&path).ok()?) })
    })
    .collect();
    let mut set = match serde_json::to_value(settings::get())? {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    set.remove("steamGridDbKey");
    set.remove("bgImage");
    let b = Backup {
        format: FORMAT.into(),
        version: 1,
        app_version: VERSION.into(),
        exported_at: chrono::Utc::now().to_rfc3339(),
        settings: set,
        categories,
        games,
        images,
    };
    std::fs::write(file, serde_json::to_vec(&b)?)?;
    crate::info!("backup", "Exportado {}", file.display());
    Ok(())
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Restaura um backup. Jogos ainda não encontrados neste PC entram como "não instalados".
pub fn import(file: &Path) -> Result<String> {
    if std::fs::metadata(file)?.len() > 512 * 1024 * 1024 {
        bail!("Arquivo de backup grande demais");
    }
    let b: Backup = match serde_json::from_slice(&std::fs::read(file)?) {
        Ok(b) => b,
        Err(e) => bail!("Arquivo de backup inválido: {e}"),
    };
    if b.format != FORMAT || b.version != 1 {
        bail!("Arquivo de backup inválido: formato não reconhecido");
    }
    // Ponto de restauração antes de alterar qualquer coisa: sem ele, não continua.
    export(&super::paths::paths().backups.join(format!("auto-{}.vortexbackup", now())))?;

    let mut ids: HashMap<&str, i64> = HashMap::new();
    tx(|c| {
        for g in &b.games {
            let Some((platform, pid)) = g.key.split_once('|').filter(|(a, b)| !a.is_empty() && !b.is_empty()) else { continue };
            let id = match super::library::find(platform, pid) {
                Some(id) => id,
                None => {
                    run(
                        "INSERT INTO games (platform, platform_game_id, name, installed, added_at) VALUES (?, ?, ?, 0, ?)",
                        params![platform, pid, cut(&g.name, 200), now()],
                    )?;
                    c.last_insert_rowid()
                }
            };
            ids.insert(&g.key, id);
            let set: GameSettings = serde_json::from_str(&g.settings).unwrap_or_default();
            run(
                "UPDATE games SET name = ?, favorite = ?, hidden = ?, launch_args = ?, settings_json = ?, steam_app_id = COALESCE(?, steam_app_id),
                   playtime_sec = MAX(playtime_sec, ?), last_played = COALESCE(?, last_played) WHERE id = ?",
                params![
                    cut(&g.name, 200), g.favorite, g.hidden, cut(&g.launch_args, 1000), serde_json::to_string(&set)?, g.steam_app_id, g.playtime_sec.max(0),
                    g.last_played, id
                ],
            )?;
            let have: HashSet<i64> = all("SELECT started_at FROM sessions WHERE game_id = ?", [id], |r| r.get(0))?.into_iter().collect();
            for (s, e, d) in g.sessions.iter().filter(|s| !have.contains(&s.0)) {
                run("INSERT INTO sessions (game_id, started_at, ended_at, duration_sec) VALUES (?, ?, ?, ?)", [id, *s, *e, *d])?;
            }
        }
        run("DELETE FROM category_games", [])?;
        run("DELETE FROM categories", [])?;
        for cat in &b.categories {
            run("INSERT INTO categories (name, position) VALUES (?, ?)", params![cut(&cat.name, 60), cat.position])?;
            let cid = c.last_insert_rowid();
            for (i, id) in cat.games.iter().filter_map(|k| ids.get(k.as_str())).enumerate() {
                run("INSERT OR IGNORE INTO category_games (category_id, game_id, position) VALUES (?, ?, ?)", [cid, *id, i as i64])?;
            }
        }
        Ok(())
    })?;
    for im in &b.images {
        let Some(id) = ids.get(im.key.as_str()).filter(|_| images::check_kind(&im.kind).is_ok()) else { continue };
        let r = BASE64_STANDARD.decode(&im.data).map_err(anyhow::Error::from).and_then(|d| images::save_bytes(*id, &im.kind, &d));
        if let Err(e) = r {
            crate::warning!("backup", "Imagem de {}: {e}", im.key);
        }
    }
    let mut set = b.settings;
    // Um backup não troca a imagem de fundo, a chave da API nem o início com o Windows.
    for k in ["bgImage", "steamGridDbKey", "startWithWindows"] {
        set.remove(k);
    }
    settings::set(&set)?;
    let _: Option<i64> = one("SELECT 1", [])?;
    crate::info!("backup", "Restaurado {}", file.display());
    Ok(format!("Backup restaurado: {} jogos, {} categorias", b.games.len(), b.categories.len()))
}
