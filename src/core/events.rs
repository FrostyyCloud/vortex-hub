//! Fila de eventos do núcleo para a interface. Cada evento acorda a tela uma vez.
use super::types::{InstallState, ScanProgress};
use parking_lot::Mutex;
use std::sync::OnceLock;

static QUEUE: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static WAKE: OnceLock<egui::Context> = OnceLock::new();

#[derive(Debug, Clone)]
pub enum Event {
    LibraryChanged,
    Scan(ScanProgress),
    Running { id: i64, running: bool },

    Install(InstallState),
    Toast { error: bool, message: String },
    /// Pedidos à janela feitos por quem não a conhece (jogo iniciado, bandeja, segunda abertura).
    Minimize,
    Restore,
    Show,
}

pub fn init(ctx: egui::Context) {
    let _ = WAKE.set(ctx);
}

pub fn emit(e: Event) {
    QUEUE.lock().push(e);
    wake();
}

pub fn wake() {
    if let Some(c) = WAKE.get() {
        c.request_repaint();
    }
}

pub fn drain() -> Vec<Event> {
    std::mem::take(&mut *QUEUE.lock())
}

pub fn changed() {
    emit(Event::LibraryChanged)
}

pub fn updated(_: i64) {
    changed()
}

pub fn info(message: impl Into<String>) {
    emit(Event::Toast { error: false, message: message.into() })
}

