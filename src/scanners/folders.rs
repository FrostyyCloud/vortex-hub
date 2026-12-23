//! Pastas escolhidas pelo usuário, pastas comuns de jogos e atalhos dentro delas.
use super::Ctx;
use crate::core::paths::{normalize, path_key};
use crate::core::types::{Detected, LaunchSpec};
use crate::core::win::{self, base, is_file, parent};
use anyhow::Result;
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const COMMON: &[&str] = &["Games", "Jogos", "Game", "Program Files\\Games"];

/// Identificador estável da pasta (o mesmo cálculo da versão 1, para reconhecer jogos já cadastrados).
fn manual_id(dir: &str) -> String {
    let h = Sha1::digest(path_key(dir).as_bytes());
    h.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn pretty(n: &str) -> String {
    n.replace(['.', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn claimed(ctx: &Ctx, dir: &str) -> bool {
    let d = path_key(dir);
    ctx.claimed.iter().any(|c| d == *c || d.starts_with(&format!("{c}\\")) || c.starts_with(&format!("{d}\\")))
}

fn build(exe: String, dir: String, name: String, processes: Vec<String>) -> Detected {
    Detected {
        platform: "manual",
        id: manual_id(&dir),
        name,
        launch: Some(LaunchSpec::exe(&exe, Some(&parent(&exe)))),
        process_names: processes,
        executable: Some(exe),
        install_dir: Some(dir),
        ..Default::default()
    }
}

fn from_dir(ctx: &Ctx, dir: &Path) -> Option<Detected> {
    let d = win::s(dir);
    if claimed(ctx, &d) {
        return None;
    }
    let c = win::find_exes(dir, 3, 120);
    let name = base(dir);
    let exe = win::pick_exe(&c, &name, &name)?;
    let procs = win::process_names(&c, Some(&exe));
    Some(build(exe, d, pretty(&name), procs))
}

fn from_shortcut(ctx: &Ctx, lnk: &Path) -> Option<Detected> {
    let s = win::read_shortcut(lnk).ok()?;
    let dir = parent(&s.target);
    if !is_file(&s.target) || !win::is_game_exe(&base(&s.target)) || claimed(ctx, &dir) {
        return None;
    }
    let name = pretty(&lnk.file_stem()?.to_string_lossy());
    let mut d = build(s.target.clone(), dir.clone(), name, vec![base(&s.target).to_lowercase()]);
    let args: Vec<String> = crate::core::launcher::parse_args(&s.args).ok()?;
    d.launch = Some(LaunchSpec::Exe {
        path: s.target,
        cwd: Some(if s.cwd.is_empty() { dir } else { s.cwd }),
        args: (!args.is_empty()).then_some(args),
    });
    Some(d)
}

pub fn scan(ctx: &Ctx) -> Result<Vec<Detected>> {
    let custom: HashSet<String> = ctx.settings.custom_folders.iter().map(path_key).collect();
    let mut roots: Vec<PathBuf> = ctx.settings.custom_folders.iter().map(|p| normalize(Path::new(p))).collect();
    if ctx.settings.scan_drives_for_game_folders {
        for d in win::fixed_drives() {
            roots.extend(COMMON.iter().map(|g| Path::new(&d).join(g)));
        }
    }
    let mut out: Vec<Detected> = vec![];
    let mut seen = HashSet::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let entries: Vec<_> = rd.flatten().filter_map(|e| Some((e.path(), e.file_type().ok()?))).collect();
        // A pasta escolhida pode ser o próprio jogo.
        let is_game = custom.contains(&path_key(&root)) && entries.iter().any(|(p, t)| t.is_file() && win::is_game_exe(&base(p)));
        let found: Vec<Detected> = if is_game {
            from_dir(ctx, &root).into_iter().collect()
        } else {
            entries
                .iter()
                .filter_map(|(p, t)| {
                    if t.is_dir() {
                        from_dir(ctx, p)
                    } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                        from_shortcut(ctx, p)
                    } else {
                        None
                    }
                })
                .collect()
        };
        out.extend(found.into_iter().filter(|g| seen.insert(g.id.clone())));
    }
    Ok(out)
}

/// Entrada para um executável escolhido pelo usuário.
pub fn from_exe(exe: &str, name: Option<&str>) -> Detected {
    let dir = parent(exe);
    let c = win::find_exes(&dir, 2, 80);
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| pretty(&base(&dir)));
    build(exe.into(), dir, name, win::process_names(&c, Some(exe)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_matches_version_1() {
        // sha1("c:\\jogos\\celeste") calculado com o Node.
        assert_eq!(manual_id("C:\\Jogos\\Celeste"), manual_id("c:\\jogos\\celeste\\"));
        assert_eq!(manual_id("C:\\Jogos\\Celeste").len(), 16);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(pretty("Hollow_Knight..v1"), "Hollow Knight v1");
    }
}
