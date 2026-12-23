//! Artes na tela: decodifica em segundo plano e envia à placa de vídeo aos poucos, sem travar.
use crate::core::{events, images, net};
use egui::{Color32, ColorImage, CornerRadius, Painter, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2, epaint::RectShape, pos2};
use image::DynamicImage;
use parking_lot::{Condvar, Mutex};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    /// Arquivo ou endereço https, na largura pedida.
    Image(String, u32),
    /// Fundo desfocado (sigma × 10).
    Blur(String, u32),
    /// Versão em preto e branco, para jogos que ainda não estão no PC.
    Gray(String, u32),
}

struct Ready {
    key: Key,
    img: Option<ColorImage>,
    luma: f32,
    flat: bool,
}

#[derive(Default)]
struct Shared {
    jobs: Mutex<Vec<Key>>,
    wake: Condvar,
    done: Mutex<Vec<Ready>>,
}

struct Slot {
    tex: Option<TextureHandle>,
    luma: f32,
    flat: bool,
    born: f64,
    used: u64,
}

pub struct Art {
    shared: Arc<Shared>,
    slots: HashMap<Key, Slot>,
    frame: u64,
    now: f64,
    pub fade: TextureHandle,
    /// Escurecimentos prontos: banner antigo, página do jogo e bordas do fundo.
    pub scrim: TextureHandle,
    pub scrim_game: TextureHandle,
    pub vignette: TextureHandle,
}

#[derive(Clone)]
pub struct Pic {
    pub tex: TextureHandle,
    pub alpha: f32,
    pub luma: f32,
    /// Arte de uma cor só: precisa do nome ou da logo por cima.
    pub flat: bool,
}

impl Art {
    pub fn new(ctx: &egui::Context) -> Self {
        let shared = Arc::new(Shared::default());
        for _ in 0..4 {
            let s = shared.clone();
            std::thread::spawn(move || worker(&s));
        }
        // Degradê vertical suave (curva em S), usado sobre artes com cantos arredondados.
        let ramp: Vec<Color32> = (0..64)
            .map(|i| {
                let t = i as f32 / 63.0;
                Color32::from_white_alpha((t * t * (3.0 - 2.0 * t) * 255.0) as u8)
            })
            .collect();
        let fade = ctx.load_texture("fade", ColorImage::new([1, 64], ramp), TextureOptions::LINEAR);
        let map = |name: &str, f: fn(f32, f32) -> f32| {
            let px = (0..64 * 64).map(|i| Color32::from_white_alpha((f((i % 64) as f32 / 63.0, (i / 64) as f32 / 63.0).clamp(0.0, 1.0) * 255.0) as u8)).collect();
            ctx.load_texture(name, ColorImage::new([64, 64], px), TextureOptions::LINEAR)
        };
        let scrim = map("scrim", |u, v| {
            let l = if u < 0.35 { 0.88 - 0.33 * u / 0.35 } else { 0.55 * (1.0 - (u - 0.35) / 0.3).max(0.0) };
            let b = 0.75 * (1.0 - (1.0 - v) / 0.45).max(0.0);
            1.0 - (1.0 - l) * (1.0 - b)
        });
        let scrim_game = map("scrim-game", |u, v| {
            let up = 1.0 - v;
            let b = if up < 0.4 { 0.95 - 0.4 * up / 0.4 } else { 0.05 + 0.5 * (1.0 - (up - 0.4) / 0.35).max(0.0) };
            let l = 0.6 * (1.0 - u / 0.6).max(0.0);
            1.0 - (1.0 - l) * (1.0 - b)
        });
        let vignette = map("vignette", |u, v| 0.55 * ((((u - 0.5) / 1.2).hypot((v - 0.3) / 0.9) - 0.4) / 0.6).max(0.0));
        Art { shared, slots: HashMap::new(), frame: 0, now: 0.0, fade, scrim, scrim_game, vignette }
    }

    pub fn begin(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        self.now = ctx.input(|i| i.time);
        let batch: Vec<Ready> = {
            let mut d = self.shared.done.lock();
            let n = d.len().min(6);
            d.drain(..n).collect()
        };
        if batch.len() == 6 {
            ctx.request_repaint();
        }
        for r in batch {
            let tex = r.img.map(|i| ctx.load_texture("arte", i, TextureOptions::LINEAR));
            if let Some(s) = self.slots.get_mut(&r.key) {
                (s.tex, s.luma, s.flat, s.born) = (tex, r.luma, r.flat, self.now);
            }
        }
        if self.slots.len() > 260 {
            let old = self.frame.saturating_sub(400);
            self.slots.retain(|_, s| s.used > old);
        }
    }

    pub fn get(&mut self, key: Key, ctx: &egui::Context) -> Option<Pic> {
        let (frame, now) = (self.frame, self.now);
        let shared = &self.shared;
        let s = self.slots.entry(key).or_insert_with_key(|k| {
            shared.jobs.lock().push(k.clone());
            shared.wake.notify_one();
            Slot { tex: None, luma: 0.0, flat: false, born: now, used: frame }
        });
        s.used = frame;
        let tex = s.tex.clone()?;
        let alpha = ((now - s.born) / 0.28).clamp(0.0, 1.0) as f32;
        if alpha < 1.0 {
            ctx.request_repaint();
        }
        Some(Pic { tex, alpha, luma: s.luma, flat: s.flat })
    }

    pub fn image(&mut self, src: &str, width: f32, ctx: &egui::Context) -> Option<Pic> {
        self.get(Key::Image(src.into(), step(width, ctx)), ctx)
    }

    pub fn gray(&mut self, src: &str, width: f32, ctx: &egui::Context) -> Option<Pic> {
        self.get(Key::Gray(src.into(), step(width, ctx)), ctx)
    }
}

/// Larguras em degraus: evita criar uma miniatura nova a cada pixel de diferença.
fn step(width: f32, ctx: &egui::Context) -> u32 {
    let want = width * ctx.pixels_per_point();
    [160, 260, 380, 560, 900, 1400, 1920].into_iter().find(|w| *w as f32 >= want * 0.95).unwrap_or(1920)
}

fn worker(s: &Shared) {
    loop {
        let key = {
            let mut j = s.jobs.lock();
            while j.is_empty() {
                s.wake.wait(&mut j);
            }
            // O último pedido é o que está na tela agora.
            j.pop().unwrap()
        };
        let img = std::panic::catch_unwind(|| load(&key)).ok().and_then(Result::ok);
        let luma = img.as_ref().map_or(0.0, images::luminance);
        let flat = img.as_ref().is_some_and(is_flat);
        let img = img.map(|i| {
            let i = i.into_rgba8();
            ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)
        });
        s.done.lock().push(Ready { key, img, luma, flat });
        events::wake();
    }
}

fn is_flat(i: &DynamicImage) -> bool {
    let t = i.thumbnail_exact(12, 12).into_rgb8();
    (0..3).all(|c| {
        let (lo, hi) = t.pixels().fold((255, 0), |(a, b), p| (p[c].min(a), p[c].max(b)));
        hi - lo < 14
    })
}

fn load(key: &Key) -> anyhow::Result<DynamicImage> {
    match key {
        Key::Image(u, w) if u.starts_with("https://") => {
            let i = image::load_from_memory(&net::bytes(u, 25 << 20)?.0)?;
            Ok(if i.width() > *w { i.resize(*w, u32::MAX, image::imageops::FilterType::Triangle) } else { i })
        }
        Key::Image(p, w) => images::sized(Path::new(p), *w),
        Key::Gray(p, w) => Ok(load(&Key::Image(p.clone(), *w))?.grayscale()),
        Key::Blur(p, s) => images::backdrop(Path::new(p), *s as f32 / 10.0),
    }
}

/// Recorte da textura para preencher `rect` sem distorcer.
pub fn cover_uv(tex: Vec2, rect: Vec2) -> Rect {
    let (a, b) = (tex.x / tex.y.max(1.0), rect.x / rect.y.max(1.0));
    if a > b {
        let w = b / a;
        Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
    } else {
        let h = a / b;
        // Mantém um pouco mais do topo: é onde ficam os rostos e títulos.
        let top = (1.0 - h) * 0.35;
        Rect::from_min_max(pos2(0.0, top), pos2(1.0, top + h))
    }
}

pub fn cover(p: &Painter, rect: Rect, radius: impl Into<CornerRadius>, pic: &Pic, alpha: f32) {
    let uv = cover_uv(pic.tex.resolution_vec2(), rect.size());
    textured(p, rect, radius, &pic.tex, uv, Color32::WHITE.gamma_multiply(alpha * pic.alpha));
}

pub fn textured(p: &Painter, rect: Rect, radius: impl Into<CornerRadius>, tex: &TextureHandle, uv: Rect, tint: Color32) {
    p.add(RectShape::new(rect, radius, tint, Stroke::NONE, StrokeKind::Inside).with_texture(tex.id(), uv));
}

/// Imagem inteira dentro de `rect`, alinhada à esquerda e embaixo (logos).
pub fn contain(p: &Painter, rect: Rect, pic: &Pic, alpha: f32) {
    let s = fit(rect, pic);
    let r = Rect::from_min_size(pos2(rect.left(), rect.bottom() - s.y), s);
    whole(p, r, pic, alpha);
}

/// Imagem inteira no meio de `rect`.
pub fn center(p: &Painter, rect: Rect, pic: &Pic, alpha: f32) {
    whole(p, Rect::from_center_size(rect.center(), fit(rect, pic)), pic, alpha);
}

fn fit(rect: Rect, pic: &Pic) -> Vec2 {
    let s = pic.tex.resolution_vec2();
    s * (rect.width() / s.x).min(rect.height() / s.y)
}

fn whole(p: &Painter, r: Rect, pic: &Pic, alpha: f32) {
    p.image(pic.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha * pic.alpha));
}

/// Arte larga que some aos poucos na base e escurece à esquerda, onde fica o texto.
pub fn dissolve(p: &Painter, rect: Rect, pic: &Pic, alpha: f32) {
    let uv = cover_uv(pic.tex.resolution_vec2(), rect.size());
    let mut m = egui::Mesh::with_texture(pic.tex.id());
    const ROWS: u32 = 28;
    const COLS: u32 = 12;
    for y in 0..=ROWS {
        for x in 0..=COLS {
            let (u, v) = (x as f32 / COLS as f32, y as f32 / ROWS as f32);
            let s = |a: f32, b: f32, t: f32| {
                let t = ((t - a) / (b - a)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let a = (1.0 - s(0.35, 1.0, v)) * alpha * pic.alpha;
            // Escurece também o topo, atrás da busca e dos botões da janela.
            let light = (0.42 + 0.58 * s(0.0, 0.62, u)) * (0.5 + 0.5 * s(0.0, 0.26, v));
            let c = Color32::from_gray((light * 255.0) as u8).gamma_multiply(a);
            m.vertices.push(egui::epaint::Vertex { pos: rect.lerp_inside(egui::vec2(u, v)), uv: uv.lerp_inside(egui::vec2(u, v)), color: c });
            if x < COLS && y < ROWS {
                let i = y * (COLS + 1) + x;
                m.add_triangle(i, i + 1, i + COLS + 1);
                m.add_triangle(i + 1, i + COLS + 2, i + COLS + 1);
            }
        }
    }
    p.add(m);
}
