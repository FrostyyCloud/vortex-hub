//! Interface nativa, desenhada na placa de vídeo. Só redesenha quando algo muda ou se move.
mod art;
mod classic;
mod downloads;
mod game;
mod home;
pub mod kit;
mod library;
pub mod logo;
mod modals;
mod settings;
#[cfg(debug_assertions)]
mod shots;

use crate::core::events::{self, Event};
use crate::core::library::Category;
use crate::core::settings::{self as prefs, AppSettings};
use crate::core::types::{DownloadRecord, Game, InstallState, ScanProgress};
use crate::core::{db, details, images, installs, launcher, library as lib, meta, scan, updates, win};
use art::{Art, Key};
use egui::{Align2, Color32, CursorIcon, Id, Rect, ResizeDirection, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2};
use kit::*;
use lucide_icons::Icon;
use modals::Modal;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Home,
    Library,
    Account,
    Category(i64),
    Categories,
    Downloads,
    Settings,
    Game(i64),
}

type Apply = Box<dyn FnOnce(&mut App) + Send>;

struct Toast {
    text: String,
    error: bool,
    at: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Splash {
    Waiting,
    Since(f64),
    Gone,
}

pub struct App {
    ctx: egui::Context,
    inbox: Arc<Mutex<Vec<Apply>>>,
    art: Art,
    page: Page,
    back: Vec<Page>,
    page_at: f64,
    games: Arc<Vec<Game>>,
    cats: Arc<Vec<Category>>,
    activity: Vec<i64>,
    set: AppSettings,
    running: HashSet<i64>,
    installs: BTreeMap<i64, InstallState>,
    history: Vec<DownloadRecord>,
    scan: ScanProgress,
    loading: bool,
    dirty: bool,
    loaded: bool,
    /// Jogo que dá a cor e o fundo do app.
    focus: Option<i64>,
    accent: Color32,
    layers: Vec<(Key, f32)>,
    toasts: Vec<Toast>,
    splash: Splash,
    last_scan: Instant,
    sized: bool,
    /// Posição e tamanho da janela no último quadro, gravados ao sair.
    place: Option<Place>,
    /// Quanto a página com arte no topo já rolou.
    scrolled: f32,
    _tray: Option<tray_icon::TrayIcon>,
    home: home::State,
    lib: library::State,
    game: game::State,
    modal: Option<Modal>,
    prefs: settings::State,
    #[cfg(debug_assertions)]
    shots: Option<shots::Shots>,
    /// Entrada simulada pelos testes de tela, um evento por quadro.
    #[cfg(debug_assertions)]
    shots_input: Vec<egui::Event>,
}

const SIDE: f32 = 220.0;
const TOP: f32 = 58.0;

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        install_fonts(&ctx);
        events::init(ctx.clone());
        #[cfg(debug_assertions)]
        let shots = shots::Shots::from_env();
        let set = prefs::get();
        let accent = hex(&set.accent).unwrap_or(logo::BLUE);
        set_look(Look::from(&set.look), &set.surface, set.glass_opacity);
        style(&ctx, accent, set.reduce_motion);
        let mut app = App {
            art: Art::new(&ctx),
            inbox: Arc::default(),
            page: Page::Home,
            back: vec![],
            page_at: 0.0,
            games: Arc::default(),
            cats: Arc::default(),
            activity: vec![],
            running: HashSet::new(),
            installs: BTreeMap::new(),
            history: vec![],
            scan: scan::progress(),
            loading: false,
            dirty: false,
            loaded: false,
            focus: None,
            accent,
            layers: vec![],
            toasts: vec![],
            splash: Splash::Waiting,
            last_scan: Instant::now(),
            sized: false,
            place: None,
            scrolled: 0.0,
            _tray: tray(),
            home: Default::default(),
            lib: Default::default(),
            game: Default::default(),
            modal: None,
            prefs: Default::default(),
            #[cfg(debug_assertions)]
            shots,
            #[cfg(debug_assertions)]
            shots_input: vec![],
            set,
            ctx,
        };
        app.reload();
        app.boot();
        app
    }

    /// Trabalho inicial, fora da tela.
    fn boot(&self) {
        let s = self.set.clone();
        std::thread::spawn(move || {
            let first = db::kv_get::<i64>("lastScanAt").unwrap_or(0) == 0;
            if s.scan_on_startup || first {
                scan::run_blocking();
            } else if let Err(e) = meta::enqueue_missing() {
                crate::warning!("app", "{e}");
            }
            if let Err(e) = launcher::adopt_running() {
                crate::warning!("app", "{e}");
            }
            installs::wake();
            match images::backfill_colors() {
                Ok(n) if n > 0 => events::changed(),
                Err(e) => crate::warning!("app", "Cores: {e}"),
                _ => {}
            }
            if s.check_updates_on_startup
                && let Ok(u) = updates::check()
                    && u.available {
                        events::info(format!("Nova versão disponível: {}", u.version));
                    }
            let mut at = Instant::now();
            loop {
                std::thread::sleep(Duration::from_secs(60));
                let min = prefs::get().auto_rescan_minutes as u64;
                if min > 0 && at.elapsed() >= Duration::from_secs(min * 60) {
                    scan::run_blocking();
                    at = Instant::now();
                }
            }
        });
    }

    // ---------------- Tarefas ----------------

    /// Faz `work` fora da tela e aplica o resultado no próximo quadro.
    fn bg<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
        let inbox = self.inbox.clone();
        std::thread::spawn(move || {
            let r = work();
            inbox.lock().push(Box::new(move |a| done(a, r)));
            events::wake();
        });
    }

    /// Como `bg`, mas mostra o erro ao usuário e recarrega a biblioteca ao terminar.
    fn act(&self, work: impl FnOnce() -> anyhow::Result<()> + Send + 'static) {
        self.bg(work, |a, r| {
            a.report(r);
            a.reload();
        });
    }

    fn report(&mut self, r: anyhow::Result<()>) {
        if let Err(e) = r {
            self.toast(e.to_string(), true);
        }
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        let at = self.ctx.input(|i| i.time);
        self.toasts.push(Toast { text: text.into(), error, at });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn reload(&mut self) {
        if std::mem::replace(&mut self.loading, true) {
            self.dirty = true;
            return;
        }
        self.bg(
            || (lib::list_games(), lib::list_categories(), lib::daily_playtime(14), installs::history(), launcher::running()),
            |a, (g, c, d, h, r)| {
                a.loading = false;
                match g {
                    Ok(g) => a.games = Arc::new(g),
                    Err(e) => a.toast(format!("Não foi possível ler a biblioteca: {e}"), true),
                }
                a.cats = Arc::new(c.unwrap_or_default());
                a.activity = d.unwrap_or_default();
                a.history = h;
                a.running = r.into_iter().collect();
                a.loaded = true;
                a.lib.stale = true;
                if a.focus.is_none() || (a.splash != Splash::Gone && a.page == Page::Home) {
                    a.focus = a.recent().first().map(|g| g.id);
                }
                if std::mem::take(&mut a.dirty) {
                    a.reload();
                }
                if let Page::Game(id) = a.page {
                    a.load_details(id);
                }
            },
        );
    }

    fn load_details(&self, id: i64) {
        self.bg(
            move || details::get(id),
            move |a, d| {
                if let Ok(Some(d)) = d {
                    a.game.details = Some((id, Arc::new(d)));
                }
            },
        );
    }

    fn find(&self, id: i64) -> Option<Game> {
        self.games.iter().find(|g| g.id == id).cloned()
    }

    fn save(&mut self, patch: Value) {
        let Value::Object(m) = patch else { return };
        match prefs::set(&m) {
            Ok(s) => self.set = s,
            Err(e) => self.toast(e.to_string(), true),
        }
        self.lib.stale = true;
    }

    /// Jogados por último, do mais novo para o mais antigo.
    fn recent(&self) -> Vec<Game> {
        let mut v: Vec<&Game> = self.visible().filter(|g| g.installed && g.last_played.is_some() && !g.settings.hide_from_recent).collect();
        v.sort_by_key(|g| std::cmp::Reverse(g.last_played));
        v.into_iter().take(12).cloned().collect()
    }

    // ---------------- Ações ----------------

    fn go(&mut self, p: Page) {
        if self.page == p {
            return;
        }
        if matches!(p, Page::Game(_)) {
            self.back.push(self.page);
        } else {
            self.back.clear();
            self.lib.reset = true;
        }
        self.show(p);
    }

    fn show(&mut self, p: Page) {
        self.page = p;
        self.page_at = self.ctx.input(|i| i.time);
        self.lib.stale = true;
        if let Page::Game(id) = p {
            self.focus = Some(id);
            self.game = game::State::default();
            self.load_details(id);
            // Jogos da conta só buscam a descrição quando a página é aberta.
            self.bg(
                move || meta::fetch_meta(id, false),
                |_, r| {
                    if let Err(e) = r {
                        crate::warning!("meta", "{e}");
                    }
                },
            );
        }
    }

    fn go_back(&mut self) {
        if let Some(p) = self.back.pop() {
            self.show(p);
        }
    }

    fn play(&mut self, id: i64) {
        if let Some(g) = self.find(id) {
            self.toast(format!("Abrindo {}", g.name), false);
        }
        self.bg(
            move || launcher::launch(id),
            |a, r| {
                if let Some(m) = r.message {
                    a.toast(m, !r.ok);
                }
            },
        );
    }

    fn install(&mut self, id: i64) {
        self.bg(
            move || installs::install(id),
            |a, r| match r {
                Ok(()) => a.toast("Confirme a instalação na janela do launcher", false),
                Err(e) => a.toast(e.to_string(), true),
            },
        );
    }

    fn patch(&mut self, id: i64, p: Value) {
        // A mudança aparece na hora; o banco confirma em seguida.
        if let Some(g) = Arc::make_mut(&mut self.games).iter_mut().find(|g| g.id == id) {
            g.favorite = p["favorite"].as_bool().unwrap_or(g.favorite);
            g.hidden = p["hidden"].as_bool().unwrap_or(g.hidden);
        }
        self.lib.stale = true;
        self.act(move || lib::update_game(id, p.as_object().unwrap()));
    }

    fn start_scan(&mut self) {
        self.last_scan = Instant::now();
        scan::start();
    }

    fn game_menu(&mut self, ui: &mut Ui, g: &Game) {
        ui.spacing_mut().item_spacing.y = 2.0;
        if g.installed && menu_item(ui, Icon::Play, "Jogar", TEXT) {
            self.play(g.id);
        }
        if !g.installed && g.owned && menu_item(ui, Icon::Download, "Instalar", TEXT) {
            self.install(g.id);
        }
        if self.page != Page::Game(g.id) && menu_item(ui, Icon::Info, "Ver detalhes", TEXT) {
            self.go(Page::Game(g.id));
        }
        if menu_item(ui, Icon::Heart, if g.favorite { "Tirar dos favoritos" } else { "Favoritar" }, TEXT) {
            self.patch(g.id, json!({ "favorite": !g.favorite }));
        }
        if menu_item(ui, Icon::Tag, "Categorias", TEXT) {
            self.modal = Some(Modal::Categories { game: g.id, name: g.name.clone(), picked: g.category_ids.clone(), new: String::new() });
        }
        if let Page::Category(c) = self.page
            && menu_item(ui, Icon::ArrowUp, "Mover para o começo", TEXT) {
                let mut ids = self.cats.iter().find(|x| x.id == c).map(|x| x.games.clone()).unwrap_or_default();
                ids.retain(|x| *x != g.id);
                ids.insert(0, g.id);
                self.act(move || lib::reorder_category_games(c, &ids));
            }
        if menu_item(ui, Icon::Image, "Trocar imagens", TEXT) {
            self.open_artwork(g.id, "cover");
        }
        if g.install_dir.is_some() && menu_item(ui, Icon::FolderOpen, "Abrir pasta", TEXT) {
            self.open_dir(g);
        }
        if menu_item(ui, if g.hidden { Icon::Eye } else { Icon::EyeOff }, if g.hidden { "Mostrar na biblioteca" } else { "Ocultar" }, TEXT) {
            self.patch(g.id, json!({ "hidden": !g.hidden }));
        }
        if menu_item(ui, Icon::Trash2, "Remover do Vortex", BAD) {
            self.modal = Some(Modal::Remove(g.id, g.name.clone()));
        }
    }

    fn open_dir(&self, g: &Game) {
        let target = g.settings.custom_executable.clone().or(g.executable.clone()).filter(|e| win::is_file(e));
        let dir = g.install_dir.clone().unwrap_or_default();
        self.bg(
            move || match target {
                Some(e) => win::reveal(std::path::Path::new(&e)),
                None => win::open_dir(std::path::Path::new(&dir)),
            },
            App::report,
        );
    }

    fn visible(&self) -> impl Iterator<Item = &Game> {
        self.games.iter().filter(|g| !g.hidden)
    }

    // ---------------- Eventos ----------------

    fn events(&mut self) {
        let apply = std::mem::take(&mut *self.inbox.lock());
        for f in apply {
            f(self);
        }
        for e in events::drain() {
            match e {
                Event::LibraryChanged => self.reload(),
                Event::Scan(p) => self.scan = p,
                Event::Running { id, running: true } => drop(self.running.insert(id)),
                Event::Running { id, .. } => drop(self.running.remove(&id)),
                Event::Install(i) if i.phase == "done" => {
                    self.installs.remove(&i.game_id);
                    if !i.cancelled {
                        let name = self.find(i.game_id).map(|g| g.name).unwrap_or_default();
                        self.toast(format!("{name} está pronto para jogar"), false);
                    }
                    self.reload();
                }
                Event::Install(i) => drop(self.installs.insert(i.game_id, i)),
                Event::Toast { error, message } => self.toast(message, error),
                Event::Minimize => self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                Event::Restore => drop(win::show_window()),
                Event::Show => {
                    self.ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    self.ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    self.ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
            }
        }
    }

    // ---------------- Cor e fundo ----------------

    fn tint(&mut self) {
        let base = hex(&self.set.accent).unwrap_or(self.accent);
        let art = || hex(self.games.iter().find(|g| Some(g.id) == self.focus)?.color.as_deref()?);
        let want = self.set.accent_from_art.then(art).flatten().unwrap_or(base);
        let c = |n: &str, v: u8| ease(&self.ctx, ("accent", n), v as f32, 5.0) as u8;
        self.accent = Color32::from_rgb(c("r", want.r()), c("g", want.g()), c("b", want.b()));
    }

    fn background(&mut self, ui: &Ui, full: Rect) {
        let p = ui.painter();
        p.rect_filled(full, 0.0, base());
        let sigma = (self.set.bg_blur as f32 * 0.8) as u32;
        let src = match self.set.bg_mode.as_str() {
            "image" => self.set.bg_image.as_deref().and_then(images::resolve).map(win::s),
            "art" => self.games.iter().find(|g| Some(g.id) == self.focus).and_then(|g| ["background", "hero", "cover"].iter().find_map(|k| g.images.get(*k)).cloned()),
            _ => None,
        };
        match src {
            Some(s) => {
                // Quase sem desfoque, usa a imagem inteira em vez da versão pequena.
                let key = if sigma < 8 { Key::Image(s, 1920) } else { Key::Blur(s, sigma) };
                if self.layers.last().map(|l| &l.0) != Some(&key) && self.art.get(key.clone(), &self.ctx).is_some() {
                    self.layers.retain(|l| l.0 != key);
                    self.layers.push((key, 0.0));
                }
            }
            None => self.layers.clear(),
        }
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        if let Some(l) = self.layers.last_mut() {
            l.1 = if self.set.reduce_motion { 1.0 } else { (l.1 + dt * 1.8).min(1.0) };
            if l.1 < 1.0 {
                self.ctx.request_repaint();
            } else {
                let n = self.layers.len() - 1;
                self.layers.drain(..n);
            }
        }
        for (key, a) in self.layers.clone() {
            let Some(pic) = self.art.get(key, &self.ctx) else { continue };
            let mut dim = self.set.bg_dim as f32 / 100.0;
            if self.set.bg_auto_contrast {
                dim = dim.max(1.0 - 0.2 / pic.luma.max(0.01));
            }
            let k = (1.0 - dim.clamp(0.0, 0.94)) * 255.0;
            let a = a * a * (3.0 - 2.0 * a);
            art::textured(p, full, 0, &pic.tex, art::cover_uv(pic.tex.resolution_vec2(), full.size()), Color32::from_rgb((k * by(0.84, 1.0)) as u8, (k * by(0.87, 1.0)) as u8, k as u8).gamma_multiply(a));
        }
        if self.layers.is_empty() {
            // Sem arte: um clarão discreto da cor de destaque no topo.
            let uv = Rect::from_min_max(pos2(0.0, 1.0), pos2(1.0, 0.0));
            let r = Rect::from_min_size(full.min, vec2(full.width(), full.height() * 0.7));
            art::textured(p, r, 0, &self.art.fade, uv, self.accent.gamma_multiply(0.3 * self.set.effects as f32 / 100.0));
        }
        if floating() {
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            art::textured(p, full, 0, &self.art.vignette, whole, Color32::BLACK);
        }
    }

    // ---------------- Estrutura ----------------

    fn nav(&mut self, ui: &mut Ui, row: Rect, page: Page, ic: Icon, name: &str, n: usize) -> Response {
        let id = Id::unique(("nav", format!("{page:?}")));
        let res = ui.interact(row, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let on = self.page == page || (matches!(self.page, Page::Game(_)) && self.back.first() == Some(&page));
        let s = ease(ui.ctx(), ("navon", id), on as u8 as f32, 18.0);
        let h = hover(&res);
        let p = ui.painter();
        p.rect_filled(row, rad(), white(0.05 * h + 0.09 * s));
        // Marcador em bloco, como as barras da marca.
        let mk = Rect::from_center_size(pos2(row.left() + 3.0, row.center().y), vec2(4.0, 20.0 * s));
        p.rect_filled(mk, 0.0, self.accent);
        let c = mix(muted(), TEXT, s.max(h * 0.6));
        icon(p, pos2(row.left() + 24.0, row.center().y), ic, 17.0, c);
        let g = elide(p, name, strong(14.0), c, row.width() - 82.0);
        p.galley(pos2(row.left() + 44.0, row.center().y - g.size().y / 2.0), g, c);
        if n > 0 {
            p.text(pos2(row.right() - 12.0, row.center().y), Align2::RIGHT_CENTER, n, body(12.0), muted());
        }
        if res.clicked() {
            let sort = self.lib.sort;
            self.lib = library::State { sort, stale: true, reset: true, ..Default::default() };
            self.go(page);
        }
        res
    }

    fn sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let alpha = match self.set.surface.as_str() {
            "opaque" => 0.94,
            "liquid" => 0.12 + self.set.glass_opacity as f32 / 260.0,
            _ => 0.22 + self.set.glass_opacity as f32 / 220.0,
        };
        ui.painter().rect_filled(r, 0.0, base().gamma_multiply(alpha));
        ui.painter().vline(r.right(), r.y_range(), Stroke::new(1.0, white(0.06)));
        self.drag(ui, Rect::from_min_size(r.min, vec2(r.width(), 74.0)), "drag-side");
        let tile = Rect::from_min_size(r.min + vec2(18.0, 18.0), Vec2::splat(38.0));
        ui.painter().rect_filled(tile, rad(), logo::BLUE);
        logo::paint(ui.painter(), tile.center(), 30.0, 1.0, Color32::WHITE);
        ui.painter().text(pos2(tile.right() + 12.0, tile.center().y), Align2::LEFT_CENTER, "Vortex", display(22.0), TEXT);

        let row = |y: f32| Rect::from_min_size(pos2(r.left() + 12.0, y), vec2(r.width() - 24.0, 40.0));
        let mut y = r.top() + 84.0;
        let installed = self.visible().filter(|g| g.installed).count();
        let account = self.visible().filter(|g| !g.installed && g.owned).count();
        let items = [
            (Page::Home, Icon::House, "Início", 0),
            (Page::Library, Icon::LibraryBig, "Biblioteca", installed),
            (Page::Account, Icon::Cloud, "Da sua conta", account),
            (Page::Downloads, Icon::Download, "Downloads", self.installs.len()),
        ];
        for (page, ic, name, n) in items {
            self.nav(ui, row(y), page, ic, name, n);
            y += 43.0;
        }
        y += 20.0;
        ui.painter().text(pos2(r.left() + 26.0, y + 8.0), Align2::LEFT_CENTER, "Categorias", body(12.5), muted());
        let mut sub = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(pos2(r.right() - 29.0, y + 8.0), Vec2::splat(26.0))));
        if icon_button(&mut sub, Icon::Plus, "Nova categoria", 26.0, soft()).clicked() {
            self.modal = Some(Modal::Category { id: None, name: String::new() });
        }
        y += 28.0;
        let bottom = r.bottom() - 108.0;
        let cats = self.cats.clone();
        let mut area = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), bottom))).id_salt("cats"));
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut area, |ui| {
            for (i, c) in cats.iter().enumerate() {
                let (a, _) = ui.allocate_exact_size(vec2(r.width(), 33.0), Sense::hover());
                let res = self.nav(ui, Rect::from_min_size(pos2(r.left() + 12.0, a.top()), vec2(r.width() - 24.0, 38.0)), Page::Category(c.id), Icon::Tag, &c.name, c.games.len());
                res.context_menu(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if menu_item(ui, Icon::Pencil, "Renomear", TEXT) {
                        self.modal = Some(Modal::Category { id: Some(c.id), name: c.name.clone() });
                    }
                    if i > 0 && menu_item(ui, Icon::ArrowUp, "Mover para cima", TEXT) {
                        let mut ids: Vec<i64> = cats.iter().map(|c| c.id).collect();
                        ids.swap(i, i - 1);
                        self.act(move || lib::reorder_categories(&ids));
                    }
                    if menu_item(ui, Icon::Trash2, "Excluir categoria", BAD) {
                        self.modal = Some(Modal::DeleteCategory(c.id, c.name.clone()));
                    }
                });
            }
        });
        // Procurar jogos e configurações ficam sempre no rodapé.
        let foot = row(r.bottom() - 98.0);
        let res = ui.interact(foot, Id::unique("scan"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let c = mix(muted(), TEXT, hover(&res) * 0.6);
        let text = if self.scan.running { self.scan.phase.as_str() } else { "Procurar jogos" };
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Procurar jogos"));
        ui.painter().rect_filled(foot, rad(), white(0.05 * hover(&res)));
        icon(ui.painter(), pos2(foot.left() + 24.0, foot.center().y), Icon::RefreshCw, 16.0, c);
        let g = elide(ui.painter(), text, strong(14.0), c, foot.width() - 56.0);
        ui.painter().galley(pos2(foot.left() + 44.0, foot.center().y - g.size().y / 2.0), g, c);
        if self.scan.running {
            let b = Rect::from_min_size(pos2(foot.left() + 44.0, foot.bottom() - 5.0), vec2(foot.width() - 60.0, 3.0));
            let t = ease(ui.ctx(), "scanbar", self.scan.current as f32 / self.scan.total.max(1) as f32, 8.0);
            bar(ui.painter(), b, t, self.accent);
        } else if res.clicked() {
            self.start_scan();
        }
        self.nav(ui, row(r.bottom() - 54.0), Page::Settings, Icon::Settings, "Configurações", 0);
    }

    fn drag(&self, ui: &Ui, r: Rect, id: &str) {
        let d = ui.interact(r, Id::unique(id), Sense::click_and_drag());
        if d.drag_started() {
            self.ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if d.double_clicked() {
            self.toggle_max();
        }
    }

    fn toggle_max(&self) {
        let m = self.ctx.input(|i| i.viewport().maximized).unwrap_or(false);
        self.ctx.send_viewport_cmd(ViewportCommand::Maximized(!m));
    }

    /// Primeira abertura: a janela nunca nasce maior que 90% da tela.
    fn fit_window(&mut self) {
        let Some(m) = self.ctx.input(|i| i.viewport().monitor_size) else { return };
        if std::mem::replace(&mut self.sized, true) {
            return;
        }
        // Volta como estava na última vez, se ainda couber na tela.
        if let Some(p) = Place::load().filter(|p| p.w >= 1060.0 && p.h >= 640.0 && p.w <= m.x && p.h <= m.y && p.x > -p.w / 2.0 && p.y >= -8.0 && p.x < m.x - 80.0 && p.y < m.y - 80.0) {
            self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(p.w, p.h)));
            self.ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(p.x, p.y)));
            if p.max {
                self.ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            }
            return;
        }
        let size = vec2(1440.0, 880.0).min(m * 0.9).max(vec2(1060.0, 640.0)).min(m);
        self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        self.ctx.send_viewport_cmd(ViewportCommand::OuterPosition(((m - size) / 2.0).to_pos2()));
    }

    /// Guarda onde a janela está; maximizada, mantém o tamanho anterior.
    fn track_window(&mut self) {
        let (outer, inner, max, min) = self.ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        let (Some(o), Some(r)) = (outer, inner) else { return };
        if min || !self.sized {
            return;
        }
        let place = match (&self.place, max) {
            (Some(p), true) => Place { max: true, ..p.clone() },
            _ => Place { x: o.left(), y: o.top(), w: r.width(), h: r.height(), max },
        };
        self.place = Some(place);
    }

    fn topbar(&mut self, ui: &mut Ui, r: Rect) {
        let k = (self.scrolled / 90.0).clamp(0.0, 1.0);
        if k > 0.0 {
            // Conteúdo rolado some atrás da barra em vez de se misturar à busca.
            ui.painter().rect_filled(r, 0.0, base().gamma_multiply(0.96 * k));
            let f = Rect::from_min_size(r.left_bottom(), vec2(r.width(), 26.0));
            let uv = Rect::from_min_max(pos2(0.0, 1.0), pos2(1.0, 0.0));
            art::textured(ui.painter(), f, 0, &self.art.fade, uv, base().gamma_multiply(0.96 * k));
        }
        self.drag(ui, r, "drag-top");
        let left = Rect::from_min_max(pos2(r.left() + 28.0, r.top() + 12.0), pos2(r.left() + 480.0, r.bottom()));
        let mut l = ui.new_child(UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Min)));
        if !self.back.is_empty() && icon_button(&mut l, Icon::ArrowLeft, "Voltar", 36.0, TEXT).clicked() {
            self.go_back();
        }
        self.search(&mut l, "Buscar jogo", 290.0);
        self.window_buttons(ui, r.right_top() + vec2(-12.0, 12.0), vec2(40.0, 32.0), 2.0);
    }

    fn search(&mut self, ui: &mut Ui, hint: &str, width: f32) {
        let res = input(ui, &mut self.lib.query, hint, width, Some(Icon::Search), false);
        if self.ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            res.request_focus();
        }
        if res.changed() {
            self.lib.stale = true;
            if !matches!(self.page, Page::Library | Page::Account | Page::Category(_)) {
                self.go(Page::Library);
            }
        }
    }

    /// `at` é o canto superior direito do grupo.
    fn window_buttons(&self, ui: &Ui, at: egui::Pos2, size: Vec2, gap: f32) {
        let mut x = at.x;
        for (i, ic, tip) in [(0, Icon::X, "Fechar"), (1, Icon::Square, "Maximizar"), (2, Icon::Minus, "Minimizar")] {
            let b = Rect::from_min_size(pos2(x - size.x, at.y), size);
            x -= size.x + gap;
            let res = ui.interact(b, Id::unique(("win", i)), Sense::click());
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
            let t = hover(&res);
            let bg = if i == 0 { Color32::from_rgb(232, 52, 68).gamma_multiply(t) } else { white(0.12 * t) };
            ui.painter().rect_filled(b, by(rad(), 0.0), bg);
            icon(ui.painter(), b.center(), ic, if i == 1 { 12.5 } else { 15.0 }, mix(soft(), Color32::WHITE, t));
            if res.clicked() {
                match i {
                    0 => self.ctx.send_viewport_cmd(ViewportCommand::Close),
                    1 => self.toggle_max(),
                    _ => self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                }
            }
        }
    }

    /// Bordas invisíveis para redimensionar a janela sem moldura.
    fn borders(&self, ui: &Ui, r: Rect) {
        if self.ctx.input(|i| i.viewport().maximized).unwrap_or(false) {
            return;
        }
        let Some(p) = self.ctx.input(|i| i.pointer.latest_pos()) else { return };
        const E: f32 = 5.0;
        let (w, e, n, s) = (p.x < r.left() + E, p.x > r.right() - E, p.y < r.top() + E, p.y > r.bottom() - E);
        use ResizeDirection as D;
        let (d, c) = match (w, e, n, s) {
            (true, _, true, _) => (D::NorthWest, CursorIcon::ResizeNwSe),
            (_, true, _, true) => (D::SouthEast, CursorIcon::ResizeNwSe),
            (_, true, true, _) => (D::NorthEast, CursorIcon::ResizeNeSw),
            (true, _, _, true) => (D::SouthWest, CursorIcon::ResizeNeSw),
            (true, ..) => (D::West, CursorIcon::ResizeHorizontal),
            (_, true, ..) => (D::East, CursorIcon::ResizeHorizontal),
            (_, _, true, _) => (D::North, CursorIcon::ResizeVertical),
            (_, _, _, true) => (D::South, CursorIcon::ResizeVertical),
            _ => return,
        };
        ui.ctx().set_cursor_icon(c);
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }

    fn show_toasts(&mut self, full: Rect) {
        let now = self.ctx.input(|i| i.time);
        self.toasts.retain(|t| now - t.at < if t.error { 7.0 } else { 4.0 });
        let p = self.ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("toasts")));
        let mut y = full.bottom() - 24.0;
        for t in self.toasts.iter().rev() {
            let life = if t.error { 7.0 } else { 4.0 };
            let age = (now - t.at) as f32;
            let k = (age / 0.2).min((life - age) / 0.25).clamp(0.0, 1.0);
            let k = k * k * (3.0 - 2.0 * k);
            let g = lines(&p, &t.text, strong(14.0), Color32::PLACEHOLDER, 420.0, 4);
            let sz = g.size() + vec2(60.0, 24.0);
            let r = Rect::from_min_size(pos2(full.right() - 24.0 - sz.x + (1.0 - k) * 24.0, y - sz.y), sz);
            shadow(&p, r, 10.0, black(0.5 * k));
            p.rect(r, 10.0, pop().gamma_multiply(k), Stroke::new(1.0, white(0.1 * k)), StrokeKind::Inside);
            icon(&p, pos2(r.left() + 24.0, r.center().y), if t.error { Icon::CircleAlert } else { Icon::Check }, 17.0, if t.error { BAD } else { self.accent }.gamma_multiply(k));
            p.galley(pos2(r.left() + 43.0, r.top() + 12.0), g, TEXT.gamma_multiply(k));
            y -= (sz.y + 10.0) * k;
        }
        if !self.toasts.is_empty() {
            self.ctx.request_repaint();
        }
    }

    // ---------------- Carregamento ----------------

    /// Cortina azul com a marca. Sai quando a biblioteca e a primeira arte estão prontas de verdade.
    fn show_splash(&mut self, full: Rect) {
        let now = self.ctx.input(|i| i.time);
        let start = match self.splash {
            Splash::Gone => return,
            Splash::Since(s) => s,
            Splash::Waiting => {
                self.splash = Splash::Since(now);
                now
            }
        };
        let t = (now - start) as f32;
        let first_run = self.loaded && self.games.is_empty() && self.scan.running;
        let art = !self.layers.is_empty() || self.focus.is_none() || self.set.bg_mode != "art";
        // Nunca prende o usuário: segue adiante mesmo que uma arte demore.
        let ready = self.loaded && !first_run && t > 1.25 && (art || t > 4.0);
        let id = Id::unique("splash-out");
        if ready {
            self.ctx.data_mut(|d| { d.get_temp_mut_or(id, now); });
        }
        let out = self.ctx.data(|d| d.get_temp::<f64>(id)).map_or(0.0, |s| ((now - s) / 0.75) as f32);
        if out >= 1.0 || (out > 0.0 && self.set.reduce_motion) {
            self.splash = Splash::Gone;
            self.page_at = now;
            return;
        }
        self.ctx.request_repaint();
        let p = self.ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("splash")));
        // Na saída a cortina se divide em barras que sobem em sequência.
        const BARS: usize = 9;
        let w = full.width() / BARS as f32;
        for i in 0..BARS {
            let k = ((out * 1.7) - i as f32 / BARS as f32 * 0.7).clamp(0.0, 1.0);
            let k = k * k * k;
            let x = full.left() + w * i as f32;
            let r = Rect::from_min_max(pos2(x.floor(), full.top()), pos2((x + w).ceil(), full.bottom() - full.height() * k));
            if k < 1.0 {
                p.rect_filled(r, 0.0, logo::BLUE);
            }
        }
        let a = (1.0 - out * 5.0).clamp(0.0, 1.0);
        let c = full.center() - vec2(0.0, 20.0);
        logo::paint(&p, c, 300.0, if self.set.reduce_motion { 1.0 } else { t / 1.0 }, Color32::WHITE.gamma_multiply(a));
        let n = self.visible().count();
        let text = match (first_run, self.loaded) {
            (true, _) if self.scan.found == 0 => format!("Procurando em {}", self.scan.phase),
            (true, _) => format!("{} jogos até agora, procurando em {}", self.scan.found, self.scan.phase),
            (_, false) => "Abrindo a biblioteca".into(),
            _ if n == 0 => "Tudo pronto".into(),
            _ => format!("{n} jogos na sua biblioteca"),
        };
        let ta = ((t - 0.5) / 0.3).clamp(0.0, 1.0) * a;
        p.text(c + vec2(0.0, 112.0), Align2::CENTER_CENTER, text, strong(16.0), Color32::WHITE.gamma_multiply(ta));
        let want = match (first_run, self.loaded, art) {
            (true, ..) => self.scan.current as f32 / self.scan.total.max(1) as f32,
            (_, false, _) => 0.1,
            (_, _, false) => 0.6,
            _ => 1.0,
        };
        let k = ease(&self.ctx, "splash-bar", want, 5.0);
        let b = Rect::from_center_size(c + vec2(0.0, 146.0), vec2(300.0, 6.0));
        p.rect_filled(b, 0.0, Color32::WHITE.gamma_multiply(0.22 * ta));
        p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * k, 6.0)), 0.0, Color32::WHITE.gamma_multiply(ta));
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.events();
        if ctx.input(|i| i.viewport().close_requested()) && self.set.close_to_tray && self._tray.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        // Voltou ao app depois de um bom tempo: confere se algo mudou.
        let focused = ctx.input(|i| i.viewport().focused == Some(true));
        if focused && self.set.auto_rescan_minutes > 0 && self.last_scan.elapsed() > Duration::from_secs(15 * 60) {
            self.start_scan();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let full = ctx.content_rect();
        self.fit_window();
        self.track_window();
        self.art.begin(&ctx);
        self.tint();
        set_look(Look::from(&self.set.look), &self.set.surface, self.set.glass_opacity);
        style(&ctx, self.accent, self.set.reduce_motion);
        ui.set_clip_rect(full);
        self.background(ui, full);

        let loose = floating();
        let (side, main) = if loose {
            let top = full.top() + classic::TOP;
            let side = Rect::from_min_max(pos2(full.left() + 10.0, top), pos2(full.left() + 10.0 + classic::SIDE, full.bottom() - 10.0));
            (side, Rect::from_min_max(pos2(side.right() + 10.0, top), full.max - vec2(10.0, 10.0)))
        } else {
            let side = Rect::from_min_size(full.min, vec2(SIDE, full.height()));
            (side, Rect::from_min_max(pos2(side.right(), full.top()), full.max))
        };
        let typing = ctx.memory(|m| m.focused().is_some());
        let esc = self.modal.is_none() && !typing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !egui::Popup::is_any_open(&ctx);
        if esc || ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            self.go_back();
        }

        let t = if self.set.reduce_motion { 1.0 } else { ((ctx.input(|i| i.time) - self.page_at) / 0.24).clamp(0.0, 1.0) as f32 };
        if t < 1.0 {
            ctx.request_repaint();
        }
        let e = 1.0 - (1.0 - t).powi(3);
        // As páginas com arte no topo passam por baixo da barra de busca.
        let bleed = matches!(self.page, Page::Home | Page::Game(_));
        let view = Rect::from_min_max(pos2(main.left(), main.top() + if bleed || loose { 0.0 } else { TOP }), main.max);
        let mut c = ui.new_child(UiBuilder::new().max_rect(view).id_salt(format!("{:?}", self.page)));
        c.set_clip_rect(view);
        c.set_opacity(e);
        self.scrolled = 0.0;
        match self.page {
            Page::Home => self.home(&mut c),
            Page::Library | Page::Account | Page::Category(_) => self.library(&mut c),
            Page::Categories => self.categories(&mut c),
            Page::Downloads => self.downloads(&mut c),
            Page::Settings => self.settings(&mut c),
            Page::Game(id) => self.game(&mut c, id),
        }
        if loose {
            self.old_sidebar(ui, side);
            self.old_topbar(ui, Rect::from_min_size(full.min, vec2(full.width(), classic::TOP)));
        } else {
            self.sidebar(ui, side);
            self.topbar(ui, Rect::from_min_size(main.min, vec2(main.width(), TOP)));
        }
        self.show_modal();
        self.show_toasts(full);
        self.show_splash(full);
        self.borders(ui, full);
        #[cfg(debug_assertions)]
        self.shoot();
    }

    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        if self.shots.is_some() {
            raw.events.clear();
            raw.events.extend(self.shots_input.pop());
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        logo::BLUE.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        launcher::flush();
        if let Some(p) = &self.place {
            p.save();
        }
    }
}

/// Posição e tamanho da janela, em `window.json` na pasta de dados.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Place {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    max: bool,
}

impl Place {
    fn file() -> std::path::PathBuf {
        crate::core::paths::paths().data.join("window.json")
    }

    fn load() -> Option<Place> {
        let p: Place = serde_json::from_str(&std::fs::read_to_string(Self::file()).ok()?).ok()?;
        [p.x, p.y, p.w, p.h].iter().all(|v| v.is_finite()).then_some(p)
    }

    fn save(&self) {
        if let Ok(s) = serde_json::to_string(self) {
            let _ = std::fs::write(Self::file(), s);
        }
    }
}

fn tray() -> Option<tray_icon::TrayIcon> {
    use tray_icon::{Icon as Image, MouseButton, TrayIconBuilder, TrayIconEvent, menu::*};
    let item = |id: &str, t: &str| MenuItem::with_id(id, t, true, None);
    let menu = Menu::with_items(&[&item("open", "Abrir Vortex Hub"), &item("scan", "Procurar jogos"), &PredefinedMenuItem::separator(), &item("quit", "Sair")]).ok()?;
    let show = || {
        // Uma janela escondida pode não receber quadros: o Windows a mostra primeiro.
        win::show_window();
        events::emit(Event::Show);
    };
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| match e.id.0.as_str() {
        "open" => show(),
        "scan" => scan::start(),
        _ => {
            launcher::flush();
            std::process::exit(0);
        }
    })));
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, .. } = e {
            show();
        }
    }));
    let icon = Image::from_rgba(logo::icon(32), 32, 32).ok()?;
    TrayIconBuilder::new().with_tooltip("Vortex Hub").with_icon(icon).with_menu(Box::new(menu)).with_menu_on_left_click(false).build().ok()
}
