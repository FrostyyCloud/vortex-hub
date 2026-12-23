//! Steam: jogos instalados e andamento de downloads, lidos dos appmanifests.
use super::{steam_account, Ctx};
use crate::core::types::{Detected, ImageSet, LaunchSpec};
use crate::core::win::{self, vnum, vobj, vstr, HKCU, HKLM};
use anyhow::Result;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Ferramentas e runtimes da Steam que não são jogos.
const NON_GAMES: &[i64] = &[228980, 1070560, 1391110, 1628350, 1493710, 1826330, 250820, 1007, 243750, 1113280, 2180100, 2348590];
static NON_GAME_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(steamworks common|steam linux runtime|proton|steamvr|steam audio|spacewar|source sdk|dedicated server)").unwrap()
});

pub fn is_tool(appid: i64) -> bool {
    NON_GAMES.contains(&appid)
}

pub fn root() -> Option<PathBuf> {
    [
        win::reg_value(HKCU, "Software\\Valve\\Steam", "SteamPath"),
        win::reg_value(HKLM, "SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath"),
        win::reg_value(HKLM, "SOFTWARE\\Valve\\Steam", "InstallPath"),
        Some("C:\\Program Files (x86)\\Steam".into()),
    ]
    .into_iter()
    .flatten()
    .map(|p| PathBuf::from(p.replace('/', "\\")))
    .find(|p| p.is_dir())
}

pub fn available() -> bool {
    root().is_some()
}

fn libraries(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    let mut seen = HashSet::from([win::s(root).to_lowercase()]);
    for f in ["steamapps\\libraryfolders.vdf", "config\\libraryfolders.vdf"] {
        let Ok(t) = win::read_text(root.join(f)) else { continue };
        let v = win::parse_vdf(&t);
        for e in vobj(&v, &["libraryfolders"]).into_iter().flat_map(Map::values) {
            let p = e.as_str().or_else(|| e.get("path")?.as_str()).unwrap_or("");
            if p.contains(['\\', '/']) && win::is_dir(p) && seen.insert(p.to_lowercase()) {
                out.push(p.into());
            }
        }
    }
    out
}

fn manifests(root: &Path) -> Vec<(PathBuf, PathBuf)> {
    libraries(root)
        .into_iter()
        .flat_map(|lib| {
            let apps = lib.join("steamapps");
            win::list(&apps)
                .into_iter()
                .filter(|f| f.to_lowercase().strip_prefix("appmanifest_").and_then(|r| r.strip_suffix(".acf")).is_some_and(|id| id.parse::<u32>().is_ok()))
                .map(|f| (apps.clone(), apps.join(f)))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn read_manifest(f: &Path) -> Option<Map<String, Value>> {
    match win::parse_vdf(&win::read_text(f).ok()?).remove("appstate")? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

pub fn scan(ctx: &Ctx) -> Result<Vec<Detected>> {
    let Some(root) = root() else { return Ok(vec![]) };
    let exe = root.join("steam.exe");
    let times = steam_account::playtimes(&root);
    let mut out = vec![];
    let mut installed = HashSet::new();
    for (apps, f) in manifests(&root) {
        let Some(st) = read_manifest(&f) else { continue };
        let (id, name, folder) = (vnum(&st, "appid"), vstr(&st, "name").trim(), vstr(&st, "installdir"));
        if id <= 0 || name.is_empty() || is_tool(id) || NON_GAME_NAME.is_match(name) {
            continue;
        }
        // Downloads em andamento continuam "não instalados" até terminar.
        let dir = apps.join("common").join(folder);
        if vnum(&st, "stateflags") & flag::INSTALLED == 0 || folder.is_empty() || !dir.is_dir() || !installed.insert(id) {
            continue;
        }
        let c = win::find_exes(&dir, 3, 200);
        let main = win::pick_exe(&c, name, folder);
        let dlcs: Vec<&str> = vobj(&st, &["installeddepots"])
            .into_iter()
            .flat_map(Map::values)
            .filter_map(|d| d.get("dlcappid")?.as_str())
            .collect();
        let t = times.get(&id);
        out.push(Detected {
            platform: "steam",
            id: id.to_string(),
            name: name.into(),
            install_dir: Some(win::s(&dir)),
            // Mecanismo oficial: -applaunch inicia o jogo com o cliente minimizado.
            launch: Some(if exe.is_file() {
                LaunchSpec::Exe { path: win::s(&exe), cwd: None, args: Some(vec!["-silent".into(), "-applaunch".into(), id.to_string()]) }
            } else {
                LaunchSpec::Uri { uri: format!("steam://rungameid/{id}") }
            }),
            process_names: win::process_names(&c, main.as_deref()),
            executable: main,
            steam_app_id: Some(id),
            size_bytes: Some(vnum(&st, "sizeondisk")).filter(|n| *n > 0),
            local: local_art(&root, id),
            playtime_sec: t.map_or(0, |t| t.minutes * 60),
            last_played: t.and_then(|t| t.last),
            extra: json!({ "installedDlcIds": dlcs, "buildId": st.get("buildid") }).as_object().cloned().unwrap_or_default(),
            ..Default::default()
        });
    }
    if ctx.settings.show_account_games {
        out.extend(steam_account::games(&root, &installed, &times));
    }
    Ok(out)
}

/// Artes que o próprio cliente já baixou (estrutura antiga e nova da pasta de cache).
fn local_art(root: &Path, id: i64) -> ImageSet {
    let cache = root.join("appcache").join("librarycache");
    let find = |old: &str, new: &str| {
        let sub = cache.join(id.to_string());
        let direct = [cache.join(format!("{id}{old}")), sub.join(new)].into_iter().find(|p| p.is_file());
        // Em versões recentes, cada arte fica em uma subpasta com nome de hash.
        direct.or_else(|| win::list(&sub).into_iter().map(|d| sub.join(d).join(new)).find(|p| p.is_file())).map(win::s)
    };
    ImageSet {
        cover: find("_library_600x900.jpg", "library_600x900.jpg"),
        hero: find("_library_hero.jpg", "library_hero.jpg"),
        logo: find("_logo.png", "logo.png"),
        icon: None,
    }
}

// ---------------- Downloads ----------------

mod flag {
    pub const UPDATE_REQUIRED: i64 = 2;
    pub const INSTALLED: i64 = 4;
    pub const RUNNING: i64 = 256;
    pub const PAUSED: i64 = 512;
    pub const STARTED: i64 = 1024;
    pub const VALIDATING: i64 = 131_072;
    pub const PREALLOC: i64 = 524_288;
    pub const DOWNLOADING: i64 = 1_048_576;
    pub const STAGING: i64 = 2_097_152;
    pub const COMMITTING: i64 = 4_194_304;
    pub const BUSY: i64 = RUNNING | PAUSED | STARTED | VALIDATING | PREALLOC | DOWNLOADING | STAGING | COMMITTING;
}

pub struct Download {
    pub appid: i64,
    pub flags: i64,
    pub installed: bool,
    /// Há instalação, atualização ou verificação em andamento.
    pub active: bool,
    pub done: u64,
    pub total: u64,
    pub staged: u64,
    pub to_stage: u64,
}

pub fn status(f: i64) -> &'static str {
    let has = |x| f & x != 0;
    match () {
        _ if has(flag::PAUSED) => "paused",
        _ if has(flag::VALIDATING) => "verifying",
        _ if has(flag::COMMITTING) => "committing",
        _ if has(flag::STAGING) => "staging",
        _ if has(flag::PREALLOC) => "preallocating",
        _ if has(flag::DOWNLOADING | flag::RUNNING) => "downloading",
        _ if has(flag::STARTED | flag::UPDATE_REQUIRED) => "queued",
        _ => "unknown",
    }
}

fn download(st: &Map<String, Value>) -> Download {
    let flags = vnum(st, "stateflags");
    let n = |k| vnum(st, k).max(0) as u64;
    let total = n("bytestodownload");
    Download {
        appid: vnum(st, "appid"),
        flags,
        installed: flags & flag::INSTALLED != 0 && flags & (flag::RUNNING | flag::STARTED) == 0,
        // Atualização adiada (só a marca "necessária") não conta como download ativo.
        active: flags & flag::BUSY != 0 || (flags & flag::INSTALLED == 0 && total > 0),
        done: n("bytesdownloaded"),
        total,
        staged: n("bytesstaged"),
        to_stage: n("bytestostage"),
    }
}

pub fn download_state(appid: i64) -> Option<Download> {
    let file = format!("appmanifest_{appid}.acf");
    libraries(&root()?).into_iter().find_map(|l| read_manifest(&l.join("steamapps").join(&file))).map(|m| download(&m))
}

pub fn active_downloads() -> Vec<Download> {
    let Some(root) = root() else { return vec![] };
    manifests(&root).iter().filter_map(|(_, f)| read_manifest(f)).map(|m| download(&m)).filter(|d| d.active && d.appid > 0 && !is_tool(d.appid)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dl(flags: i64, total: &str) -> Download {
        download(&win::parse_vdf(&format!("\"StateFlags\" \"{flags}\" \"BytesToDownload\" \"{total}\" \"appid\" \"5\"")))
    }

    #[test]
    fn state_flags() {
        assert!(dl(4, "0").installed && !dl(4, "0").active);
        assert!(!dl(6, "100").active, "atualização só agendada");
        let d = dl(1026 | flag::DOWNLOADING, "100");
        assert!(d.active && !d.installed && status(d.flags) == "downloading");
        assert_eq!(status(flag::PAUSED | flag::RUNNING), "paused");
    }
}
