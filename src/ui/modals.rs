//! Janelas sobre a tela: categorias, confirmações, imagens e capturas.
use super::kit::*;
use super::{App, Page, art};
use crate::core::{images, library as lib, meta, sgdb};
use egui::{Align2, CursorIcon, Frame, Id, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use lucide_icons::Icon;

pub enum Modal {
    Category { id: Option<i64>, name: String },
    DeleteCategory(i64, String),
    Remove(i64, String),
    Reset,
    Categories { game: i64, name: String, picked: Vec<i64>, new: String },
    Artwork(Artwork),
}

pub struct Artwork {
    game: i64,
    kind: String,
    url: String,
    /// `None` enquanto busca.
    found: Option<Result<Vec<sgdb::Art>, String>>,
    saved: Vec<images::Saved>,
    busy: bool,
}

const KINDS: [(&str, &str); 4] = [("cover", "Capa"), ("hero", "Arte larga"), ("background", "Fundo"), ("logo", "Logo")];

enum Act {
    None,
    Close,
    Run(Box<dyn FnOnce(&mut App)>),
}

impl App {
    pub(super) fn open_artwork(&mut self, game: i64, kind: &str) {
        self.modal = Some(Modal::Artwork(Artwork { game, kind: kind.into(), url: String::new(), found: None, saved: vec![], busy: false }));
        self.load_artwork(game, kind.into());
    }

    fn load_artwork(&self, game: i64, kind: String) {
        let g = self.find(game);
        let key = !self.set.steam_grid_db_key.is_empty();
        let k = kind.clone();
        self.bg(
            move || {
                let saved: Vec<_> = images::history(game).unwrap_or_default().into_iter().filter(|s| s.kind == k).collect();
                let found = match g {
                    _ if !key => Err("Com uma chave gratuita do SteamGridDB, em Configurações, aparecem aqui muitas outras artes.".to_string()),
                    Some(g) => match meta::sgdb_game(&g) {
                        Some(m) => sgdb::images(m.id, &k).map_err(|e| e.to_string()),
                        None => Err("O SteamGridDB não tem este jogo.".into()),
                    },
                    None => Ok(vec![]),
                };
                (saved, found)
            },
            move |a, (saved, found)| {
                if let Some(Modal::Artwork(w)) = &mut a.modal
                    && w.game == game && w.kind == kind {
                        (w.saved, w.found, w.busy) = (saved, Some(found), false);
                    }
            },
        );
    }

    /// Aplica uma arte fora da tela e atualiza a janela em seguida.
    fn apply_art(&mut self, work: impl FnOnce() -> anyhow::Result<()> + Send + 'static) {
        if let Some(Modal::Artwork(w)) = &mut self.modal {
            w.busy = true;
        }
        self.bg(work, |a, r| {
            a.report(r);
            a.reload();
            if let Some(Modal::Artwork(w)) = &mut a.modal {
                w.busy = false;
                let (g, k) = (w.game, w.kind.clone());
                a.load_artwork(g, k);
            }
        });
    }

    pub(super) fn show_modal(&mut self) {
        self.screenshot_view();
        let Some(mut m) = self.modal.take() else { return };
        let accent = self.accent;
        let ctx = self.ctx.clone();
        let wide = matches!(m, Modal::Artwork(_));
        let frame = Frame::new().fill(pop()).stroke(Stroke::new(1.0, white(0.1))).corner_radius(14).inner_margin(24);
        let r = egui::Modal::new(Id::unique("modal")).frame(frame).backdrop_color(black(0.62)).show(&ctx, |ui| {
            ui.set_width(if wide { 880.0 } else { 420.0 });
            ui.spacing_mut().item_spacing = vec2(10.0, 12.0);
            match &mut m {
                Modal::Category { id, name } => {
                    label(ui, if id.is_some() { "Renomear categoria" } else { "Nova categoria" }, title(21.0), TEXT);
                    let i = input(ui, name, "Nome da categoria", 420.0, None, false);
                    if ui.memory(|m| m.focused().is_none()) && !i.lost_focus() {
                        i.request_focus();
                    }
                    let enter = i.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let ok = !name.trim().is_empty();
                    let (yes, no) = footer(ui, if id.is_some() { "Renomear" } else { "Criar" }, Kind::Primary(accent), ok);
                    if ok && (yes || enter) {
                        let (id, name) = (*id, name.trim().to_string());
                        return Act::Run(Box::new(move |a| {
                            a.act(move || match id {
                                Some(id) => lib::rename_category(id, &name),
                                None => lib::create_category(&name).map(drop),
                            })
                        }));
                    }
                    if no { Act::Close } else { Act::None }
                }
                Modal::DeleteCategory(id, name) => {
                    let id = *id;
                    confirm(ui, &format!("Excluir a categoria {name}?"), "Os jogos dela continuam na biblioteca.", "Excluir", move |a| {
                        if a.page == Page::Category(id) {
                            a.go(Page::Library);
                        }
                        a.act(move || lib::delete_category(id));
                    })
                }
                Modal::Remove(id, name) => {
                    let id = *id;
                    confirm(ui, &format!("Remover {name}?"), "O jogo sai do Vortex junto com o tempo de jogo registrado aqui. Ele continua instalado no PC e pode voltar na próxima procura.", "Remover", move |a| {
                        if a.page == Page::Game(id) {
                            a.go_back();
                        }
                        a.act(move || lib::remove_game(id));
                    })
                }
                Modal::Reset => confirm(ui, "Apagar a biblioteca?", "Jogos, categorias e tempo de jogo registrados no Vortex serão apagados. Isso não pode ser desfeito. Os jogos continuam instalados.", "Apagar tudo", App::reset_all),
                Modal::Categories { game, name, picked, new } => {
                    label(ui, "Categorias", title(21.0), TEXT);
                    label(ui, name, body(14.0), soft());
                    ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for c in self.cats.iter() {
                            let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                            let on = picked.contains(&c.id);
                            ui.painter().rect_filled(r, rad(), white(0.05 + 0.06 * hover(&res)));
                            let b = Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(18.0, 18.0));
                            ui.painter().rect_filled(b, 4.0, if on { accent } else { white(0.14) });
                            if on {
                                icon(ui.painter(), b.center(), Icon::Check, 13.0, ink(accent));
                            }
                            ui.painter().text(pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, &c.name, body(14.5), TEXT);
                            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &c.name));
                            if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                if on { picked.retain(|x| *x != c.id) } else { picked.push(c.id) }
                            }
                        }
                    });
                    input(ui, new, "Criar outra categoria", 420.0, Some(Icon::Plus), false);
                    let (yes, no) = footer(ui, "Salvar", Kind::Primary(accent), true);
                    if yes {
                        let (game, mut ids, new) = (*game, picked.clone(), new.trim().to_string());
                        return Act::Run(Box::new(move |a| {
                            a.act(move || {
                                if !new.is_empty() {
                                    ids.push(lib::create_category(&new)?);
                                }
                                lib::set_game_categories(game, &ids)
                            })
                        }));
                    }
                    if no { Act::Close } else { Act::None }
                }
                Modal::Artwork(w) => self.artwork(ui, w),
            }
        });
        match r.inner {
            Act::Run(f) => {
                // A janela de imagens continua aberta; as outras fecham.
                if wide {
                    self.modal = Some(m);
                }
                f(self);
            }
            Act::Close => {}
            Act::None if r.should_close() => {}
            Act::None => self.modal = Some(m),
        }
    }

    fn artwork(&mut self, ui: &mut Ui, w: &mut Artwork) -> Act {
        let accent = self.accent;
        let game = w.game;
        let mut act = Act::None;
        ui.horizontal(|ui| {
            label(ui, "Trocar imagens", title(21.0), TEXT);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::X, "Fechar", 32.0, soft()).clicked() {
                    act = Act::Close;
                }
            });
        });
        ui.horizontal(|ui| {
            let opts = KINDS.map(|(k, l)| (k.to_string(), l));
            if segmented(ui, "artkind", &mut w.kind, &opts, accent) {
                (w.found, w.saved) = (None, vec![]);
                let k = w.kind.clone();
                act = Act::Run(Box::new(move |a| a.load_artwork(game, k)));
            }
            let k = w.kind.clone();
            if button(ui, Some(Icon::FolderOpen), "Do computador", Kind::Glass).clicked() {
                let k = k.clone();
                act = Act::Run(Box::new(move |a| {
                    a.apply_art(move || match rfd::FileDialog::new().add_filter("Imagens", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file() {
                        Some(f) => images::save_from_file(game, &k, &f, "custom", true),
                        None => Ok(()),
                    })
                }));
            }
            if button(ui, Some(Icon::RotateCcw), "Voltar à original", Kind::Glass).clicked() {
                act = Act::Run(Box::new(move |a| a.apply_art(move || images::reset(game, &k))));
            }
        });
        ui.horizontal(|ui| {
            input(ui, &mut w.url, "Ou cole o endereço https de uma imagem", 700.0, None, false);
            let ok = w.url.trim().starts_with("https://");
            if ui.add_enabled_ui(ok, |ui| button(ui, None, "Usar", Kind::Primary(accent))).inner.clicked() {
                let (u, k) = (std::mem::take(&mut w.url), w.kind.clone());
                act = Act::Run(Box::new(move |a| a.apply_art(move || images::save_from_url(game, &k, u.trim(), "custom"))));
            }
        });
        let ratio = match w.kind.as_str() {
            "cover" => 1.5,
            "logo" => 0.5,
            _ => 0.42,
        };
        let cols = if w.kind == "cover" { 6 } else { 3 };
        ScrollArea::vertical().min_scrolled_height(400.0).max_height(400.0).auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            let cw = (ui.available_width() - 12.0 * (cols as f32 - 1.0)) / cols as f32;
            if !w.saved.is_empty() {
                label(ui, "Já usadas", strong(14.0), soft());
                for chunk in w.saved.chunks(cols) {
                    ui.horizontal(|ui| {
                        for s in chunk {
                            if self.thumb(ui, &s.path, vec2(cw, cw * ratio), s.active, w.kind == "logo", "") && !s.active {
                                let (k, h) = (w.kind.clone(), s.id);
                                act = Act::Run(Box::new(move |a| a.apply_art(move || images::restore(game, &k, h))));
                            }
                        }
                    });
                }
            }
            match &w.found {
                None => {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
                    busy_bar(ui, Rect::from_center_size(r.center(), vec2(220.0, 4.0)), accent);
                }
                Some(Err(e)) => drop(label(ui, e, body(14.0), soft())),
                Some(Ok(v)) if v.is_empty() => drop(label(ui, "Nenhuma arte deste tipo no SteamGridDB.", body(14.0), soft())),
                Some(Ok(v)) => {
                    label(ui, "SteamGridDB", strong(14.0), soft());
                    for chunk in v.chunks(cols) {
                        ui.horizontal(|ui| {
                            for x in chunk {
                                let tip = format!("{} x {}, por {}", x.size.0, x.size.1, x.author);
                                if self.thumb(ui, &x.thumb, vec2(cw, cw * ratio), false, w.kind == "logo", &tip) {
                                    let (k, u) = (w.kind.clone(), x.url.clone());
                                    act = Act::Run(Box::new(move |a| a.apply_art(move || images::save_from_url(game, &k, &u, "steamgriddb"))));
                                }
                            }
                        });
                    }
                }
            }
        });
        if w.busy {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
            busy_bar(ui, r, accent);
        }
        act
    }

    fn thumb(&mut self, ui: &mut Ui, src: &str, size: egui::Vec2, on: bool, fit: bool, tip: &str) -> bool {
        let (r, res) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(r) {
            return false;
        }
        ui.painter().rect_filled(r, 8.0, white(0.06));
        if let Some(pic) = self.art.image(src, size.x, ui.ctx()) {
            if fit { art::center(ui.painter(), r.shrink(10.0), &pic, 1.0) } else { art::cover(ui.painter(), r, 8, &pic, 1.0) }
        }
        let h = hover(&res);
        let c = if on { self.accent } else { white(0.08 + 0.6 * h) };
        ui.painter().rect_stroke(r, 8.0, Stroke::new(if on { 3.0 } else { 1.5 }, c), egui::StrokeKind::Inside);
        let res = res.on_hover_cursor(CursorIcon::PointingHand);
        let res = if tip.is_empty() { res } else { res.on_hover_text(tip) };
        res.clicked()
    }

    /// Captura de tela em tamanho grande; setas trocam, clique ou Esc fecha.
    fn screenshot_view(&mut self) {
        let (Some(i), Page::Game(id)) = (self.game.shot, self.page) else { return };
        let Some(g) = self.find(id) else { return };
        let list: Vec<String> = g.meta.as_ref().and_then(|m| m["screenshots"].as_array()).into_iter().flatten().filter_map(|v| v.as_str().map(Into::into)).collect();
        let Some(src) = list.get(i) else { return self.game.shot = None };
        let ctx = self.ctx.clone();
        let full = ctx.content_rect();
        let (l, r) = ctx.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
        let mut next = if r { (i + 1) % list.len() } else if l { (i + list.len() - 1) % list.len() } else { i };
        let w = (full.width() * 0.84).min(full.height() * 0.84 * 16.0 / 9.0);
        let res = egui::Modal::new(Id::unique("shotview")).frame(Frame::NONE).backdrop_color(black(0.86)).show(&ctx, |ui| {
            let (r, res) = ui.allocate_exact_size(vec2(w, w * 0.5625), Sense::click());
            match self.art.image(src, w, ui.ctx()) {
                Some(pic) => art::cover(ui.painter(), r, 10, &pic, 1.0),
                None => busy_bar(ui, Rect::from_center_size(r.center(), vec2(220.0, 4.0)), self.accent),
            }
            ui.painter().text(r.center_bottom() + vec2(0.0, 18.0), Align2::CENTER_CENTER, format!("{} de {}", i + 1, list.len()), body(13.0), soft());
            if res.clicked() {
                next = (i + 1) % list.len();
            }
        });
        self.game.shot = if res.should_close() { None } else { Some(next) };
    }
}

fn footer(ui: &mut Ui, yes: &str, kind: Kind, enabled: bool) -> (bool, bool) {
    ui.add_space(4.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let y = ui.add_enabled_ui(enabled, |ui| button(ui, None, yes, kind)).inner.clicked();
        (y, button(ui, None, "Cancelar", Kind::Glass).clicked())
    })
    .inner
}

fn confirm(ui: &mut Ui, head: &str, text: &str, yes: &str, f: impl FnOnce(&mut App) + 'static) -> Act {
    label(ui, head, title(21.0), TEXT);
    label(ui, text, body(14.5), soft());
    match footer(ui, yes, Kind::Danger, true) {
        (true, _) => Act::Run(Box::new(f)),
        (_, true) => Act::Close,
        _ => Act::None,
    }
}
