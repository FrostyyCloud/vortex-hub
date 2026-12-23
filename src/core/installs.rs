//! Downloads feitos pelos launchers oficiais. O Vortex não baixa arquivos de jogo: ele abre a
//! instalação na Steam ou na Epic e acompanha o andamento pelos arquivos locais delas.
//!
//! - Steam: bytes e etapa vêm do appmanifest; velocidade e tempo restante são calculados aqui.
//! - Epic: o launcher não grava progresso, então a velocidade é medida pelo crescimento da pasta.
use super::events::{emit, Event};
use super::types::{DownloadRecord, Game, InstallState};
use super::{db, library, now, scan, win};
use crate::scanners::{epic, steam};
use anyhow::{bail, Result};
use parking_lot::{Condvar, Mutex};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Once;
use std::time::{Duration, Instant};

const MAX_WAIT: i64 = 6 * 3_600_000;
const TICK: Duration = Duration::from_secs(2);
const DISCOVER: Duration = Duration::from_secs(15);
const MAX_SAMPLES: usize = 90;
const HISTORY: &str = "downloadHistory";

struct Tracker {
    state: InstallState,
    last_bytes: Option<u64>,
    last_at: Instant,
    first_bytes: Option<u64>,
    /// Pasta acompanhada (Epic).
    dir: Option<PathBuf>,
}

static ACTIVE: Mutex<BTreeMap<i64, Tracker>> = Mutex::new(BTreeMap::new());
static WAKE: Condvar = Condvar::new();
static SIGNAL: Mutex<bool> = Mutex::new(false);
static START: Once = Once::new();

impl Tracker {
    fn new(game: i64, platform: &str, kind: &'static str, phase: &'static str) -> Self {
        let at = now();
        Tracker {
            state: InstallState {
                game_id: game,
                platform: platform.into(),
                kind,
                phase,
                status: if phase == "waiting" { "queued" } else { "unknown" },
                progress: None,
                bytes_done: None,
                bytes_total: None,
                disk_done: None,
                disk_total: None,
                speed: None,
                peak_speed: None,
                eta: None,
                samples: vec![],
                started_at: at,
                updated_at: at,
                cancelled: false,
            },
            last_bytes: None,
            last_at: Instant::now(),
            first_bytes: None,
            dir: None,
        }
    }

    /// Atualiza velocidade (média móvel), pico, amostras e tempo restante.
    fn measure(&mut self, bytes: u64, total: Option<u64>) {
        self.measure_at(bytes, total, Instant::now())
    }

    fn measure_at(&mut self, bytes: u64, total: Option<u64>, at: Instant) {
        let s = &mut self.state;
        self.first_bytes.get_or_insert(bytes);
        if let Some(prev) = self.last_bytes.filter(|p| bytes >= *p) {
            let dt = at.duration_since(self.last_at).as_secs_f64();
            if dt > 0.5 {
                let inst = (bytes - prev) as f64 / dt;
                let v = s.speed.map_or(inst, |v| v * 0.7 + inst * 0.3);
                s.speed = Some(if v < 1.0 { 0.0 } else { v });
                s.peak_speed = Some(s.peak_speed.unwrap_or(0.0).max(inst));
                s.samples.push(inst.round() as u64);
                if s.samples.len() > MAX_SAMPLES {
                    s.samples.remove(0);
                }
            }
        }
        self.last_bytes = Some(bytes);
        self.last_at = at;
        s.bytes_done = Some(bytes);
        s.progress = None;
        s.eta = None;
        if let Some(t) = total.filter(|t| *t > 0) {
            s.bytes_total = Some(t);
            s.progress = Some((bytes as f64 / t as f64).min(1.0));
            s.eta = s.speed.filter(|v| *v > 1024.0).map(|v| (t.saturating_sub(bytes) as f64 / v).round() as i64);
        }
        s.updated_at = now();
    }
}

fn publish(s: &InstallState) {
    emit(Event::Install(s.clone()));
}

pub fn history() -> Vec<DownloadRecord> {
    db::kv_get(HISTORY).unwrap_or_default()
}

pub fn clear_history() -> Result<()> {
    db::kv_set(HISTORY, &Vec::<DownloadRecord>::new())
}

pub fn open_platform(platform: &str) -> Result<()> {
    win::open_uri(match platform {
        "steam" => "steam://open/downloads",
        "epic" => "com.epicgames.launcher://store/library",
        _ => bail!("Plataforma sem tela de downloads"),
    })
}

/// Endereço de instalação do launcher oficial, com todos os identificadores validados.
fn install_uri(g: &Game) -> Result<String> {
    if g.installed {
        bail!("Este jogo já está instalado");
    }
    if !g.owned {
        bail!("A instalação só está disponível para jogos da sua conta Steam ou Epic");
    }
    match g.platform.as_str() {
        "steam" => match g.platform_game_id.parse::<u32>() {
            Ok(id) if id > 0 => Ok(format!("steam://install/{id}")),
            _ => bail!("AppID inválido"),
        },
        "epic" => {
            let x = library::extra(g.id);
            let id = |k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let (ns, item) = (id("catalogNamespace"), id("catalogItemId"));
            if ![&ns, &item, &g.platform_game_id].iter().all(|v| epic::safe_id(v)) {
                bail!("Dados do catálogo da Epic inválidos");
            }
            Ok(format!("com.epicgames.launcher://apps/{ns}%3A{item}%3A{}?action=install", g.platform_game_id))
        }
        _ => bail!("Instalação não suportada para esta plataforma"),
    }
}

pub fn install(id: i64) -> Result<()> {
    let Some(g) = library::get_game(id)? else { bail!("Jogo não encontrado") };
    win::open_uri(&install_uri(&g)?)?;
    let t = Tracker::new(id, &g.platform, "install", "waiting");
    publish(&t.state);
    ACTIVE.lock().insert(id, t);
    crate::info!("installs", "Instalação pedida ao launcher: {} {}", g.platform, g.platform_game_id);
    wake();
    Ok(())
}

pub fn wake() {
    START.call_once(|| {
        std::thread::spawn(watch);
    });
    *SIGNAL.lock() = true;
    WAKE.notify_one();
}

fn watch() {
    let mut last = None::<Instant>;
    loop {
        {
            // Sem downloads, só procura novos a cada 15 s.
            let wait = if ACTIVE.lock().is_empty() { DISCOVER } else { TICK };
            let mut sig = SIGNAL.lock();
            if !*sig {
                WAKE.wait_for(&mut sig, wait);
            }
            if std::mem::take(&mut *sig) {
                last = None;
            }
        }
        if last.is_none_or(|l| l.elapsed() >= DISCOVER) {
            last = Some(Instant::now());
            discover();
        }
        if tick() {
            scan::run_blocking();
            ACTIVE.lock().retain(|_, t| t.state.phase != "done");
        }
    }
}

/// Downloads e atualizações da Steam iniciados em qualquer lugar também entram na lista.
fn discover() {
    for st in steam::active_downloads() {
        let Some(id) = library::find("steam", &st.appid.to_string()) else { continue };
        if ACTIVE.lock().contains_key(&id) {
            continue;
        }
        let installed = library::get_game(id).ok().flatten().is_some_and(|g| g.installed);
        let kind = if installed { "update" } else { "install" };
        ACTIVE.lock().insert(id, Tracker::new(id, "steam", kind, "downloading"));
        crate::info!("installs", "Download da Steam detectado: {} ({kind})", st.appid);
    }
}

/// Atualiza todos os downloads. Retorna `true` quando algum terminou.
fn tick() -> bool {
    let ids: Vec<i64> = ACTIVE.lock().keys().copied().collect();
    let mut finished = false;
    for id in ids {
        // Os arquivos são lidos fora do bloqueio, para não travar a interface.
        let Some(g) = library::get_game(id).ok().flatten() else {
            ACTIVE.lock().remove(&id);
            continue;
        };
        let dir = ACTIVE.lock().get(&id).and_then(|t| t.dir.clone());
        let reading = read(&g, dir);
        let mut all = ACTIVE.lock();
        let Some(t) = all.get_mut(&id) else { continue };
        if t.state.phase == "done" {
            continue;
        }
        match reading {
            Reading::Done => {
                mark_done(t, &g.name);
                finished = true;
            }
            Reading::Steam(st) => {
                let s = &mut t.state;
                s.phase = "downloading";
                s.status = steam::status(st.flags);
                s.disk_done = Some(st.staged);
                s.disk_total = Some(st.to_stage);
                t.measure(st.done, Some(st.total));
                if t.state.status == "paused" {
                    t.state.speed = Some(0.0);
                    t.state.eta = None;
                }
                publish(&t.state);
            }
            Reading::Folder(dir, size) => {
                t.dir = Some(dir);
                if let Some(n) = size {
                    t.state.phase = "downloading";
                    t.state.status = "downloading";
                    t.measure(n, None);
                    publish(&t.state);
                }
            }
            // O manifesto sumiu depois de começar: cancelado na Steam.
            Reading::Nothing if g.platform == "steam" && t.state.phase == "downloading" => {
                let mut s = t.state.clone();
                (s.phase, s.status, s.cancelled) = ("done", "unknown", true);
                s.samples.clear();
                publish(&s);
                all.remove(&id);
            }
            Reading::Nothing => {
                if t.state.phase == "waiting" && now() - t.state.started_at > MAX_WAIT {
                    all.remove(&id);
                }
            }
        }
    }
    finished
}

enum Reading {
    Done,
    Steam(steam::Download),
    Folder(PathBuf, Option<u64>),
    Nothing,
}

fn read(g: &Game, dir: Option<PathBuf>) -> Reading {
    match g.platform.as_str() {
        "steam" => match g.platform_game_id.parse().ok().and_then(steam::download_state) {
            Some(st) if st.installed && !st.active => Reading::Done,
            Some(st) => Reading::Steam(st),
            None => Reading::Nothing,
        },
        "epic" if epic::is_installed(&g.platform_game_id) => Reading::Done,
        "epic" => match dir.or_else(|| epic::download_dir(&g.name)) {
            Some(d) => {
                let n = win::dir_size(&d, 60_000);
                Reading::Folder(d, n)
            }
            None => Reading::Nothing,
        },
        _ => Reading::Nothing,
    }
}

fn mark_done(t: &mut Tracker, name: &str) {
    let s = &mut t.state;
    s.phase = "done";
    s.progress = Some(1.0);
    s.speed = Some(0.0);
    s.eta = Some(0);
    publish(s);
    let at = now();
    let secs = (at - s.started_at) as f64 / 1000.0;
    let moved = s.bytes_done.zip(t.first_bytes).map(|(a, b)| a.saturating_sub(b)).filter(|m| *m > 0);
    let rec = DownloadRecord {
        game_id: s.game_id,
        name: name.into(),
        platform: s.platform.clone(),
        kind: s.kind.into(),
        bytes: s.bytes_total.or(s.bytes_done),
        started_at: s.started_at,
        finished_at: at,
        avg_speed: moved.filter(|_| secs > 0.0).map(|m| (m as f64 / secs) as u64),
        peak_speed: s.peak_speed.filter(|p| *p > 0.0).map(|p| p as u64),
    };
    let mut h = history();
    h.insert(0, rec);
    h.truncate(50);
    if let Err(e) = db::kv_set(HISTORY, &h) {
        crate::error!("installs", "Histórico: {e}");
    }
    crate::info!("installs", "Download concluído: {name}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_eta_and_progress() {
        let mut t = Tracker::new(1, "steam", "install", "downloading");
        let t0 = Instant::now();
        const MB: u64 = 1 << 20;
        t.measure_at(100 * MB, Some(1000 * MB), t0);
        assert_eq!(t.state.speed, None);
        t.measure_at(120 * MB, Some(1000 * MB), t0 + Duration::from_secs(2));
        assert_eq!(t.state.speed, Some((10 * MB) as f64));
        assert_eq!(t.state.eta, Some(88));
        assert_eq!(t.state.progress, Some(0.12));
        // A Steam zera o contador ao mudar de etapa: não pode virar velocidade negativa.
        t.measure_at(0, Some(1000 * MB), t0 + Duration::from_secs(4));
        assert_eq!(t.state.samples.len(), 1);
    }
}
