//! SQLite nativo. Cada alteração grava só as páginas tocadas (a versão 1 regravava o arquivo inteiro).
use super::paths::paths;
use anyhow::{Context, Result};
use parking_lot::ReentrantMutex;
use rusqlite::{types::FromSql, Connection, OptionalExtension, Params, Row};
use serde::{de::DeserializeOwned, Serialize};
use std::sync::OnceLock;

static DB: OnceLock<ReentrantMutex<Connection>> = OnceLock::new();

const MIGRATIONS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS games (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       platform TEXT NOT NULL,
       platform_game_id TEXT NOT NULL,
       name TEXT NOT NULL,
       install_dir TEXT,
       executable TEXT,
       launch_json TEXT,
       process_names_json TEXT NOT NULL DEFAULT '[]',
       installed INTEGER NOT NULL DEFAULT 1,
       hidden INTEGER NOT NULL DEFAULT 0,
       favorite INTEGER NOT NULL DEFAULT 0,
       added_at INTEGER NOT NULL,
       last_played INTEGER,
       playtime_sec INTEGER NOT NULL DEFAULT 0,
       launch_args TEXT NOT NULL DEFAULT '',
       steam_app_id INTEGER,
       size_bytes INTEGER,
       settings_json TEXT NOT NULL DEFAULT '{}',
       meta_json TEXT,
       extra_json TEXT NOT NULL DEFAULT '{}',
       UNIQUE(platform, platform_game_id)
     );
     CREATE TABLE IF NOT EXISTS images (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       game_id INTEGER NOT NULL,
       kind TEXT NOT NULL,
       path TEXT NOT NULL,
       source TEXT NOT NULL,
       active INTEGER NOT NULL DEFAULT 0,
       created_at INTEGER NOT NULL
     );
     CREATE INDEX IF NOT EXISTS idx_images_game ON images(game_id, kind);
     CREATE TABLE IF NOT EXISTS categories (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       name TEXT NOT NULL,
       position INTEGER NOT NULL DEFAULT 0
     );
     CREATE TABLE IF NOT EXISTS category_games (
       category_id INTEGER NOT NULL,
       game_id INTEGER NOT NULL,
       position INTEGER NOT NULL DEFAULT 0,
       PRIMARY KEY(category_id, game_id)
     );
     CREATE TABLE IF NOT EXISTS sessions (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       game_id INTEGER NOT NULL,
       started_at INTEGER NOT NULL,
       ended_at INTEGER NOT NULL,
       duration_sec INTEGER NOT NULL
     );
     CREATE INDEX IF NOT EXISTS idx_sessions_game ON sessions(game_id);
     CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    // 2.0: cor dominante de cada arte.
    "ALTER TABLE images ADD COLUMN color TEXT;",
];

pub fn open() -> Result<()> {
    let file = &paths().db;
    let mut conn = None;
    if file.exists() {
        match try_open(file) {
            Ok(c) => conn = Some(c),
            Err(e) => {
                // Banco corrompido: preserva uma cópia e recomeça limpo.
                crate::error!("db", "Banco corrompido, criando novo: {e}");
                let bad = file.with_extension(format!("db.corrupt-{}", super::now()));
                std::fs::rename(file, bad).context("não foi possível preservar o banco corrompido")?;
            }
        }
    }
    let conn = match conn {
        Some(c) => c,
        None => try_open(file)?,
    };
    migrate(&conn)?;
    let _ = DB.set(ReentrantMutex::new(conn));
    crate::info!("db", "Banco aberto {}", file.display());
    Ok(())
}

fn try_open(file: &std::path::Path) -> Result<Connection> {
    let c = Connection::open(file)?;
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    let ok: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    anyhow::ensure!(ok == "ok", "{ok}");
    Ok(c)
}

fn migrate(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (v INTEGER NOT NULL)")?;
    let v: Option<i64> = c.query_row("SELECT v FROM schema_version LIMIT 1", [], |r| r.get(0)).optional()?;
    if v.is_none() {
        c.execute("INSERT INTO schema_version (v) VALUES (0)", [])?;
    }
    let from = v.unwrap_or(0).max(0) as usize;
    // Cópia de segurança antes de mudar o formato de uma biblioteca existente.
    if from > 0 && from < MIGRATIONS.len() {
        let dst = paths().backups.join(format!("antes-da-2.0-{}.db", super::now()));
        std::fs::copy(&paths().db, &dst).context("cópia de segurança do banco")?;
        crate::info!("db", "Cópia de segurança em {}", dst.display());
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(from) {
        let tx = c.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.execute("UPDATE schema_version SET v = ?", [i as i64 + 1])?;
        tx.commit()?;
    }
    Ok(())
}

/// Acesso ao banco. O bloqueio é reentrante: funções que já têm o banco podem chamar outras.
pub fn with<T>(f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let g = DB.get().context("Banco de dados não inicializado")?.lock();
    f(&g)
}

/// Executa tudo ou nada.
pub fn tx<T>(f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    with(|c| {
        let t = c.unchecked_transaction()?;
        let r = f(&t)?;
        t.commit()?;
        Ok(r)
    })
}

pub fn run(sql: &str, p: impl Params) -> Result<usize> {
    with(|c| Ok(c.prepare_cached(sql)?.execute(p)?))
}

pub fn all<T>(sql: &str, p: impl Params, f: impl FnMut(&Row) -> rusqlite::Result<T>) -> Result<Vec<T>> {
    with(|c| {
        let mut st = c.prepare_cached(sql)?;
        let rows = st.query_map(p, f)?.collect::<rusqlite::Result<Vec<T>>>()?;
        Ok(rows)
    })
}

pub fn one<T: FromSql>(sql: &str, p: impl Params) -> Result<Option<T>> {
    with(|c| Ok(c.prepare_cached(sql)?.query_row(p, |r| r.get::<_, Option<T>>(0)).optional()?.flatten()))
}

pub fn kv_get<T: DeserializeOwned>(key: &str) -> Option<T> {
    let s: String = one("SELECT value FROM kv WHERE key = ?", [key]).ok()??;
    serde_json::from_str(&s).ok()
}

pub fn kv_set(key: &str, v: &impl Serialize) -> Result<()> {
    run(
        "INSERT INTO kv (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, &serde_json::to_string(v)?],
    )?;
    Ok(())
}
