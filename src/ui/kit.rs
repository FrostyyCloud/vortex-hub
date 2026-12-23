//! Peças da interface: fontes, cores, botões, chaves, controles e formatação.
use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Frame, Galley, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
    pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};
use lucide_icons::Icon;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

pub const TEXT: Color32 = Color32::from_rgb(246, 246, 252);
pub const BAD: Color32 = Color32::from_rgb(255, 112, 120);

// ---------------- Estilo ----------------

/// Os três visuais do app. Vale para a interface inteira, por isso fica aqui.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    New,
    Classic,
    Mixed,
}

static LOOK: AtomicU8 = AtomicU8::new(0);
static GLASS: AtomicU32 = AtomicU32::new(0);

pub fn look() -> Look {
    [Look::New, Look::Classic, Look::Mixed][LOOK.load(Relaxed) as usize]
}
/// Antigo e Mesclado dividem a mesma estrutura: painéis soltos de vidro.
pub fn floating() -> bool {
    look() != Look::New
}
pub fn classic() -> bool {
    look() == Look::Classic
}

impl Look {
    pub fn from(s: &str) -> Look {
        match s {
            "new" => Look::New,
            "classic" => Look::Classic,
            _ => Look::Mixed,
        }
    }
}

pub fn by<T>(new: T, old: T) -> T {
    if floating() { old } else { new }
}
pub fn soft() -> Color32 {
    by(Color32::from_rgb(202, 203, 218), Color32::from_rgb(216, 216, 222))
}
pub fn muted() -> Color32 {
    by(Color32::from_rgb(154, 156, 178), Color32::from_rgb(178, 178, 186))
}
pub fn base() -> Color32 {
    by(Color32::from_rgb(8, 9, 20), Color32::from_rgb(6, 6, 8))
}
/// Fundo de menus, janelas e avisos.
pub fn pop() -> Color32 {
    by(Color32::from_rgb(20, 21, 38), Color32::from_rgb(34, 34, 38))
}
/// Raio dos controles: quase reto no visual novo, como os blocos da marca.
pub fn rad() -> f32 {
    by(7.0, 10.0)
}

// ---------------- Fontes ----------------

pub fn install_fonts(ctx: &Context) {
    let mut f = FontDefinitions::default();
    f.font_data.insert("display".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/bricolage-bold.ttf"))));
    f.font_data.insert("title".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/bricolage-medium.ttf"))));
    f.font_data.insert("icons".into(), Arc::new(FontData::from_static(lucide_icons::LUCIDE_FONT_BYTES)));
    let dir = crate::core::win::windows_dir().join("Fonts");
    let mut have = vec![];
    for (name, file) in [("body", "segoeui.ttf"), ("strong", "seguisb.ttf"), ("symbols", "seguisym.ttf")] {
        if let Ok(b) = std::fs::read(dir.join(file)) {
            f.font_data.insert(name.into(), Arc::new(FontData::from_owned(b)));
            have.push(name);
        }
    }
    // A fonte variável do Windows 11, com os mesmos pesos do visual antigo.
    if let Ok(b) = std::fs::read(dir.join("SegUIVar.ttf")) {
        let b: &'static [u8] = b.leak();
        for (name, weight) in [("vbody", 400.0), ("vstrong", 600.0)] {
            let mut d = FontData::from_static(b);
            d.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight), (b"opsz", 24.0)]);
            f.font_data.insert(name.into(), Arc::new(d));
            have.push(name);
        }
    }
    f.font_data.insert("cond".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/bricolage-cond.ttf"))));
    let defaults = f.families[&FontFamily::Proportional].clone();
    let chain = |first: &str| -> Vec<String> {
        let mut v = vec![first.to_string()];
        v.extend(have.iter().filter(|n| **n != first && !n.ends_with("strong") && **n != "vbody").map(|n| n.to_string()));
        v.extend(defaults.iter().cloned());
        v
    };
    let name = |n: &str| FontFamily::Name(n.into());
    f.families.insert(name("display"), chain("display"));
    f.families.insert(name("title"), chain("title"));
    f.families.insert(name("icons"), vec!["icons".into()]);
    f.families.insert(name("strong"), chain(if have.contains(&"strong") { "strong" } else { "title" }));
    let pick = |n: &'static str, other: &'static str| if have.contains(&n) { n } else if have.contains(&other) { other } else { "title" };
    f.families.insert(name("cond"), chain("cond"));
    f.families.insert(name("vbody"), chain(pick("vbody", "body")));
    f.families.insert(name("vstrong"), chain(pick("vstrong", "strong")));
    if have.contains(&"body") {
        f.families.insert(FontFamily::Proportional, chain("body"));
    }
    ctx.set_fonts(f);
}

pub fn body(s: f32) -> FontId {
    if floating() { named(s, "vbody") } else { FontId::new(s, FontFamily::Proportional) }
}
fn named(s: f32, n: &str) -> FontId {
    FontId::new(s, FontFamily::Name(n.into()))
}
pub fn strong(s: f32) -> FontId {
    named(s, by("strong", "vstrong"))
}
pub fn title(s: f32) -> FontId {
    named(s, "title")
}
pub fn display(s: f32) -> FontId {
    named(s, "display")
}

/// Título de página: estreito e alto nos visuais com painéis soltos.
pub fn headline(s: f32) -> FontId {
    if floating() { cond(s * 1.3) } else { display(s) }
}
pub fn cond(s: f32) -> FontId {
    named(s, "cond")
}

/// Define o visual e o vidro dos painéis para o próximo quadro.
pub fn set_look(l: Look, surface: &str, opacity: i64) {
    LOOK.store(l as u8, Relaxed);
    let a = 0.18 + opacity as f32 / 100.0 * 0.72;
    let c = match surface {
        "opaque" => Color32::from_rgb(18, 18, 20),
        "liquid" => Color32::from_rgb(20, 20, 23).gamma_multiply(a * 0.5),
        _ => Color32::from_rgb(20, 20, 23).gamma_multiply(a),
    };
    GLASS.store(u32::from_le_bytes(c.to_array()), Relaxed);
}

pub fn style(ctx: &Context, accent: Color32, still: bool) {
    ctx.global_style_mut(|s| {
        s.animation_time = if still { 0.0 } else { 0.12 };
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.override_font_id = Some(body(14.0));
        let mut v = egui::Visuals::dark();
        v.override_text_color = Some(TEXT);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = pop();
        v.window_stroke = Stroke::new(1.0, Color32::from_white_alpha(22));
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.selection.bg_fill = accent.gamma_multiply(0.6);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.popup_shadow = egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(140) };
        s.visuals = v;
    });
}

// ---------------- Texto ----------------

pub fn icon(p: &Painter, c: Pos2, i: Icon, size: f32, color: Color32) {
    // Centraliza pelo desenho, não pela linha de texto: a fonte de ícones tem folga embaixo.
    if classic() && matches!(i, Icon::Play) {
        let s = size * 0.4;
        let pts = vec![c + vec2(-s * 0.72, -s), c + vec2(s * 0.98, 0.0), c + vec2(-s * 0.72, s)];
        p.add(egui::Shape::convex_polygon(pts, color, Stroke::new(1.6, color)));
        return;
    }
    let g = p.layout_no_wrap(char::from(i).to_string(), named(size, "icons"), color);
    p.galley(c - g.mesh_bounds.center().to_vec2(), g, color);
}

/// Texto em uma linha, cortado com reticências quando não couber.
pub fn elide(p: &Painter, s: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    lines(p, s, font, color, width, 1)
}

pub fn lines(p: &Painter, s: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(s.into(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: width.max(1.0), max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    p.layout_job(job)
}

pub fn label(ui: &mut Ui, s: &str, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(s).font(font).color(color)).wrap())
}

// ---------------- Movimento ----------------

/// Aproxima um valor do alvo com desaceleração natural, no ritmo do monitor.
pub fn ease(ctx: &Context, id: impl std::hash::Hash, target: f32, speed: f32) -> f32 {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new();
    id.hash(&mut h);
    let id = Id::unique(("ease", h.finish()));
    let still = ctx.global_style().animation_time <= 0.0;
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let v = ctx.data_mut(|d| {
        let v = d.get_temp_mut_or(id, target);
        let next = if still { target } else { *v + (target - *v) * (1.0 - (-speed * dt).exp()) };
        *v = if (next - target).abs() < 0.001 * target.abs().max(1.0) { target } else { next };
        *v
    });
    if v != target {
        ctx.request_repaint();
    }
    v
}

pub fn hover(r: &Response) -> f32 {
    ease(&r.ctx, ("h", r.id), if r.is_pointer_button_down_on() { 0.7 } else if r.hovered() || r.has_focus() { 1.0 } else { 0.0 }, 16.0)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

pub fn hex(s: &str) -> Option<Color32> {
    Color32::from_hex(s).ok()
}

/// Preto ou branco, o que ler melhor sobre a cor.
pub fn ink(bg: Color32) -> Color32 {
    let l = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if l > 130.0 { Color32::from_rgb(12, 12, 24) } else { Color32::WHITE }
}

pub fn white(a: f32) -> Color32 {
    Color32::from_white_alpha((a * 255.0).clamp(0.0, 255.0) as u8)
}
pub fn black(a: f32) -> Color32 {
    Color32::from_black_alpha((a * 255.0).clamp(0.0, 255.0) as u8)
}

// ---------------- Superfícies ----------------

pub fn shadow(p: &Painter, r: Rect, radius: f32, color: Color32) {
    p.add(egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color }.as_shape(r, radius));
}

/// Sombra só do lado de fora, para não escurecer o vidro por baixo: anéis que se apagam.
fn outer_shadow(p: &Painter, r: Rect, radius: f32) {
    const RINGS: usize = 6;
    const STEPS: usize = 8;
    const N: u32 = 4 * (STEPS as u32 + 1);
    let mut m = egui::Mesh::default();
    for k in 0..=RINGS {
        let t = k as f32 / RINGS as f32;
        let (grow, down) = (26.0 * t, 9.0 * t);
        let color = black(0.26 * (1.0 - t).powi(2));
        let corners = [(r.right_top(), -1.0), (r.right_bottom(), 0.0), (r.left_bottom(), 1.0), (r.left_top(), 2.0)];
        let mid = r.center();
        for (c, turn) in corners {
            let o = c + vec2(if c.x > mid.x { -radius } else { radius }, if c.y > mid.y { -radius } else { radius });
            for s in 0..=STEPS {
                let a = (turn + s as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
                m.colored_vertex(o + vec2(a.cos(), a.sin()) * (radius + grow) + vec2(0.0, down), color);
            }
        }
        if k > 0 {
            let (a, b) = ((k as u32 - 1) * N, k as u32 * N);
            for i in 0..N {
                let n = (i + 1) % N;
                m.add_triangle(a + i, a + n, b + i);
                m.add_triangle(a + n, b + n, b + i);
            }
        }
    }
    p.add(m);
}

fn glass_fill() -> Color32 {
    let [r, g, b, a] = GLASS.load(Relaxed).to_le_bytes();
    Color32::from_rgba_premultiplied(r, g, b, a)
}

/// Superfície de vidro solta sobre o fundo.
pub fn glass(p: &Painter, r: Rect, radius: f32) {
    outer_shadow(p, r, radius);
    p.rect_filled(r, radius, glass_fill());
    p.rect_stroke(r, radius, Stroke::new(1.0, white(0.07)), StrokeKind::Inside);
}

/// Bloco de conteúdo desenhado à mão, no estilo atual.
pub fn slab(p: &Painter, r: Rect) {
    if floating() {
        glass(p, r, 16.0);
    } else {
        p.rect_filled(r, 12.0, black(0.34));
    }
}

/// Painel com conteúdo, na largura disponível.
pub fn panel<T>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> T) -> T {
    if floating() {
        let f = Frame::new().fill(glass_fill()).corner_radius(16).inner_margin(egui::Margin::symmetric(22, 20));
        let out = f.show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
        outer_shadow(ui.painter(), out.response.rect, 16.0);
        ui.painter().rect_stroke(out.response.rect, 16.0, Stroke::new(1.0, white(0.07)), StrokeKind::Inside);
        return out.inner;
    }
    Frame::new()
        .fill(black(0.34))
        .stroke(Stroke::new(1.0, white(0.06)))
        .corner_radius(12)
        .inner_margin(20)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

// ---------------- Controles ----------------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary(Color32),
    Glass,
    Danger,
    /// Jogo aberto agora.
    Live,
}

fn named_button(res: &Response, label: &str) {
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
}

pub fn button(ui: &mut Ui, ic: Option<Icon>, label: &str, kind: Kind) -> Response {
    button_h(ui, ic, label, kind, 36.0)
}

pub fn button_h(ui: &mut Ui, ic: Option<Icon>, label: &str, kind: Kind, h: f32) -> Response {
    let big = h > 42.0;
    let g = ui.painter().layout_no_wrap(label.into(), strong(if big { by(16.0, 15.5) } else { 14.0 }), Color32::PLACEHOLDER);
    let pad = h * 0.45;
    let iw = if ic.is_some() { if big { 28.0 } else { 23.0 } } else { 0.0 };
    let (r, res) = ui.allocate_exact_size(vec2(g.size().x + pad * 2.0 + iw, h), Sense::click());
    let on = ui.is_enabled();
    let t = if on { hover(&res) } else { 0.0 };
    let (bg, fg) = match kind {
        Kind::Primary(a) => (mix(a, Color32::WHITE, t * 0.16), ink(a)),
        // Fundo claro no antigo: botão pequeno escurece em vez de clarear.
        Kind::Glass if classic() && !big => (black(0.24 + 0.1 * t), TEXT),
        Kind::Glass => (white(0.1 + 0.08 * t), TEXT),
        Kind::Live => (Color32::from_rgb(16, 70, 52).gamma_multiply(0.86), Color32::from_rgb(110, 231, 183)),
        Kind::Danger => (BAD.gamma_multiply(0.16 + 0.14 * t), BAD),
    };
    let k = if on { 1.0 } else { 0.45 };
    let p = ui.painter();
    if let Kind::Primary(a) = kind {
        shadow(p, r.shrink(2.0), rad(), a.gamma_multiply(0.35 * t * k));
    }
    p.rect_filled(r, rad(), bg.gamma_multiply(k));
    let x = r.left() + pad;
    if let Some(i) = ic {
        icon(p, pos2(x + 8.0, r.center().y), i, if big { 19.0 } else { 16.0 }, fg.gamma_multiply(k));
    }
    p.galley(pos2(x + iw, r.center().y - g.size().y / 2.0), g, fg.gamma_multiply(k));
    named_button(&res, label);
    if on { res.on_hover_cursor(CursorIcon::PointingHand) } else { res }
}

pub fn icon_button(ui: &mut Ui, i: Icon, tip: &str, size: f32, color: Color32) -> Response {
    let (r, res) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let t = hover(&res);
    ui.painter().rect_filled(r, rad(), white(0.06 + 0.1 * t));
    icon(ui.painter(), r.center(), i, size * 0.46, mix(color, Color32::WHITE, t * 0.4));
    named_button(&res, tip);
    res.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip)
}

/// Opções lado a lado com marcador que desliza.
pub fn segmented<T: PartialEq + Clone>(ui: &mut Ui, id: &str, value: &mut T, opts: &[(T, &str)], accent: Color32) -> bool {
    let gs: Vec<_> = opts.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), strong(13.0), Color32::PLACEHOLDER)).collect();
    let w: f32 = gs.iter().map(|g| g.size().x + 26.0).sum();
    let (r, _) = ui.allocate_exact_size(vec2(w + 6.0, 36.0), Sense::hover());
    ui.painter().rect_filled(r, rad() + 2.0, black(by(0.32, 0.25)));
    // No antigo a opção escolhida é clara e discreta; nos outros leva a cor.
    let (accent, ink_on) = if classic() { (white(0.16), TEXT) } else { (accent, ink(accent)) };
    let mut x = r.left() + 3.0;
    let cells: Vec<Rect> = gs
        .iter()
        .map(|g| {
            let c = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(g.size().x + 26.0, 30.0));
            x = c.right();
            c
        })
        .collect();
    if let Some(i) = opts.iter().position(|(v, _)| v == value) {
        let l = ease(ui.ctx(), (id, "l"), cells[i].left() - r.left(), 18.0);
        let w = ease(ui.ctx(), (id, "w"), cells[i].width(), 18.0);
        ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + l, cells[i].top()), vec2(w, 30.0)), rad(), accent);
    }
    let mut changed = false;
    for (i, g) in gs.into_iter().enumerate() {
        let res = ui.interact(cells[i], ui.scope_id().with((id, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        named_button(&res, opts[i].1);
        if res.clicked() && *value != opts[i].0 {
            *value = opts[i].0.clone();
            changed = true;
        }
        let s = ease(ui.ctx(), (id, "t", i), (*value == opts[i].0) as u8 as f32, 18.0);
        ui.painter().galley(cells[i].center() - g.size() / 2.0, g, mix(mix(muted(), TEXT, hover(&res)), ink_on, s));
    }
    changed
}

pub fn toggle(ui: &mut Ui, on: &mut bool, accent: Color32, label: &str) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if res.clicked() {
        *on = !*on;
    }
    let t = ease(ui.ctx(), ("tg", res.id), *on as u8 as f32, 18.0);
    ui.painter().rect_filled(r, by(6.0, 12.0), mix(white(0.14), accent, t));
    let k = Rect::from_min_size(pos2(r.left() + 4.0 + 20.0 * t, r.top() + 4.0), Vec2::splat(16.0));
    ui.painter().rect_filled(k, by(3.0, 8.0), Color32::WHITE);
    let v = *on;
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, v, label));
    res.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Controle deslizante. Retorna verdadeiro quando o usuário solta.
pub fn slider(ui: &mut Ui, id: &str, v: &mut i64, lo: i64, hi: i64, accent: Color32, unit: &str) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(250.0, 26.0), Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(r.left() + 8.0, r.center().y - 2.0), pos2(r.right() - 66.0, r.center().y + 2.0));
    if let Some(p) = res.interact_pointer_pos() {
        let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *v = (lo as f32 + t * (hi - lo) as f32).round() as i64;
    }
    let t = ease(ui.ctx(), ("sl", id), (*v - lo) as f32 / (hi - lo) as f32, 30.0);
    let x = track.left() + track.width() * t;
    let p = ui.painter();
    p.rect_filled(track, 2.0, white(0.14));
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), 2.0, accent);
    p.rect_filled(Rect::from_center_size(pos2(x, track.center().y), Vec2::splat(14.0 + hover(&res) * 2.0)), by(3.0, 8.0), Color32::WHITE);
    p.text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, format!("{v}{unit}"), body(13.0), soft());
    res.drag_stopped() || res.clicked()
}

pub fn input(ui: &mut Ui, text: &mut String, hint: &str, width: f32, ic: Option<Icon>, password: bool) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let mut inner = r.shrink2(vec2(13.0, 7.0));
    let bg = ui.painter().add(egui::Shape::Noop);
    if let Some(i) = ic {
        icon(ui.painter(), pos2(r.left() + 19.0, r.center().y), i, 15.0, muted());
        inner.min.x += 22.0;
    }
    let edit = TextEdit::singleline(text)
        .id_salt(hint)
        .frame(Frame::NONE)
        .hint_text(egui::RichText::new(hint).color(muted()))
        .font(body(14.0))
        .password(password)
        .desired_width(inner.width());
    let res = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(hint)).add(edit);
    let f = ease(ui.ctx(), ("in", res.id), res.has_focus() as u8 as f32, 16.0);
    ui.painter().set(bg, egui::epaint::RectShape::new(r, rad(), black(0.36), Stroke::new(1.0, white(0.07 + 0.4 * f)), StrokeKind::Inside));
    res
}

/// Texto clicável na cor de destaque.
pub fn link(ui: &mut Ui, text: &str, color: Color32) -> bool {
    let g = ui.painter().layout_no_wrap(text.into(), body(13.0), Color32::PLACEHOLDER);
    let (r, res) = ui.allocate_exact_size(g.size() + vec2(0.0, 6.0), Sense::click());
    ui.painter().galley(r.min + vec2(0.0, 3.0), g, mix(color, Color32::WHITE, 0.15 + 0.4 * hover(&res)));
    named_button(&res, text);
    res.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

// ---------------- Plataformas ----------------

/// Siglas neutras, sem copiar a marca de ninguém.
fn mono(platform: &str) -> &'static str {
    match platform {
        "steam" => "ST",
        "epic" => "EG",
        "ubisoft" => "UB",
        "ea" => "EA",
        "xbox" => "XB",
        "riot" => "RI",
        "rockstar" => "R★",
        "minecraft" => "MC",
        "curseforge" => "CF",
        "modrinth" => "MR",
        "hydra" => "HY",
        _ => "•••",
    }
}

pub fn badge(p: &Painter, c: Pos2, size: f32, platform: &str, alpha: f32) {
    let r = Rect::from_center_size(c, Vec2::splat(size));
    p.rect(r, 6.0, white(0.1 * alpha), Stroke::new(1.0, white(0.08 * alpha)), StrokeKind::Inside);
    p.text(c, Align2::CENTER_CENTER, mono(platform), strong((size * 0.4).max(8.0)), TEXT.gamma_multiply(alpha));
}

/// Etiqueta com fundo; devolve a largura usada.
pub fn chip(p: &Painter, at: Pos2, text: &str, platform: Option<&str>) -> f32 {
    let g = p.layout_no_wrap(text.into(), strong(12.5), TEXT);
    let x = if platform.is_some() { 27.0 } else { 10.0 };
    let r = Rect::from_min_size(at, vec2(g.size().x + x + 10.0, 25.0));
    p.rect_filled(r, 7.0, white(0.14));
    if let Some(s) = platform {
        badge(p, pos2(r.left() + 13.0, r.center().y), 18.0, s, 1.0);
    }
    p.galley(pos2(r.left() + x, r.center().y - g.size().y / 2.0), g, TEXT);
    r.width()
}

pub fn menu_item(ui: &mut Ui, i: Icon, label: &str, color: Color32) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(218.0, 32.0), Sense::click());
    ui.painter().rect_filled(r, 6.0, white(0.1 * hover(&res)));
    icon(ui.painter(), pos2(r.left() + 18.0, r.center().y), i, 15.0, color);
    let g = elide(ui.painter(), label, body(14.0), color, 170.0);
    ui.painter().galley(pos2(r.left() + 36.0, r.center().y - g.size().y / 2.0), g, color);
    named_button(&res, label);
    if res.clicked() {
        ui.close();
    }
    res.clicked()
}

pub fn bar(p: &Painter, r: Rect, t: f32, color: Color32) {
    p.rect_filled(r, 1.5, white(0.13));
    if t > 0.0 {
        p.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * t.min(1.0), r.height())), 1.5, color);
    }
}

/// Barra sem valor conhecido: um trecho que percorre o trilho.
pub fn busy_bar(ui: &Ui, r: Rect, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let w = r.width() * 0.3;
    bar(ui.painter(), r, 0.0, color);
    let x = r.left() - w + (r.width() + w) * (t * 0.55).fract();
    let seg = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height())).intersect(r);
    if seg.width() > 1.0 {
        ui.painter().rect_filled(seg, 1.5, color);
    }
    ui.ctx().request_repaint();
}

// ---------------- Formatos ----------------

pub fn playtime(sec: i64) -> String {
    match (sec / 3600, sec % 3600 / 60) {
        _ if sec <= 0 => "Nunca jogado".into(),
        (0, 0) => "Menos de 1 min".into(),
        (0, m) => format!("{m} min"),
        (h, m) if h < 10 && m > 0 => format!("{h} h {m} min"),
        (h, _) => format!("{} h", thousands(h)),
    }
}

pub fn thousands(n: i64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

pub fn bytes(n: f64) -> String {
    let (mut v, mut i) = (n, 0);
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    let u = ["B", "KB", "MB", "GB", "TB"][i];
    if i < 2 || v >= 100.0 { format!("{v:.0} {u}") } else { format!("{v:.1} {u}").replace('.', ",") }
}

pub fn eta(s: i64) -> String {
    match (s / 3600, s % 3600 / 60) {
        (0, 0) => format!("{s} s"),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

pub fn ago(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    let Some(d) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let min = (Local::now() - d).num_minutes();
    let days = (Local::now().date_naive() - d.date_naive()).num_days();
    match (days, min) {
        (_, m) if m < 2 => "agora há pouco".into(),
        (_, m) if m < 60 => format!("há {m} min"),
        (0, m) => format!("há {} h", m / 60),
        (1, _) => "ontem".into(),
        (n, _) if n < 7 => format!("há {n} dias"),
        (n, _) if n < 14 => "há 1 semana".into(),
        (n, _) if n < 60 => format!("há {} semanas", n / 7),
        _ => d.format("%d/%m/%Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(playtime(5220), "1 h 27 min");
        assert_eq!(playtime(1_507_260 * 4), "1.674 h");
        assert_eq!(bytes(1.5 * 1024.0 * 1024.0 * 1024.0), "1,5 GB");
        assert_eq!(eta(3700), "1 h 01 min");
    }
}
