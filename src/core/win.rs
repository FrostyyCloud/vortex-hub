//! Acesso direto ao Windows: registro, shell, atalhos e busca de executáveis.
//! Tudo somente leitura, exceto a opção "iniciar com o Windows".
use super::paths::{env_dir, path_key};
use anyhow::{bail, Result};
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winreg::enums::*;
use winreg::RegKey;

// ---------------- Registro ----------------

#[derive(Debug, Clone, Default)]
pub struct Key {
    /// Nome da chave (último segmento).
    pub name: String,
    values: HashMap<String, String>,
}

impl Key {
    pub fn get(&self, k: &str) -> &str {
        self.values.get(&k.to_lowercase()).map(String::as_str).unwrap_or("")
    }
    /// Valor usado como pasta: sem aspas e sem barra no final.
    pub fn dir(&self, k: &str) -> String {
        self.get(k).replace('"', "").replace('/', "\\").trim_end_matches('\\').to_string()
    }
}

fn read_key(k: &RegKey, name: &str) -> Key {
    let values = k
        .enum_values()
        .flatten()
        .filter_map(|(n, v)| {
            let s = match v.vtype {
                REG_SZ | REG_EXPAND_SZ => k.get_value::<String, _>(&n).ok()?,
                REG_DWORD => k.get_value::<u32, _>(&n).ok()?.to_string(),
                _ => return None,
            };
            Some((n.to_lowercase(), s.trim().to_string()))
        })
        .collect();
    Key { name: name.into(), values }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Root {
    Machine,
    User,
}
pub const HKLM: Root = Root::Machine;
pub const HKCU: Root = Root::User;

fn open(root: Root, path: &str) -> Option<RegKey> {
    let r = RegKey::predef(if root == HKLM { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER });
    r.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY).ok()
}

pub fn reg_exists(root: Root, path: &str) -> bool {
    open(root, path).is_some()
}

pub fn reg_value(root: Root, path: &str, name: &str) -> Option<String> {
    open(root, path)?.get_value::<String, _>(name).ok().filter(|s| !s.is_empty())
}

/// Subchaves diretas de uma chave, com seus valores.
pub fn reg_children(root: Root, path: &str) -> Vec<Key> {
    let Some(k) = open(root, path) else { return vec![] };
    k.enum_keys().flatten().filter_map(|n| Some(read_key(&k.open_subkey_with_flags(&n, KEY_READ).ok()?, &n))).collect()
}

type Cached = Option<(Instant, Arc<Vec<Key>>)>;
static UNINSTALL: Mutex<Cached> = Mutex::new(None);

/// Programas instalados (usuário e máquina, 32 e 64 bits), com cache de 1 minuto.
pub fn uninstall_entries() -> Arc<Vec<Key>> {
    let mut c = UNINSTALL.lock();
    if let Some((at, v)) = c.as_ref()
        && at.elapsed() < Duration::from_secs(60) {
            return v.clone();
        }
    const P: &str = "Microsoft\\Windows\\CurrentVersion\\Uninstall";
    let mut out = reg_children(HKLM, &format!("SOFTWARE\\{P}"));
    out.extend(reg_children(HKLM, &format!("SOFTWARE\\WOW6432Node\\{P}")));
    out.extend(reg_children(HKCU, &format!("Software\\{P}")));
    out.retain(|k| !k.get("DisplayName").is_empty());
    let v = Arc::new(out);
    *c = Some((Instant::now(), v.clone()));
    v
}

pub fn set_autostart(on: bool) {
    let run = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(run) else { return };
    // Nome usado pela versão 1 (Electron).
    let _ = k.delete_value("app.vortexhub.launcher");
    let r = if on {
        std::env::current_exe().and_then(|exe| k.set_value("Vortex Hub", &format!("\"{}\" --hidden", exe.display())))
    } else {
        let _ = k.delete_value("Vortex Hub");
        Ok(())
    };
    if let Err(e) = r {
        crate::warning!("win", "Iniciar com o Windows: {e}");
    }
}

// ---------------- Shell ----------------

/// Mantém o COM inicializado na thread atual enquanto o valor existir.
pub struct Com(bool);
impl Com {
    pub fn init() -> Self {
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

fn shell_execute(file: &str, args: Option<&str>, cwd: Option<&str>) -> Result<()> {
    let _com = Com::init();
    let (f, a, d) = (HSTRING::from(file), args.map(HSTRING::from), cwd.map(HSTRING::from));
    let p = |s: &Option<HSTRING>| s.as_ref().map(|s| PCWSTR(s.as_ptr())).unwrap_or(PCWSTR::null());
    let r = unsafe { ShellExecuteW(None, w!("open"), &f, p(&a), p(&d), SW_SHOWNORMAL) };
    match r.0 as isize {
        x if x > 32 => Ok(()),
        5 => bail!("A abertura foi cancelada ou não é permitida"),
        31 => bail!("Nenhum aplicativo instalado abre este tipo de link"),
        x => bail!("O Windows não conseguiu abrir (código {x})"),
    }
}

/// Abre um endereço já validado por quem chama.
pub fn open_uri(uri: &str) -> Result<()> {
    shell_execute(uri, None, None)
}

pub fn open_dir(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        bail!("Pasta não encontrada");
    }
    shell_execute(&s(dir), None, None)
}

/// Inicia um executável que pede permissão de administrador (o Windows mostra a confirmação).
pub fn open_with_prompt(exe: &str, args: &[String], cwd: &str) -> Result<()> {
    let a = args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
    shell_execute(exe, Some(&a), Some(cwd))
}

/// Aspas dentro do argumento já são recusadas na validação; barras finais precisam ser dobradas.
fn quote(a: &str) -> String {
    if a.is_empty() || a.contains([' ', '\t']) {
        let tail = a.chars().rev().take_while(|c| *c == '\\').count();
        format!("\"{a}{}\"", "\\".repeat(tail))
    } else {
        a.to_string()
    }
}

/// Mostra um arquivo selecionado no Explorador.
pub fn reveal(file: &Path) -> Result<()> {
    let _com = Com::init();
    unsafe {
        let pidl = ILCreateFromPathW(&HSTRING::from(file.as_os_str()));
        if pidl.is_null() {
            bail!("Arquivo não encontrado");
        }
        let r = SHOpenFolderAndSelectItems(pidl, None, 0);
        ILFree(Some(pidl));
        Ok(r?)
    }
}

pub struct Shortcut {
    pub target: String,
    pub cwd: String,
    pub args: String,
}

/// Lê um atalho .lnk sem resolver nem alterar nada.
pub fn read_shortcut(lnk: &Path) -> Result<Shortcut> {
    let _com = Com::init();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ)?;
        let mut t = [0u16; 1024];
        let mut d = [0u16; 1024];
        let mut a = [0u16; 2048];
        link.GetPath(&mut t, std::ptr::null_mut(), 0)?;
        let _ = link.GetWorkingDirectory(&mut d);
        let _ = link.GetArguments(&mut a);
        let text = |b: &mut [u16]| PWSTR(b.as_mut_ptr()).to_string().unwrap_or_default();
        Ok(Shortcut { target: expand_env(&text(&mut t)), cwd: expand_env(&text(&mut d)), args: text(&mut a) })
    }
}

pub fn expand_env(p: &str) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new("%([^%]+)%").unwrap());
    RE.replace_all(p, |c: &regex::Captures| std::env::var(&c[1]).unwrap_or_else(|_| c[0].to_string())).into_owned()
}

// ---------------- Arquivos ----------------

pub fn is_dir(p: impl AsRef<Path>) -> bool {
    !p.as_ref().as_os_str().is_empty() && p.as_ref().is_dir()
}

pub fn is_file(p: impl AsRef<Path>) -> bool {
    !p.as_ref().as_os_str().is_empty() && p.as_ref().is_file()
}

/// Caminho como texto.
pub fn s(p: impl AsRef<Path>) -> String {
    p.as_ref().to_string_lossy().into_owned()
}

pub fn base(p: impl AsRef<Path>) -> String {
    p.as_ref().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn parent(p: impl AsRef<Path>) -> String {
    p.as_ref().parent().map(s).unwrap_or_default()
}

/// Nomes dentro de uma pasta (vazio se não existir).
pub fn list(dir: impl AsRef<Path>) -> Vec<String> {
    std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

pub fn read_json(p: impl AsRef<Path>) -> Result<Value> {
    let b = std::fs::read(p)?;
    Ok(serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b))?)
}

pub fn read_text(p: impl AsRef<Path>) -> Result<String> {
    Ok(String::from_utf8_lossy(&std::fs::read(p)?).into_owned())
}

pub fn fixed_drives() -> Vec<String> {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    const FIXED: u32 = 3;
    ('C'..='Z').map(|c| format!("{c}:\\")).filter(|d| unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) } == FIXED).collect()
}

// ---------------- VDF / ACF (formato da Valve) ----------------

/// Chaves ficam em minúsculas: o formato não é consistente entre versões do cliente.
pub fn parse_vdf(text: &str) -> Map<String, Value> {
    let b = text.as_bytes();
    let mut stack: Vec<(String, Map<String, Value>)> = vec![(String::new(), Map::new())];
    let mut key: Option<String> = None;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let mut v = Vec::new();
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' && i + 1 < b.len() {
                        i += 1;
                    }
                    v.push(b[i]);
                    i += 1;
                }
                let v = String::from_utf8_lossy(&v).into_owned();
                match key.take() {
                    None => key = Some(v),
                    Some(k) => {
                        stack.last_mut().unwrap().1.insert(k.to_lowercase(), Value::String(v));
                    }
                }
            }
            b'{' => stack.push((key.take().unwrap_or_default().to_lowercase(), Map::new())),
            b'}' => {
                key = None;
                if stack.len() > 1 {
                    let (k, m) = stack.pop().unwrap();
                    stack.last_mut().unwrap().1.insert(k, Value::Object(m));
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    while stack.len() > 1 {
        let (k, m) = stack.pop().unwrap();
        stack.last_mut().unwrap().1.insert(k, Value::Object(m));
    }
    stack.pop().unwrap().1
}

pub fn vstr<'a>(m: &'a Map<String, Value>, k: &str) -> &'a str {
    m.get(k).and_then(Value::as_str).unwrap_or("")
}

pub fn vnum(m: &Map<String, Value>, k: &str) -> i64 {
    vstr(m, k).trim().parse().unwrap_or(0)
}

pub fn vobj<'a>(m: &'a Map<String, Value>, path: &[&str]) -> Option<&'a Map<String, Value>> {
    let mut cur = m;
    for k in path {
        cur = cur.get(*k)?.as_object()?;
    }
    Some(cur)
}

// ---------------- Executáveis ----------------

/// Programas auxiliares que nunca são o jogo em si.
static NOT_GAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^unins|uninstall|^setup|install|redist|^dxsetup|^dotnet|crash|report|prereq|^easyanticheat|^battleye|",
        r"^be(service|launcher)|^eac|cefprocess|helper|^notification|^touchup|^cleanup|^activation|^vulkan|^directx|",
        r"^physx|^oalinst|^update|^quicksfv|^dowser|^7z|^python|^javaw?$|^node$|^benchmark|server|^config|^settings|",
        r"^register|^support|^webhelper|^overlay"
    ))
    .unwrap()
});
static SKIP_DIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(redist|_commonredist|directx|vcredist|support|__installer|installers?|prereq|dotnet|\.|thirdparty|crashreport|uplay_download|downloading$)").unwrap()
});

pub fn is_game_exe(name: &str) -> bool {
    let l = name.to_lowercase();
    l.strip_suffix(".exe").is_some_and(|n| !NOT_GAME.is_match(n))
}

#[derive(Debug, Clone)]
pub struct Exe {
    pub path: PathBuf,
    pub size: u64,
    pub depth: usize,
}

/// Lista executáveis com profundidade e quantidade limitadas: nunca varre o disco inteiro.
pub fn find_exes(dir: impl AsRef<Path>, max_depth: usize, limit: usize) -> Vec<Exe> {
    fn walk(d: &Path, depth: usize, max: usize, limit: usize, out: &mut Vec<Exe>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            if out.len() >= limit {
                return;
            }
            let Ok(t) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if t.is_dir() {
                if depth < max && !SKIP_DIR.is_match(&name) {
                    walk(&e.path(), depth + 1, max, limit, out);
                }
            } else if t.is_file() && is_game_exe(&name)
                && let Ok(m) = e.metadata() {
                    out.push(Exe { path: e.path(), size: m.len(), depth });
                }
        }
    }
    let mut out = vec![];
    walk(dir.as_ref(), 0, max_depth, limit, &mut out);
    out
}

pub fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect()
}

/// Escolhe o executável principal mais provável de uma pasta de jogo.
pub fn pick_exe(c: &[Exe], game: &str, folder: &str) -> Option<String> {
    let (gn, fnm) = (norm(game), norm(folder));
    let score = |e: &Exe| {
        let path = path_key(&e.path);
        let file = base(&e.path).to_lowercase();
        let n = norm(file.trim_end_matches(".exe"));
        let similar = |a: &str| !n.is_empty() && !a.is_empty() && (a.contains(&n) || n.contains(a));
        let mut v = (e.size.max(1) as f64).log10() * 2.0 - e.depth as f64 * 1.5;
        let mut add = |cond: bool, pts: f64| v += if cond { pts } else { 0.0 };
        add(similar(&gn), 8.0);
        add(similar(&fnm), 5.0);
        add(path.contains("shipping"), 4.0);
        add(path.contains("win64") || path.contains("x64") || path.contains("binaries"), 1.5);
        add(n.contains("launcher"), -3.0);
        add(n.ends_with("32") || n.ends_with("x86"), -1.0);
        add(e.size < 300 * 1024, -6.0);
        v
    };
    c.iter().max_by(|a, b| score(a).total_cmp(&score(b))).map(|e| s(&e.path))
}

/// Nomes genéricos demais para identificar um jogo só pelo processo.
fn is_generic(n: &str) -> bool {
    matches!(n, "launcher.exe" | "game.exe" | "start.exe" | "play.exe" | "run.exe" | "client.exe" | "app.exe" | "main.exe")
}

pub fn process_names(c: &[Exe], main: Option<&str>) -> Vec<String> {
    let mut set = BTreeSet::new();
    if let Some(m) = main {
        set.insert(base(m).to_lowercase());
    }
    for e in c {
        if set.len() >= 12 {
            break;
        }
        let n = base(&e.path).to_lowercase();
        if e.size >= 500 * 1024 && !is_generic(&n) && !n.contains("launcher") {
            set.insert(n);
        }
    }
    set.into_iter().collect()
}

/// Tamanho de uma pasta; `None` se passar do limite de arquivos.
pub fn dir_size(dir: &Path, max_files: usize) -> Option<u64> {
    let (mut total, mut count) = (0, 0);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            count += 1;
            if count > max_files {
                return None;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    Some(total)
}

/// Mostra a janela do Vortex, inclusive a de outra instância, mesmo escondida ou minimizada.
pub fn show_window() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        // A classe evita confundir com uma pasta do Explorer que tenha o mesmo nome.
        let Ok(h) = FindWindowW(w!("Window Class"), w!("Vortex Hub")) else { return false };
        let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(h);
    }
    true
}

/// Verdadeiro se esta é a única instância aberta. O bloqueio dura até o processo terminar.
pub fn single_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    unsafe {
        let h = CreateMutexW(None, false, w!("Local\\VortexHub.Instance"));
        let first = GetLastError() != ERROR_ALREADY_EXISTS;
        std::mem::forget(h);
        first
    }
}

pub fn windows_dir() -> PathBuf {
    let r = env_dir("SystemRoot");
    if r.as_os_str().is_empty() {
        PathBuf::from("C:\\Windows")
    } else {
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf_nested_escaped_and_case_insensitive() {
        let m = parse_vdf("\"AppState\"\n{\n \"AppID\" \"10\" // x\n \"path\" \"D:\\\\Games\"\n \"Sub\" { \"k\" \"v\" }\n}");
        let st = vobj(&m, &["appstate"]).unwrap();
        assert_eq!(vnum(st, "appid"), 10);
        assert_eq!(vstr(st, "path"), "D:\\Games");
        assert_eq!(vstr(vobj(st, &["sub"]).unwrap(), "k"), "v");
    }

    #[test]
    fn picks_game_over_helpers() {
        assert!(!is_game_exe("UnityCrashHandler64.exe"));
        assert!(!is_game_exe("vc_redist.x64.exe"));
        let e = |p: &str, size, depth| Exe { path: p.into(), size, depth };
        let c = [e("C:\\g\\Hades II\\Launcher.exe", 9_000_000, 0), e("C:\\g\\Hades II\\Ship\\Hades2.exe", 4_000_000, 1)];
        assert_eq!(pick_exe(&c, "Hades 2", "Hades II").unwrap(), "C:\\g\\Hades II\\Ship\\Hades2.exe");
    }

    #[test]
    fn quotes_arguments() {
        assert_eq!(quote("-a"), "-a");
        assert_eq!(quote("C:\\a b\\"), "\"C:\\a b\\\\\"");
    }
}
