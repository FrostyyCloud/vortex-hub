//! Xbox e Microsoft Store: pacotes do usuário que declaram um `MicrosoftGame.config`.
use super::Ctx;
use crate::core::types::{Detected, ImageSet, LaunchSpec};
use crate::core::win::{self, is_file};
use anyhow::Result;
use regex::Regex;
use serde_json::json;
use std::path::Path;
use windows::core::HSTRING;
use windows::Management::Deployment::PackageManager;
use windows::ApplicationModel::Package;

pub struct Pkg {
    pub name: String,
    pub family: String,
    pub dir: String,
    display: String,
    app_id: Option<String>,
}

/// Pacotes do usuário atual, filtrados antes das consultas mais lentas.
pub fn packages(keep: impl Fn(&str, &str) -> bool) -> Result<Vec<Pkg>> {
    let read = |p: &Package| -> windows::core::Result<Option<Pkg>> {
        if p.IsFramework()? {
            return Ok(None);
        }
        let id = p.Id()?;
        let (name, dir) = (id.Name()?.to_string(), p.InstalledPath()?.to_string());
        if !keep(&name, &dir) {
            return Ok(None);
        }
        let family = id.FamilyName()?.to_string();
        // O identificador do aplicativo vem depois do "!" no AUMID.
        let aumid = p.GetAppListEntries().and_then(|l| l.GetAt(0)).and_then(|e| e.AppUserModelId()).map(|s| s.to_string()).unwrap_or_default();
        Ok(Some(Pkg {
            app_id: aumid.split_once('!').map(|(_, a)| a.to_string()),
            display: p.DisplayName().map(|s| s.to_string()).unwrap_or_default(),
            name,
            family,
            dir,
        }))
    };
    let list = PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())?;
    Ok(list.into_iter().filter_map(|p| read(&p).ok().flatten()).collect())
}

fn attr(xml: &str, tag: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!("(?is)<{tag}\\b[^>]*?\\b{name}=\"([^\"]+)\"")).ok()?;
    Some(re.captures(xml)?[1].to_string())
}

pub fn scan(_: &Ctx) -> Result<Vec<Detected>> {
    let pkgs = packages(|_, dir| is_file(Path::new(dir).join("MicrosoftGame.config")))?;
    Ok(pkgs
        .into_iter()
        .map(|p| {
            let dir = Path::new(&p.dir);
            let xml = win::read_text(dir.join("MicrosoftGame.config")).unwrap_or_default();
            let file = |rel: Option<String>| rel.map(|r| win::s(dir.join(r))).filter(|f| is_file(f));
            let exe = attr(&xml, "Executable", "Name");
            let app = p.app_id.clone().or_else(|| attr(&xml, "Executable", "Id")).unwrap_or_else(|| "Game".into());
            let name = attr(&xml, "ShellVisuals", "DefaultDisplayName")
                .filter(|n| !n.starts_with("ms-resource"))
                .or_else(|| Some(p.display.clone()).filter(|d| !d.is_empty() && !d.starts_with("ms-resource")))
                .unwrap_or_else(|| p.name.clone());
            Detected {
                platform: "xbox",
                // A ativação pelo Windows cuida da licença.
                launch: Some(LaunchSpec::Appx { aumid: format!("{}!{app}", p.family) }),
                id: p.family,
                name,
                process_names: exe.iter().map(|e| win::base(e).to_lowercase()).collect(),
                executable: file(exe),
                local: ImageSet {
                    cover: file(attr(&xml, "ShellVisuals", "StoreLogo")),
                    icon: file(attr(&xml, "ShellVisuals", "Square150x150Logo")),
                    ..Default::default()
                },
                extra: json!({ "publisher": attr(&xml, "ShellVisuals", "PublisherDisplayName") }).as_object().cloned().unwrap_or_default(),
                install_dir: Some(p.dir),
                ..Default::default()
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_game_config() {
        let x = "<Game><ExecutableList><Executable Id=\"Game\"\n Name=\"bin\\a.exe\"/></ExecutableList><ShellVisuals DefaultDisplayName=\"Jogo\"/></Game>";
        assert_eq!(attr(x, "Executable", "Name").unwrap(), "bin\\a.exe");
        assert_eq!(attr(x, "Executable", "Id").unwrap(), "Game");
        assert_eq!(attr(x, "ShellVisuals", "DefaultDisplayName").unwrap(), "Jogo");
    }
}
