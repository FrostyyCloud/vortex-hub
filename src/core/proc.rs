//! Processos em execução, lidos direto do Windows (sem abrir `tasklist`).
use super::paths::path_key;
use super::types::Game;
use super::win::base;
use windows::core::PWSTR;
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, HANDLE, UNICODE_STRING};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;

pub struct Proc {
    pub pid: u32,
    pub name: String,
}

pub fn list() -> Vec<Proc> {
    let mut out = vec![];
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            out.push(Proc { pid: e.th32ProcessID, name: String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase() });
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn with_handle<T>(pid: u32, f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let r = f(h);
        let _ = CloseHandle(h);
        r
    }
}

fn exe_path(pid: u32) -> Option<String> {
    with_handle(pid, |h| unsafe {
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    })
}

/// Linha de comando do processo (para saber qual instância do Minecraft está aberta).
fn command_line(pid: u32) -> Option<String> {
    const PROCESS_COMMAND_LINE: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
    with_handle(pid, |h| unsafe {
        let mut len = 0u32;
        let _ = NtQueryInformationProcess(h, PROCESS_COMMAND_LINE, std::ptr::null_mut(), 0, &mut len);
        if len == 0 || len > 1 << 20 {
            return None;
        }
        // u64 garante o alinhamento exigido por UNICODE_STRING.
        let mut buf = vec![0u64; len as usize / 8 + 3];
        NtQueryInformationProcess(h, PROCESS_COMMAND_LINE, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut len).ok().ok()?;
        let u = &*(buf.as_ptr() as *const UNICODE_STRING);
        if u.Buffer.is_null() {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(u.Buffer.0, u.Length as usize / 2)))
    })
}

/// Regra que diz se um processo pertence a um jogo.
#[derive(Clone)]
pub struct Matcher {
    pub names: Vec<String>,
    /// Pastas aceitas (como gravada e como resolvida pelo sistema). Vazio: basta o nome.
    dirs: Vec<String>,
    java: Option<Java>,
}

#[derive(Clone)]
enum Java {
    /// Instância de mods: a pasta dela aparece na linha de comando.
    Instance(String),
    /// Minecraft oficial: usa `.minecraft` e nenhuma pasta de instância.
    Vanilla,
}

impl Matcher {
    pub fn for_game(g: &Game) -> Self {
        let custom = g.settings.monitor_process.as_deref().map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty());
        if let Some(m) = custom {
            let n = if m.ends_with(".exe") { m } else { m + ".exe" };
            return Matcher { names: vec![n], dirs: vec![], java: None };
        }
        let mut names = g.process_names.clone();
        if let Some(e) = &g.executable {
            names.push(base(e).to_lowercase());
        }
        names.sort();
        names.dedup();
        let java = match (g.platform.as_str(), &g.install_dir) {
            ("curseforge" | "modrinth", Some(d)) => Some(Java::Instance(path_key(d))),
            ("minecraft", _) => Some(Java::Vanilla),
            _ => None,
        };
        // Xbox e Riot iniciam processos fora da pasta conhecida: o nome já é específico.
        let dirs = match &g.install_dir {
            Some(d) if java.is_none() && !matches!(g.platform.as_str(), "xbox" | "riot") => {
                let mut v = vec![path_key(d)];
                if let Ok(c) = std::fs::canonicalize(d) {
                    v.push(path_key(c.to_string_lossy().trim_start_matches("\\\\?\\")));
                }
                v.dedup();
                v
            }
            _ => vec![],
        };
        Matcher { names, dirs, java }
    }

    pub fn running(&self, procs: &[Proc]) -> bool {
        procs.iter().any(|p| self.names.contains(&p.name) && self.accepts(p))
    }

    fn accepts(&self, p: &Proc) -> bool {
        if let Some(j) = &self.java {
            if p.name == "javaw.exe" || p.name == "java.exe" {
                return command_line(p.pid).is_some_and(|c| j.accepts(&c.replace('/', "\\").to_lowercase()));
            }
            return true;
        }
        if self.dirs.is_empty() {
            return true;
        }
        match exe_path(p.pid) {
            Some(path) => {
                let k = path_key(path);
                self.dirs.iter().any(|d| k.starts_with(&format!("{d}\\")))
            }
            // Um anti-cheat pode esconder o caminho: nesse caso vale o nome.
            None => true,
        }
    }
}

impl Java {
    fn accepts(&self, cmd: &str) -> bool {
        match self {
            Java::Instance(dir) => cmd.split(dir.as_str()).skip(1).any(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_') || rest.starts_with(" --")),
            Java::Vanilla => {
                cmd.contains(".minecraft") && cmd.contains("--gamedir") && !cmd.contains("\\curseforge\\minecraft\\instances\\") && !cmd.contains("\\modrinthapp\\")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_instances_do_not_match_each_other() {
        let inst = |n: &str| Java::Instance(format!("c:\\u\\curseforge\\minecraft\\instances\\{n}"));
        let cmd = "javaw.exe -cp x main --gamedir c:\\u\\curseforge\\minecraft\\instances\\pack two --version 1";
        assert!(inst("pack two").accepts(cmd));
        assert!(!inst("pack").accepts(cmd));
        assert!(!inst("pack a").accepts(cmd));
        assert!(!Java::Vanilla.accepts(cmd));
        assert!(Java::Vanilla.accepts("javaw --gamedir c:\\users\\x\\appdata\\roaming\\.minecraft"));
    }

    #[test]
    fn sees_itself() {
        let me = list().into_iter().find(|p| p.pid == std::process::id()).expect("processo atual");
        assert!(exe_path(me.pid).unwrap().to_lowercase().ends_with(&me.name));
        assert!(command_line(me.pid).is_some());
    }
}
