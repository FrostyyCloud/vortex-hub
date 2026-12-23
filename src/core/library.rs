//! Biblioteca: jogos, sessões e categorias.
use super::db::{all, kv_set, one, run, tx, with};
use super::paths::is_inside;
use super::types::*;
use super::now;
use anyhow::{bail, Result};
use rusqlite::{params, Row};
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

fn parse<T: DeserializeOwned + Default>(s: Option<String>) -> T {
    s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn to_game(r: &Row) -> rusqlite::Result<Game> {
    let extra: Map<String, Value> = parse(r.get("extra_json")?);
    Ok(Game {
        id: r.get("id")?,
        platform: r.get("platform")?,
        platform_game_id: r.get("platform_game_id")?,
        name: r.get("name")?,
        install_dir: r.get("install_dir")?,
        executable: r.get("executable")?,
        launch: parse(r.get("launch_json")?),
        process_names: parse(r.get("process_names_json")?),
        installed: r.get("installed")?,
        owned: extra.get("owned").and_then(Value::as_bool).unwrap_or(false),
        hidden: r.get("hidden")?,
        favorite: r.get("favorite")?,
        added_at: r.get("added_at")?,
        last_played: r.get("last_played")?,
        playtime_sec: r.get("playtime_sec")?,
        launch_args: r.get("launch_args")?,
        steam_app_id: r.get("steam_app_id")?,
        size_bytes: r.get("size_bytes")?,
        images: BTreeMap::new(),
        color: None,
        meta: parse(r.get("meta_json")?),
        settings: parse(r.get("settings_json")?),
        category_ids: vec![],
    })
}

/// Completa os jogos com artes e categorias. `only` limita a consulta a um jogo.
fn decorate(games: &mut [Game], only: Option<i64>) -> Result<()> {
    let at: HashMap<i64, usize> = games.iter().enumerate().map(|(i, g)| (g.id, i)).collect();
    let imgs = all(
        "SELECT game_id, kind, path, color FROM images WHERE active = 1 AND (?1 IS NULL OR game_id = ?1)",
        [only],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?)),
    )?;
    for (id, kind, path, color) in imgs {
        let Some(g) = at.get(&id).map(|i| &mut games[*i]) else { continue };
        // A capa costuma representar melhor o jogo; o banner serve de reserva.
        if let Some(c) = color.filter(|c| !c.is_empty())
            && (kind == "cover" || (kind == "hero" && g.color.is_none())) {
                g.color = Some(c);
            }
        g.images.insert(kind, path);
    }
    let cats = all("SELECT game_id, category_id FROM category_games WHERE ?1 IS NULL OR game_id = ?1", [only], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    })?;
    for (id, c) in cats {
        if let Some(i) = at.get(&id) {
            games[*i].category_ids.push(c);
        }
    }
    Ok(())
}

pub fn list_games() -> Result<Vec<Game>> {
    with(|_| {
        let mut g = all("SELECT * FROM games ORDER BY name COLLATE NOCASE", [], to_game)?;
        decorate(&mut g, None)?;
        Ok(g)
    })
}

pub fn get_game(id: i64) -> Result<Option<Game>> {
    with(|_| {
        let mut g = all("SELECT * FROM games WHERE id = ?", [id], to_game)?;
        decorate(&mut g, Some(id))?;
        Ok(g.pop())
    })
}

pub fn extra(id: i64) -> Map<String, Value> {
    parse(one::<String>("SELECT extra_json FROM games WHERE id = ?", [id]).ok().flatten())
}

pub fn find(platform: &str, pid: &str) -> Option<i64> {
    one("SELECT id FROM games WHERE platform = ? AND platform_game_id = ?", [platform, pid]).ok().flatten()
}

#[derive(Debug, Default, PartialEq)]
pub struct Merge {
    pub added: usize,
    pub removed: usize,
}

struct Old {
    id: i64,
    installed: bool,
    manual: bool,
    extra: Map<String, Value>,
}

/// Mescla o escaneamento: insere novos, atualiza dados técnicos dos existentes (sem tocar em
/// nome, favoritos ou tempo já registrado) e marca como não instalados os que sumiram.
pub fn merge(detected: &[Detected], scanned: &HashSet<&str>) -> Result<Merge> {
    let mut res = Merge::default();
    let at = now();
    let account: HashSet<_> = detected.iter().filter(|d| d.account_only).map(Detected::key).collect();
    let platform_dirs: HashSet<String> = detected
        .iter()
        .filter(|d| !d.account_only && d.platform != "manual")
        .filter_map(|d| d.install_dir.as_ref())
        .map(|d| d.to_lowercase())
        .collect();
    tx(|_| {
        let old: HashMap<(String, String), Old> =
            all("SELECT platform, platform_game_id, id, installed, settings_json, extra_json FROM games", [], |r| {
                let manual = parse::<GameSettings>(r.get(4)?).manual_entry;
                Ok(((r.get(0)?, r.get(1)?), Old { id: r.get(2)?, installed: r.get(3)?, manual, extra: parse(r.get(5)?) }))
            })?
            .into_iter()
            .collect();
        let mut seen = HashSet::new();

        for d in detected.iter().filter(|d| !d.account_only) {
            if d.platform == "manual" && d.install_dir.as_ref().is_some_and(|x| platform_dirs.contains(&x.to_lowercase())) {
                continue; // a plataforma já lista esta pasta
            }
            if !seen.insert(d.key()) {
                continue;
            }
            let mut extra = d.extra.clone();
            if account.contains(&d.key()) {
                extra.insert("owned".into(), json!(true));
            }
            let extra = serde_json::to_string(&extra)?;
            let launch = serde_json::to_string(&d.launch)?;
            let procs = serde_json::to_string(&d.process_names)?;
            let played = d.playtime_sec.max(0);
            if let Some(o) = old.get(&d.key()) {
                run(
                    "UPDATE games SET install_dir = ?1, executable = ?2, launch_json = ?3, process_names_json = ?4, installed = 1,
                       steam_app_id = COALESCE(steam_app_id, ?5), size_bytes = COALESCE(?6, size_bytes), extra_json = ?7,
                       playtime_sec = MAX(playtime_sec, ?8),
                       last_played = NULLIF(MAX(COALESCE(last_played, 0), COALESCE(?9, 0)), 0)
                     WHERE id = ?10",
                    params![d.install_dir, d.executable, launch, procs, d.steam_app_id, d.size_bytes, extra, played, d.last_played, o.id],
                )?;
            } else {
                run(
                    "INSERT INTO games (platform, platform_game_id, name, install_dir, executable, launch_json, process_names_json,
                       installed, added_at, steam_app_id, size_bytes, extra_json, playtime_sec, last_played, favorite)
                     VALUES (?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?, ?, ?, ?, ?)",
                    params![
                        d.platform, d.id, d.name, d.install_dir, d.executable, launch, procs, at, d.steam_app_id, d.size_bytes, extra, played,
                        d.last_played, d.favorite
                    ],
                )?;
                res.added += 1;
            }
        }

        for d in detected.iter().filter(|d| d.account_only) {
            if !seen.insert(d.key()) {
                continue;
            }
            let prev = old.get(&d.key());
            let mut extra = prev.map(|o| o.extra.clone()).unwrap_or_default();
            extra.extend(d.extra.clone());
            extra.insert("owned".into(), json!(true));
            let extra = serde_json::to_string(&extra)?;
            let played = d.playtime_sec.max(0);
            if let Some(o) = prev {
                let gone = o.installed && scanned.contains(d.platform);
                run(
                    "UPDATE games SET steam_app_id = COALESCE(steam_app_id, ?1), extra_json = ?2, playtime_sec = MAX(playtime_sec, ?3),
                       last_played = NULLIF(MAX(COALESCE(last_played, 0), COALESCE(?4, 0)), 0),
                       installed = CASE WHEN ?5 THEN 0 ELSE installed END
                     WHERE id = ?6",
                    params![d.steam_app_id, extra, played, d.last_played, gone, o.id],
                )?;
                res.removed += gone as usize;
            } else {
                run(
                    "INSERT INTO games (platform, platform_game_id, name, installed, added_at, steam_app_id, extra_json, playtime_sec, last_played)
                     VALUES (?, ?, ?, 0, ?, ?, ?, ?, ?)",
                    params![d.platform, d.id, d.name, at, d.steam_app_id, extra, played, d.last_played],
                )?;
                res.added += 1;
            }
        }

        // Só plataformas realmente escaneadas agora podem perder jogos.
        for (key, o) in &old {
            if o.installed && !o.manual && scanned.contains(key.0.as_str()) && !seen.contains(key) {
                run("UPDATE games SET installed = 0 WHERE id = ?", [o.id])?;
                res.removed += 1;
            }
        }
        Ok(())
    })?;
    Ok(res)
}

pub fn insert_manual(d: &Detected) -> Result<i64> {
    let launch = serde_json::to_string(&d.launch)?;
    if let Some(id) = find(d.platform, &d.id) {
        run("UPDATE games SET executable = ?, launch_json = ?, installed = 1, name = ? WHERE id = ?", params![d.executable, launch, d.name, id])?;
        return Ok(id);
    }
    with(|c| {
        run(
            "INSERT INTO games (platform, platform_game_id, name, install_dir, executable, launch_json, process_names_json, installed, added_at, settings_json)
             VALUES (?, ?, ?, ?, ?, ?, ?, 1, ?, '{\"manualEntry\":true}')",
            params![d.platform, d.id, d.name, d.install_dir, d.executable, launch, serde_json::to_string(&d.process_names)?, now()],
        )?;
        Ok(c.last_insert_rowid())
    })
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

pub fn update_game(id: i64, patch: &Map<String, Value>) -> Result<()> {
    let Some(g) = get_game(id)? else { bail!("Jogo não encontrado") };
    tx(|_| {
        let name = patch.get("name").and_then(Value::as_str).map(|n| cut(n.trim(), 200)).filter(|n| !n.is_empty());
        if let Some(n) = name {
            run("UPDATE games SET name = ? WHERE id = ?", params![n, id])?;
        }
        if let Some(b) = patch.get("favorite").and_then(Value::as_bool) {
            run("UPDATE games SET favorite = ? WHERE id = ?", params![b, id])?;
        }
        if let Some(b) = patch.get("hidden").and_then(Value::as_bool) {
            run("UPDATE games SET hidden = ? WHERE id = ?", params![b, id])?;
        }
        if let Some(a) = patch.get("launchArgs").and_then(Value::as_str) {
            run("UPDATE games SET launch_args = ? WHERE id = ?", params![cut(a, 1000), id])?;
        }
        if let Some(a) = patch.get("steamAppId") {
            run("UPDATE games SET steam_app_id = ? WHERE id = ?", params![a.as_i64().filter(|n| *n > 0), id])?;
        }
        if let Some(p) = patch.get("settings").and_then(Value::as_object) {
            let s = apply_settings(&g, p)?;
            run("UPDATE games SET settings_json = ? WHERE id = ?", params![serde_json::to_string(&s)?, id])?;
        }
        Ok(())
    })
}

fn apply_settings(g: &Game, p: &Map<String, Value>) -> Result<GameSettings> {
    let mut s = g.settings.clone();
    let text = |v: &Value| v.as_str().map(|s| cut(s.trim(), 500)).filter(|s| !s.is_empty());
    for (k, v) in p {
        match k.as_str() {
            "preferDirect" => s.prefer_direct = v.as_bool().unwrap_or(false),
            "hideFromRecent" => s.hide_from_recent = v.as_bool().unwrap_or(false),
            "sortName" => s.sort_name = text(v),
            "customExecutable" => s.custom_executable = text(v),
            "monitorProcess" => s.monitor_process = text(v).filter(|n| n.chars().all(|c| c.is_alphanumeric() || "_ .()+-".contains(c))),
            _ => {}
        }
    }
    if let Some(e) = &s.custom_executable
        && (!g.install_dir.as_ref().is_some_and(|d| is_inside(d, e)) || !e.to_lowercase().ends_with(".exe")) {
            bail!("O executável precisa estar dentro da pasta de instalação do jogo");
        }
    Ok(s)
}

pub fn set_meta(id: i64, meta: &Value) -> Result<()> {
    run("UPDATE games SET meta_json = ? WHERE id = ?", params![meta.to_string(), id]).map(drop)
}

pub fn remove_game(id: i64) -> Result<()> {
    tx(|_| {
        run("DELETE FROM games WHERE id = ?", [id])?;
        for t in ["category_games", "sessions", "images"] {
            run(&format!("DELETE FROM {t} WHERE game_id = ?"), [id])?;
        }
        Ok(())
    })
}

pub fn reset() -> Result<()> {
    tx(|c| Ok(c.execute_batch("DELETE FROM games; DELETE FROM images; DELETE FROM category_games; DELETE FROM sessions;")?))?;
    kv_set("lastScanAt", &0)
}

// ---------------- Sessões ----------------

pub fn record_launch(id: i64, at: i64) -> Result<()> {
    run("UPDATE games SET last_played = ? WHERE id = ?", [at, id]).map(drop)
}

pub fn record_session(id: i64, start: i64, end: i64) -> Result<()> {
    let dur = (end - start) / 1000;
    if dur < 5 {
        return Ok(());
    }
    tx(|_| {
        run("INSERT INTO sessions (game_id, started_at, ended_at, duration_sec) VALUES (?, ?, ?, ?)", [id, start, end, dur])?;
        run("UPDATE games SET playtime_sec = playtime_sec + ?, last_played = ? WHERE id = ?", [dur, start, id])?;
        Ok(())
    })
}

#[derive(Clone, Debug)]
pub struct Session {
    pub started_at: i64,
    pub duration_sec: i64,
}

pub fn sessions(id: i64, limit: i64) -> Result<Vec<Session>> {
    all("SELECT started_at, duration_sec FROM sessions WHERE game_id = ? ORDER BY started_at DESC LIMIT ?", [id, limit], |r| {
        Ok(Session { started_at: r.get(0)?, duration_sec: r.get(1)? })
    })
}

/// Segundos jogados em cada um dos últimos `days` dias (o último item é hoje).
pub fn daily_playtime(days: usize) -> Result<Vec<i64>> {
    use chrono::{Local, NaiveDate, TimeZone};
    let today = Local::now().date_naive();
    let day = |ms: i64| Local.timestamp_millis_opt(ms).single().map(|d| d.date_naive());
    let mut out = vec![0; days];
    let since = now() - (days as i64 + 1) * 86_400_000;
    for (at, sec) in all("SELECT started_at, duration_sec FROM sessions WHERE started_at > ?", [since], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let ago = day(at).map_or(-1, |d: NaiveDate| (today - d).num_days());
        if (0..days as i64).contains(&ago) {
            out[days - 1 - ago as usize] += sec;
        }
    }
    Ok(out)
}

// ---------------- Categorias ----------------

#[derive(Clone, Debug)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub games: Vec<i64>,
}

pub fn list_categories() -> Result<Vec<Category>> {
    let links = all("SELECT category_id, game_id FROM category_games ORDER BY position, rowid", [], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    })?;
    all("SELECT id, name FROM categories ORDER BY position, id", [], |r| {
        let id: i64 = r.get(0)?;
        Ok(Category { id, name: r.get(1)?, games: links.iter().filter(|l| l.0 == id).map(|l| l.1).collect() })
    })
}

fn clean_name(n: &str) -> Result<String> {
    let s = cut(n.trim(), 60);
    if s.is_empty() {
        bail!("Nome de categoria vazio");
    }
    Ok(s)
}

pub fn create_category(name: &str) -> Result<i64> {
    let name = clean_name(name)?;
    tx(|c| {
        let pos: i64 = one("SELECT COALESCE(MAX(position), -1) + 1 FROM categories", [])?.unwrap_or(0);
        run("INSERT INTO categories (name, position) VALUES (?, ?)", params![name, pos])?;
        Ok(c.last_insert_rowid())
    })
}

pub fn rename_category(id: i64, name: &str) -> Result<()> {
    run("UPDATE categories SET name = ? WHERE id = ?", params![clean_name(name)?, id]).map(drop)
}

pub fn delete_category(id: i64) -> Result<()> {
    tx(|_| {
        run("DELETE FROM categories WHERE id = ?", [id])?;
        run("DELETE FROM category_games WHERE category_id = ?", [id])?;
        Ok(())
    })
}

pub fn reorder_categories(ids: &[i64]) -> Result<()> {
    tx(|_| ids.iter().enumerate().try_for_each(|(i, id)| run("UPDATE categories SET position = ? WHERE id = ?", [i as i64, *id]).map(drop)))
}

pub fn set_game_categories(game: i64, ids: &[i64]) -> Result<()> {
    tx(|_| {
        let cur: HashSet<i64> = all("SELECT category_id FROM category_games WHERE game_id = ?", [game], |r| r.get(0))?.into_iter().collect();
        let next: HashSet<i64> = ids.iter().copied().collect();
        for c in cur.difference(&next) {
            run("DELETE FROM category_games WHERE category_id = ? AND game_id = ?", [*c, game])?;
        }
        for c in next.difference(&cur) {
            run(
                "INSERT OR IGNORE INTO category_games (category_id, game_id, position)
                 VALUES (?1, ?2, (SELECT COALESCE(MAX(position), -1) + 1 FROM category_games WHERE category_id = ?1))",
                [*c, game],
            )?;
        }
        Ok(())
    })
}

pub fn reorder_category_games(cat: i64, games: &[i64]) -> Result<()> {
    tx(|_| {
        games.iter().enumerate().try_for_each(|(i, g)| {
            run("UPDATE category_games SET position = ? WHERE category_id = ? AND game_id = ?", [i as i64, cat, *g]).map(drop)
        })
    })
}
