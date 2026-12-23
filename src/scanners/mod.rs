//! Scanners de plataforma. Para adicionar uma plataforma, escreva um módulo e registre em `SCANNERS`.
pub mod epic;
pub mod folders;
pub mod hydra;
pub mod minecraft;
mod publishers;
pub mod steam;
mod steam_account;
mod xbox;

use crate::core::settings::AppSettings;
use crate::core::types::Detected;
use anyhow::Result;
use std::collections::HashSet;

pub struct Ctx {
    pub settings: AppSettings,
    /// Pastas já reivindicadas por uma plataforma (normalizadas), para evitar jogos duplicados.
    pub claimed: HashSet<String>,
}

pub struct Scanner {
    pub id: &'static str,
    pub label: &'static str,
    /// Rápido: indica se a plataforma parece instalada.
    pub available: fn() -> bool,
    pub scan: fn(&Ctx) -> Result<Vec<Detected>>,
}

/// A ordem importa: as plataformas rodam antes do scanner de pastas.
pub const SCANNERS: &[Scanner] = &[
    Scanner { id: "steam", label: "Steam", available: steam::available, scan: steam::scan },
    Scanner { id: "epic", label: "Epic Games", available: epic::available, scan: epic::scan },
    Scanner { id: "ubisoft", label: "Ubisoft Connect", available: publishers::ubisoft_available, scan: publishers::ubisoft },
    Scanner { id: "ea", label: "EA App", available: publishers::ea_available, scan: publishers::ea },
    Scanner { id: "xbox", label: "Xbox / Microsoft Store", available: || true, scan: xbox::scan },
    Scanner { id: "riot", label: "Riot Client", available: publishers::riot_available, scan: publishers::riot },
    Scanner { id: "rockstar", label: "Rockstar Games Launcher", available: publishers::rockstar_available, scan: publishers::rockstar },
    Scanner { id: "minecraft", label: "Minecraft Launcher", available: minecraft::available, scan: minecraft::scan },
    Scanner { id: "curseforge", label: "CurseForge", available: minecraft::curseforge_available, scan: minecraft::curseforge },
    Scanner { id: "modrinth", label: "Modrinth", available: minecraft::modrinth_available, scan: minecraft::modrinth },
    Scanner { id: "hydra", label: "Hydra", available: hydra::available, scan: hydra::scan },
    Scanner { id: "manual", label: "Pastas e atalhos", available: || true, scan: folders::scan },
];
