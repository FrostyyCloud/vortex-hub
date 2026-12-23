//! Só no modo de desenvolvimento: percorre as telas e grava uma imagem de cada uma.
//! Uso: VORTEX_SHOTS=pasta (com VORTEX_DATA_DIR apontando para uma cópia dos dados).
use super::kit::floating;
use super::modals::Modal;
use super::{App, Page, Splash, game, settings};
use crate::core::types::InstallState;
use std::path::PathBuf;

pub struct Shots {
    dir: PathBuf,
    step: usize,
    at: f64,
    taken: bool,
}

impl Shots {
    pub fn from_env() -> Option<Self> {
        let dir = std::env::var_os("VORTEX_SHOTS")?;
        if let Ok(l) = std::env::var("VORTEX_LOOK") {
            let fresh = l != "classic";
            let p = serde_json::json!({ "look": l, "accentFromArt": fresh, "bgAutoContrast": fresh });
            let _ = crate::core::settings::set(p.as_object().unwrap());
        }
        Some(Shots { dir: dir.into(), step: 0, at: 0.0, taken: false })
    }
}

/// (nome, espera em segundos, preparo)
type Step = (&'static str, f64, fn(&mut App));

fn richest(a: &App) -> i64 {
    a.visible().filter(|g| g.installed && g.images.contains_key("hero") && g.meta.as_ref().is_some_and(|m| m["screenshots"].is_array())).max_by_key(|g| g.playtime_sec).map_or(0, |g| g.id)
}

const STEPS: &[Step] = &[
    ("00-carregando", 0.45, |_| {}),
    ("01-carregado", 0.6, |_| {}),
    ("02-inicio", 3.2, |_| {}),
    ("03-biblioteca", 2.5, |a| a.go(Page::Library)),
    ("04-conta", 2.5, |a| a.go(Page::Account)),
    ("05-jogo", 4.0, |a| a.go(Page::Game(richest(a)))),
    ("06-ajustes-jogo", 1.0, |a| a.game.tab = game::Tab::Settings),
    ("07-downloads", 2.0, |a| {
        // Dados de exemplo, só para conferir o desenho.
        let id = richest(a);
        let samples = (0..80).map(|i| (38e6 + 12e6 * (i as f64 * 0.21).sin() + 5e6 * (i as f64 * 0.9).cos()) as u64).collect();
        let s = InstallState {
            game_id: id, platform: "steam".into(), kind: "install", phase: "downloading", status: "downloading", progress: Some(0.43), bytes_done: Some(18_400_000_000), bytes_total: Some(42_800_000_000),
            disk_done: Some(15_000_000_000), disk_total: Some(60_000_000_000), speed: Some(41e6), peak_speed: Some(55e6), eta: Some(595), samples, started_at: 0, updated_at: 0, cancelled: false,
        };
        a.installs.insert(id, s);
        a.go(Page::Downloads)
    }),
    ("08-aparencia", 1.2, |a| {
        a.installs.clear();
        a.go(Page::Settings)
    }),
    ("09-plataformas", 1.5, |a| {
        a.prefs.tab = settings::Tab::Sources;
        a.prefs.part = 2
    }),
    ("10-dados", 1.0, |a| {
        a.prefs.tab = settings::Tab::Data;
        a.prefs.part = 7
    }),
    ("11-imagens", 3.0, |a| {
        let id = richest(a);
        a.open_artwork(id, "cover")
    }),
    ("13-menu", 1.2, |a| {
        a.modal = None;
        a.go(Page::Library);
        a.point(420.0, 200.0, Some(egui::PointerButton::Secondary))
    }),
    ("14-filtro", 1.0, |a| {
        a.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        a.point(875.0, 84.0, Some(egui::PointerButton::Primary))
    }),
    ("15-criar", 1.5, |a| {
        a.point(700.0, 630.0, Some(egui::PointerButton::Primary));
        a.point(172.0, 256.0, Some(egui::PointerButton::Primary));
        for _ in 0..20 {
            a.push(egui::Event::PointerMoved(egui::pos2(700.0, 600.0)));
        }
        a.push(egui::Event::Text("Cooperativos".into()));
        a.push(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() })
    }),
    ("16-rolar", 1.5, |a| {
        a.go(Page::Home);
        a.point(700.0, 500.0, None);
        a.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -560.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel })
    }),
    ("17-capturas", 3.0, |a| {
        let id = richest(a);
        a.go(Page::Game(id));
        a.game.shot = Some(0)
    }),
    ("18-categoria", 1.0, |a| {
        a.game.shot = None;
        a.modal = Some(Modal::Category { id: None, name: "Terror".into() })
    }),
    ("19-jogo-rolado", 2.5, |a| {
        a.modal = None;
        a.point(700.0, 500.0, None);
        a.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -520.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel })
    }),
    ("20-jogo-fim", 2.5, |a| {
        a.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -900.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel })
    }),
    ("21-categorias", 1.5, |a| {
        if floating() {
            a.go(Page::Categories)
        }
    }),
    ("22-dlcs", 1.0, |a| {
        let id = richest(a);
        a.go(Page::Game(id));
        a.game.tab = game::Tab::Dlc
    }),
    ("23-troca-visual", 2.0, |a| {
        a.go(Page::Settings);
        a.prefs.part = 0;
        if floating() {
            // Clique de verdade na miniatura do Antigo.
            let k = a.ctx.content_rect().width() / 1200.0;
            a.point(855.0 * k, 255.0 * k, Some(egui::PointerButton::Primary))
        }
    }),
];

impl App {
    fn push(&mut self, e: egui::Event) {
        self.shots_input.insert(0, e);
    }

    fn point(&mut self, x: f32, y: f32, click: Option<egui::PointerButton>) {
        let pos = egui::pos2(x, y);
        self.push(egui::Event::PointerMoved(pos));
        for pressed in [true, false] {
            if let Some(button) = click {
                self.push(egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
            }
        }
    }

    pub(super) fn shoot(&mut self) {
        let Some(mut s) = self.shots.take() else { return };
        let now = self.ctx.input(|i| i.time);
        self.ctx.request_repaint();
        if s.at == 0.0 {
            s.at = now;
        }
        if s.step >= STEPS.len() {
            if now - s.at > 1.5 {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            let (name, wait, _) = STEPS[s.step];
            // Depois da entrada, espera a cortina terminar de abrir.
            let ok = s.step < 2 || self.splash == Splash::Gone;
            if !ok {
                s.at = now;
            }
            if ok && !s.taken && now - s.at >= wait {
                s.taken = true;
                let f = s.dir.join(format!("{name}.png"));
                self.ctx.request_screenshot(move |img| {
                    let b: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                    let _ = image::RgbaImage::from_raw(img.width() as u32, img.height() as u32, b).map(|i| i.save(f));
                });
            } else if s.taken {
                (s.step, s.at, s.taken) = (s.step + 1, now, false);
                if let Some((_, _, f)) = STEPS.get(s.step) {
                    f(self);
                }
            }
        }
        self.shots = Some(s);
    }
}
