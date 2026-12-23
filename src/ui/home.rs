//! Início: o jogo em foco ocupa o topo; os recentes logo abaixo trocam o foco.
use super::kit::*;
use super::{App, Page, art};
use crate::core::types::Game;
use chrono::{Datelike, Duration, Local};
use egui::{Align2, CursorIcon, Id, Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use lucide_icons::Icon;

#[derive(Default)]
pub struct State {
    /// Desde quando o ponteiro está parado sobre um recente.
    over: Option<(i64, f64)>,
    /// Destaque atual, o anterior e quando trocou.
    pub cur: Option<i64>,
    pub prev: Option<i64>,
    pub since: f64,
}

pub const PAD: f32 = 28.0;

impl App {
    /// Arte grande no topo, que se dissolve no fundo. Retorna a área de texto.
    pub(super) fn banner(&mut self, ui: &mut Ui, g: &Game, height: f32) -> Rect {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        // A arte anda mais devagar que a página ao rolar.
        let shift = (ui.clip_rect().top() - r.top()).max(0.0) * 0.35;
        let src = ["hero", "background", "cover"].iter().find_map(|k| g.images.get(*k));
        if let Some(pic) = src.and_then(|s| self.art.image(s, r.width(), ui.ctx())) {
            art::dissolve(ui.painter(), r.translate(vec2(0.0, shift)), &pic, 1.0);
        }
        Rect::from_min_max(pos2(r.left() + PAD, r.top() + 70.0), pos2(r.right() - PAD, r.bottom() - 18.0))
    }

    /// Logo do jogo quando existe; senão, o nome em letras grandes. `bottom` é a base.
    pub(super) fn game_title(&mut self, ui: &mut Ui, g: &Game, left: f32, bottom: f32, width: f32) {
        let logo = g.images.get("logo").and_then(|l| self.art.image(l, 420.0, ui.ctx()));
        match logo {
            Some(pic) => {
                let h = 130.0_f32.min(width * 0.3);
                art::contain(ui.painter(), Rect::from_min_max(pos2(left, bottom - h), pos2(left + width.min(400.0), bottom)), &pic, 1.0);
            }
            None => {
                let size = if g.name.chars().count() > 26 { 38.0 } else { 52.0 };
                let t = lines(ui.painter(), &g.name, display(size), TEXT, width.min(760.0), 2);
                ui.painter().galley(pos2(left, bottom - t.size().y), t, TEXT);
            }
        }
    }

    pub(super) fn main_action(&mut self, ui: &mut Ui, g: &Game) {
        let k = self.primary();
        if self.running.contains(&g.id) {
            button_h(ui, Some(Icon::Gamepad2), by("Jogando agora", "Em execução"), Kind::Live, 48.0);
        } else if let Some(i) = self.installs.get(&g.id) {
            let t = i.progress.map_or("Baixando".to_string(), |p| format!("Baixando {:.0}%", p * 100.0));
            if button_h(ui, Some(Icon::Download), &t, k, 48.0).clicked() {
                self.go(Page::Downloads);
            }
        } else if g.installed {
            if button_h(ui, Some(Icon::Play), "Jogar", k, 48.0).clicked() {
                self.play(g.id);
            }
        } else if g.owned && button_h(ui, Some(Icon::Download), by("Instalar", if g.platform == "epic" { "Instalar pela Epic" } else { "Instalar pela Steam" }), k, 48.0).clicked() {
            self.install(g.id);
        }
    }

    pub(super) fn home(&mut self, ui: &mut Ui) {
        let recent = self.recent();
        if self.games.is_empty() {
            return self.empty_home(ui);
        }
        if floating() {
            return self.old_home(ui, &recent);
        }
        let focus = self.focus.and_then(|id| recent.iter().find(|g| g.id == id)).or(recent.first()).cloned();
        if let Some(g) = &focus {
            self.focus = Some(g.id);
        }
        let view = ui.max_rect();
        let out = ScrollArea::vertical().auto_shrink(false).id_salt("home").show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            match &focus {
                Some(g) => {
                    let area = self.banner(ui, g, (view.height() * 0.6).clamp(380.0, 640.0));
                    self.hero_text(ui, g, area.left(), area.bottom() - 4.0, (area.width() * 0.56).min(620.0));
                }
                None => drop(ui.allocate_space(vec2(10.0, 86.0))),
            }
            ui.add_space(14.0);
            if recent.len() > 1 {
                self.strip(ui, &recent, focus.as_ref().map(|g| g.id));
                ui.add_space(30.0);
            }
            self.today(ui);
            ui.add_space(30.0);
            self.rows(ui, &recent);
            ui.add_space(24.0);
        });
        self.scrolled = out.state.clamped_offset().y;
    }

    /// Recentes em miniaturas largas. Parar o ponteiro sobre uma delas traz o jogo para o topo.
    pub(super) fn strip(&mut self, ui: &mut Ui, recent: &[Game], focus: Option<i64>) {
        let w = ui.available_width() - PAD * 2.0;
        let n = ((w / 190.0) as usize).clamp(3, 8).min(recent.len());
        let gap = 10.0;
        let cw = ((w - gap * (n as f32 - 1.0)) / n as f32).min(260.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), cw * 0.47), Sense::hover());
        let now = ui.input(|i| i.time);
        let mut over = None;
        for (i, g) in recent.iter().take(n).enumerate() {
            let c = Rect::from_min_size(pos2(r.left() + PAD + (cw + gap) * i as f32, r.top()), vec2(cw, r.height()));
            let res = ui.interact(c, Id::unique(("strip", g.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &g.name));
            let s = ease(ui.ctx(), ("strip", g.id), (focus == Some(g.id)) as u8 as f32, 14.0);
            let h = hover(&res);
            let src = ["hero", "background", "cover"].iter().find_map(|k| g.images.get(*k));
            ui.painter().rect_filled(c, rad(), black(0.4));
            if let Some(pic) = src.and_then(|s| self.art.image(s, cw, ui.ctx())) {
                art::cover(ui.painter(), c, rad() as u8, &pic, 0.55 + 0.45 * s.max(h));
            }
            let fade = Rect::from_min_max(pos2(c.left(), c.center().y), c.max);
            let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            art::textured(ui.painter(), fade, egui::CornerRadius { sw: rad() as u8, se: rad() as u8, ..Default::default() }, &self.art.fade, full, black(0.85));
            let t = elide(ui.painter(), &g.name, strong(13.0), TEXT, cw - 20.0);
            ui.painter().galley(pos2(c.left() + 10.0, c.bottom() - t.size().y - 7.0), t, TEXT);
            ui.painter().rect_filled(Rect::from_min_size(pos2(c.left(), c.bottom() + 5.0), vec2(cw * s, 3.0)), 0.0, self.accent);
            if res.hovered() {
                over = Some(g.id);
            }
            if res.clicked() {
                if focus == Some(g.id) { self.go(Page::Game(g.id)) } else { self.focus = Some(g.id) }
            }
            res.context_menu(|ui| self.game_menu(ui, g));
        }
        match (over, self.home.over) {
            (Some(id), Some((was, at))) if id == was => {
                if now - at > 0.35 && focus != Some(id) {
                    self.focus = Some(id);
                } else if focus != Some(id) {
                    ui.ctx().request_repaint();
                }
            }
            (o, _) => self.home.over = o.map(|id| (id, now)),
        }
    }

    /// Painel do dia: a semana de jogo, o que está baixando e a biblioteca, lado a lado.
    pub(super) fn today(&mut self, ui: &mut Ui) {
        let pad = if classic() { 6.0 } else { PAD };
        let w = ui.available_width() - pad * 2.0;
        let gap = 14.0;
        let wide = w >= 700.0;
        let h = 196.0;
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), if wide { h } else { h * 3.0 + gap * 2.0 }), Sense::hover());
        let x0 = all.left() + pad;
        let cells: Vec<Rect> = if wide {
            let unit = (w - gap * 2.0) / 3.5;
            let ws = [unit * 1.4, unit, unit * 1.1];
            let mut x = x0;
            ws.iter().map(|cw| { let r = Rect::from_min_size(pos2(x, all.top()), vec2(*cw, h)); x += cw + gap; r }).collect()
        } else {
            (0..3).map(|i| Rect::from_min_size(pos2(x0, all.top() + (h + gap) * i as f32), vec2(w, h))).collect()
        };
        self.week_tile(ui, cells[0]);
        self.downloads_tile(ui, cells[1]);
        self.library_tile(ui, cells[2]);
    }

    fn tile_head(ui: &Ui, r: Rect, ic: Icon, name: &str) -> Rect {
        slab(ui.painter(), r);
        let p = ui.painter();
        icon(p, pos2(r.left() + 30.0, r.top() + 30.0), ic, 17.0, soft());
        p.text(pos2(r.left() + 46.0, r.top() + 30.0), Align2::LEFT_CENTER, name, strong(14.0), soft());
        Rect::from_min_max(pos2(r.left() + 22.0, r.top() + 52.0), pos2(r.right() - 22.0, r.bottom() - 18.0))
    }

    /// Tempo de jogo nos últimos 7 dias, a comparação com a semana anterior e as barras de 14 dias.
    fn week_tile(&mut self, ui: &mut Ui, r: Rect) {
        let inner = Self::tile_head(ui, r, Icon::Activity, "Sua semana");
        let p = ui.painter().clone();
        let n = self.activity.len();
        let week: i64 = self.activity.iter().rev().take(7).sum();
        let before: i64 = self.activity.iter().rev().skip(7).take(7).sum();
        let big = if week > 0 { playtime(week) } else { "0 min".into() };
        let t = p.layout_no_wrap(big, title(30.0), TEXT);
        let bw = t.size().x;
        p.galley(inner.min, t, TEXT);
        let diff = week - before;
        let note = match (week, before) {
            (0, 0) => "Nenhum jogo nos últimos 14 dias".to_string(),
            (_, 0) => "Nada na semana anterior".to_string(),
            _ if diff.abs() < 300 => "Quase igual à semana anterior".to_string(),
            _ if diff > 0 => format!("{} a mais que a semana anterior", playtime(diff)),
            _ => format!("{} a menos que a semana anterior", playtime(-diff)),
        };
        let left = (inner.width() * 0.42).max(bw + 12.0).min(inner.width() * 0.6);
        let nt = lines(&p, &note, body(13.0), muted(), left - 8.0, 2);
        p.galley(inner.min + vec2(0.0, 44.0), nt, TEXT);
        let total: i64 = self.visible().map(|g| g.playtime_sec).sum();
        p.text(pos2(inner.left(), inner.bottom() - 8.0), Align2::LEFT_CENTER, format!("{} no total", playtime(total).replace("Nunca jogado", "0 h")), body(13.0), soft());
        // Barras de 14 dias.
        let chart = Rect::from_min_max(pos2(inner.left() + left + 8.0, inner.top() + 4.0), pos2(inner.right(), inner.bottom() - 20.0));
        let max = self.activity.iter().copied().max().unwrap_or(0);
        if max == 0 || n == 0 || chart.width() < 80.0 {
            return;
        }
        let slot = chart.width() / n as f32;
        let today = Local::now().date_naive();
        p.hline(chart.x_range(), chart.bottom(), egui::Stroke::new(1.0, white(0.12)));
        for (i, v) in self.activity.clone().into_iter().enumerate() {
            let hit = Rect::from_min_size(pos2(chart.left() + slot * i as f32, chart.top()), vec2(slot, chart.height() + 22.0));
            let res = ui.interact(hit, Id::unique(("day", i)), Sense::hover());
            let day = today - Duration::days((n - 1 - i) as i64);
            let hgt = ease(ui.ctx(), ("dayh", i), v as f32 / max as f32, 7.0) * chart.height();
            let bw = (slot * 0.6).min(18.0);
            let x = hit.center().x;
            let recent = i + 7 >= n;
            let color = if recent { self.accent } else { mix(self.accent, egui::Color32::from_gray(90), 0.6) };
            if v > 0 {
                let b = Rect::from_min_max(pos2(x - bw / 2.0, chart.bottom() - hgt.max(3.0)), pos2(x + bw / 2.0, chart.bottom()));
                p.rect_filled(b, egui::CornerRadius { nw: 3, ne: 3, ..Default::default() }, mix(color, egui::Color32::WHITE, 0.25 * hover(&res)));
            }
            if i == n - 1 || i == n - 8 || i == 0 {
                let l = if i == n - 1 { "hoje".to_string() } else { ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"][day.weekday().num_days_from_monday() as usize].to_string() };
                p.text(pos2(x, chart.bottom() + 12.0), Align2::CENTER_CENTER, l, body(11.0), muted());
            }
            res.on_hover_text(format!("{}: {}", day.format("%d/%m"), if v > 0 { playtime(v) } else { "não jogou".into() }));
        }
    }

    /// O download mais recente com barra e velocidade; sem downloads, os jogos da conta para instalar.
    fn downloads_tile(&mut self, ui: &mut Ui, r: Rect) {
        let inner = Self::tile_head(ui, r, Icon::Download, "Downloads");
        let p = ui.painter().clone();
        let mut active: Vec<_> = self.installs.values().filter(|i| !i.cancelled).cloned().collect();
        active.sort_by_key(|i| std::cmp::Reverse(i.updated_at));
        let res = ui.interact(r, Id::unique("tile-dl"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Abrir downloads"));
        if let Some(i) = active.first() {
            let name = self.find(i.game_id).map(|g| g.name).unwrap_or_else(|| "Jogo".into());
            let t = elide(&p, &name, strong(16.0), TEXT, inner.width());
            p.galley(inner.min, t, TEXT);
            let line = Rect::from_min_size(inner.min + vec2(0.0, 38.0), vec2(inner.width(), 6.0));
            match i.progress {
                Some(v) => {
                    p.rect_filled(line, 3.0, white(0.1));
                    p.rect_filled(Rect::from_min_size(line.min, vec2(line.width() * v as f32, line.height())), 3.0, self.accent);
                }
                None => busy_bar(ui, line, self.accent),
            }
            let pct = i.progress.map_or("Preparando".into(), |v| format!("{:.0}%", v * 100.0));
            let speed = i.speed.filter(|s| *s > 0.0).map(|s| format!("{}/s", bytes(s)));
            let left = i.eta.filter(|e| *e > 0).map(|e| format!("faltam {}", eta(e)));
            let info: Vec<String> = [Some(pct), speed, left].into_iter().flatten().collect();
            p.text(inner.min + vec2(0.0, 62.0), Align2::LEFT_CENTER, info.join("   "), body(13.0), soft());
            if active.len() > 1 {
                p.text(pos2(inner.left(), inner.bottom() - 8.0), Align2::LEFT_CENTER, format!("e mais {}", active.len() - 1), body(13.0), muted());
            }
        } else {
            let owned = self.visible().filter(|g| g.owned && !g.installed).count();
            p.text(inner.min, Align2::LEFT_TOP, "Nada baixando", title(22.0), TEXT);
            let note = if owned > 0 { format!("{} jogos da sua conta prontos para instalar.", thousands(owned as i64)) } else { "Downloads pela Steam e pela Epic aparecem aqui.".into() };
            let t = lines(&p, &note, body(13.0), muted(), inner.width(), 2);
            p.galley(inner.min + vec2(0.0, 36.0), t, TEXT);
            p.text(pos2(inner.left(), inner.bottom() - 8.0), Align2::LEFT_CENTER, if owned > 0 { "Ver jogos da conta" } else { "Abrir downloads" }, strong(13.0), mix(soft(), TEXT, hover(&res)));
            if res.clicked() {
                self.go(if owned > 0 { Page::Account } else { Page::Downloads });
            }
            return;
        }
        if res.clicked() {
            self.go(Page::Downloads);
        }
    }

    /// Contagem da biblioteca e os atalhos de procurar e adicionar.
    fn library_tile(&mut self, ui: &mut Ui, r: Rect) {
        let inner = Self::tile_head(ui, r, Icon::LibraryBig, "Biblioteca");
        let p = ui.painter().clone();
        let installed = self.visible().filter(|g| g.installed).count();
        let size: i64 = self.visible().filter(|g| g.installed).filter_map(|g| g.size_bytes).sum();
        let fresh = self.visible().filter(|g| g.installed && g.playtime_sec == 0 && g.last_played.is_none()).count();
        let t = p.layout_no_wrap(thousands(installed as i64), title(30.0), TEXT);
        let tw = t.size().x;
        p.galley(inner.min, t, TEXT);
        p.text(inner.min + vec2(tw + 8.0, 30.0), Align2::LEFT_BOTTOM, if installed == 1 { "jogo instalado" } else { "jogos instalados" }, body(13.0), muted());
        let mut facts = vec![];
        if size > 0 {
            facts.push(format!("{} no disco", bytes(size as f64)));
        }
        if fresh > 0 {
            facts.push(format!("{fresh} sem jogar"));
        }
        p.text(inner.min + vec2(0.0, 52.0), Align2::LEFT_CENTER, facts.join("   "), body(13.0), soft());
        let b = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 38.0), inner.max);
        if self.scan.running {
            let t = elide(&p, &self.scan.phase, body(12.5), muted(), b.width());
            p.galley(b.left_center() - vec2(0.0, 8.0 + t.size().y / 2.0), t, TEXT);
            return busy_bar(ui, Rect::from_min_size(b.left_center() + vec2(0.0, 6.0), vec2(b.width(), 3.0)), self.accent);
        }
        let mut row = ui.new_child(UiBuilder::new().max_rect(b).id_salt("libtile").layout(egui::Layout::left_to_right(egui::Align::Center)));
        row.spacing_mut().item_spacing.x = 8.0;
        // Sem espaço para dois botões com ícone, ficam só os textos.
        let roomy = b.width() >= 250.0;
        if button_h(&mut row, roomy.then_some(Icon::RefreshCw), "Procurar", Kind::Glass, 36.0).clicked() {
            self.start_scan();
        }
        if button_h(&mut row, roomy.then_some(Icon::Plus), "Adicionar", Kind::Glass, 36.0).clicked() {
            self.add_game();
        }
    }

    fn empty_home(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let c = r.center();
        let busy = self.scan.running;
        ui.painter().text(c - vec2(0.0, 60.0), Align2::CENTER_CENTER, if busy { "Procurando seus jogos" } else { "Nenhum jogo por aqui ainda" }, display(34.0), TEXT);
        let text = if busy { self.scan.phase.clone() } else { "Procure nos launchers instalados ou escolha o executável de um jogo.".into() };
        ui.painter().text(c - vec2(0.0, 20.0), Align2::CENTER_CENTER, text, body(15.0), soft());
        if busy {
            return busy_bar(ui, Rect::from_center_size(c + vec2(0.0, 18.0), vec2(260.0, 4.0)), self.accent);
        }
        let mut row = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(c + vec2(0.0, 34.0), Vec2::new(330.0, 44.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if button(&mut row, Some(Icon::RefreshCw), "Procurar jogos", Kind::Primary(self.accent)).clicked() {
            self.start_scan();
        }
        if button(&mut row, Some(Icon::Plus), "Adicionar jogo", Kind::Glass).clicked() {
            self.add_game();
        }
    }
}
