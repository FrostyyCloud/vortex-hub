//! Biblioteca, jogos da conta e categorias: a mesma grade, com filtros.
use super::home::PAD;
use super::kit::*;
use super::{App, Page, art};
use crate::core::library as lib;
use crate::core::types::{Game, platform_label};
use crate::scanners::folders;
use egui::{Align2, Color32, CursorIcon, Popup, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use lucide_icons::Icon;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Sort {
    #[default]
    Name,
    Recent,
    Played,
    Added,
    Size,
}

const SORTS: [(Sort, &str); 5] = [(Sort::Name, "Nome"), (Sort::Recent, "Jogados por último"), (Sort::Played, "Mais jogados"), (Sort::Added, "Adicionados por último"), (Sort::Size, "Maiores no disco")];

#[derive(Default)]
pub struct State {
    pub query: String,
    pub stale: bool,
    pub reset: bool,
    /// Vazio na categoria significa a ordem escolhida pelo usuário.
    pub sort: Option<Sort>,
    pub platform: Option<String>,
    pub favorites: bool,
    pub hidden: bool,
    pub list: Vec<usize>,
    pub platforms: Vec<(String, usize)>,
}

/// Compara sem acentos, símbolos ou maiúsculas.
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'á' | 'à' | 'ã' | 'â' | 'ä' => Some('a'),
            'é' | 'ê' | 'è' | 'ë' => Some('e'),
            'í' | 'ì' | 'î' | 'ï' => Some('i'),
            'ó' | 'õ' | 'ô' | 'ò' | 'ö' => Some('o'),
            'ú' | 'ù' | 'û' | 'ü' => Some('u'),
            'ç' => Some('c'),
            c if c.is_alphanumeric() => Some(c),
            c if c.is_whitespace() || c == '-' || c == ':' => Some(' '),
            _ => None,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl App {
    fn refilter(&mut self) {
        let q = fold(&self.lib.query);
        let cat = match self.page {
            Page::Category(id) => Some(self.cats.iter().find(|c| c.id == id).map(|c| c.games.clone()).unwrap_or_default()),
            _ => None,
        };
        let account = self.page == Page::Account;
        let l = &self.lib;
        let base: Vec<usize> = (0..self.games.len())
            .filter(|i| {
                let g = &self.games[*i];
                let here = match &cat {
                    Some(ids) => ids.contains(&g.id),
                    None if account => !g.installed && g.owned,
                    None => g.installed,
                };
                here && g.hidden == l.hidden
            })
            .collect();
        let mut count = BTreeMap::<String, usize>::new();
        for i in &base {
            *count.entry(self.games[*i].platform.clone()).or_default() += 1;
        }
        let mut list: Vec<usize> = base
            .into_iter()
            .filter(|i| {
                let g = &self.games[*i];
                (q.is_empty() || fold(&g.name).contains(&q)) && (!l.favorites || g.favorite) && l.platform.as_ref().is_none_or(|p| *p == g.platform)
            })
            .collect();
        let g = |i: &usize| &self.games[*i];
        use std::cmp::Reverse;
        match (l.sort, &cat) {
            (None, Some(ids)) => list.sort_by_key(|i| ids.iter().position(|x| *x == g(i).id)),
            (s, _) => {
                // A conta do visual antigo começa pelos mais jogados.
                let s = s.or((account && floating()).then_some(Sort::Played));
                list.sort_by_cached_key(|i| fold(g(i).settings.sort_name.as_deref().unwrap_or(&g(i).name)));
                match s.unwrap_or_default() {
                    Sort::Name => {}
                    Sort::Recent => list.sort_by_key(|i| Reverse(g(i).last_played)),
                    Sort::Played => list.sort_by_key(|i| Reverse(g(i).playtime_sec)),
                    Sort::Added => list.sort_by_key(|i| Reverse(g(i).added_at)),
                    Sort::Size => list.sort_by_key(|i| Reverse(g(i).size_bytes)),
                }
            }
        }
        self.lib.list = list;
        self.lib.platforms = count.into_iter().collect();
        self.lib.stale = false;
    }

    pub(super) fn library(&mut self, ui: &mut Ui) {
        if self.lib.stale {
            self.refilter();
        }
        let view = ui.max_rect();
        let (name, cat) = match self.page {
            Page::Account => ("Da sua conta".to_string(), false),
            Page::Category(id) => (self.cats.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default(), true),
            _ => ("Biblioteca".into(), false),
        };
        if floating() {
            return self.old_library(ui, &name, cat);
        }
        let head = Rect::from_min_size(view.min + vec2(PAD, 10.0), vec2(view.width() - PAD * 2.0, 50.0));
        let n = self.lib.list.len();
        let t = elide(ui.painter(), &name, headline(32.0), TEXT, head.width() * 0.4);
        let tw = t.size().x;
        ui.painter().galley(pos2(head.left(), head.center().y - t.size().y / 2.0), t, TEXT);
        ui.painter().text(pos2(head.left() + tw + 14.0, head.center().y + 5.0), Align2::LEFT_CENTER, if n == 1 { "1 jogo".into() } else { format!("{n} jogos") }, body(14.0), muted());

        let mut bar = ui.new_child(UiBuilder::new().max_rect(head).layout(egui::Layout::right_to_left(egui::Align::Center)));
        self.lib_tools(&mut bar, cat);

        let body_r = Rect::from_min_max(pos2(view.left(), head.bottom() + 12.0), view.max);
        if n == 0 {
            return self.empty_library(ui, body_r);
        }
        self.grid(ui, body_r, None);
    }

    fn grid(&mut self, ui: &mut Ui, body_r: Rect, head: Option<(&str, bool)>) {
        let n = self.lib.list.len();
        let hh = if head.is_some() { self.old_head_height() } else { 0.0 };
        let mut c = ui.new_child(UiBuilder::new().max_rect(body_r).id_salt("grid"));
        c.set_clip_rect(body_r);
        let mut area = ScrollArea::vertical().auto_shrink(false).id_salt(format!("{:?}", self.page));
        if std::mem::take(&mut self.lib.reset) {
            area = area.vertical_scroll_offset(0.0);
        }
        let banner = self.set.card_style == "banner";
        let want = self.set.card_size as f32 * if banner { 1.6 } else { 1.0 };
        let titles = if self.set.show_card_titles { 44.0 } else { 0.0 };
        area.show_viewport(&mut c, |ui, vp| {
            let w = body_r.width() - PAD * 2.0;
            let gap = 16.0;
            let cols = (((w + gap) / (want + gap)).floor() as usize).max(2);
            let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
            let ch = if banner { cw * by(0.47, 0.5625) } else { cw * 1.5 };
            let row = ch + gap + titles;
            let rows = n.div_ceil(cols);
            ui.set_height(hh + rows as f32 * row + 24.0);
            let o = ui.max_rect().min + vec2(PAD, 8.0 + hh);
            if let Some((name, cat)) = head {
                self.old_head(ui, Rect::from_min_size(o - vec2(0.0, 8.0 + hh), vec2(w, hh)), name, cat);
            }
            let first = ((vp.top() - hh) / row).floor().max(0.0) as usize;
            let last = (((vp.bottom() - hh).max(0.0) / row).ceil() as usize).min(rows);
            let games = self.games.clone();
            for i in first * cols..(last * cols).min(n) {
                let r = Rect::from_min_size(o + vec2((i % cols) as f32 * (cw + gap), (i / cols) as f32 * row), vec2(cw, ch));
                let Some(g) = self.lib.list.get(i).and_then(|i| games.get(*i)) else { continue };
                self.card(ui, r, g, "grid", banner);
                if titles > 0.0 {
                    let t = elide(ui.painter(), &g.name, strong(14.0), TEXT, cw);
                    ui.painter().galley(pos2(r.left(), r.bottom() + 8.0), t, TEXT);
                    ui.painter().text(pos2(r.left(), r.bottom() + 28.0), Align2::LEFT_TOP, playtime(g.playtime_sec), body(12.0), muted());
                }
            }
        });
    }

    /// Nos visuais com painéis soltos, o título rola junto com a grade.
    fn old_library(&mut self, ui: &mut Ui, name: &str, cat: bool) {
        let view = ui.max_rect();
        if self.lib.list.is_empty() {
            let hh = self.old_head_height();
            let r = Rect::from_min_size(view.min + vec2(PAD, 0.0), vec2(view.width() - PAD * 2.0, hh));
            self.old_head(ui, r, name, cat);
            return self.empty_library(ui, view.with_min_y(r.bottom()));
        }
        self.grid(ui, view, Some((name, cat)));
    }

    /// Adicionar, ordem e filtros, da direita para a esquerda.
    pub(super) fn lib_tools(&mut self, ui: &mut Ui, cat: bool) {
        if self.page == Page::Library && button(ui, Some(Icon::Plus), "Adicionar", Kind::Glass).clicked() {
            self.add_game();
        }
        let sort = self.lib.sort;
        let label = SORTS.iter().find(|s| Some(s.0) == sort.or((!cat).then_some(Sort::Name))).map_or("Sua ordem", |s| s.1);
        let b = button(ui, Some(Icon::ArrowDownUp), label, Kind::Glass);
        Popup::menu(&b).gap(6.0).show(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if cat && menu_item(ui, if sort.is_none() { Icon::Check } else { Icon::Tag }, "Sua ordem", TEXT) {
                (self.lib.sort, self.lib.stale) = (None, true);
            }
            for (s, l) in SORTS {
                if menu_item(ui, if sort.or((!cat).then_some(Sort::Name)) == Some(s) { Icon::Check } else { Icon::ArrowDownUp }, l, TEXT) {
                    (self.lib.sort, self.lib.stale) = (Some(s), true);
                }
            }
        });
        let active = self.lib.favorites || self.lib.hidden || self.lib.platform.is_some();
        let label = match (&self.lib.platform, self.lib.favorites, self.lib.hidden) {
            (Some(p), ..) => platform_label(p),
            (_, true, _) => "Favoritos",
            (_, _, true) => "Ocultos",
            _ => "Filtrar",
        };
        let b = button(ui, Some(Icon::ListFilter), label, if active { Kind::Primary(self.accent) } else { Kind::Glass });
        Popup::menu(&b).gap(6.0).show(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let check = |on: bool, i: Icon| if on { Icon::Check } else { i };
            if menu_item(ui, check(!active, Icon::LibraryBig), "Todos", TEXT) {
                (self.lib.platform, self.lib.favorites, self.lib.hidden, self.lib.stale) = (None, false, false, true);
            }
            if menu_item(ui, check(self.lib.favorites, Icon::Heart), "Favoritos", TEXT) {
                (self.lib.favorites, self.lib.stale) = (!self.lib.favorites, true);
            }
            if menu_item(ui, check(self.lib.hidden, Icon::EyeOff), "Ocultos", TEXT) {
                (self.lib.hidden, self.lib.stale) = (!self.lib.hidden, true);
            }
            for (p, n) in self.lib.platforms.clone() {
                let on = self.lib.platform.as_ref() == Some(&p);
                if menu_item(ui, check(on, Icon::Gamepad2), &format!("{} ({n})", platform_label(&p)), TEXT) {
                    self.lib.platform = (!on).then_some(p);
                    self.lib.stale = true;
                }
            }
        });
    }

    fn empty_library(&mut self, ui: &mut Ui, r: Rect) {
        let filtered = !self.lib.query.is_empty() || self.lib.favorites || self.lib.hidden || self.lib.platform.is_some();
        let (a, b) = match self.page {
            _ if filtered => ("Nada com esse filtro", "Limpe a busca e os filtros para ver todos os jogos."),
            Page::Category(_) => ("Categoria vazia", "Clique com o botão direito em um jogo e escolha Categorias."),
            Page::Account => ("Nenhum jogo da conta por aqui", "Abra a Steam ou a Epic neste PC e procure jogos de novo."),
            _ => ("Nenhum jogo por aqui ainda", "Procure nos launchers instalados ou adicione um jogo."),
        };
        ui.painter().text(r.center() - vec2(0.0, 46.0), Align2::CENTER_CENTER, a, title(24.0), TEXT);
        ui.painter().text(r.center() - vec2(0.0, 14.0), Align2::CENTER_CENTER, b, body(15.0), soft());
        if filtered {
            let mut c = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(r.center() + vec2(0.0, 28.0), vec2(126.0, 36.0))));
            if button(&mut c, None, "Limpar filtros", Kind::Glass).clicked() {
                self.lib = State { sort: self.lib.sort, stale: true, ..Default::default() };
            }
        }
    }

    pub(super) fn add_game(&mut self) {
        self.bg(
            || -> anyhow::Result<Option<i64>> {
                let Some(f) = rfd::FileDialog::new().set_title("Escolha o executável do jogo").add_filter("Programas", &["exe"]).pick_file() else { return Ok(None) };
                let exe = crate::core::win::s(&f);
                Ok(Some(lib::insert_manual(&folders::from_exe(&exe, None))?))
            },
            |a, r| match r {
                Ok(Some(id)) => {
                    a.reload();
                    a.go(Page::Game(id));
                    a.toast("Jogo adicionado", false);
                }
                Ok(None) => {}
                Err(e) => a.toast(e.to_string(), true),
            },
        );
    }

    /// Capa de um jogo. `salt` diferencia o mesmo jogo em prateleiras distintas.
    pub(super) fn card(&mut self, ui: &mut Ui, r: Rect, g: &Game, salt: &str, banner: bool) {
        if !ui.is_rect_visible(r.expand(30.0)) {
            return;
        }
        let id = ui.scope_id().with((salt, g.id));
        let res = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &g.name));
        let act = Rect::from_min_size(r.right_bottom() - vec2(50.0, 50.0), Vec2::splat(40.0));
        let quick = ui.interact(act, id.with("play"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&res));
        let h = ease(ui.ctx(), ("card", id), (res.hovered() || quick.hovered() || res.has_focus() || open) as u8 as f32, 14.0);
        let fx = self.set.effects as f32 / 100.0;
        let kit_rad = rad();
        let rad = self.set.card_radius.clamp(0, 28) as u8;
        let r = r.translate(vec2(0.0, -5.0 * h * fx));
        let tone = g.color.as_deref().and_then(hex).unwrap_or(self.accent);
        let p = ui.painter().clone();
        if floating() {
            shadow(&p, r.shrink(2.0), rad as f32, black(0.22 + 0.25 * h));
        }
        if h > 0.01 && !classic() {
            shadow(&p, r, rad as f32, tone.gamma_multiply(0.42 * h * fx));
        }
        p.rect_filled(r, rad, mix(Color32::from_rgb(22, 23, 40), tone, 0.16));
        let keys: &[&str] = if banner { &["hero", "background", "cover"] } else { &["cover", "hero"] };
        let src = keys.iter().find_map(|k| g.images.get(*k));
        let pic = src.and_then(|s| self.art.image(s, r.width(), ui.ctx()));
        let dim = if g.installed || self.page == Page::Account { 1.0 } else { 0.5 };
        if let Some(pic) = &pic {
            // Jogo da conta fica em preto e branco; o ponteiro devolve a cor e o download a preenche de baixo para cima.
            let away = floating() && !g.installed && g.owned;
            let load = self.installs.get(&g.id).and_then(|i| i.progress);
            let gray = src.filter(|_| away && (h < 0.99 || load.is_some())).and_then(|s| self.art.gray(s, r.width(), ui.ctx()));
            if let Some(gray) = &gray {
                art::cover(&p, r, rad, gray, 0.8);
                if load.is_none() && h > 0.01 {
                    art::cover(&p, r, rad, pic, h);
                }
                if let Some(t) = load {
                    let up = r.with_min_y(r.bottom() - r.height() * ease(ui.ctx(), ("fill", g.id), t as f32, 4.0));
                    art::cover(&p.with_clip_rect(up.intersect(p.clip_rect())), r, rad, pic, 1.0);
                }
            } else {
                art::cover(&p, r, rad, pic, dim);
            }
            if floating() && banner && !pic.flat
                && let Some(l) = g.images.get("logo").and_then(|l| self.art.image(l, r.width() * 0.55, ui.ctx())) {
                    let b = Rect::from_min_max(pos2(r.left() + 14.0, r.bottom() - 14.0 - r.height() * 0.42), pos2(r.left() + 14.0 + r.width() * 0.55, r.bottom() - 14.0));
                    art::contain(&p, b, &l, 1.0 - h);
                }
            if pic.flat {
                let area = r.shrink(r.width() * 0.12);
                match g.images.get("logo").and_then(|l| self.art.image(l, r.width(), ui.ctx())) {
                    Some(l) => art::center(&p, area, &l, dim),
                    None => {
                        let c = if pic.luma > 0.45 { black(0.85) } else { TEXT };
                        let t = lines(&p, &g.name, title(21.0), c, area.width(), 4);
                        p.galley(area.center() - t.size() / 2.0, t, c);
                    }
                }
            }
        } else if src.is_none() {
            let t = lines(&p, &g.name, title(19.0), TEXT, r.width() - 28.0, 4);
            let at = if floating() { r.center() - t.size() / 2.0 } else { r.min + vec2(14.0, 16.0) };
            p.galley(at, t, TEXT);
        }
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if h > 0.01 {
            let f = Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * if banner { 0.9 } else { 0.5 }), r.max);
            art::textured(&p, f, egui::CornerRadius { sw: rad, se: rad, ..Default::default() }, &self.art.fade, whole, black(0.92 * h));
            let w = r.width() - 70.0;
            let t = lines(&p, &g.name, strong(14.0), TEXT, w, 2);
            let y = r.bottom() - 32.0 - t.size().y;
            p.galley_with_override_text_color(pos2(r.left() + 12.0, y), t, TEXT.gamma_multiply(h));
            let sub = if g.installed { playtime(g.playtime_sec) } else { platform_label(&g.platform).into() };
            let t = elide(&p, &sub, body(12.5), soft(), w);
            p.galley_with_override_text_color(pos2(r.left() + 12.0, r.bottom() - 28.0), t, soft().gamma_multiply(h));
            if g.installed || g.owned {
                let a = act.translate(vec2(0.0, -5.0 * h * fx));
                let k = hover(&quick);
                if classic() {
                    p.circle_filled(a.center(), 19.0 + 2.0 * k, Color32::WHITE.gamma_multiply(h));
                } else {
                    p.rect_filled(a, kit_rad, mix(self.accent, Color32::WHITE, 0.2 * k).gamma_multiply(h));
                }
                icon(&p, a.center(), if g.installed { Icon::Play } else { Icon::Download }, if classic() { 16.0 } else { 18.0 }, if classic() { Color32::BLACK } else { ink(self.accent) }.gamma_multiply(h));
            }
        }
        p.rect_stroke(r, rad, Stroke::new(1.0, white(0.07 + 0.2 * h)), StrokeKind::Inside);
        let running = self.running.contains(&g.id);
        if floating() && !running && h > 0.01 {
            let b = Rect::from_min_size(r.min + vec2(8.0, 8.0), Vec2::splat(22.0));
            p.rect_filled(b, 6.0, black(0.5 * h));
            badge(&p, b.center(), 22.0, &g.platform, h);
        }
        if classic() && (running || g.favorite) {
            if running {
                let green = Color32::from_rgb(52, 211, 153);
                p.rect_stroke(r, rad, Stroke::new(2.0, green), StrokeKind::Outside);
                let t = p.layout_no_wrap("Em execução".into(), strong(11.5), Color32::from_rgb(2, 44, 34));
                let b = Rect::from_min_size(r.min + vec2(8.0, 8.0), t.size() + vec2(16.0, 7.0));
                p.rect_filled(b, 6.0, green);
                p.galley(b.min + vec2(8.0, 3.5), t, TEXT);
            }
            if g.favorite {
                let c = pos2(r.right() - 18.0, r.top() + 18.0);
                p.circle_filled(c, 13.0, black(0.55));
                icon(&p, c, Icon::Star, 14.0, Color32::from_rgb(251, 191, 36));
            }
        } else if running || g.favorite {
            let b = Rect::from_min_size(pos2(r.right() - 36.0, r.top() + 8.0), Vec2::splat(28.0));
            p.rect_filled(b, 6.0, if running { self.accent } else { black(0.62) });
            icon(&p, b.center(), if running { Icon::Gamepad2 } else { Icon::Heart }, 14.0, if running { ink(self.accent) } else { TEXT });
        }
        if let Some(i) = self.installs.get(&g.id) {
            let b = Rect::from_min_max(pos2(r.left() + 10.0, r.bottom() - 10.0), pos2(r.right() - 10.0, r.bottom() - 6.0));
            match i.progress {
                Some(t) => bar(&p, b, t as f32, self.accent),
                None => busy_bar(ui, b, self.accent),
            }
        }
        if quick.clicked() && (g.installed || g.owned) {
            if g.installed { self.play(g.id) } else { self.install(g.id) }
        } else if res.clicked() {
            self.go(Page::Game(g.id));
        }
        res.context_menu(|ui| self.game_menu(ui, g));
        quick.context_menu(|ui| self.game_menu(ui, g));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_ignores_accents_and_marks() {
        assert_eq!(super::fold("Pokémon™: São Paulo-Édition"), "pokemon sao paulo edition");
    }
}
