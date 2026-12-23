//! Página de um jogo.
use super::home::PAD;
use super::kit::*;
use super::{App, art};
use crate::core::details::Details;
use crate::core::types::{Game, platform_label};
use crate::core::{launcher, library as lib, meta, win};
use egui::{Align2, CursorIcon, Id, Popup, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use lucide_icons::Icon;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    About,
    Activity,
    Dlc,
    Mods,
    Settings,
}

#[derive(Default)]
pub struct State {
    pub tab: Tab,
    pub details: Option<(i64, Arc<Details>)>,
    edit: Option<Edit>,
    pub shot: Option<usize>,
    pub open: bool,
}

struct Edit {
    name: String,
    sort: String,
    args: String,
    appid: String,
    process: String,
}

pub fn strings(v: &Value) -> Vec<&str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

impl App {
    pub(super) fn game(&mut self, ui: &mut Ui, id: i64) {
        let Some(g) = self.find(id) else {
            if self.loaded {
                self.go_back();
            }
            return;
        };
        if floating() {
            return self.old_game(ui, &g);
        }
        let view = ui.max_rect();
        let out = ScrollArea::vertical().auto_shrink(false).id_salt(("game", id, self.page_at.to_bits())).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let area = self.banner(ui, &g, (view.height() * 0.6).clamp(380.0, 640.0));
            self.game_title(ui, &g, area.left(), area.bottom() - 70.0, area.width());
            let b = Rect::from_min_max(pos2(area.left(), area.bottom() - 50.0), area.max);
            let mut row = ui.new_child(UiBuilder::new().max_rect(b).layout(egui::Layout::left_to_right(egui::Align::Center)));
            row.spacing_mut().item_spacing.x = 10.0;
            self.main_action(&mut row, &g);
            if self.running.contains(&id) && button_h(&mut row, Some(Icon::X), "Encerrar", Kind::Danger, 48.0).clicked() {
                self.bg(move || launcher::stop(id), |_, _| {});
            }
            let heart = if g.favorite { self.accent } else { TEXT };
            if icon_button(&mut row, Icon::Heart, if g.favorite { "Tirar dos favoritos" } else { "Favoritar" }, 48.0, heart).clicked() {
                self.patch(id, json!({ "favorite": !g.favorite }));
            }
            let more = icon_button(&mut row, Icon::Ellipsis, "Mais opções", 48.0, TEXT);
            Popup::menu(&more).gap(6.0).show(|ui| self.game_menu(ui, &g));
            ui.add_space(18.0);
            self.facts(ui, &g);
            ui.add_space(22.0);

            let d = self.game.details.clone().filter(|(i, _)| *i == id).map(|(_, d)| d);
            let mods = d.as_ref().map_or(0, |d| d.mods.len());
            let label = format!("Mods ({mods})");
            let mut tabs = vec![(Tab::About, "Sobre"), (Tab::Activity, "Atividade")];
            if mods > 0 {
                tabs.push((Tab::Mods, &label));
            }
            tabs.push((Tab::Settings, "Ajustes"));
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                let mut tab = self.game.tab;
                segmented(ui, "gametabs", &mut tab, &tabs, self.accent);
                self.game.tab = tab;
            });
            ui.add_space(20.0);
            egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, bottom: 40, top: 0 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(14.0, 10.0);
                match self.game.tab {
                    Tab::About => self.about(ui, &g, d.as_deref()),
                    Tab::Activity => self.sessions(ui, d.as_deref()),
                    Tab::Dlc => {}
                    Tab::Mods => mod_list(ui, d.as_deref()),
                    Tab::Settings => self.game_settings(ui, &g, d.as_deref()),
                }
            });
        });
        self.scrolled = out.state.clamped_offset().y;
    }

    fn facts(&self, ui: &mut Ui, g: &Game) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
        let r = r.shrink2(vec2(PAD, 0.0));
        slab(ui.painter(), r);
        let mut f = vec![(playtime(g.playtime_sec), "tempo de jogo"), (g.last_played.map_or("Ainda não".into(), ago), "última vez"), (platform_label(&g.platform).into(), "plataforma")];
        if let Some(s) = g.size_bytes.filter(|s| *s > 0 && g.installed) {
            f.push((bytes(s as f64), "em disco"));
        }
        if let Some(n) = g.meta.as_ref().and_then(|m| m["metacritic"]["score"].as_i64()) {
            f.push((n.to_string(), "no Metacritic"));
        }
        let w = r.width() / f.len() as f32;
        for (i, (v, l)) in f.iter().enumerate() {
            let x = r.left() + 22.0 + w * i as f32;
            let t = elide(ui.painter(), v, title(19.0), TEXT, w - 26.0);
            ui.painter().galley(pos2(x, r.top() + 13.0), t, TEXT);
            ui.painter().text(pos2(x, r.top() + 41.0), Align2::LEFT_TOP, l, body(12.5), muted());
        }
    }

    fn about(&mut self, ui: &mut Ui, g: &Game, d: Option<&Details>) {
        let none = Value::Null;
        let m = g.meta.as_ref().unwrap_or(&none);
        let text = m["about"].as_str().or(m["description"].as_str()).unwrap_or("");
        let shots = strings(&m["screenshots"]);
        if text.is_empty() && shots.is_empty() {
            panel(ui, |ui| {
                label(ui, "Sem descrição para este jogo", title(18.0), TEXT);
                label(ui, "Se ele existe na Steam, informe o Steam AppID em Ajustes e o Vortex busca descrição e imagens.", body(14.0), soft());
            });
        }
        if !shots.is_empty() {
            let w = ui.available_width();
            let n = if w > 1000.0 { 4 } else { 3 };
            let cw = (w - 12.0 * (n as f32 - 1.0)) / n as f32;
            let (r, _) = ui.allocate_exact_size(vec2(w, cw * 0.5625), Sense::hover());
            for (i, s) in shots.iter().take(n).enumerate() {
                let c = Rect::from_min_size(pos2(r.left() + (cw + 12.0) * i as f32, r.top()), vec2(cw, r.height()));
                let res = ui.interact(c, Id::unique(("shot", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().rect_filled(c, 10.0, black(0.35));
                if let Some(pic) = self.art.image(s, cw, ui.ctx()) {
                    art::cover(ui.painter(), c, 10, &pic, 0.86 + 0.14 * hover(&res));
                }
                if i == n - 1 && shots.len() > n {
                    ui.painter().rect_filled(c, 10.0, black(0.55));
                    ui.painter().text(c.center(), Align2::CENTER_CENTER, format!("mais {}", shots.len() - n), title(18.0), TEXT);
                }
                if res.clicked() {
                    self.game.shot = Some(i);
                }
            }
            ui.add_space(8.0);
        }
        let side = 300.0;
        let w = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.allocate_ui(vec2(w - side - 16.0, 0.0), |ui| {
                ui.vertical(|ui| {
                    if !text.is_empty() {
                        panel(ui, |ui| {
                            for p in text.split('\n').map(str::trim).filter(|p| !p.is_empty()).take(40) {
                                label(ui, p, body(15.0), soft());
                            }
                        });
                    }
                    let req = &m["requirements"];
                    for (k, l) in [("minimum", "Requisitos mínimos"), ("recommended", "Requisitos recomendados")] {
                        if let Some(t) = req[k].as_str().filter(|t| !t.is_empty()) {
                            panel(ui, |ui| {
                                label(ui, l, title(17.0), TEXT);
                                label(ui, t, body(13.5), soft());
                            });
                        }
                    }
                });
            });
            ui.allocate_ui(vec2(side, 0.0), |ui| {
                ui.vertical(|ui| {
                    panel(ui, |ui| {
                        let mut row = |l: &str, v: String| {
                            if !v.is_empty() {
                                label(ui, l, body(12.5), muted());
                                label(ui, &v, strong(14.0), TEXT);
                                ui.add_space(4.0);
                            }
                        };
                        row("Desenvolvido por", strings(&m["developers"]).join(", "));
                        row("Publicado por", strings(&m["publishers"]).join(", "));
                        row("Lançamento", m["releaseDate"].as_str().unwrap_or("").into());
                        row("Gêneros", strings(&m["genres"]).join(", "));
                        let cats: Vec<&str> = self.cats.iter().filter(|c| g.category_ids.contains(&c.id)).map(|c| c.name.as_str()).collect();
                        row("Suas categorias", cats.join(", "));
                        if let Some(n) = m["recommendations"].as_i64() {
                            row("Recomendações na Steam", thousands(n));
                        }
                        if m["source"].as_str() == Some("Steam Store") {
                            label(ui, "Informações da loja Steam", body(12.0), muted());
                        }
                    });
                    let dlcs = d.map(|d| d.dlcs.as_slice()).unwrap_or_default();
                    if !dlcs.is_empty() {
                        panel(ui, |ui| {
                            label(ui, &format!("DLCs instaladas ({})", dlcs.len()), title(16.0), TEXT);
                            for x in dlcs.iter().take(30) {
                                label(ui, x, body(13.5), soft());
                            }
                        });
                    }
                });
            });
        });
    }

    pub(super) fn sessions(&mut self, ui: &mut Ui, d: Option<&Details>) {
        let Some(d) = d else { return };
        if d.sessions.is_empty() {
            return panel(ui, |ui| {
                label(ui, "Nenhuma sessão registrada", title(18.0), TEXT);
                label(ui, "Abra o jogo pelo Vortex e cada sessão aparece aqui com data e duração.", body(14.0), soft());
            });
        }
        let max = d.sessions.iter().map(|s| s.duration_sec).max().unwrap_or(1).max(1);
        panel(ui, |ui| {
            for s in &d.sessions {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                let when = chrono::DateTime::from_timestamp_millis(s.started_at).map(|t| t.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default();
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, when, body(14.0), soft());
                ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, playtime(s.duration_sec), strong(14.0), TEXT);
                let b = Rect::from_min_max(pos2(r.left() + 160.0, r.center().y - 3.0), pos2(r.right() - 120.0, r.center().y + 3.0));
                bar(ui.painter(), b, s.duration_sec as f32 / max as f32, self.accent);
            }
        });
    }

    pub(super) fn game_settings(&mut self, ui: &mut Ui, g: &Game, d: Option<&Details>) {
        let id = g.id;
        let mut e = self.game.edit.take().unwrap_or_else(|| Edit {
            name: g.name.clone(),
            sort: g.settings.sort_name.clone().unwrap_or_default(),
            args: g.launch_args.clone(),
            appid: g.steam_app_id.map(|n| n.to_string()).unwrap_or_default(),
            process: g.settings.monitor_process.clone().unwrap_or_default(),
        });
        let accent = self.accent;
        let mut change: Option<Value> = None;
        panel(ui, |ui| {
            let mut field = |ui: &mut Ui, l: &str, hint: &str, text: &mut String, hintbox: &str, make: &dyn Fn(&str) -> Value| {
                setting(ui, l, hint, |ui| {
                    if input(ui, text, hintbox, 340.0, None, false).lost_focus() {
                        change = Some(make(text));
                    }
                });
            };
            field(ui, "Nome", "Como o jogo aparece no Vortex.", &mut e.name, "Nome do jogo", &|t| json!({ "name": t }));
            field(ui, "Nome para ordenar", "Usado só na ordem alfabética.", &mut e.sort, "Igual ao nome", &|t| json!({ "settings": { "sortName": t } }));
            field(ui, "Argumentos de inicialização", "Valem quando o executável é aberto direto.", &mut e.args, "-windowed", &|t| json!({ "launchArgs": t }));
            field(ui, "Steam AppID", "De onde vêm a descrição e as imagens.", &mut e.appid, "Número da loja Steam", &|t| json!({ "steamAppId": t.trim().parse::<i64>().ok() }));
            field(ui, "Processo a monitorar", "Para contar o tempo quando o jogo abre outro programa.", &mut e.process, "jogo.exe", &|t| json!({ "settings": { "monitorProcess": t } }));
            let (mut direct, mut hide) = (g.settings.prefer_direct, g.settings.hide_from_recent);
            setting(ui, "Abrir o executável direto", "Pula o launcher quando o jogo permite. Alguns jogos exigem o launcher.", |ui| {
                if toggle(ui, &mut direct, accent, "Abrir o executável direto") {
                    change = Some(json!({ "settings": { "preferDirect": direct } }));
                }
            });
            setting(ui, "Fora dos recentes", "O jogo não aparece na tela inicial.", |ui| {
                if toggle(ui, &mut hide, accent, "Fora dos recentes") {
                    change = Some(json!({ "settings": { "hideFromRecent": hide } }));
                }
            });
            if let Some(dir) = g.install_dir.clone() {
                let cur = g.settings.custom_executable.as_deref().or(g.executable.as_deref()).map_or("Nenhum encontrado".into(), win::base);
                setting(ui, "Executável", &cur, |ui| {
                    if g.settings.custom_executable.is_some() && button(ui, None, "Usar o padrão", Kind::Glass).clicked() {
                        change = Some(json!({ "settings": { "customExecutable": "" } }));
                    }
                    if button(ui, Some(Icon::FolderOpen), "Escolher", Kind::Glass).clicked() {
                        self.act(move || {
                            let Some(f) = rfd::FileDialog::new().set_directory(&dir).add_filter("Programas", &["exe"]).pick_file() else { return Ok(()) };
                            lib::update_game(id, json!({ "settings": { "customExecutable": win::s(&f) } }).as_object().unwrap())
                        });
                    }
                });
            }
            setting(ui, "Descrição e imagens", "Busca tudo de novo nas fontes públicas.", |ui| {
                if button(ui, Some(Icon::Image), "Trocar imagens", Kind::Glass).clicked() {
                    self.open_artwork(id, "cover");
                }
                if button(ui, Some(Icon::RefreshCw), "Buscar de novo", Kind::Glass).clicked() {
                    self.toast("Buscando informações", false);
                    self.act(move || meta::fetch_meta(id, true));
                }
            });
        });
        self.game.edit = Some(e);
        if let Some(c) = change {
            let refetch = c.get("steamAppId").is_some_and(|v| v.as_i64() != g.steam_app_id);
            self.patch(id, c);
            if refetch {
                self.act(move || {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    meta::fetch_meta(id, true)
                });
            }
        }
        if let Some(d) = d {
            panel(ui, |ui| {
                label(ui, "Detalhes técnicos", title(17.0), TEXT);
                for (l, v) in &d.technical {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(vec2(200.0, 18.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                            ui.set_min_width(200.0);
                            label(ui, l, body(13.5), muted());
                        });
                        ui.add(egui::Label::new(egui::RichText::new(v).font(body(13.5)).color(soft())).wrap().selectable(true));
                    });
                }
            });
        }
    }
}

pub fn mod_list(ui: &mut Ui, d: Option<&Details>) {
    panel(ui, |ui| {
        for m in d.map(|d| d.mods.as_slice()).unwrap_or_default() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            let c = if m.enabled { TEXT } else { muted() };
            icon(ui.painter(), pos2(r.left() + 8.0, r.center().y), Icon::Puzzle, 15.0, c);
            let t = elide(ui.painter(), &m.name, body(14.0), c, r.width() - 150.0);
            ui.painter().galley(pos2(r.left() + 28.0, r.center().y - t.size().y / 2.0), t, c);
            if !m.enabled {
                ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, "Desativado", body(13.0), muted());
            }
        }
    });
}

/// Linha de ajuste: texto à esquerda, controle à direita.
pub fn setting(ui: &mut Ui, name: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 52.0), Sense::hover());
    // O controle vem primeiro: o texto usa só o espaço que sobra.
    let mut c = ui.new_child(UiBuilder::new().max_rect(r.with_min_x(r.left() + 150.0)).id_salt(name).layout(egui::Layout::right_to_left(egui::Align::Center)));
    control(&mut c);
    let tw = (c.min_rect().left() - r.left() - 18.0).clamp(110.0, 560.0);
    let h = lines(ui.painter(), hint, body(13.0), muted(), tw, 2);
    let th = if hint.is_empty() { 20.0 } else { 22.0 + h.size().y };
    let y = r.center().y - th / 2.0;
    let t = elide(ui.painter(), name, strong(14.5), TEXT, tw);
    ui.painter().galley(pos2(r.left(), y), t, TEXT);
    ui.painter().galley(pos2(r.left(), y + 22.0), h, muted());
}
