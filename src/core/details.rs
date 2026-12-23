//! Dados da página do jogo. Só mostra o que existe de verdade no computador.
use super::types::{platform_label, Game, LaunchSpec};
use super::library;
use crate::core::paths::{env_dir, path_key};
use anyhow::Result;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;

const MOD_DIRS: &[&str] = &["mods", "BepInEx\\plugins", "MelonLoader\\Mods", "scripts", "plugins"];
const MOD_EXTS: &[&str] = &["jar", "disabled", "dll", "asi", "pak", "zip", "esp", "esm", "lua", "package"];

pub struct Details {
    pub sessions: Vec<library::Session>,
    pub mods: Vec<Mod>,
    pub dlcs: Vec<String>,
    pub technical: Vec<(&'static str, String)>,
}

pub struct Mod {
    pub name: String,
    pub enabled: bool,
}

/// Lista mods somente quando há uma pasta de mods identificável.
fn mods(g: &Game) -> Vec<Mod> {
    let Some(dir) = &g.install_dir else { return vec![] };
    let root = if g.platform == "minecraft" && g.platform_game_id == "java" { env_dir("APPDATA").join(".minecraft") } else { PathBuf::from(dir) };
    let mut out = vec![];
    let mut seen = HashSet::new();
    for d in MOD_DIRS {
        let dir = root.join(d);
        if !dir.is_dir() || !seen.insert(path_key(&dir)) {
            continue;
        }
        // "scripts" e "plugins" são nomes comuns: só contam com extensões típicas de mods.
        let strict = matches!(*d, "scripts" | "plugins");
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let ext = name.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
            let is_file = e.file_type().is_ok_and(|t| t.is_file());
            if strict && !matches!(ext.as_str(), "asi" | "dll") || is_file && !MOD_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let label = name.trim_end_matches(".disabled").trim_end_matches(".jar");
            out.push(Mod { name: label.into(), enabled: ext != "disabled" });
            if out.len() >= 500 {
                return out;
            }
        }
    }
    out
}

fn bytes(n: i64) -> String {
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    let unit = ["B", "KB", "MB", "GB", "TB"][i];
    if i == 0 { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") }
}

pub fn get(id: i64) -> Result<Option<Details>> {
    let Some(g) = library::get_game(id)? else { return Ok(None) };
    let x = library::extra(id);
    let text = |k: &str| match x.get(k) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) if n.as_i64() != Some(0) => Some(n.to_string()),
        _ => None,
    };
    let mode = g.launch.as_ref().map(|l| match l {
        _ if g.settings.prefer_direct => "Executável direto (personalizado)",
        LaunchSpec::Uri { .. } => "Protocolo oficial da plataforma",
        LaunchSpec::Appx { .. } => "Aplicativo da Microsoft Store",
        LaunchSpec::Exe { .. } => "Executável",
    });
    let hydra_time = x.get("hydraPlaytimeSec").and_then(Value::as_i64).filter(|s| *s > 0).map(|s| match (s / 3600, s % 3600 / 60) {
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m} min"),
    });
    let technical = [
        ("Plataforma", Some(platform_label(&g.platform).to_string())),
        ("ID na plataforma", Some(g.platform_game_id.clone())),
        ("Steam AppID", g.steam_app_id.map(|n| n.to_string())),
        ("Pasta de instalação", g.install_dir.clone()),
        ("Executável", g.executable.clone()),
        ("Tamanho em disco", g.size_bytes.filter(|n| *n > 0).map(bytes)),
        ("Modo de inicialização", mode.map(Into::into)),
        ("Processos monitorados", Some(g.process_names.iter().take(6).cloned().collect::<Vec<_>>().join(", ")).filter(|s| !s.is_empty())),
        ("Versão", text("version")),
        ("Build", text("buildId")),
        ("Versão do Minecraft", text("gameVersion")),
        ("Mod loader", text("modLoader")),
        ("Tempo registrado no Hydra", hydra_time),
        ("Publicadora", text("publisher")),
    ]
    .into_iter()
    .filter_map(|(label, v)| Some((label, v?)))
    .collect();

    let known = g.meta.as_ref().and_then(|m| m["dlcs"].as_array()).cloned().unwrap_or_default();
    let dlcs = x
        .get("installedDlcIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|d| {
            let name = known.iter().find(|k| k["id"] == d).and_then(|k| k["name"].as_str());
            name.map(str::to_string).unwrap_or_else(|| format!("DLC {d}"))
        })
        .collect();

    Ok(Some(Details { sessions: library::sessions(id, 50)?, mods: mods(&g), dlcs, technical }))
}
