//! Pastas de dados. Usa a mesma pasta da versão 1 para preservar a biblioteca.
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

pub struct Paths {
    pub data: PathBuf,
    pub db: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
    pub images: PathBuf,
    pub thumbs: PathBuf,
    pub custom: PathBuf,
    pub backups: PathBuf,
}

static PATHS: OnceLock<Paths> = OnceLock::new();

pub fn paths() -> &'static Paths {
    PATHS.get_or_init(|| {
        // VORTEX_DATA_DIR permite testar com uma cópia dos dados, sem tocar nos originais.
        let data = std::env::var_os("VORTEX_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| env_dir("APPDATA").join("Vortex Hub"));
        let cache = data.join("cache");
        let p = Paths {
            db: data.join("vortex.db"),
            logs: data.join("logs"),
            images: cache.join("images"),
            thumbs: cache.join("thumbs"),
            custom: data.join("custom"),
            backups: data.join("backups"),
            cache,
            data,
        };
        for d in [&p.logs, &p.images, &p.thumbs, &p.custom, &p.backups] {
            let _ = std::fs::create_dir_all(d);
        }
        p
    })
}

pub fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

/// Resolve `.` e `..` sem tocar no disco.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// Caminho normalizado em minúsculas, para comparações no Windows.
pub fn path_key(p: impl AsRef<Path>) -> String {
    let s = normalize(p.as_ref()).to_string_lossy().replace('/', "\\").to_lowercase();
    s.trim_end_matches('\\').to_string()
}

/// Garante que `target` está dentro de `root` (proteção contra path traversal).
pub fn is_inside(root: impl AsRef<Path>, target: impl AsRef<Path>) -> bool {
    let (r, t) = (path_key(root), path_key(target));
    !r.is_empty() && (t == r || t.starts_with(&format!("{r}\\")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_blocks_traversal_and_lookalikes() {
        assert!(is_inside("C:\\Jogos\\A", "c:\\jogos\\a\\bin\\x.exe"));
        assert!(!is_inside("C:\\Jogos\\A", "C:\\Jogos\\A\\..\\B\\x.exe"));
        assert!(!is_inside("C:\\Jogos\\A", "C:\\Jogos\\AB\\x.exe"));
        assert!(!is_inside("", "C:\\x"));
    }
}
