//! Minecraft Launcher e instâncias de CurseForge e Modrinth.
use super::{xbox, Ctx};
use crate::core::paths::env_dir;
use crate::core::types::{Detected, LaunchSpec};
use crate::core::win::{self, is_dir, is_file};
use anyhow::Result;
use serde_json::{json, Map, Value};
use std::path::PathBuf;

const LAUNCHER: &str = "Microsoft.4297127D64EC6";
const BEDROCK: &str = "Microsoft.MinecraftUWP";

fn dot_minecraft() -> PathBuf {
    env_dir("APPDATA").join(".minecraft")
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn first_file(c: impl IntoIterator<Item = PathBuf>) -> Option<String> {
    c.into_iter().find(is_file_ref).map(win::s)
}
fn is_file_ref(p: &PathBuf) -> bool {
    is_file(p)
}

// ---------------- Oficial ----------------

pub fn available() -> bool {
    is_dir(dot_minecraft()) || xbox::packages(|n, _| n == LAUNCHER || n == BEDROCK).is_ok_and(|p| !p.is_empty())
}

pub fn scan(_: &Ctx) -> Result<Vec<Detected>> {
    let pkgs = xbox::packages(|n, _| n == LAUNCHER || n == BEDROCK)?;
    let store = pkgs.iter().find(|p| p.name == LAUNCHER);
    let classic = first_file([
        "C:\\Program Files (x86)\\Minecraft Launcher\\MinecraftLauncher.exe".into(),
        "C:\\Program Files\\Minecraft Launcher\\MinecraftLauncher.exe".into(),
        env_dir("LOCALAPPDATA").join("Programs\\Minecraft Launcher\\MinecraftLauncher.exe"),
    ]);
    let mut out = vec![];
    let launch = store.map(|p| LaunchSpec::Appx { aumid: format!("{}!Minecraft", p.family) }).or_else(|| classic.as_deref().map(|c| LaunchSpec::exe(c, None)));
    if launch.is_some() {
        let dot = dot_minecraft();
        let versions: Vec<_> = win::list(dot.join("versions")).into_iter().take(50).collect();
        out.push(Detected {
            platform: "minecraft",
            id: "java".into(),
            name: "Minecraft: Java Edition".into(),
            install_dir: if is_dir(&dot) { Some(win::s(dot)) } else { store.map(|p| p.dir.clone()) },
            executable: classic,
            launch,
            process_names: vec!["javaw.exe".into()],
            extra: obj(json!({ "versions": versions })),
            ..Default::default()
        });
    }
    if let Some(b) = pkgs.iter().find(|p| p.name == BEDROCK) {
        out.push(Detected {
            platform: "minecraft",
            id: "bedrock".into(),
            name: "Minecraft for Windows (Bedrock)".into(),
            install_dir: Some(b.dir.clone()),
            launch: Some(LaunchSpec::Appx { aumid: format!("{}!App", b.family) }),
            process_names: vec!["minecraft.windows.exe".into()],
            ..Default::default()
        });
    }
    Ok(out)
}

/// Os dois apps não têm um comando público para abrir uma instância: o Vortex abre o app oficial.
fn instance(platform: &'static str, id: String, name: String, dir: PathBuf, exe: Option<&str>, extra: Value) -> Detected {
    Detected {
        platform,
        id,
        name,
        install_dir: Some(win::s(dir)),
        launch: exe.map(|e| LaunchSpec::exe(e, None)),
        process_names: vec!["javaw.exe".into()],
        extra: obj(extra),
        ..Default::default()
    }
}

// ---------------- CurseForge ----------------

fn curseforge_exe() -> Option<String> {
    first_file([env_dir("LOCALAPPDATA").join("Programs\\CurseForge Windows\\CurseForge.exe"), "C:\\Program Files\\CurseForge Windows\\CurseForge.exe".into()]).or_else(|| {
        let un = win::uninstall_entries();
        let icon = un.iter().find(|u| u.get("DisplayName").to_lowercase().starts_with("curseforge"))?.get("DisplayIcon").replace('"', "");
        let icon = icon.rsplit_once(',').map(|(p, _)| p.to_string()).unwrap_or(icon);
        (icon.to_lowercase().ends_with(".exe") && is_file(&icon)).then_some(icon)
    })
}

fn curseforge_roots() -> Vec<PathBuf> {
    let home = env_dir("USERPROFILE");
    let mut v = vec![home.join("curseforge\\minecraft\\Instances"), home.join("Documents\\Curse\\Minecraft\\Instances")];
    if let Ok(j) = win::read_json(env_dir("APPDATA").join("CurseForge\\settings.json")) {
        let p = j["minecraftSettings"]["instancesPath"].as_str().or(j["minecraft"]["instancesPath"].as_str());
        v.extend(p.map(PathBuf::from));
    }
    v.retain(|p| is_dir(p));
    v.dedup();
    v
}

pub fn curseforge_available() -> bool {
    !curseforge_roots().is_empty() || curseforge_exe().is_some()
}

pub fn curseforge(_: &Ctx) -> Result<Vec<Detected>> {
    let exe = curseforge_exe();
    let mut out = vec![];
    for root in curseforge_roots() {
        for inst in win::list(&root) {
            let dir = root.join(&inst);
            let Ok(j) = win::read_json(dir.join("minecraftinstance.json")) else { continue };
            let extra = json!({
                "kind": "minecraft-instance", "gameVersion": j["gameVersion"], "modLoader": j["baseModLoader"]["name"],
                "addons": j["installedAddons"].as_array().map(Vec::len)
            });
            let name = j["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&inst).to_string();
            out.push(instance("curseforge", inst, name, dir, exe.as_deref(), extra));
        }
    }
    Ok(out)
}

// ---------------- Modrinth ----------------

fn modrinth_data() -> Vec<PathBuf> {
    let a = env_dir("APPDATA");
    [a.join("ModrinthApp"), a.join("com.modrinth.theseus")].into_iter().filter(|p| is_dir(p)).collect()
}

fn modrinth_exe() -> Option<String> {
    let l = env_dir("LOCALAPPDATA");
    const EXE: &str = "Modrinth App\\Modrinth App.exe";
    first_file([l.join(EXE), l.join("Programs").join(EXE), PathBuf::from("C:\\Program Files").join(EXE)]).or_else(|| {
        let un = win::uninstall_entries();
        let dir = un.iter().find(|u| u.get("DisplayName").to_lowercase().starts_with("modrinth app"))?.dir("InstallLocation");
        first_file([PathBuf::from(dir).join("Modrinth App.exe")])
    })
}

pub fn modrinth_available() -> bool {
    !modrinth_data().is_empty() || modrinth_exe().is_some()
}

pub fn modrinth(_: &Ctx) -> Result<Vec<Detected>> {
    let exe = modrinth_exe();
    let mut out = vec![];
    for data in modrinth_data() {
        for p in win::list(data.join("profiles")) {
            let dir = data.join("profiles").join(&p);
            if !is_dir(&dir) {
                continue;
            }
            // Versões novas guardam os dados em app.db; o nome da pasta já é o do perfil.
            let j = win::read_json(dir.join("profile.json")).unwrap_or_default();
            let get = |k: &str| j["metadata"][k].as_str().or(j[k].as_str()).map(str::to_string);
            let extra = json!({ "kind": "minecraft-instance", "gameVersion": get("game_version"), "modLoader": get("loader") });
            let name = get("name").unwrap_or_else(|| p.clone());
            out.push(instance("modrinth", p, name, dir, exe.as_deref(), extra));
        }
    }
    Ok(out)
}
