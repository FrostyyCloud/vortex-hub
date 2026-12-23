//! Tipos trocados com a interface (JSON em camelCase).
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Como o jogo deve ser iniciado. Sempre pelos mecanismos oficiais quando a plataforma exige.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LaunchSpec {
    Exe {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Vec<String>>,
    },
    Uri {
        uri: String,
    },
    Appx {
        aumid: String,
    },
}

impl LaunchSpec {
    pub fn exe(path: &str, cwd: Option<&str>) -> Self {
        Self::Exe { path: path.into(), cwd: cwd.map(Into::into), args: None }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSettings {
    #[serde(default, skip_serializing_if = "is_false")]
    pub prefer_direct: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_executable: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hide_from_recent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor_process: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub manual_entry: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub id: i64,
    pub platform: String,
    pub platform_game_id: String,
    pub name: String,
    pub install_dir: Option<String>,
    pub executable: Option<String>,
    pub launch: Option<LaunchSpec>,
    pub process_names: Vec<String>,
    pub installed: bool,
    pub owned: bool,
    pub hidden: bool,
    pub favorite: bool,
    pub added_at: i64,
    pub last_played: Option<i64>,
    pub playtime_sec: i64,
    pub launch_args: String,
    pub steam_app_id: Option<i64>,
    pub size_bytes: Option<i64>,
    pub images: BTreeMap<String, String>,
    /// Cor dominante da arte, já ajustada para servir de destaque sobre fundo escuro.
    pub color: Option<String>,
    pub meta: Option<Value>,
    pub settings: GameSettings,
    pub category_ids: Vec<i64>,
}

impl Game {
    pub fn is_minecraft(&self) -> bool {
        matches!(self.platform.as_str(), "curseforge" | "modrinth" | "minecraft")
    }
    pub fn meta_fetched_at(&self) -> Option<i64> {
        self.meta.as_ref()?.get("fetchedAt")?.as_i64()
    }
    pub fn meta_is_none(&self) -> bool {
        self.meta.as_ref().and_then(|m| m.get("source")).and_then(Value::as_str) == Some("none")
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImageSet {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
    pub icon: Option<String>,
}

impl ImageSet {
    pub fn get(&self, kind: &str) -> Option<&str> {
        match kind {
            "cover" => self.cover.as_deref(),
            "hero" => self.hero.as_deref(),
            "logo" => self.logo.as_deref(),
            "icon" => self.icon.as_deref(),
            _ => None,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.cover.is_none() && self.hero.is_none() && self.logo.is_none() && self.icon.is_none()
    }
}

/// Resultado bruto de um scanner, antes de ser mesclado à biblioteca.
#[derive(Debug, Clone, Default)]
pub struct Detected {
    pub platform: &'static str,
    pub id: String,
    pub name: String,
    pub install_dir: Option<String>,
    pub executable: Option<String>,
    pub launch: Option<LaunchSpec>,
    pub process_names: Vec<String>,
    pub steam_app_id: Option<i64>,
    pub size_bytes: Option<i64>,
    /// Imagens que a plataforma já guarda no disco.
    pub local: ImageSet,
    /// Imagens https informadas pela plataforma.
    pub remote: ImageSet,
    /// Tempo de jogo informado pela plataforma.
    pub playtime_sec: i64,
    pub last_played: Option<i64>,
    pub favorite: bool,
    pub extra: Map<String, Value>,
    /// Jogo da conta que não está instalado neste PC.
    pub account_only: bool,
}

impl Detected {
    pub fn key(&self) -> (String, String) {
        (self.platform.to_string(), self.id.clone())
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub running: bool,
    pub phase: String,
    pub current: usize,
    pub total: usize,
    pub found: usize,
    pub added: usize,
    pub removed: usize,
    pub errors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_running: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallState {
    pub game_id: i64,
    pub platform: String,
    pub kind: &'static str,
    pub phase: &'static str,
    pub status: &'static str,
    pub progress: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_done: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_done: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_total: Option<u64>,
    pub speed: Option<f64>,
    pub peak_speed: Option<f64>,
    pub eta: Option<i64>,
    pub samples: Vec<u64>,
    pub started_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    pub game_id: i64,
    pub name: String,
    pub platform: String,
    pub kind: String,
    pub bytes: Option<u64>,
    pub started_at: i64,
    pub finished_at: i64,
    pub avg_speed: Option<u64>,
    pub peak_speed: Option<u64>,
}

pub fn platform_label(id: &str) -> &'static str {
    match id {
        "steam" => "Steam",
        "epic" => "Epic Games",
        "ubisoft" => "Ubisoft Connect",
        "ea" => "EA App",
        "xbox" => "Xbox / Microsoft Store",
        "riot" => "Riot Client",
        "rockstar" => "Rockstar Games",
        "minecraft" => "Minecraft Launcher",
        "curseforge" => "CurseForge",
        "modrinth" => "Modrinth",
        "hydra" => "Hydra",
        _ => "Outros",
    }
}
