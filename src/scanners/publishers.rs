//! Ubisoft Connect, EA App, Riot Client e Rockstar Games Launcher.
use super::Ctx;
use crate::core::paths::env_dir;
use crate::core::types::{Detected, LaunchSpec};
use crate::core::win::{self, base, is_dir, is_file, HKLM};
use anyhow::Result;
use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

// ---------------- Ubisoft ----------------

const UBI: &str = "SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher";

pub fn ubisoft_available() -> bool {
    win::reg_value(HKLM, UBI, "InstallDir").is_some()
}

pub fn ubisoft(_: &Ctx) -> Result<Vec<Detected>> {
    let un = win::uninstall_entries();
    Ok(win::reg_children(HKLM, &format!("{UBI}\\Installs"))
        .into_iter()
        .filter_map(|k| {
            let dir = k.dir("InstallDir");
            if k.name.parse::<u32>().is_err() || !is_dir(&dir) {
                return None;
            }
            let entry = format!("uplay install {}", k.name);
            let name = un.iter().find(|u| u.name.to_lowercase() == entry).map(|u| u.get("DisplayName").to_string()).unwrap_or_else(|| base(&dir));
            let c = win::find_exes(&dir, 2, 150);
            let exe = win::pick_exe(&c, &name, &base(&dir));
            // Só a pasta temporária do Connect: o download ainda não terminou.
            if exe.is_none() && is_dir(format!("{dir}\\uplay_download")) {
                return None;
            }
            Some(Detected {
                platform: "ubisoft",
                id: k.name.clone(),
                // O Connect precisa autenticar: usa o protocolo oficial.
                launch: Some(LaunchSpec::Uri { uri: format!("uplay://launch/{}/0", k.name) }),
                process_names: win::process_names(&c, exe.as_deref()),
                name,
                install_dir: Some(dir),
                executable: exe,
                ..Default::default()
            })
        })
        .collect())
}

// ---------------- EA ----------------

pub fn ea_available() -> bool {
    win::reg_exists(HKLM, "SOFTWARE\\Electronic Arts\\EA Desktop") || is_dir("C:\\Program Files\\Electronic Arts\\EA Desktop")
}

pub fn ea(_: &Ctx) -> Result<Vec<Detected>> {
    static PUB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)electronic arts|^ea\b|ea games|ea swiss|respawn|codemasters|criterion|dice").unwrap());
    static TOOL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(ea app|ea desktop|origin|ea installer|ea anticheat|ea javelin)").unwrap());
    let mut seen = HashSet::new();
    let mut out = vec![];
    let mut add = |dir: String, name: String, id: &str| {
        if is_dir(&dir) && !TOOL.is_match(&name) && seen.insert(dir.to_lowercase()) {
            out.push(ea_game(dir, name, id));
        }
    };
    for u in win::uninstall_entries().iter().filter(|u| PUB.is_match(u.get("Publisher"))) {
        add(u.dir("InstallLocation"), u.get("DisplayName").into(), &u.name);
    }
    // Chaves antigas criadas por Origin e instaladores próprios.
    for root in ["SOFTWARE\\WOW6432Node\\EA Games", "SOFTWARE\\WOW6432Node\\Electronic Arts"] {
        for k in win::reg_children(HKLM, root) {
            let dir = if k.get("Install Dir").is_empty() { k.dir("InstallDir") } else { k.dir("Install Dir") };
            let name = if k.get("DisplayName").is_empty() { k.name.clone() } else { k.get("DisplayName").into() };
            add(dir, name, &k.name);
        }
    }
    Ok(out)
}

fn ea_game(dir: String, name: String, id: &str) -> Detected {
    static PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<filePath>\s*\[[^\]]+\]([^<]+)</filePath>").unwrap());
    let d = Path::new(&dir);
    // O instalador declara o executável oficial do jogo.
    let declared = win::read_text(d.join("__Installer\\installerdata.xml"))
        .ok()
        .and_then(|t| Some(win::s(d.join(PATH.captures(&t)?[1].trim()))))
        .filter(|p| is_file(p));
    let c = win::find_exes(d, 3, 150);
    let exe = declared.or_else(|| win::pick_exe(&c, &name, &base(d)));
    Detected {
        platform: "ea",
        id: id.into(),
        name,
        // O próprio jogo aciona o EA App para autenticar.
        launch: exe.as_deref().map(|e| LaunchSpec::exe(e, Some(&dir))),
        process_names: win::process_names(&c, exe.as_deref()),
        executable: exe,
        install_dir: Some(dir),
        ..Default::default()
    }
}

// ---------------- Riot ----------------

fn riot_data() -> PathBuf {
    env_dir("ProgramData").join("Riot Games")
}

pub fn riot_available() -> bool {
    riot_data().is_dir()
}

fn riot_client() -> Option<String> {
    let j = win::read_json(riot_data().join("RiotClientInstalls.json")).unwrap_or_default();
    ["rc_default", "rc_live", "rc_beta"]
        .iter()
        .filter_map(|k| j[*k].as_str())
        .chain(["C:\\Riot Games\\Riot Client\\RiotClientServices.exe"])
        .map(|p| p.replace('/', "\\"))
        .find(|p| is_file(p))
}

pub fn riot(_: &Ctx) -> Result<Vec<Detected>> {
    static DIR: LazyLock<Regex> = LazyLock::new(|| Regex::new("product_install_full_path:\\s*\"?([^\"\\r\\n]+)\"?").unwrap());
    let Some(client) = riot_client() else { return Ok(vec![]) };
    let meta = riot_data().join("Metadata");
    let mut out = vec![];
    for entry in win::list(&meta) {
        // Formato <produto>.<canal>, por exemplo valorant.live
        let Some((product, line)) = entry.split_once('.').filter(|(p, _)| *p != "riot_client") else { continue };
        let safe = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !safe(product) || !safe(line) {
            continue;
        }
        let Ok(y) = win::read_text(meta.join(&entry).join(format!("{entry}.product_settings.yaml"))) else { continue };
        let Some(dir) = DIR.captures(&y).map(|c| c[1].trim().replace('/', "\\")).filter(|d| is_dir(d)) else { continue };
        let (name, procs): (String, &[&str]) = match product {
            "league_of_legends" => ("League of Legends".into(), &["leagueclient.exe", "league of legends.exe"]),
            "valorant" => ("VALORANT".into(), &["valorant-win64-shipping.exe", "valorant.exe"]),
            "bacon" => ("Legends of Runeterra".into(), &["lor.exe"]),
            "lion" => ("2XKO".into(), &["2xko.exe"]),
            p => (p.replace('_', " "), &[]),
        };
        out.push(Detected {
            platform: "riot",
            id: entry.clone(),
            name,
            install_dir: Some(dir),
            launch: Some(LaunchSpec::Exe {
                path: client.clone(),
                cwd: None,
                args: Some(vec![format!("--launch-product={product}"), format!("--launch-patchline={line}")]),
            }),
            process_names: procs.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        });
    }
    Ok(out)
}

// ---------------- Rockstar ----------------

const ROCKSTAR: &str = "SOFTWARE\\WOW6432Node\\Rockstar Games";

pub fn rockstar_available() -> bool {
    win::reg_exists(HKLM, &format!("{ROCKSTAR}\\Launcher"))
}

/// Executáveis de entrada oficiais e os processos de cada jogo.
fn known(name: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match name.to_lowercase().as_str() {
        "grand theft auto v" => (&["PlayGTAV.exe", "GTA5.exe"], &["gta5.exe", "gta5_enhanced.exe"]),
        "grand theft auto v enhanced" => (&["PlayGTAV.exe", "GTA5_Enhanced.exe"], &["gta5_enhanced.exe"]),
        "red dead redemption 2" => (&["RDR2.exe"], &["rdr2.exe"]),
        "red dead redemption" => (&["RDR.exe"], &["rdr.exe"]),
        "l.a. noire" => (&["LANoire.exe"], &["lanoire.exe"]),
        "max payne 3" => (&["MaxPayne3.exe"], &["maxpayne3.exe"]),
        "grand theft auto iv" => (&["GTAIV.exe"], &["gtaiv.exe"]),
        "bully: scholarship edition" => (&["Bully.exe"], &["bully.exe"]),
        _ => (&[], &[]),
    }
}

pub fn rockstar(_: &Ctx) -> Result<Vec<Detected>> {
    static SKIP: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)launcher|social club").unwrap());
    static SLUG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9_]+").unwrap());
    let mut seen = HashSet::new();
    let mut out = vec![];
    let from_reg = win::reg_children(HKLM, ROCKSTAR).into_iter().map(|k| (k.name.clone(), k.dir("InstallFolder")));
    let un = win::uninstall_entries();
    let from_un = un.iter().filter(|u| u.get("Publisher").to_lowercase().contains("rockstar games")).map(|u| (u.get("DisplayName").to_string(), u.dir("InstallLocation")));
    for (name, dir) in from_reg.chain(from_un) {
        if !is_dir(&dir) || SKIP.is_match(&name) || !seen.insert(dir.to_lowercase()) {
            continue;
        }
        let (exes, procs) = known(&name);
        let c = win::find_exes(&dir, 2, 100);
        let exe = exes.iter().map(|e| win::s(Path::new(&dir).join(e))).find(|p| is_file(p)).or_else(|| win::pick_exe(&c, &name, &base(&dir)));
        out.push(Detected {
            platform: "rockstar",
            id: SLUG.replace_all(&name.to_lowercase(), "-").into_owned(),
            name,
            launch: exe.as_deref().map(|e| LaunchSpec::exe(e, Some(&dir))),
            process_names: if procs.is_empty() { win::process_names(&c, exe.as_deref()) } else { procs.iter().map(|s| s.to_string()).collect() },
            executable: exe,
            install_dir: Some(dir),
            ..Default::default()
        });
    }
    Ok(out)
}
