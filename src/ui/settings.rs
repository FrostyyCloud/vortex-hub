//! Configurações. Cada mudança vale e é salva na hora.
use super::game::setting;
use super::home::PAD;
use super::kit::*;
use super::modals::Modal;
use super::{App, Page};
use crate::core::{backup, images, library as lib, sgdb, updates, win};
use crate::scanners::{SCANNERS, hydra};
use egui::{ScrollArea, Sense, Ui, Vec2, pos2, vec2};
use lucide_icons::Icon;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Look,
    Sources,
    Behavior,
    Data,
}

#[derive(Default)]
pub struct State {
    pub tab: Tab,
    /// Seção aberta na lista dos visuais com painéis soltos.
    pub part: usize,
    key: Option<String>,
    feed: Option<String>,
    args: BTreeMap<String, String>,
    available: Option<Vec<bool>>,
}

const ACCENTS: [&str; 8] = ["#0000ff", "#3b82f6", "#7c8cff", "#a855f7", "#ec4899", "#f97316", "#eab308", "#22c55e"];

impl App {
    fn switch(&mut self, ui: &mut Ui, name: &str, hint: &str, key: &str, mut v: bool) {
        let a = self.accent;
        setting(ui, name, hint, |ui| {
            if toggle(ui, &mut v, a, name) {
                self.save(json!({ key: v }));
            }
        });
    }

    fn slide(&mut self, ui: &mut Ui, name: &str, hint: &str, key: &str, range: (i64, i64), unit: &str, get: fn(&mut crate::core::settings::AppSettings) -> &mut i64) {
        let a = self.accent;
        setting(ui, name, hint, |ui| {
            // O valor muda ao vivo na tela; só grava quando o controle é solto.
            if slider(ui, key, get(&mut self.set), range.0, range.1, a, unit) {
                let v = *get(&mut self.set);
                self.save(json!({ key: v }));
            }
        });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui) {
        if floating() {
            return self.old_settings(ui);
        }
        ScrollArea::vertical().auto_shrink(false).id_salt(("settings", self.prefs.tab as u8)).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 10, bottom: 40 }).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1040.0));
                ui.spacing_mut().item_spacing = vec2(10.0, 14.0);
                label(ui, "Configurações", headline(32.0), TEXT);
                let mut tab = self.prefs.tab;
                segmented(ui, "settabs", &mut tab, &[(Tab::Look, "Aparência"), (Tab::Sources, "Plataformas"), (Tab::Behavior, "Comportamento"), (Tab::Data, "Dados")], self.accent);
                self.prefs.tab = tab;
                match tab {
                    Tab::Look => self.look(ui),
                    Tab::Sources => self.sources(ui),
                    Tab::Behavior => self.behavior(ui),
                    Tab::Data => self.data(ui),
                }
            });
        });
    }

    fn look(&mut self, ui: &mut Ui) {
        self.style_panel(ui);
        self.look_panel(ui);
        self.cards_panel(ui);
        self.motion_panel(ui);
    }

    fn pick_background(&mut self) {
        self.bg(
            || rfd::FileDialog::new().add_filter("Imagens", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file().map(|f| images::import_background(&f)),
            |a, r| match r {
                Some(Ok(u)) => a.save(json!({ "bgImage": u, "bgMode": "image" })),
                Some(Err(e)) => a.toast(e.to_string(), true),
                None => {}
            },
        );
    }

    fn sources(&mut self, ui: &mut Ui) {
        let a = self.accent;
        if self.prefs.available.is_none() {
            self.prefs.available = Some(vec![]);
            self.bg(|| SCANNERS.iter().map(|s| (s.available)()).collect::<Vec<_>>(), |a, v| a.prefs.available = Some(v));
        }
        let avail = self.prefs.available.clone().unwrap_or_default();
        panel(ui, |ui| {
            label(ui, "Onde procurar jogos", title(18.0), TEXT);
            for (i, s) in SCANNERS.iter().enumerate() {
                let found = avail.get(i).copied().unwrap_or(true);
                let n = self.games.iter().filter(|g| g.platform == s.id && g.installed).count();
                let hint = match (found, n) {
                    (false, _) => "Não encontrado neste PC".to_string(),
                    (_, 0) => "Nenhum jogo instalado".into(),
                    (_, 1) => "1 jogo instalado".into(),
                    (_, n) => format!("{n} jogos instalados"),
                };
                setting(ui, s.label, &hint, |ui| {
                    let mut on = self.set.enabled_platforms.get(s.id).copied().unwrap_or(true);
                    if toggle(ui, &mut on, a, s.label) {
                        let mut m = self.set.enabled_platforms.clone();
                        m.insert(s.id.into(), on);
                        self.save(json!({ "enabledPlatforms": m }));
                    }
                    if found && s.id == "hydra"
                        && button(ui, Some(Icon::ExternalLink), "Abrir", Kind::Glass).clicked() {
                            self.bg(|| hydra::exe().map_or(Ok(()), |e| win::open_with_prompt(&e, &[], &win::parent(&e))), App::report);
                        }
                    if found && n > 0 && !matches!(s.id, "minecraft" | "curseforge" | "modrinth" | "xbox") {
                        let cur = self.set.global_launch_args.get(s.id).cloned().unwrap_or_default();
                        let t = self.prefs.args.entry(s.id.into()).or_insert(cur.clone());
                        if input(ui, t, "Argumentos para todos", 200.0, None, false).lost_focus() && *t != cur {
                            let mut m = self.set.global_launch_args.clone();
                            m.insert(s.id.into(), t.trim().into());
                            self.save(json!({ "globalLaunchArgs": m }));
                        }
                    }
                });
            }
        });
        if !floating() {
            self.folders_panel(ui);
            self.accounts_panel(ui);
        }
    }

    fn behavior(&mut self, ui: &mut Ui) {
        self.play_panel(ui);
        self.window_panel(ui);
        self.scan_panel(ui);
    }

    fn data(&mut self, ui: &mut Ui) {
        self.backup_panel(ui);
        self.files_panel(ui);
        self.about_panel(ui);
    }

    fn look_panel(&mut self, ui: &mut Ui) {
        let a = self.accent;
        panel(ui, |ui| {
            label(ui, "Cores e fundo", title(18.0), TEXT);
            self.switch(ui, "Cor do jogo", "O app assume a cor da arte do jogo em foco.", "accentFromArt", self.set.accent_from_art);
            setting(ui, "Cor de destaque", if self.set.accent_from_art { "Usada quando o jogo não tem arte." } else { "Botões, barras e marcadores." }, |ui| {
                for c in ACCENTS.iter().rev() {
                    let (r, res) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                    let on = self.set.accent.eq_ignore_ascii_case(c);
                    ui.painter().rect_filled(r.shrink(3.0 - 2.0 * hover(&res)), 5.0, hex(c).unwrap());
                    if on {
                        ui.painter().rect_stroke(r, 7.0, egui::Stroke::new(2.0, TEXT), egui::StrokeKind::Inside);
                    }
                    if res.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(*c).clicked() {
                        self.save(json!({ "accent": c }));
                    }
                }
            });
            setting(ui, "Fundo", "Arte do jogo, imagem sua ou só cor.", |ui| {
                if self.set.bg_mode == "image" && button(ui, Some(Icon::Image), "Escolher", Kind::Glass).clicked() {
                    self.pick_background();
                }
                let mut v = self.set.bg_mode.clone();
                let opts = [("art".to_string(), "Arte do jogo"), ("image".into(), "Minha imagem"), ("gradient".into(), "Só cor")];
                if segmented(ui, "bgmode", &mut v, &opts, a) {
                    let pick = v == "image" && self.set.bg_image.is_none();
                    self.save(json!({ "bgMode": v }));
                    if pick {
                        self.pick_background();
                    }
                }
            });
            self.slide(ui, "Desfoque do fundo", "", "bgBlur", (0, 100), "%", |s| &mut s.bg_blur);
            self.slide(ui, "Escurecer o fundo", "", "bgDim", (0, 100), "%", |s| &mut s.bg_dim);
            self.switch(ui, "Contraste automático", "Escurece artes claras para o texto continuar legível.", "bgAutoContrast", self.set.bg_auto_contrast);
            setting(ui, "Barra lateral", "", |ui| {
                let mut v = self.set.surface.clone();
                if segmented(ui, "surface", &mut v, &[("liquid".to_string(), "Transparente"), ("frosted".into(), "Vidro"), ("opaque".into(), "Sólida")], a) {
                    self.save(json!({ "surface": v }));
                }
            });
            self.slide(ui, "Opacidade do vidro", "", "glassOpacity", (0, 100), "%", |s| &mut s.glass_opacity);
        });
    }

    fn cards_panel(&mut self, ui: &mut Ui) {
        let a = self.accent;
        panel(ui, |ui| {
            label(ui, "Capas", title(18.0), TEXT);
            setting(ui, "Formato", "", |ui| {
                let mut v = self.set.card_style.clone();
                if segmented(ui, "cardstyle", &mut v, &[("cover".to_string(), "Capa"), ("banner".into(), "Faixa")], a) {
                    self.save(json!({ "cardStyle": v }));
                }
            });
            self.slide(ui, "Tamanho", "", "cardSize", (130, 320), " px", |s| &mut s.card_size);
            self.slide(ui, "Cantos", "", "cardRadius", (0, 28), " px", |s| &mut s.card_radius);
            self.switch(ui, "Mostrar nomes", "Nome e tempo de jogo abaixo de cada capa.", "showCardTitles", self.set.show_card_titles);
        });
    }

    fn motion_panel(&mut self, ui: &mut Ui) {
        panel(ui, |ui| {
            label(ui, "Movimento", title(18.0), TEXT);
            self.slide(ui, "Brilho e elevação", "Intensidade dos efeitos ao passar o ponteiro.", "effects", (0, 100), "%", |s| &mut s.effects);
            self.switch(ui, "Reduzir movimento", "Desliga transições e animações.", "reduceMotion", self.set.reduce_motion);
        });
    }

    fn folders_panel(&mut self, ui: &mut Ui) {
        panel(ui, |ui| {
            label(ui, "Pastas", title(18.0), TEXT);
            self.switch(ui, "Procurar pastas de jogos nos discos", "Olha pastas comuns como Jogos e Games na raiz de cada disco.", "scanDrivesForGameFolders", self.set.scan_drives_for_game_folders);
            let dirs = self.set.custom_folders.clone();
            for (i, d) in dirs.iter().enumerate() {
                setting(ui, &win::base(d), d, |ui| {
                    if button(ui, Some(Icon::X), "Tirar", Kind::Glass).clicked() {
                        let mut v = dirs.clone();
                        v.remove(i);
                        self.save(json!({ "customFolders": v }));
                    }
                });
            }
            setting(ui, "Adicionar pasta", "Cada subpasta com um executável vira um jogo.", |ui| {
                if button(ui, Some(Icon::Plus), "Escolher pasta", Kind::Glass).clicked() {
                    self.bg(
                        || rfd::FileDialog::new().pick_folder(),
                        |a, f| {
                            if let Some(f) = f {
                                let mut v = a.set.custom_folders.clone();
                                v.push(win::s(&f));
                                v.dedup();
                                a.save(json!({ "customFolders": v }));
                                a.start_scan();
                            }
                        },
                    );
                }
            });
        });
    }

    fn accounts_panel(&mut self, ui: &mut Ui) {
        let a = self.accent;
        panel(ui, |ui| {
            label(ui, "Contas e imagens", title(18.0), TEXT);
            self.switch(ui, "Mostrar jogos da conta", "Lê o que a Steam e a Epic já guardam neste PC. O Vortex nunca pede sua senha.", "showAccountGames", self.set.show_account_games);
            self.switch(ui, "Buscar imagens", "Capas e artes que faltarem.", "autoFetchArt", self.set.auto_fetch_art);
            self.switch(ui, "Buscar descrições", "Textos, gêneros e capturas da loja Steam.", "autoFetchMeta", self.set.auto_fetch_meta);
            setting(ui, "Idioma das descrições", "", |ui| {
                let mut v = self.set.language.clone();
                if segmented(ui, "lang", &mut v, &[("pt-BR".to_string(), "Português"), ("en".into(), "Inglês")], a) {
                    self.save(json!({ "language": v }));
                }
            });
            setting(ui, "Chave do SteamGridDB", "Opcional, para escolher entre muito mais artes. Fica só neste PC.", |ui| {
                let cur = self.set.steam_grid_db_key.clone();
                let mut t = self.prefs.key.take().unwrap_or(cur);
                if button(ui, None, "Salvar", Kind::Glass).clicked() {
                    let k = t.trim().to_string();
                    if k.is_empty() {
                        self.save(json!({ "steamGridDbKey": "" }));
                    } else {
                        self.bg(
                            move || sgdb::test_key(&k).map(|_| k),
                            |a, r| match r {
                                Ok(k) => {
                                    a.save(json!({ "steamGridDbKey": k }));
                                    a.toast("Chave salva", false);
                                }
                                Err(e) => a.toast(e.to_string(), true),
                            },
                        );
                    }
                }
                input(ui, &mut t, "Cole a chave", 260.0, None, true);
                self.prefs.key = Some(t);
            });
        });
    }

    fn play_panel(&mut self, ui: &mut Ui) {
        let s = self.set.clone();
        panel(ui, |ui| {
            label(ui, "Ao jogar", title(18.0), TEXT);
            self.switch(ui, "Minimizar ao abrir um jogo", "", "minimizeOnLaunch", s.minimize_on_launch);
            self.switch(ui, "Voltar quando o jogo fechar", "", "restoreAfterExit", s.restore_after_exit);
        });
    }

    fn window_panel(&mut self, ui: &mut Ui) {
        let s = self.set.clone();
        panel(ui, |ui| {
            label(ui, "Janela", title(18.0), TEXT);
            self.switch(ui, "Fechar para a bandeja", "O botão de fechar esconde a janela. Para encerrar, use o ícone ao lado do relógio.", "closeToTray", s.close_to_tray);
            self.switch(ui, "Iniciar com o Windows", "Abre escondido na bandeja.", "startWithWindows", s.start_with_windows);
        });
    }

    fn scan_panel(&mut self, ui: &mut Ui) {
        let s = self.set.clone();
        panel(ui, |ui| {
            label(ui, "Procura automática", title(18.0), TEXT);
            self.switch(ui, "Procurar jogos ao abrir", "", "scanOnStartup", s.scan_on_startup);
            setting(ui, "Repetir a procura", "", |ui| {
                let mut v = s.auto_rescan_minutes;
                if segmented(ui, "rescan", &mut v, &[(0, "Nunca"), (15, "15 min"), (30, "30 min"), (60, "1 hora"), (180, "3 horas")], self.accent) {
                    self.save(json!({ "autoRescanMinutes": v }));
                }
            });
        });
    }

    fn backup_panel(&mut self, ui: &mut Ui) {
        panel(ui, |ui| {
            label(ui, "Cópia de segurança", title(18.0), TEXT);
            setting(ui, "Salvar cópia", "Biblioteca, categorias, tempo de jogo e preferências. Sua chave do SteamGridDB fica de fora.", |ui| {
                if button(ui, Some(Icon::Download), "Salvar em arquivo", Kind::Glass).clicked() {
                    self.bg(
                        || rfd::FileDialog::new().set_file_name("vortex-backup.json").add_filter("Cópia do Vortex", &["json"]).save_file().map(|f| backup::export(&f)),
                        |a, r| match r {
                            Some(Ok(())) => a.toast("Cópia salva", false),
                            Some(Err(e)) => a.toast(e.to_string(), true),
                            None => {}
                        },
                    );
                }
            });
            setting(ui, "Restaurar cópia", "Antes de trocar, o Vortex guarda um ponto de retorno dos dados atuais.", |ui| {
                if button(ui, Some(Icon::Upload), "Abrir arquivo", Kind::Glass).clicked() {
                    self.bg(
                        || rfd::FileDialog::new().add_filter("Cópia do Vortex", &["json"]).pick_file().map(|f| backup::import(&f)),
                        |a, r| {
                            match r {
                                Some(Ok(m)) => a.toast(m, false),
                                Some(Err(e)) => a.toast(e.to_string(), true),
                                None => return,
                            }
                            a.set = crate::core::settings::get();
                            a.reload();
                        },
                    );
                }
            });
        });
    }

    fn files_panel(&mut self, ui: &mut Ui) {
        panel(ui, |ui| {
            label(ui, "Arquivos do Vortex", title(18.0), TEXT);
            for (n, h, d) in [("Pasta de dados", "Biblioteca, imagens escolhidas e cópias.", &crate::core::paths::paths().data), ("Registros", "Úteis para entender um erro.", &crate::core::paths::paths().logs)] {
                setting(ui, n, h, |ui| {
                    if button(ui, Some(Icon::FolderOpen), "Abrir", Kind::Glass).clicked() {
                        self.bg(move || win::open_dir(d), App::report);
                    }
                });
            }
            setting(ui, "Imagens baixadas", "São buscadas de novo quando necessário. As que você escolheu ficam.", |ui| {
                if button(ui, None, "Limpar", Kind::Glass).clicked() {
                    self.act(images::clear_cache);
                    self.toast("Imagens limpas", false);
                }
            });
            setting(ui, "Apagar biblioteca", "Remove jogos, categorias e tempo de jogo do Vortex. Os jogos continuam instalados.", |ui| {
                if button(ui, Some(Icon::Trash2), "Apagar", Kind::Danger).clicked() {
                    self.modal = Some(Modal::Reset);
                }
            });
        });
    }

    fn about_panel(&mut self, ui: &mut Ui) {
        panel(ui, |ui| {
            label(ui, &format!("Vortex Hub {}", updates::VERSION), title(18.0), TEXT);
            setting(ui, "Endereço de atualizações", "Opcional. Um arquivo https com a versão mais nova.", |ui| {
                let cur = self.set.update_feed_url.clone();
                if !cur.is_empty() && button(ui, None, "Verificar", Kind::Glass).clicked() {
                    self.bg(updates::check, |a, r| match r {
                        Ok(u) if u.available => {
                            a.toast(format!("Versão {} disponível", u.version), false);
                            if let Some(l) = u.url {
                                a.bg(move || win::open_uri(&l), App::report);
                            }
                        }
                        Ok(_) => a.toast("Você já tem a versão mais nova", false),
                        Err(e) => a.toast(e.to_string(), true),
                    });
                }
                let mut t = self.prefs.feed.take().unwrap_or(cur.clone());
                if input(ui, &mut t, "https://", 300.0, None, false).lost_focus() && t != cur {
                    self.save(json!({ "updateFeedUrl": t.trim() }));
                }
                self.prefs.feed = Some(t);
            });
            self.switch(ui, "Verificar ao abrir", "", "checkUpdatesOnStartup", self.set.check_updates_on_startup);
        });
    }

    /// Os três visuais, cada um com uma miniatura feita com a arte do jogo em foco.
    fn style_panel(&mut self, ui: &mut Ui) {
        panel(ui, |ui| {
            label(ui, "Visual", title(18.0), TEXT);
            let w = ui.available_width();
            let cw = (w - 28.0) / 3.0;
            let ih = cw * 0.58;
            let (r, _) = ui.allocate_exact_size(vec2(w, ih + 56.0), Sense::hover());
            let opts = [("new", "Novo", "Arte aberta, barra reta"), ("classic", "Antigo", "Banner e painéis soltos"), ("mixed", "Mesclado", "Um pouco dos dois")];
            for (i, (key, name, hint)) in opts.into_iter().enumerate() {
                let c = egui::Rect::from_min_size(r.min + vec2((cw + 14.0) * i as f32, 0.0), vec2(cw, ih));
                let hit = egui::Rect::from_min_size(c.min, vec2(cw, ih + 62.0));
                let res = ui.interact(hit, egui::Id::unique(("look", key)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let on = self.set.look == key;
                res.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
                self.mini(ui, c, Look::from(key));
                let s = ease(ui.ctx(), ("look", key), on as u8 as f32, 16.0);
                let p = ui.painter();
                p.rect_stroke(c, 0.0, egui::Stroke::new(1.0 + s * 1.5, mix(white(0.16 + 0.3 * hover(&res)), self.accent, s)), egui::StrokeKind::Outside);
                let t = elide(p, name, strong(15.0), TEXT, cw);
                p.galley(c.left_bottom() + vec2(0.0, 12.0), t, TEXT);
                let t = elide(p, hint, body(13.0), muted(), cw);
                p.galley(c.left_bottom() + vec2(0.0, 35.0), t, TEXT);
                if res.clicked() && !on {
                    // O antigo usava cor fixa e fundo claro. Os dois ajustes continuam livres logo abaixo.
                    let fresh = key != "classic";
                    self.save(json!({ "look": key, "accentFromArt": fresh, "bgAutoContrast": fresh }));
                }
            }
        });
    }

    /// Lista de seções à esquerda, como no visual antigo.
    fn old_settings(&mut self, ui: &mut Ui) {
        type Part = fn(&mut App, &mut Ui);
        const PARTS: [(&str, Icon, &[Part]); 9] = [
            ("Aparência", Icon::Palette, &[App::style_panel, App::look_panel, App::motion_panel]),
            ("Personalização", Icon::Brush, &[App::cards_panel]),
            ("Bibliotecas", Icon::Layers, &[App::sources]),
            ("Diretórios de jogos", Icon::HardDrive, &[App::folders_panel]),
            ("Contas e imagens", Icon::Image, &[App::accounts_panel]),
            ("Escaneamento", Icon::Radar, &[App::scan_panel]),
            ("Inicialização", Icon::Play, &[App::play_panel, App::window_panel]),
            ("Dados e backup", Icon::Database, &[App::backup_panel, App::files_panel]),
            ("Sobre e atualizações", Icon::Info, &[App::about_panel]),
        ];
        let v = ui.max_rect();
        ui.painter().text(v.min + vec2(PAD, 48.0), egui::Align2::LEFT_CENTER, "Configurações", cond(42.0), TEXT);
        let nav = egui::Rect::from_min_size(v.min + vec2(PAD, 86.0), vec2(230.0, 16.0 + 37.0 * PARTS.len() as f32));
        glass(ui.painter(), nav, 16.0);
        for (i, (name, ic, _)) in PARTS.iter().enumerate() {
            let r = egui::Rect::from_min_size(nav.min + vec2(8.0, 8.0 + 37.0 * i as f32), vec2(214.0, 36.0));
            let res = ui.interact(r, egui::Id::unique(("part", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, self.prefs.part == i, *name));
            let s = ease(ui.ctx(), ("part", i), (self.prefs.part == i) as u8 as f32, 18.0);
            let h = hover(&res);
            let c = mix(soft(), TEXT, s.max(h));
            let p = ui.painter();
            p.rect_filled(r, 9.0, white(0.06 * h * (1.0 - s) + 0.11 * s));
            icon(p, pos2(r.left() + 20.0, r.center().y), *ic, 16.0, c);
            p.text(pos2(r.left() + 38.0, r.center().y), egui::Align2::LEFT_CENTER, name, body(14.5), c);
            if res.clicked() {
                self.prefs.part = i;
            }
        }
        let body_r = egui::Rect::from_min_max(pos2(nav.right() + 18.0, v.top()), v.max);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body_r).id_salt("oldset"));
        c.set_clip_rect(egui::Rect::from_min_max(pos2(body_r.left() - 20.0, v.top()), v.max + vec2(10.0, 0.0)));
        ScrollArea::vertical().auto_shrink(false).id_salt(("oldset", self.prefs.part)).show(&mut c, |ui| {
            ui.set_max_width((ui.available_width() - 30.0).min(900.0));
            ui.spacing_mut().item_spacing = vec2(10.0, 16.0);
            ui.add_space(86.0);
            for f in PARTS[self.prefs.part.min(PARTS.len() - 1)].2 {
                f(self, ui);
            }
            ui.add_space(24.0);
        });
    }

    pub(super) fn reset_all(&mut self) {
        self.bg(lib::reset, |a, r| {
            a.report(r);
            a.focus = None;
            a.reload();
            a.go(Page::Home);
            a.start_scan();
        });
    }
}
