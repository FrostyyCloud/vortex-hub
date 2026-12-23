//! Inicia jogos e contabiliza o tempo pelos processos abertos.
use super::events::{self, emit, Event};
use super::paths::is_inside;
use super::proc::{self, Matcher};
use super::types::*;
use super::{library, now, settings, win};
use anyhow::{bail, Result};
use parking_lot::{Condvar, Mutex};
use regex::Regex;
use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Once};
use std::time::Duration;

const SCHEMES: &[&str] = &["steam", "com.epicgames.launcher", "uplay", "origin2", "ea", "riotclient", "minecraft", "xbox"];
const DETECT_WINDOW: i64 = 4 * 60_000;

/// Separa e valida os argumentos. Eles vão ao processo como lista, nunca por um interpretador de comandos.
pub fn parse_args(input: &str) -> Result<Vec<String>> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]*)"|([^\s"]+)"#).unwrap());
    let s = input.trim();
    if s.len() > 1000 {
        bail!("Argumentos longos demais");
    }
    if s.contains(['\r', '\n', '\0', '&', '|', '<', '>', '^', '`']) {
        bail!("Argumentos contêm caracteres não permitidos (& | < > ^ `)");
    }
    let out: Vec<String> = RE.captures_iter(s).map(|c| c.get(1).or(c.get(2)).unwrap().as_str().to_string()).collect();
    if out.len() > 60 {
        bail!("Argumentos demais");
    }
    Ok(out)
}

// ---------------- Monitoramento ----------------

struct Track {
    matcher: Matcher,
    launch_at: i64,
    started_at: Option<i64>,
    last_seen: i64,
    misses: u8,
}

static TRACKS: Mutex<BTreeMap<i64, Track>> = Mutex::new(BTreeMap::new());
static WAKE: Condvar = Condvar::new();
static START: Once = Once::new();

fn track(id: i64, t: Track) {
    TRACKS.lock().insert(id, t);
    START.call_once(|| {
        std::thread::spawn(watch);
    });
    WAKE.notify_one();
}

fn watch() {
    loop {
        {
            let mut t = TRACKS.lock();
            while t.is_empty() {
                WAKE.wait(&mut t);
            }
            // Curto enquanto espera o jogo abrir; longo durante a partida.
            let waiting = t.values().any(|t| t.started_at.is_none());
            WAKE.wait_for(&mut t, Duration::from_secs(if waiting { 3 } else { 10 }));
        }
        tick();
    }
}

fn tick() {
    let procs = proc::list();
    let at = now();
    let mut started = vec![];
    let mut lost = vec![];
    let mut ended = vec![];
    let empty = {
        let mut all = TRACKS.lock();
        all.retain(|id, t| {
            if t.matcher.running(&procs) {
                if t.started_at.is_none() {
                    t.started_at = Some(at);
                    started.push(*id);
                }
                t.last_seen = at;
                t.misses = 0;
                return true;
            }
            let Some(s) = t.started_at else {
                if at - t.launch_at > DETECT_WINDOW {
                    lost.push(*id);
                    return false;
                }
                return true;
            };
            t.misses += 1;
            if t.misses >= 2 {
                ended.push((*id, s, t.last_seen));
                return false;
            }
            true
        });
        all.is_empty()
    };
    for id in started {
        crate::info!("launcher", "Em execução: {id}");
        emit(Event::Running { id, running: true });
    }
    for id in lost {
        crate::warning!("launcher", "Processo não detectado, tempo não contabilizado: {id}");
        emit(Event::Running { id, running: false });
    }
    let any = !ended.is_empty();
    for (id, s, e) in ended {
        end(id, s, e);
    }
    if any && empty && settings::get().restore_after_exit {
        emit(Event::Restore);
    }
}

fn end(id: i64, start: i64, last_seen: i64) {
    if let Err(e) = library::record_session(id, start, last_seen) {
        crate::error!("launcher", "Sessão de {id}: {e}");
    }
    crate::info!("launcher", "Sessão encerrada: {id}");
    emit(Event::Running { id, running: false });
    events::updated(id);
}

pub fn stop(id: i64) {
    let t = TRACKS.lock().remove(&id);
    if let Some(s) = t.as_ref().and_then(|t| t.started_at) {
        end(id, s, now());
    }
}

/// Ao fechar o app: grava o tempo das partidas que continuam abertas.
pub fn flush() {
    for (id, t) in std::mem::take(&mut *TRACKS.lock()) {
        if let Some(s) = t.started_at {
            let _ = library::record_session(id, s, now());
        }
    }
}

pub fn running() -> Vec<i64> {
    TRACKS.lock().iter().filter(|(_, t)| t.started_at.is_some()).map(|(id, _)| *id).collect()
}

/// Passa a contar jogos que já estavam abertos quando o Vortex iniciou.
pub fn adopt_running() -> Result<()> {
    let procs = proc::list();
    for g in library::list_games()?.iter().filter(|g| g.installed) {
        let m = Matcher::for_game(g);
        if !m.names.is_empty() && m.running(&procs) && !TRACKS.lock().contains_key(&g.id) {
            track(g.id, Track { matcher: m, launch_at: now(), started_at: Some(now()), last_seen: now(), misses: 0 });
            emit(Event::Running { id: g.id, running: true });
        }
    }
    Ok(())
}

// ---------------- Início ----------------

pub fn launch(id: i64) -> LaunchResult {
    let msg = |m: &str| LaunchResult { ok: false, already_running: None, message: Some(m.into()) };
    let g = match library::get_game(id) {
        Ok(Some(g)) => g,
        Ok(None) => return msg("Jogo não encontrado"),
        Err(e) => return msg(&e.to_string()),
    };
    if !g.installed {
        return msg("O jogo não está mais instalado neste computador");
    }
    let m = Matcher::for_game(&g);
    if !m.names.is_empty() && m.running(&proc::list()) {
        return LaunchResult { ok: true, already_running: Some(true), message: Some("O jogo já está em execução".into()) };
    }
    if let Err(e) = start(&g) {
        crate::error!("launcher", "Falha ao iniciar {}: {e}", g.name);
        return msg(&e.to_string());
    }
    crate::info!("launcher", "Iniciado {}", g.name);
    let _ = library::record_launch(id, now());
    if !m.names.is_empty() {
        track(id, Track { matcher: m, launch_at: now(), started_at: None, last_seen: now(), misses: 0 });
    }
    if settings::get().minimize_on_launch {
        emit(Event::Minimize);
    }
    events::updated(id);
    LaunchResult { ok: true, already_running: None, message: None }
}

fn start(g: &Game) -> Result<()> {
    let global = settings::get().global_launch_args.get(&g.platform).cloned().unwrap_or_default();
    let mut user = parse_args(&global)?;
    user.extend(parse_args(&g.launch_args)?);

    let direct = g.settings.custom_executable.as_ref().or(g.executable.as_ref()).filter(|_| g.settings.prefer_direct);
    if let Some(exe) = direct {
        if g.settings.custom_executable.as_ref() == Some(exe) && !g.install_dir.as_ref().is_some_and(|d| is_inside(d, exe)) {
            bail!("O executável personalizado precisa estar dentro da pasta de instalação do jogo");
        }
        return spawn(exe, &win::parent(exe), &user);
    }
    match &g.launch {
        None => bail!("Não foi possível identificar como iniciar este jogo. Defina um executável nas configurações do jogo."),
        Some(LaunchSpec::Exe { path, cwd, args }) => {
            let mut a = args.clone().unwrap_or_default();
            a.extend(user);
            spawn(path, cwd.as_deref().unwrap_or(&win::parent(path)), &a)
        }
        Some(LaunchSpec::Uri { uri }) => {
            check_uri(uri)?;
            if !user.is_empty() {
                crate::warning!("launcher", "Argumentos ignorados: {} inicia pelo launcher", g.name);
            }
            win::open_uri(uri)
        }
        Some(LaunchSpec::Appx { aumid }) => {
            static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[\w.-]+_[a-z0-9]+![\w.-]+$").unwrap());
            if !RE.is_match(aumid) {
                bail!("Identificador de aplicativo inválido");
            }
            Command::new(win::windows_dir().join("explorer.exe")).arg(format!("shell:AppsFolder\\{aumid}")).spawn()?;
            Ok(())
        }
    }
}

pub fn check_uri(uri: &str) -> Result<()> {
    let scheme = uri.split(':').next().unwrap_or("").to_lowercase();
    if !SCHEMES.contains(&scheme.as_str()) || uri.contains(['"', ' ', '\r', '\n', '\0']) {
        bail!("Protocolo de inicialização não permitido");
    }
    Ok(())
}

fn spawn(exe: &str, cwd: &str, args: &[String]) -> Result<()> {
    const DETACHED_PROCESS: u32 = 0x8;
    const ERROR_ELEVATION_REQUIRED: i32 = 740;
    if !exe.to_lowercase().ends_with(".exe") {
        bail!("O arquivo de inicialização não é um executável (.exe)");
    }
    if !win::is_file(exe) {
        bail!("Executável não encontrado: {exe}");
    }
    let cwd = if Path::new(cwd).is_dir() { cwd.to_string() } else { win::parent(exe) };
    let r = Command::new(exe)
        .args(args)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS)
        .spawn();
    match r {
        Ok(_) => Ok(()),
        // O próprio jogo exige administrador: o Windows pede a confirmação ao usuário.
        Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => win::open_with_prompt(exe, args, &cwd),
        Err(e) => bail!("Não foi possível iniciar o jogo: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_split_and_validate() {
        assert_eq!(parse_args("-novid  \"+exec my cfg\" -w 1920").unwrap(), ["-novid", "+exec my cfg", "-w", "1920"]);
        assert!(parse_args("-a & calc").is_err());
        assert!(parse_args("").unwrap().is_empty());
    }

    #[test]
    fn only_known_protocols() {
        assert!(check_uri("steam://rungameid/10").is_ok());
        assert!(check_uri("file:///c:/windows/system32/calc.exe").is_err());
        assert!(check_uri("ms-settings:privacy").is_err());
        assert!(check_uri("steam://x\" -y").is_err());
    }
}
