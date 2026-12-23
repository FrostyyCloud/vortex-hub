//! Núcleo do Vortex Hub: banco, biblioteca, escaneamento, inicialização e downloads.
pub mod backup;
pub mod db;
pub mod details;
pub mod events;
pub mod images;
pub mod installs;
pub mod launcher;
pub mod library;
pub mod logger;
pub mod meta;
pub mod net;
pub mod paths;
pub mod proc;
pub mod scan;
pub mod settings;
pub mod sgdb;
pub mod types;
pub mod updates;
pub mod win;

/// Milissegundos desde 1970 (mesmo formato usado pela interface).
pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
