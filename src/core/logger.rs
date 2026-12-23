//! Log em arquivo diário, mantendo os 10 mais recentes.
use super::paths::paths;
use parking_lot::Mutex;
use std::fs::{File, OpenOptions};
use std::io::Write;

static FILE: Mutex<Option<(String, File)>> = Mutex::new(None);

pub fn write(level: &str, scope: &str, msg: &str) {
    let now = chrono::Utc::now();
    let day = now.format("%Y-%m-%d").to_string();
    let line = format!("{} [{level}] [{scope}] {msg}\n", now.format("%Y-%m-%dT%H:%M:%S%.3fZ"));
    if cfg!(debug_assertions) {
        eprint!("{line}");
    }
    let mut f = FILE.lock();
    if f.as_ref().map(|(d, _)| d != &day).unwrap_or(true) {
        rotate();
        let path = paths().logs.join(format!("vortex-{day}.log"));
        *f = OpenOptions::new().create(true).append(true).open(path).ok().map(|h| (day, h));
    }
    if let Some((_, h)) = f.as_mut() {
        let _ = h.write_all(line.as_bytes());
    }
}

fn rotate() {
    let Ok(rd) = std::fs::read_dir(&paths().logs) else { return };
    let mut files: Vec<_> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in files.into_iter().skip(10) {
        let _ = std::fs::remove_file(p);
    }
}

#[macro_export]
macro_rules! info { ($s:expr, $($a:tt)*) => { $crate::core::logger::write("INFO", $s, &format!($($a)*)) } }
#[macro_export]
macro_rules! warning { ($s:expr, $($a:tt)*) => { $crate::core::logger::write("WARN", $s, &format!($($a)*)) } }
#[macro_export]
macro_rules! error { ($s:expr, $($a:tt)*) => { $crate::core::logger::write("ERROR", $s, &format!($($a)*)) } }
