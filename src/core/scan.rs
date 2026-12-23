//! Escaneamento da biblioteca. Nunca roda dois ao mesmo tempo.
use super::events::{self, emit, Event};
use super::paths::path_key;
use super::types::{Detected, ScanProgress};
use super::{db, images, installs, library, meta, now, settings, win};
use crate::scanners::{Ctx, SCANNERS};
use anyhow::Result;
use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

static PROGRESS: Mutex<Option<ScanProgress>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
static DONE: Condvar = Condvar::new();
static DONE_LOCK: Mutex<()> = Mutex::new(());

pub fn progress() -> ScanProgress {
    PROGRESS.lock().clone().unwrap_or_default()
}

fn publish(p: &ScanProgress) {
    *PROGRESS.lock() = Some(p.clone());
    emit(Event::Scan(p.clone()));
}

/// Inicia em segundo plano (ou aproveita o que já está rodando).
pub fn start() {
    if !BUSY.swap(true, Ordering::AcqRel) {
        std::thread::spawn(|| finish(run_safe()));
    }
}

/// Executa e espera terminar.
pub fn run_blocking() {
    if BUSY.swap(true, Ordering::AcqRel) {
        let mut g = DONE_LOCK.lock();
        while BUSY.load(Ordering::Acquire) {
            DONE.wait(&mut g);
        }
    } else {
        finish(run_safe());
    }
}

fn finish(r: Result<()>) {
    if let Err(e) = r {
        crate::error!("scan", "Escaneamento falhou: {e}");
        let mut p = progress();
        p.errors.push(e.to_string());
        p.running = false;
        p.finished_at = Some(now());
        publish(&p);
    }
    let _g = DONE_LOCK.lock();
    BUSY.store(false, Ordering::Release);
    DONE.notify_all();
}

/// Uma falha inesperada não pode deixar o escaneamento travado como "em andamento".
fn run_safe() -> Result<()> {
    std::panic::catch_unwind(scan).unwrap_or_else(|_| anyhow::bail!("erro interno"))
}

fn scan() -> Result<()> {
    let s = settings::get();
    let t0 = Instant::now();
    let list: Vec<_> = SCANNERS.iter().filter(|x| s.enabled_platforms.get(x.id) != Some(&false)).collect();
    let mut p = ScanProgress { running: true, phase: "Preparando".into(), total: list.len(), ..Default::default() };
    publish(&p);

    let mut ctx = Ctx { settings: s, claimed: HashSet::new() };
    let mut detected: Vec<Detected> = vec![];
    let mut scanned: HashSet<&str> = HashSet::new();
    for sc in list {
        p.phase = sc.label.into();
        publish(&p);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if (sc.available)() { (sc.scan)(&ctx) } else { Ok(vec![]) }));
        match r.unwrap_or_else(|_| Err(anyhow::anyhow!("erro interno"))) {
            Ok(found) => {
                ctx.claimed.extend(found.iter().filter(|f| f.platform != "manual").filter_map(|f| f.install_dir.as_ref()).map(path_key));
                if !found.is_empty() {
                    crate::info!("scan", "{}: {} jogo(s)", sc.label, found.len());
                }
                detected.extend(found);
                scanned.insert(sc.id);
            }
            Err(e) => {
                crate::error!("scan", "{}: {e}", sc.label);
                p.errors.push(format!("{}: {e}", sc.label));
            }
        }
        p.current += 1;
        p.found = detected.iter().filter(|d| !d.account_only).count();
        publish(&p);
    }

    p.phase = "Atualizando biblioteca".into();
    publish(&p);
    let mut res = library::merge(&detected, &scanned)?;
    for g in library::list_games()? {
        if g.installed && g.platform == "manual" && g.executable.as_ref().is_some_and(|e| !win::is_file(e)) {
            db::run("UPDATE games SET installed = 0 WHERE id = ?", [g.id])?;
            res.removed += 1;
        }
    }
    p.added = res.added;
    p.removed = res.removed;
    p.running = false;
    p.phase = "Concluído".into();
    p.finished_at = Some(now());
    db::kv_set("lastScanAt", &now())?;
    crate::info!("scan", "Concluído em {}ms: {} detectados, +{}, -{}", t0.elapsed().as_millis(), detected.len(), res.added, res.removed);
    publish(&p);
    events::changed();

    for d in detected {
        if d.local.is_empty() && d.remote.is_empty() {
            continue;
        }
        if let Some(id) = library::find(d.platform, &d.id)
            && ["cover", "hero", "logo", "icon"].iter().any(|k| (d.local.get(k).is_some() || d.remote.get(k).is_some()) && !images::has(id, k)) {
                meta::enqueue(id, d.local, d.remote);
            }
    }
    meta::enqueue_missing()?;
    installs::wake();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Roda sobre uma cópia da biblioteca: `VORTEX_DATA_DIR=... cargo test real_scan -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_scan() {
        assert!(std::env::var_os("VORTEX_DATA_DIR").is_some(), "use uma cópia dos dados");
        db::open().unwrap();
        let before = library::list_games().unwrap();
        scan().unwrap();
        let after = library::list_games().unwrap();
        println!("antes {} depois {}", before.len(), after.len());
        for a in &after {
            let b = before.iter().find(|b| b.id == a.id);
            if b.is_none_or(|b| b.installed != a.installed || b.playtime_sec != a.playtime_sec || b.executable != a.executable) {
                println!("{:?} {} | inst {:?}->{} | tempo {:?}->{} | {:?} -> {:?}", a.platform, a.name, b.map(|b| b.installed), a.installed, b.map(|b| b.playtime_sec), a.playtime_sec, b.map(|b| &b.executable), a.executable);
            }
        }
        let t = Instant::now();
        println!("cores: {} em {:?}", images::backfill_colors().unwrap(), t.elapsed());
        println!("{:?}", progress());
    }
}
