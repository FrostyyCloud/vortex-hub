//! Visuais com painéis soltos. O Antigo repete a primeira versão do Vortex; o Mesclado usa a mesma
//! estrutura com a arte aberta, a cor do jogo e os recentes do visual novo.
use super::game::{Tab, mod_list, strings};
use super::kit::*;
use super::library::Sort;
use super::modals::Modal;
use super::{App, Page, art, home, library, logo};
use crate::core::details::Details;
use crate::core::types::{Game, platform_label};
use crate::core::{launcher, library as lib, meta};
use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Popup, Rect, Response, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};
use lucide_icons::Icon;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const SIDE: f32 = 236.0;
pub const TOP: f32 = 52.0;
/// Folga à direita do conteúdo, onde corre a barra de rolagem.
const GUTTER: f32 = 12.0;

enum Lead<'a> {
    Icon(Icon),
    Dot,
    Plat(&'a str),
}

/// Para onde leva o "Ver tudo" de uma fileira.
enum More {
    No,
    To(Page),
    Platform(String),
    Favorites,
}

/// Margem lateral do conteúdo do início e da página do jogo.
fn inset() -> f32 {
    if classic() { 6.0 } else { home::PAD }
}

impl App {
    pub(super) fn primary(&self) -> Kind {
        Kind::Primary(if classic() { Color32::from_rgb(244, 244, 246) } else { self.accent })
    }

    // ---------------- Estrutura ----------------

    fn old_nav(&mut self, ui: &mut Ui, row: Rect, key: &str, on: bool, lead: Lead, name: &str, n: &str) -> Response {
        let id = Id::unique(("oldnav", key));
        let res = ui.interact(row, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let s = ease(ui.ctx(), ("oldon", id), on as u8 as f32, 18.0);
        let h = hover(&res);
        let p = ui.painter();
        p.rect_filled(row, 9.0, white(0.06 * h * (1.0 - s) + 0.1 * s));
        if s > 0.01 {
            let c = pos2(row.left() - 7.5, row.center().y);
            p.rect_filled(Rect::from_center_size(c, vec2(3.0, 18.0 * s)), CornerRadius { ne: 3, se: 3, ..Default::default() }, self.accent);
        }
        let c = mix(muted(), TEXT, s.max(h * 0.8));
        let at = pos2(row.left() + 19.0, row.center().y);
        let mut x = 38.0;
        match lead {
            Lead::Icon(i) => icon(p, at, i, 17.0, c),
            Lead::Dot => {
                let g = Color32::from_rgb(52, 211, 153);
                p.circle_filled(at, 8.0, g.gamma_multiply(0.16));
                p.circle_filled(at, 4.0, g);
            }
            Lead::Plat(s) => {
                badge(p, at + vec2(2.0, 0.0), 22.0, s, 1.0);
                x = 43.0;
            }
        }
        let g = elide(p, name, body(14.5), c, row.width() - x - if n.is_empty() { 8.0 } else { 44.0 });
        p.galley(pos2(row.left() + x, row.center().y - g.size().y / 2.0), g, c);
        p.text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, n, body(12.0), muted());
        res
    }

    /// Abre uma página pela barra lateral, sempre sem filtros antigos.
    fn open(&mut self, page: Page, platform: Option<String>, favorites: bool) {
        let sort = self.lib.sort;
        self.lib = library::State { sort, platform, favorites, stale: true, reset: true, ..Default::default() };
        self.back.clear();
        if self.page != page {
            self.go(page);
        }
    }

    pub(super) fn old_sidebar(&mut self, ui: &mut Ui, r: Rect) {
        glass(ui.painter(), r, 16.0);
        let row = |y: f32| Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(r.width() - 16.0, 36.0));
        let line = |ui: &Ui, y: f32| {
            ui.painter().hline(r.left() + 8.0..=r.right() - 8.0, y, Stroke::new(1.0, white(0.09)));
        };
        let head = |ui: &Ui, y: f32, t: &str| {
            ui.painter().text(pos2(r.left() + 18.0, y), Align2::LEFT_CENTER, t, strong(12.0), muted());
        };
        let num = |n: usize| if n > 0 { n.to_string() } else { String::new() };
        let installed = self.visible().filter(|g| g.installed).count();
        let account = self.visible().filter(|g| !g.installed && g.owned).count();
        let root = match self.page {
            Page::Game(_) => self.back.first().copied(),
            p => Some(p),
        };
        let plain = self.lib.platform.is_none() && !self.lib.favorites;
        let speed: f64 = self.installs.values().filter_map(|i| i.speed).sum();
        let live = if speed > 0.0 { format!("{}/s", bytes(speed)) } else { num(self.installs.len()) };
        let mut y = r.top() + 11.0;
        let items = [
            (Page::Home, Icon::House, "Início", String::new(), true),
            (Page::Library, Icon::LayoutGrid, "Biblioteca", num(installed), plain),
            (Page::Account, Icon::CloudDownload, "Da sua conta", num(account), true),
            (Page::Downloads, Icon::ArrowDownToLine, "Downloads", live, true),
            (Page::Categories, Icon::FolderKanban, "Categorias", String::new(), true),
        ];
        for (page, ic, name, n, ok) in items {
            let on = ok && (root == Some(page) || (page == Page::Categories && matches!(root, Some(Page::Category(_)))));
            if self.old_nav(ui, row(y), name, on, Lead::Icon(ic), name, &n).clicked() {
                self.open(page, None, false);
            }
            y += 37.0;
        }
        y += 6.0;
        let end = r.bottom() - 112.0;
        let playing: Vec<(i64, String)> = self.visible().filter(|g| self.running.contains(&g.id)).map(|g| (g.id, g.name.clone())).collect();
        if !playing.is_empty() {
            line(ui, y);
            head(ui, y + 22.0, "Em execução");
            y += 37.0;
            for (id, name) in playing.iter().take(3) {
                if self.old_nav(ui, row(y), &format!("run{id}"), self.page == Page::Game(*id), Lead::Dot, name, "").clicked() {
                    self.go(Page::Game(*id));
                }
                y += 37.0;
            }
            y += 6.0;
        }
        let mut count = BTreeMap::<String, usize>::new();
        for g in self.visible().filter(|g| g.installed) {
            *count.entry(g.platform.clone()).or_default() += 1;
        }
        let mut plats: Vec<_> = count.into_iter().collect();
        plats.sort_by_key(|p| std::cmp::Reverse(p.1));
        let fav = self.visible().any(|g| g.installed && g.favorite);
        if !plats.is_empty() && y + 70.0 < end {
            line(ui, y);
            head(ui, y + 22.0, "Plataformas");
            y += 37.0;
            let area = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), end));
            let mut c = ui.new_child(UiBuilder::new().max_rect(area).id_salt("plats"));
            ScrollArea::vertical().auto_shrink(false).id_salt("plats").show(&mut c, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (p, n) in &plats {
                    let (a, _) = ui.allocate_exact_size(vec2(r.width(), 36.0), Sense::hover());
                    let on = root == Some(Page::Library) && self.lib.platform.as_ref() == Some(p);
                    if self.old_nav(ui, row(a.top()), &format!("plat{p}"), on, Lead::Plat(p), platform_label(p), &n.to_string()).clicked() {
                        self.open(Page::Library, Some(p.clone()), false);
                    }
                }
                if fav {
                    let (a, _) = ui.allocate_exact_size(vec2(r.width(), 36.0), Sense::hover());
                    let on = root == Some(Page::Library) && self.lib.favorites;
                    if self.old_nav(ui, row(a.top()), "favs", on, Lead::Icon(Icon::Star), "Favoritos", "").clicked() {
                        self.open(Page::Library, None, true);
                    }
                }
            });
        }
        line(ui, r.bottom() - 112.0);
        let foot = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 104.0), vec2(r.width() - 16.0, 52.0));
        let res = ui.interact(foot, Id::unique("oldscan"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Escanear biblioteca"));
        let h = hover(&res);
        let c = mix(muted(), TEXT, h * 0.8);
        ui.painter().rect_filled(foot, 9.0, white(0.06 * h));
        icon(ui.painter(), pos2(foot.left() + 18.0, foot.center().y), Icon::RefreshCw, 15.0, c);
        let x = foot.left() + 37.0;
        let s = &self.scan;
        let (a, b) = match (s.running, s.found) {
            (true, _) => ("Escaneando…", format!("{}, {} de {}", s.phase, s.current, s.total)),
            (_, 0) => ("Escanear biblioteca", "Procurar jogos neste PC".into()),
            (_, 1) => ("Escanear biblioteca", "1 jogo encontrado".into()),
            (_, n) => ("Escanear biblioteca", format!("{n} jogos encontrados")),
        };
        ui.painter().text(pos2(x, foot.top() + 18.0), Align2::LEFT_CENTER, a, body(14.5), c);
        let g = elide(ui.painter(), &b, body(11.5), muted(), foot.right() - x - 8.0);
        ui.painter().galley(pos2(x, foot.top() + 28.0), g, muted());
        if self.scan.running {
            let b = Rect::from_min_max(pos2(foot.left() + 10.0, foot.bottom() - 5.0), pos2(foot.right() - 10.0, foot.bottom() - 3.0));
            let t = ease(ui.ctx(), "oldscanbar", self.scan.current as f32 / self.scan.total.max(1) as f32, 8.0);
            bar(ui.painter(), b, t, self.accent);
        } else if res.clicked() {
            self.start_scan();
        }
        if self.old_nav(ui, row(r.bottom() - 46.0), "settings", root == Some(Page::Settings), Lead::Icon(Icon::Settings), "Configurações", "").clicked() {
            self.open(Page::Settings, None, false);
        }
    }

    pub(super) fn old_topbar(&mut self, ui: &mut Ui, r: Rect) {
        self.drag(ui, r, "drag-old");
        let tile = Rect::from_center_size(pos2(r.left() + 30.0, r.center().y), Vec2::splat(26.0));
        ui.painter().rect_filled(tile, 6.0, logo::BLUE);
        logo::paint(ui.painter(), tile.center(), 20.0, 1.0, Color32::WHITE);
        ui.painter().text(pos2(tile.right() + 9.0, r.center().y), Align2::LEFT_CENTER, "Vortex", cond(20.0), TEXT);

        let b = Rect::from_center_size(pos2(r.left() + 265.0, r.center().y), Vec2::splat(30.0));
        let res = ui.interact(b, Id::unique("oldback"), Sense::click());
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !self.back.is_empty(), "Voltar"));
        let can = !self.back.is_empty();
        let h = if can { hover(&res) } else { 0.0 };
        ui.painter().rect_filled(b, 9.0, white(0.1 * h));
        icon(ui.painter(), b.center(), Icon::ChevronLeft, 18.0, TEXT.gamma_multiply(if can { 0.9 } else { 0.35 }));
        if can && res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.go_back();
        }

        let w = (r.width() * 0.4).min(440.0);
        let s = Rect::from_min_size(pos2(r.left() + 292.0, r.center().y - 17.0), vec2(w, 36.0));
        glass(ui.painter(), s, 10.0);
        let mut c = ui.new_child(UiBuilder::new().max_rect(s).id_salt("oldsearch"));
        self.search(&mut c, "Pesquisar jogos", w);
        if self.lib.query.is_empty() {
            let k = Rect::from_center_size(pos2(s.right() - 30.0, s.center().y), vec2(38.0, 19.0));
            ui.painter().rect_stroke(k, 5.0, Stroke::new(1.0, white(0.12)), egui::StrokeKind::Inside);
            ui.painter().text(k.center(), Align2::CENTER_CENTER, "Ctrl F", body(11.0), muted());
        }
        self.window_buttons(ui, r.right_top(), vec2(46.0, TOP), 0.0);
    }

    // ---------------- Início ----------------

    /// Destaques: os últimos jogados com arte larga, completados pelos mais jogados.
    fn featured(&self, recent: &[Game]) -> Vec<Game> {
        let art = |g: &&Game| g.images.contains_key("hero");
        let mut v: Vec<Game> = recent.iter().filter(art).take(3).cloned().collect();
        let mut rest: Vec<&Game> = self.visible().filter(|g| g.installed).filter(art).filter(|g| !v.iter().any(|x| x.id == g.id)).collect();
        rest.sort_by_key(|g| std::cmp::Reverse(g.playtime_sec));
        v.extend(rest.into_iter().take(6 - v.len()).cloned());
        if v.is_empty() {
            v.extend(self.visible().find(|g| g.installed).cloned());
        }
        v
    }

    pub(super) fn old_home(&mut self, ui: &mut Ui, recent: &[Game]) {
        let list = if classic() { self.featured(recent) } else { recent.to_vec() };
        let cur = self.focus.and_then(|id| list.iter().position(|g| g.id == id)).unwrap_or(0);
        let focus = list.get(cur).cloned();
        let now = ui.input(|i| i.time);
        if let Some(g) = &focus {
            self.focus = Some(g.id);
            if self.home.cur != Some(g.id) {
                (self.home.prev, self.home.cur, self.home.since) = (self.home.cur, Some(g.id), now);
            }
        }
        let tall = ui.ctx().content_rect().height();
        ScrollArea::vertical().auto_shrink(false).id_salt("oldhome").show(ui, |ui| {
            ui.set_max_width(ui.available_width() - GUTTER);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            match &focus {
                Some(g) if classic() => self.old_hero(ui, g, &list, cur, (tall * 0.58).clamp(380.0, 620.0)),
                Some(g) => {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), (tall * 0.56).clamp(350.0, 600.0)), Sense::hover());
                    let t = self.swap(now);
                    let prev = self.home.prev.and_then(|id| self.find(id));
                    if let Some(p) = prev.filter(|_| t < 1.0) {
                        self.open_art(ui, r, &p, 1.0 - t);
                    }
                    self.open_art(ui, r, g, t);
                    self.hero_text(ui, g, r.left() + inset(), r.bottom() - 18.0, r.width() * 0.56);
                }
                None => drop(ui.allocate_space(vec2(10.0, 10.0))),
            }
            if !classic() && recent.len() > 1 {
                ui.add_space(8.0);
                self.strip(ui, recent, self.focus);
            }
            ui.add_space(26.0);
            // No antigo, "Continuar jogando" vem logo depois do banner, como na versão 1.
            if !classic() {
                self.today(ui);
                ui.add_space(30.0);
            }
            self.rows(ui, recent);
            ui.add_space(24.0);
        });
    }

    /// Andamento da troca de destaque, de 0 a 1.
    fn swap(&self, now: f64) -> f32 {
        if self.set.reduce_motion || self.home.prev.is_none() {
            return 1.0;
        }
        let t = ((now - self.home.since) / 0.55).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            self.ctx.request_repaint();
        }
        t * t * (3.0 - 2.0 * t)
    }

    /// Arte do Mesclado: ocupa a janela toda, por trás da barra lateral e da busca.
    fn open_art(&mut self, ui: &Ui, r: Rect, g: &Game, alpha: f32) {
        let full = ui.ctx().content_rect();
        let a = Rect::from_min_max(pos2(full.left(), r.top() - TOP), pos2(full.right(), r.bottom() + 40.0));
        let src = ["hero", "background", "cover"].iter().find_map(|k| g.images.get(*k));
        if let Some(pic) = src.and_then(|s| self.art.image(s, a.width(), ui.ctx())) {
            let mut p = ui.painter().clone();
            p.set_clip_rect(full);
            art::dissolve(&p, a, &pic, alpha);
        }
    }

    /// Arte do Antigo: banner com cantos redondos.
    fn boxed_art(&mut self, ui: &Ui, r: Rect, g: &Game, alpha: f32) {
        let pic = match ["hero", "background"].iter().find_map(|k| g.images.get(*k)) {
            Some(s) => self.art.image(s, r.width(), ui.ctx()),
            None => g.images.get("cover").and_then(|s| self.art.get(art::Key::Blur(s.clone(), 30), ui.ctx())),
        };
        if let Some(pic) = pic {
            art::cover(ui.painter(), r, 16, &pic, alpha);
        }
    }

    fn old_hero(&mut self, ui: &mut Ui, g: &Game, list: &[Game], cur: usize, h: f32) {
        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let now = ui.input(|i| i.time);
        ui.painter().rect_filled(r, 16.0, Color32::from_rgb(20, 20, 23));
        let t = self.swap(now);
        let prev = self.home.prev.and_then(|id| self.find(id));
        if let Some(p) = prev.filter(|_| t < 1.0) {
            self.boxed_art(ui, r, &p, 1.0);
        }
        self.boxed_art(ui, r, g, t);
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        art::textured(ui.painter(), r, 16, &self.art.scrim, whole, Color32::from_rgb(6, 6, 8));
        self.hero_text(ui, g, r.left() + 48.0, r.bottom() - 54.0, (r.width() * 0.5).min(560.0));

        // Marcadores: clique troca o destaque, que também passa sozinho a cada 9 segundos.
        let mut go = None;
        let mut x = r.right() - 28.0;
        for (i, f) in list.iter().enumerate().rev().filter(|_| list.len() > 1) {
            let k = ease(ui.ctx(), ("dot", i), (i == cur) as u8 as f32, 12.0);
            let d = Rect::from_min_size(pos2(x - 22.0 - 16.0 * k, r.bottom() - 32.0), vec2(22.0 + 16.0 * k, 4.0));
            x = d.left() - 7.0;
            let hit = ui.interact(d.expand2(vec2(3.0, 9.0)), Id::unique(("dothit", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &f.name));
            ui.painter().rect_filled(d, 2.0, white((0.28 + 0.72 * k).max(0.5 * hover(&hit))));
            if hit.clicked() {
                go = Some(f.id);
            }
        }
        let awake = ui.input(|i| i.viewport().focused != Some(false));
        if list.len() > 1 && awake && !self.set.reduce_motion {
            if res.contains_pointer() {
                self.home.since = self.home.since.max(now - 8.0);
            }
            let left = self.home.since + 9.0 - now;
            if left <= 0.0 {
                go = go.or(Some(list[(cur + 1) % list.len()].id));
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
        }
        if go.is_some() {
            self.focus = go;
            ui.ctx().request_repaint();
        }
        res.context_menu(|ui| self.game_menu(ui, g));
    }

    /// Logo, dados, descrição e botões, montados da base para cima.
    pub(super) fn hero_text(&mut self, ui: &mut Ui, g: &Game, left: f32, bottom: f32, w: f32) {
        let b = Rect::from_min_max(pos2(left, bottom - 46.0), pos2(left + w.max(420.0), bottom));
        let mut row = ui.new_child(UiBuilder::new().max_rect(b).id_salt("heroacts").layout(egui::Layout::left_to_right(egui::Align::Center)));
        row.spacing_mut().item_spacing.x = 10.0;
        self.main_action(&mut row, g);
        if button_h(&mut row, Some(Icon::Info), "Detalhes", Kind::Glass, 46.0).clicked() {
            self.go(Page::Game(g.id));
        }
        let mut y = b.top() - 18.0;
        let text = g.meta.as_ref().and_then(|m| m["description"].as_str()).unwrap_or("");
        if !text.is_empty() {
            let t = lines(ui.painter(), text, body(14.5), white(0.82), w.min(500.0), 3);
            y -= t.size().y;
            ui.painter().galley(pos2(left, y), t, TEXT);
            y -= 14.0;
        }
        y -= 25.0;
        self.meta_line(ui, g, pos2(left, y), left + w.max(420.0), true);
        self.game_title(ui, g, left, y - 14.0, w);
    }

    /// Plataforma, tempo de jogo, última vez e gêneros em uma linha.
    fn meta_line(&self, ui: &Ui, g: &Game, at: egui::Pos2, right: f32, played: bool) {
        let p = ui.painter();
        let mut x = at.x + chip(p, at, platform_label(&g.platform), Some(&g.platform)) + 16.0;
        if !g.installed {
            x += chip(p, pos2(x, at.y), if g.owned { "Na sua conta" } else { "Não instalado" }, None) + 16.0;
        }
        let none = Value::Null;
        let m = g.meta.as_ref().unwrap_or(&none);
        let mut v = vec![];
        if played && g.playtime_sec > 0 {
            v.push(playtime(g.playtime_sec));
        }
        if let Some(t) = g.last_played.filter(|_| played) {
            v.push(format!("Jogado {}", ago(t)));
        }
        if !played {
            v.extend(m["releaseDate"].as_str().map(String::from));
        }
        v.extend(strings(&m["genres"]).into_iter().take(2).map(String::from));
        for s in v {
            let t = p.layout_no_wrap(s, body(13.5), white(0.82));
            if x + t.size().x > right {
                break;
            }
            let w = t.size().x;
            p.galley(pos2(x, at.y + 12.5 - t.size().y / 2.0), t, TEXT);
            x += w + 18.0;
        }
    }

    pub(super) fn rows(&mut self, ui: &mut Ui, recent: &[Game]) {
        let games = self.games.clone();
        let here = || games.iter().filter(|g| g.installed && !g.hidden);
        let by_name = |v: &mut Vec<&Game>| v.sort_by_cached_key(|g| library::fold(&g.name));
        if classic() {
            self.row(ui, "Continuar jogando", &recent.iter().collect::<Vec<_>>(), true, More::No);
            self.today(ui);
            ui.add_space(30.0);
        }
        let mut fav: Vec<&Game> = here().filter(|g| g.favorite).collect();
        by_name(&mut fav);
        self.row(ui, "Favoritos", &fav, false, More::Favorites);
        // Jogos bons de retomar: muito tempo de jogo, mas parados há mais de três semanas.
        let cut = chrono::Local::now().timestamp_millis() - 21 * 86_400_000;
        let mut back: Vec<&Game> = here().filter(|g| g.playtime_sec >= 2 * 3600 && g.last_played.is_some_and(|t| t < cut)).collect();
        back.sort_by_key(|g| std::cmp::Reverse(g.playtime_sec));
        back.truncate(16);
        self.row(ui, "Para voltar a jogar", &back, false, More::No);
        let mut unplayed: Vec<&Game> = here().filter(|g| g.playtime_sec == 0 && g.last_played.is_none()).collect();
        unplayed.sort_by_key(|g| std::cmp::Reverse(g.added_at));
        unplayed.truncate(16);
        self.row(ui, "Ainda não jogados", &unplayed, false, More::No);
        let mut fresh: Vec<&Game> = here().collect();
        fresh.sort_by_key(|g| std::cmp::Reverse(g.added_at));
        fresh.truncate(16);
        self.row(ui, "Adicionados recentemente", &fresh, false, More::No);
        let mut most: Vec<&Game> = here().filter(|g| g.playtime_sec > 0).collect();
        most.sort_by_key(|g| std::cmp::Reverse(g.playtime_sec));
        most.truncate(16);
        self.row(ui, "Mais jogados", &most, false, More::No);
        let mut owned: Vec<&Game> = games.iter().filter(|g| g.owned && !g.installed && !g.hidden).collect();
        owned.sort_by_key(|g| std::cmp::Reverse(g.playtime_sec));
        owned.truncate(24);
        self.row(ui, "Na sua conta, prontos para instalar", &owned, false, More::To(Page::Account));
        for c in self.cats.clone().iter() {
            let v: Vec<&Game> = c.games.iter().filter_map(|id| here().find(|g| g.id == *id)).collect();
            self.row(ui, &c.name, &v, false, More::To(Page::Category(c.id)));
        }
        if classic() {
            let mut plats = BTreeMap::<&str, Vec<&Game>>::new();
            for g in here() {
                plats.entry(&g.platform).or_default().push(g);
            }
            if plats.len() > 1 {
                for (p, mut v) in plats {
                    by_name(&mut v);
                    self.row(ui, platform_label(p), &v, false, More::Platform(p.to_string()));
                }
            }
        }
        let mut all: Vec<&Game> = here().collect();
        by_name(&mut all);
        self.row(ui, "Todos os jogos", &all, false, More::To(Page::Library));
    }

    /// Fileira horizontal com setas. A roda horizontal e Shift + roda também andam.
    fn row(&mut self, ui: &mut Ui, name: &str, games: &[&Game], wide: bool, more: More) {
        if games.is_empty() {
            return;
        }
        let pad = inset();
        let banner = wide || self.set.card_style == "banner";
        let w = ui.available_width();
        let cw = self.set.card_size as f32 * if wide { 1.9 } else if banner { 1.6 } else { 1.0 };
        let ch = if banner { cw * 0.5625 } else { cw * 1.5 };
        let (h, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
        let t = ui.painter().layout_no_wrap(name.into(), title(21.0), TEXT);
        let tw = t.size().x;
        ui.painter().galley(pos2(h.left() + pad, h.top() + 12.0 - t.size().y / 2.0), t, TEXT);
        ui.painter().text(pos2(h.left() + pad + tw + 10.0, h.top() + 14.0), Align2::LEFT_CENTER, games.len(), body(12.5), muted());
        if !matches!(more, More::No) {
            let l = Rect::from_min_max(pos2(h.right() - 90.0, h.top()), pos2(h.right() - pad, h.top() + 26.0));
            let mut c = ui.new_child(UiBuilder::new().max_rect(l).id_salt(("more", name)).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if link(&mut c, "Ver tudo", soft()) {
                match more {
                    More::To(p) => self.open(p, None, false),
                    More::Platform(p) => self.open(Page::Library, Some(p), false),
                    _ => self.open(Page::Library, None, true),
                }
            }
        }
        let gap = 14.0;
        let (r, res) = ui.allocate_exact_size(vec2(w, ch + 34.0), Sense::hover());
        let max = (games.len() as f32 * (cw + gap) - gap + pad * 2.0 - w).max(0.0);
        let id = Id::unique(("rowx", name));
        let mut to = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        let over = res.contains_pointer();
        if over {
            to -= ui.input(|i| i.smooth_scroll_delta().x);
        }
        to = to.clamp(0.0, max);
        let x = ease(ui.ctx(), ("rowx", name), to, 11.0);
        let mut c = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("row", name)));
        c.set_clip_rect(Rect::from_min_max(pos2(r.left(), r.top() - 8.0), r.max).intersect(ui.clip_rect()));
        for (i, g) in games.iter().enumerate() {
            let k = Rect::from_min_size(pos2(r.left() + pad - x + (cw + gap) * i as f32, r.top() + 8.0), vec2(cw, ch));
            self.card(&mut c, k, g, name, banner);
        }
        for (side, show) in [(0, to > 2.0), (1, to < max - 2.0)] {
            let s = ease(ui.ctx(), ("arrow", name, side), (over && show) as u8 as f32, 14.0);
            if s < 0.02 {
                continue;
            }
            let left = if side == 0 { r.left() } else { r.right() - 44.0 };
            let a = Rect::from_min_size(pos2(left, r.top() + 8.0), vec2(44.0, ch));
            let hit = c.interact(a, id.with(side), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if side == 0 { "Anteriores" } else { "Próximos" }));
            c.painter().rect_filled(a, 12.0, pop().gamma_multiply((0.72 + 0.2 * hover(&hit)) * s));
            icon(c.painter(), a.center(), if side == 0 { Icon::ChevronLeft } else { Icon::ChevronRight }, 22.0, TEXT.gamma_multiply(s));
            if hit.clicked() {
                to = (to + if side == 0 { -w } else { w } * 0.85).clamp(0.0, max);
            }
        }
        ui.data_mut(|d| d.insert_temp(id, to));
    }

    // ---------------- Página do jogo ----------------

    pub(super) fn old_game(&mut self, ui: &mut Ui, g: &Game) {
        let id = g.id;
        let tall = ui.ctx().content_rect().height();
        ScrollArea::vertical().auto_shrink(false).id_salt(("oldgame", id, self.page_at.to_bits())).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - GUTTER);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), (tall * 0.6).clamp(400.0, 620.0)), Sense::hover());
            let pad = if classic() { 36.0 } else { home::PAD };
            if classic() {
                ui.painter().rect_filled(r, 16.0, Color32::from_rgb(20, 20, 23));
                self.boxed_art(ui, r, g, 1.0);
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                art::textured(ui.painter(), r, 16, &self.art.scrim_game, whole, Color32::from_rgb(8, 8, 10));
            } else {
                self.open_art(ui, r, g, 1.0);
            }
            let bottom = r.bottom() - if classic() { 32.0 } else { 12.0 };
            let mut left = r.left() + pad;
            if let Some(src) = g.images.get("cover") {
                let c = Rect::from_min_size(pos2(left, bottom - 264.0), vec2(176.0, 264.0));
                shadow(ui.painter(), c, 12.0, black(0.55));
                ui.painter().rect_filled(c, 12.0, Color32::from_rgb(20, 20, 22));
                if let Some(pic) = self.art.image(src, 176.0, ui.ctx()) {
                    art::cover(ui.painter(), c, 12, &pic, 1.0);
                }
                ui.painter().rect_stroke(c, 12.0, Stroke::new(1.0, white(0.12)), egui::StrokeKind::Inside);
                left = c.right() + 28.0;
            }
            let right = r.right() - pad;
            let b = Rect::from_min_max(pos2(left, bottom - 46.0), pos2(right, bottom));
            let mut row = ui.new_child(UiBuilder::new().max_rect(b).id_salt("gameacts").layout(egui::Layout::left_to_right(egui::Align::Center)));
            row.spacing_mut().item_spacing.x = 8.0;
            self.main_action(&mut row, g);
            if self.running.contains(&id) && button_h(&mut row, Some(Icon::X), "Encerrar", Kind::Danger, 46.0).clicked() {
                self.bg(move || launcher::stop(id), |_, _| {});
            }
            let star = if g.favorite { Color32::from_rgb(251, 191, 36) } else { TEXT };
            if icon_button(&mut row, Icon::Star, if g.favorite { "Tirar dos favoritos" } else { "Favoritar" }, 46.0, star).clicked() {
                self.patch(id, json!({ "favorite": !g.favorite }));
            }
            if g.install_dir.is_some() && icon_button(&mut row, Icon::FolderOpen, "Abrir pasta", 46.0, TEXT).clicked() {
                self.open_dir(g);
            }
            if icon_button(&mut row, Icon::Image, "Trocar imagens", 46.0, TEXT).clicked() {
                self.open_artwork(id, "cover");
            }
            if icon_button(&mut row, Icon::Tag, "Categorias", 46.0, TEXT).clicked() {
                self.modal = Some(Modal::Categories { game: id, name: g.name.clone(), picked: g.category_ids.clone(), new: String::new() });
            }
            let more = icon_button(&mut row, Icon::Ellipsis, "Mais opções", 46.0, TEXT);
            Popup::menu(&more).gap(6.0).show(|ui| self.game_menu(ui, g));
            let mut y = b.top() - 18.0 - 25.0;
            self.meta_line(ui, g, pos2(left, y), right, false);
            if g.images.contains_key("logo") {
                y -= 32.0;
                let t = elide(ui.painter(), &g.name, strong(15.0), soft(), right - left);
                ui.painter().galley(pos2(left, y), t, TEXT);
            }
            self.game_title(ui, g, left, y - 14.0, right - left);

            ui.add_space(16.0);
            let d = self.game.details.clone().filter(|(i, _)| *i == id).map(|(_, d)| d);
            let d = d.as_deref();
            let side = if classic() { 0.0 } else { home::PAD };
            egui::Frame::new().inner_margin(egui::Margin { left: side as i8, right: side as i8, bottom: 40, top: 0 }).show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                self.stats(ui, g, d);
                ui.add_space(6.0);
                self.old_tabs(ui, g, d);
                ui.add_space(8.0);
                match self.game.tab {
                    Tab::About => self.old_about(ui, g, d),
                    Tab::Dlc => dlc_list(ui, g, d),
                    Tab::Activity => self.sessions(ui, d),
                    Tab::Mods => mod_list(ui, d),
                    Tab::Settings => self.game_settings(ui, g, d),
                }
            });
        });
    }

    fn stats(&self, ui: &mut Ui, g: &Game, d: Option<&Details>) {
        let mut v = vec![
            (Icon::Clock, "Tempo jogado", playtime(g.playtime_sec), TEXT),
            (Icon::CalendarClock, "Última vez", g.last_played.map_or("Nunca".into(), ago), TEXT),
            (Icon::History, "Sessões", d.map_or("—".into(), |d| d.sessions.len().to_string()), TEXT),
        ];
        if let Some(n) = g.meta.as_ref().and_then(|m| m["metacritic"]["score"].as_i64()) {
            v.push((Icon::Gamepad2, "Metacritic", n.to_string(), mix(self.accent, Color32::WHITE, 0.25)));
        }
        if let Some(s) = g.size_bytes.filter(|s| *s > 0 && g.installed) {
            v.push((Icon::HardDrive, "Em disco", bytes(s as f64), TEXT));
        }
        let w = ui.available_width();
        let cw = ((w - 10.0 * (v.len() as f32 - 1.0)) / v.len() as f32).min(170.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 64.0), Sense::hover());
        for (i, (ic, l, t, c)) in v.into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(r.left() + (cw + 10.0) * i as f32, r.top()), vec2(cw, 64.0));
            let p = ui.painter();
            glass(p, b, 12.0);
            icon(p, pos2(b.left() + 26.0, b.center().y), ic, 16.0, soft());
            p.text(pos2(b.left() + 47.0, b.top() + 22.0), Align2::LEFT_CENTER, l, body(12.0), soft());
            let t = elide(p, &t, strong(15.0), c, cw - 56.0);
            p.galley(pos2(b.left() + 47.0, b.top() + 41.0 - t.size().y / 2.0), t, c);
        }
    }

    fn old_tabs(&mut self, ui: &mut Ui, g: &Game, d: Option<&Details>) {
        let known = g.meta.as_ref().and_then(|m| m["dlcs"].as_array()).map_or(0, Vec::len);
        let dlcs = known.max(d.map_or(0, |d| d.dlcs.len()));
        let tabs = [(Tab::About, "Visão geral", 0), (Tab::Dlc, "DLCs", dlcs), (Tab::Mods, "Mods", d.map_or(0, |d| d.mods.len())), (Tab::Activity, "Estatísticas", 0), (Tab::Settings, "Configurações", 0)];
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, white(0.1)));
        let mut x = r.left() + 4.0;
        for (t, name, n) in tabs {
            let on = self.game.tab == t;
            let g = ui.painter().layout_no_wrap(name.into(), strong(14.5), Color32::PLACEHOLDER);
            let num = (n > 0).then(|| ui.painter().layout_no_wrap(n.to_string(), strong(11.5), Color32::PLACEHOLDER));
            let extra = num.as_ref().map_or(0.0, |n| n.size().x + 19.0);
            let b = Rect::from_min_size(pos2(x, r.top()), vec2(g.size().x + extra + 28.0, 42.0));
            x = b.right() + 4.0;
            let res = ui.interact(b, Id::unique(("oldtab", name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
            let s = ease(ui.ctx(), ("oldtab", name), on as u8 as f32, 16.0);
            let c = mix(soft(), TEXT, s.max(hover(&res)));
            let at = pos2(b.left() + 14.0, b.center().y - g.size().y / 2.0);
            let w = g.size().x;
            ui.painter().galley(at, g, c);
            if let Some(n) = num {
                let k = Rect::from_min_size(pos2(at.x + w + 7.0, b.center().y - 9.0), vec2(n.size().x + 12.0, 18.0));
                ui.painter().rect_filled(k, 6.0, white(0.14));
                ui.painter().galley(k.center() - n.size() / 2.0, n, c);
            }
            let u = Rect::from_center_size(pos2(b.center().x, b.bottom()), vec2((b.width() - 20.0) * s, 2.0));
            ui.painter().rect_filled(u, 1.0, self.accent);
            if res.clicked() {
                self.game.tab = t;
            }
        }
    }

    fn old_about(&mut self, ui: &mut Ui, g: &Game, d: Option<&Details>) {
        let none = Value::Null;
        let m = g.meta.as_ref().unwrap_or(&none);
        let lead = m["description"].as_str().unwrap_or("");
        let about = m["about"].as_str().unwrap_or("");
        let shots = strings(&m["screenshots"]);
        let w = ui.available_width();
        let side = if w < 960.0 { 290.0 } else { 340.0 };
        let accent = self.accent;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.allocate_ui(vec2(w - side - 18.0, 0.0), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 16.0;
                    if lead.is_empty() && about.is_empty() && shots.is_empty() {
                        panel(ui, |ui| {
                            label(ui, "Sem descrição para este jogo", title(18.0), TEXT);
                            label(ui, "Se ele existe na Steam, informe o Steam AppID em Configurações e o Vortex busca descrição e imagens.", body(14.0), soft());
                        });
                    }
                    if !lead.is_empty() {
                        label(ui, lead, body(16.0), white(0.9));
                    }
                    if !about.is_empty() {
                        panel(ui, |ui| {
                            label(ui, "Sobre o jogo", title(16.5), TEXT);
                            let text = about.split('\n').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n");
                            let long = text.chars().count() > 900;
                            let rows = if long && !self.game.open { 11 } else { 4000 };
                            let t = lines(ui.painter(), &text, body(14.5), white(0.82), ui.available_width(), rows);
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), t.size().y), Sense::hover());
                            ui.painter().galley(r.min, t, TEXT);
                            if long && link(ui, if self.game.open { "Mostrar menos" } else { "Ler mais" }, accent) {
                                self.game.open = !self.game.open;
                            }
                        });
                    }
                    if !shots.is_empty() {
                        let w = ui.available_width();
                        let n = 2;
                        let cw = (w - 10.0) / n as f32;
                        let ch = cw * 0.5625;
                        let list = &shots[..shots.len().min(8)];
                        let rows = list.len().div_ceil(n) as f32;
                        let (r, _) = ui.allocate_exact_size(vec2(w, rows * (ch + 10.0) - 10.0), Sense::hover());
                        for (i, s) in list.iter().enumerate() {
                            let c = Rect::from_min_size(r.min + vec2((i % n) as f32 * (cw + 10.0), (i / n) as f32 * (ch + 10.0)), vec2(cw, ch));
                            if !ui.is_rect_visible(c.expand(200.0)) {
                                continue;
                            }
                            let res = ui.interact(c, Id::unique(("oldshot", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Imagem {}", i + 1)));
                            ui.painter().rect_filled(c, 10.0, black(0.35));
                            if let Some(pic) = self.art.image(s, cw, ui.ctx()) {
                                art::cover(ui.painter(), c, 10, &pic, 0.9 + 0.1 * hover(&res));
                            }
                            if i + 1 == list.len() && shots.len() > list.len() {
                                ui.painter().rect_filled(c, 10.0, black(0.55));
                                ui.painter().text(c.center(), Align2::CENTER_CENTER, format!("mais {}", shots.len() - list.len()), title(18.0), TEXT);
                            }
                            if res.clicked() {
                                self.game.shot = Some(i);
                            }
                        }
                    }
                    let req = &m["requirements"];
                    let cols: Vec<(&str, &str)> = [("Mínimos", "minimum"), ("Recomendados", "recommended")].into_iter().filter_map(|(l, k)| Some((l, req[k].as_str().filter(|t| !t.is_empty())?))).collect();
                    if !cols.is_empty() {
                        panel(ui, |ui| {
                            label(ui, "Requisitos do sistema", title(16.5), TEXT);
                            let cw = (ui.available_width() - 16.0 * (cols.len() as f32 - 1.0)) / cols.len() as f32;
                            let ts: Vec<_> = cols.iter().map(|(l, t)| lines(ui.painter(), &if t.starts_with(l) { t.to_string() } else { format!("{l}:\n{t}") }, body(13.0), soft(), cw, 80)).collect();
                            let h = ts.iter().map(|t| t.size().y).fold(0.0, f32::max);
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                            for (i, t) in ts.into_iter().enumerate() {
                                ui.painter().galley(r.min + vec2((cw + 16.0) * i as f32, 0.0), t, TEXT);
                            }
                        });
                    }
                });
            });
            ui.allocate_ui(vec2(side, 0.0), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(side);
                    ui.spacing_mut().item_spacing.y = 16.0;
                    let mut v = vec![
                        ("Desenvolvedora", strings(&m["developers"]).join(", ")),
                        ("Publicadora", strings(&m["publishers"]).join(", ")),
                        ("Lançamento", m["releaseDate"].as_str().unwrap_or("").to_string()),
                        ("Gêneros", strings(&m["genres"]).join(", ")),
                        ("Metacritic", m["metacritic"]["score"].as_i64().map_or(String::new(), |n| format!("{n}/100"))),
                        ("Avaliações na Steam", m["recommendations"].as_i64().map_or(String::new(), thousands)),
                        ("Suas categorias", self.cats.iter().filter(|c| g.category_ids.contains(&c.id)).map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")),
                    ];
                    v.retain(|(_, t)| !t.is_empty());
                    if !v.is_empty() {
                        panel(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            label(ui, "Informações", title(16.5), TEXT);
                            ui.add_space(8.0);
                            let n = v.len();
                            for (i, (l, t)) in v.iter().enumerate() {
                                info(ui, l, t, i + 1 < n);
                            }
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if let Some(s) = m["source"].as_str() {
                                    label(ui, &format!("Fonte: {s}"), body(12.0), muted());
                                }
                                if link(ui, "Atualizar", accent) {
                                    self.toast("Buscando informações", false);
                                    let id = g.id;
                                    self.act(move || meta::fetch_meta(id, true));
                                }
                            });
                        });
                    }
                    let tech = d.map(|d| d.technical.as_slice()).unwrap_or_default();
                    if !tech.is_empty() {
                        panel(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            label(ui, "Informações técnicas", title(16.5), TEXT);
                            ui.add_space(8.0);
                            for (i, (l, t)) in tech.iter().enumerate() {
                                info(ui, l, t, i + 1 < tech.len());
                            }
                        });
                    }
                });
            });
        });
    }

    // ---------------- Biblioteca, conta e categorias ----------------

    pub(super) fn old_head_height(&self) -> f32 {
        if self.page == Page::Account { 206.0 } else { 98.0 }
    }

    /// Título e filtros, que rolam junto com a grade.
    pub(super) fn old_head(&mut self, ui: &mut Ui, r: Rect, name: &str, cat: bool) {
        let n = self.lib.list.len();
        let count = if n == 1 { "1 jogo".to_string() } else { format!("{n} jogos") };
        let name = match (&self.lib.platform, self.lib.favorites) {
            _ if self.page != Page::Library => name.to_string(),
            (Some(p), _) => platform_label(p).into(),
            (_, true) => "Favoritos".into(),
            _ if !self.lib.query.is_empty() => "Resultados da pesquisa".into(),
            _ => name.to_string(),
        };
        if self.page != Page::Account {
            let t = elide(ui.painter(), &name, cond(42.0), TEXT, r.width() * 0.5);
            ui.painter().galley(pos2(r.left(), r.top() + 34.0 - t.size().y / 2.0), t, TEXT);
            ui.painter().text(pos2(r.left(), r.top() + 70.0), Align2::LEFT_CENTER, count, body(14.0), soft());
            let b = Rect::from_min_size(pos2(r.left(), r.top() + 32.0), vec2(r.width(), 44.0));
            let mut c = ui.new_child(UiBuilder::new().max_rect(b).id_salt("oldtools").layout(egui::Layout::right_to_left(egui::Align::Center)));
            return self.lib_tools(&mut c, cat);
        }
        let t = elide(ui.painter(), &name, cond(54.0), TEXT, r.width());
        ui.painter().galley(pos2(r.left(), r.top() + 42.0 - t.size().y / 2.0), t, TEXT);
        let t = lines(ui.painter(), "Jogos que você tem na Steam e na Epic, mas que não estão neste PC. Instalar abre o launcher da plataforma, que cuida do download.", body(14.5), soft(), r.width().min(470.0), 2);
        ui.painter().galley(pos2(r.left(), r.top() + 82.0), t, TEXT);
        let b = Rect::from_min_size(pos2(r.left(), r.top() + 144.0), vec2(r.width(), 40.0));
        let mut c = ui.new_child(UiBuilder::new().max_rect(b).id_salt("oldplat").layout(egui::Layout::left_to_right(egui::Align::Center)));
        let mut plats = vec![(None, "Todas")];
        let known = self.lib.platforms.clone();
        plats.extend(known.iter().map(|(p, _)| (Some(p.clone()), platform_label(p))));
        let mut p = self.lib.platform.clone();
        if plats.len() > 2 && segmented(&mut c, "accplat", &mut p, &plats, self.accent) {
            (self.lib.platform, self.lib.stale) = (p, true);
        }
        let mut c = ui.new_child(UiBuilder::new().max_rect(b).id_salt("oldsort").layout(egui::Layout::right_to_left(egui::Align::Center)));
        let mut s = self.lib.sort.unwrap_or(Sort::Played);
        if segmented(&mut c, "accsort", &mut s, &[(Sort::Played, "Mais jogados"), (Sort::Name, "Nome")], self.accent) {
            (self.lib.sort, self.lib.stale) = (Some(s), true);
        }
        label(&mut c, &count, body(13.0), soft());
    }

    pub(super) fn categories(&mut self, ui: &mut Ui) {
        let cats = self.cats.clone();
        let games = self.games.clone();
        ScrollArea::vertical().auto_shrink(false).id_salt("cats").show(ui, |ui| {
            let w = ui.available_width() - GUTTER;
            let (h, _) = ui.allocate_exact_size(vec2(w, 108.0), Sense::hover());
            let h = h.shrink2(vec2(home::PAD, 0.0));
            ui.painter().text(pos2(h.left(), h.top() + 36.0), Align2::LEFT_CENTER, "Categorias", cond(42.0), TEXT);
            let t = elide(ui.painter(), "Organize sua biblioteca em coleções próprias. Elas viram fileiras no início.", body(14.0), soft(), h.width() - 180.0);
            ui.painter().galley(pos2(h.left(), h.top() + 64.0), t, TEXT);
            let mut c = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(h.left(), h.top() + 30.0), vec2(h.width(), 44.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if button(&mut c, Some(Icon::Plus), "Nova categoria", Kind::Primary(self.accent)).clicked() {
                self.modal = Some(Modal::Category { id: None, name: String::new() });
            }
            if cats.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(w, 200.0), Sense::hover());
                icon(ui.painter(), r.center() - vec2(0.0, 20.0), Icon::FolderKanban, 30.0, soft());
                ui.painter().text(r.center() + vec2(0.0, 22.0), Align2::CENTER_CENTER, "Nenhuma categoria ainda", body(15.0), soft());
                return;
            }
            let gap = 14.0;
            let cols = (((h.width() + gap) / (260.0 + gap)) as usize).max(1);
            let cw = (h.width() - gap * (cols as f32 - 1.0)) / cols as f32;
            let ids: Vec<i64> = cats.iter().map(|c| c.id).collect();
            let rows = cats.len().div_ceil(cols) as f32;
            let (area, _) = ui.allocate_exact_size(vec2(w, rows * (224.0 + gap) + 30.0), Sense::hover());
            for (i, cat) in cats.iter().enumerate() {
                let r = Rect::from_min_size(pos2(h.left() + (cw + gap) * (i % cols) as f32, area.top() + (224.0 + gap) * (i / cols) as f32), vec2(cw, 224.0));
                let res = ui.interact(r, Id::unique(("cat", cat.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &cat.name));
                let r = r.translate(vec2(0.0, -3.0 * hover(&res)));
                glass(ui.painter(), r, 16.0);
                let top = Rect::from_min_size(r.min, vec2(cw, 130.0));
                ui.painter().rect_filled(top, CornerRadius { nw: 16, ne: 16, ..Default::default() }, black(0.3));
                let covers: Vec<&String> = cat.games.iter().filter_map(|id| games.iter().find(|g| g.id == *id)?.images.get("cover")).take(4).collect();
                if covers.is_empty() {
                    icon(ui.painter(), top.center(), Icon::FolderKanban, 28.0, muted());
                }
                let k = cw / covers.len().max(1) as f32;
                for (j, s) in covers.iter().enumerate() {
                    let b = Rect::from_min_size(pos2(r.left() + k * j as f32, r.top()), vec2(k, 130.0));
                    let rad = CornerRadius { nw: if j == 0 { 16 } else { 0 }, ne: if j + 1 == covers.len() { 16 } else { 0 }, ..Default::default() };
                    if let Some(pic) = self.art.image(s, k.max(90.0), ui.ctx()) {
                        art::cover(ui.painter(), b, rad, &pic, 1.0);
                    }
                }
                let t = elide(ui.painter(), &cat.name, strong(15.0), TEXT, cw - 28.0);
                ui.painter().galley(pos2(r.left() + 14.0, r.top() + 142.0), t, TEXT);
                let n = cat.games.len();
                ui.painter().text(pos2(r.left() + 14.0, r.top() + 172.0), Align2::LEFT_CENTER, if n == 1 { "1 jogo".into() } else { format!("{n} jogos") }, body(13.0), muted());
                let tools = Rect::from_min_max(pos2(r.left(), r.bottom() - 42.0), pos2(r.right() - 10.0, r.bottom() - 8.0));
                let mut c = ui.new_child(UiBuilder::new().max_rect(tools).id_salt(("cattools", cat.id)).layout(egui::Layout::right_to_left(egui::Align::Center)));
                c.spacing_mut().item_spacing.x = 4.0;
                if icon_button(&mut c, Icon::Trash2, "Excluir", 32.0, soft()).clicked() {
                    self.modal = Some(Modal::DeleteCategory(cat.id, cat.name.clone()));
                }
                if icon_button(&mut c, Icon::Pencil, "Renomear", 32.0, soft()).clicked() {
                    self.modal = Some(Modal::Category { id: Some(cat.id), name: cat.name.clone() });
                }
                for (ic, tip, to) in [(Icon::ArrowDown, "Mover para baixo", i + 1), (Icon::ArrowUp, "Mover para cima", i.wrapping_sub(1))] {
                    if to < ids.len() && icon_button(&mut c, ic, tip, 32.0, soft()).clicked() {
                        let mut v = ids.clone();
                        v.swap(i, to);
                        self.act(move || lib::reorder_categories(&v));
                    }
                }
                if res.clicked() {
                    self.go(Page::Category(cat.id));
                }
            }
        });
    }

    /// Miniatura de um visual, com a arte do jogo em foco, para o seletor das configurações.
    pub(super) fn mini(&mut self, ui: &Ui, r: Rect, l: Look) {
        let p = ui.painter().clone();
        let a = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(r.lerp_inside(vec2(x0, y0)), r.lerp_inside(vec2(x1, y1)));
        let src = self.focus.and_then(|id| self.find(id)).and_then(|g| g.images.get("hero").cloned());
        let pic = src.and_then(|s| self.art.image(&s, r.width(), ui.ctx()));
        let bg = [Color32::from_rgb(16, 17, 30), Color32::from_rgb(118, 118, 122), Color32::from_rgb(26, 26, 30)][l as usize];
        p.rect_filled(r, 0.0, bg);
        let bars = |r: Rect| {
            for i in 0..4 {
                let b = Rect::from_min_size(r.min + vec2(r.width() * 0.16, 9.0 + 9.0 * i as f32), vec2(r.width() * if i == 0 { 0.66 } else { 0.5 }, 3.0));
                p.rect_filled(b, 1.5, white(if i == 0 { 0.8 } else { 0.3 }));
            }
        };
        let cards = |x: f32, y: f32, n: usize, w: f32, h: f32, rad: f32| {
            for i in 0..n {
                let x = x + (w + 0.02) * i as f32;
                p.rect_filled(a(x, y, x + w, y + h), rad, white(0.22));
            }
        };
        match l {
            Look::New => {
                if let Some(pic) = &pic {
                    art::dissolve(&p, a(0.19, 0.0, 1.0, 0.72), pic, 1.0);
                }
                p.rect_filled(a(0.0, 0.0, 0.19, 1.0), 0.0, black(0.35));
                bars(a(0.0, 0.0, 0.19, 1.0));
                p.rect_filled(a(0.24, 0.48, 0.38, 0.57), 2.0, self.accent);
                cards(0.24, 0.66, 4, 0.16, 0.13, 2.0);
                p.rect_filled(a(0.24, 0.84, 0.95, 1.0), 2.0, black(0.35));
            }
            Look::Classic => {
                let side = a(0.02, 0.1, 0.2, 0.97);
                p.rect_filled(side, 4.0, black(0.5));
                bars(side);
                let hero = a(0.22, 0.1, 0.98, 0.64);
                if let Some(pic) = &pic {
                    art::cover(&p, hero, 5, pic, 1.0);
                }
                p.rect_filled(hero, 5.0, black(0.2));
                p.rect_filled(a(0.26, 0.49, 0.39, 0.57), 3.0, TEXT);
                cards(0.22, 0.73, 3, 0.24, 0.27, 4.0);
            }
            Look::Mixed => {
                if let Some(pic) = &pic {
                    art::dissolve(&p, a(0.0, 0.0, 1.0, 0.74), pic, 1.0);
                }
                let side = a(0.02, 0.1, 0.2, 0.97);
                p.rect_filled(side, 4.0, black(0.5));
                bars(side);
                p.rect_filled(a(0.25, 0.48, 0.38, 0.57), 3.0, self.accent);
                cards(0.25, 0.65, 4, 0.16, 0.12, 4.0);
                p.rect_filled(a(0.25, 0.83, 0.97, 1.0), 4.0, black(0.4));
            }
        }
    }
}

/// Linha "nome ........ valor", com o valor inteiro ao passar o ponteiro.
fn info(ui: &mut Ui, name: &str, value: &str, rule: bool) {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let p = ui.painter();
    let l = p.layout_no_wrap(name.into(), body(13.5), soft());
    let left = l.size().x + 16.0;
    p.galley(pos2(r.left(), r.center().y - l.size().y / 2.0), l, TEXT);
    let v = elide(p, value, strong(13.5), TEXT, r.width() - left);
    let cut = v.elided;
    p.galley(pos2(r.right() - v.size().x, r.center().y - v.size().y / 2.0), v, TEXT);
    if rule {
        p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, white(0.08)));
    }
    if cut {
        res.on_hover_text(value);
    }
}

fn dlc_list(ui: &mut Ui, g: &Game, d: Option<&Details>) {
    let mut v: Vec<(String, bool)> = g.meta.as_ref().and_then(|m| m["dlcs"].as_array()).into_iter().flatten().filter_map(|x| Some((x["name"].as_str()?.to_string(), x["installed"].as_bool().unwrap_or(false)))).collect();
    for x in d.map(|d| d.dlcs.as_slice()).unwrap_or_default() {
        match v.iter_mut().find(|(n, _)| n == x) {
            Some(k) => k.1 = true,
            None => v.push((x.clone(), true)),
        }
    }
    panel(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if v.is_empty() {
            label(ui, "Nenhuma DLC conhecida para este jogo", body(14.0), soft());
        }
        for (i, (n, on)) in v.iter().enumerate() {
            info(ui, n, if *on { "Instalada" } else { "Não instalada" }, i + 1 < v.len());
        }
    });
}
