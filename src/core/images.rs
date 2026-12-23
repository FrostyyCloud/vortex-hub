//! Artes: download validado, miniaturas, desfoque e cor dominante.
use super::db::{all, one, run, tx};
use super::paths::{is_inside, normalize, paths};
use super::{net, now, win};
use anyhow::{bail, Context, Result};
use image::{imageops::FilterType, DynamicImage, GenericImageView, ImageFormat, ImageReader};
use rusqlite::params;
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 25 * 1024 * 1024;
const STORED: &str = "vortex://data/";

pub fn check_kind(k: &str) -> Result<&str> {
    if !["hero", "cover", "logo", "icon", "background"].contains(&k) {
        bail!("Tipo de imagem inválido");
    }
    Ok(k)
}

// ---------------- Endereços ----------------

/// Forma gravada para um arquivo da pasta de dados (a mesma da versão 1).
fn to_stored(file: &Path) -> String {
    let (root, f) = (win::s(&paths().data), win::s(file));
    let rel = f.get(root.len()..).unwrap_or("").trim_start_matches('\\');
    format!("{STORED}{}", rel.split('\\').map(|s| urlencoding::encode(s).into_owned()).collect::<Vec<_>>().join("/"))
}

/// Aceita só imagens guardadas pelo próprio app.
pub fn stored(u: &str) -> Option<String> {
    resolve(u).map(|_| u.to_string())
}

/// Arquivo de um endereço gravado. Só vale dentro das pastas de imagens.
pub fn resolve(u: &str) -> Option<PathBuf> {
    let mut p = paths().data.clone();
    for seg in u.strip_prefix(STORED)?.split('/') {
        p.push(urlencoding::decode(seg).ok()?.as_ref());
    }
    let p = normalize(&p);
    (is_inside(&paths().images, &p) || is_inside(&paths().custom, &p)).then_some(p)
}

pub fn load(p: &Path) -> Result<DynamicImage> {
    let mut r = ImageReader::open(p)?.with_guessed_format()?;
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(12_000);
    lim.max_image_height = Some(12_000);
    r.limits(lim);
    Ok(r.decode()?)
}

/// Imagem pronta para a tela: lê a miniatura guardada, ou cria na primeira vez.
pub fn sized(src: &Path, width: u32) -> Result<DynamicImage> {
    load(&thumb(src, width).unwrap_or_else(|_| src.to_path_buf()))
}

/// Versão bem desfocada e pequena, usada como fundo: a placa de vídeo suaviza ao ampliar.
pub fn backdrop(src: &Path, sigma: f32) -> Result<DynamicImage> {
    let small = load(src)?.resize_to_fill(192, 108, FilterType::Triangle);
    Ok(if sigma > 0.2 { small.blur(sigma) } else { small })
}

/// Gera a miniatura uma única vez. Animações e formatos não suportados voltam ao original.
fn thumb(src: &Path, w: u32) -> Result<PathBuf> {
    let ext = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if ["gif", "ico", "avif"].contains(&ext.as_str()) {
        bail!("sem miniatura");
    }
    let id = win::base(src.parent().unwrap_or(Path::new("")));
    let stem = format!("{id}-{}-{w}", win::base(src).replace('.', "_"));
    for e in ["jpg", "png"] {
        let p = paths().thumbs.join(format!("{stem}.{e}"));
        if p.is_file() {
            return Ok(p);
        }
    }
    let img = load(src)?;
    if img.width() <= w {
        bail!("já é pequena");
    }
    let h = (img.height() as u64 * w as u64 / img.width() as u64).max(1) as u32;
    let alpha = img.color().has_alpha() && img.pixels().any(|(_, _, p)| p.0[3] < 250);
    let small = img.resize_exact(w, h, FilterType::CatmullRom);
    let (name, buf) = if alpha {
        let mut b = std::io::Cursor::new(vec![]);
        small.write_to(&mut b, ImageFormat::Png)?;
        (format!("{stem}.png"), b.into_inner())
    } else {
        let mut b = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 88).encode_image(&small.to_rgb8())?;
        (format!("{stem}.jpg"), b)
    };
    let out = paths().thumbs.join(name);
    write_atomic(&out, &buf)?;
    Ok(out)
}

fn write_atomic(p: &Path, b: &[u8]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let tmp = p.with_extension(format!("tmp{}", N.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&tmp, b)?;
    std::fs::rename(&tmp, p)?;
    Ok(())
}

// ---------------- Cor ----------------

fn hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-4 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn to_hex(h: f32, s: f32, l: f32) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let u = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", u(r), u(g), u(b))
}

/// Cor mais presente entre as vivas, clareada para funcionar como destaque em fundo escuro.
/// Artes em preto e branco não têm cor: devolve `None`.
fn dominant(img: &DynamicImage) -> Option<String> {
    const BINS: usize = 24;
    let mut acc = [[0f32; 4]; BINS]; // peso, seno, cosseno, saturação
    let small = img.thumbnail(64, 64).to_rgba8();
    let total = small.pixels().len() as f32;
    for p in small.pixels() {
        let [r, g, b, a] = p.0.map(|v| v as f32 / 255.0);
        let (h, s, l) = hsl(r, g, b);
        if a < 0.5 || s < 0.2 || !(0.12..=0.92).contains(&l) {
            continue;
        }
        let w = s * (1.0 - (2.0 * l - 1.0).abs()).sqrt();
        let e = &mut acc[(h / 360.0 * BINS as f32) as usize % BINS];
        let rad = h.to_radians();
        e[0] += w;
        e[1] += w * rad.sin();
        e[2] += w * rad.cos();
        e[3] += w * s;
    }
    let best = (0..BINS).max_by(|a, b| {
        let near = |i: usize| acc[i][0] + 0.5 * (acc[(i + 1) % BINS][0] + acc[(i + BINS - 1) % BINS][0]);
        near(*a).total_cmp(&near(*b))
    })?;
    let [w, sin, cos, sat] = acc[best];
    if w < total * 0.015 {
        return None;
    }
    let h = sin.atan2(cos).to_degrees().rem_euclid(360.0);
    let s = (sat / w).clamp(0.5, 0.85);
    // Azuis e roxos parecem mais escuros na mesma luminosidade.
    let l = if (215.0..300.0).contains(&h) { 0.73 } else if (40.0..190.0).contains(&h) { 0.6 } else { 0.66 };
    Some(to_hex(h, s, l))
}

/// Luminância média (0 a 1), para ajustar o escurecimento do fundo.
pub fn luminance(img: &DynamicImage) -> f32 {
    let img = img.thumbnail(48, 48).to_rgb8();
    let lin = |v: u8| (v as f32 / 255.0).powf(2.2);
    let sum: f32 = img.pixels().map(|p| 0.2126 * lin(p.0[0]) + 0.7152 * lin(p.0[1]) + 0.0722 * lin(p.0[2])).sum();
    (sum / img.pixels().len().max(1) as f32).powf(1.0 / 2.2)
}

/// Calcula a cor das artes que ainda não têm (bibliotecas vindas da versão 1). Texto vazio = sem cor.
pub fn backfill_colors() -> Result<usize> {
    let rows = all("SELECT id, path FROM images WHERE active = 1 AND kind IN ('cover', 'hero') AND color IS NULL", [], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    for (id, path) in &rows {
        let c = load(Path::new(path)).ok().and_then(|i| dominant(&i)).unwrap_or_default();
        run("UPDATE images SET color = ? WHERE id = ?", params![c, id])?;
    }
    Ok(rows.len())
}

// ---------------- Entrada de imagens ----------------

/// Formato pela assinatura do arquivo, nunca pela extensão ou pelo que o servidor diz.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.len() < 12 {
        return None;
    }
    Some(match b {
        _ if b.starts_with(&[0xff, 0xd8]) => "jpg",
        _ if b.starts_with(&[0x89, b'P', b'N', b'G']) => "png",
        _ if b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" => "webp",
        _ if b.starts_with(b"GIF") => "gif",
        _ if b.starts_with(&[0, 0, 1, 0]) => "ico",
        _ if b.starts_with(b"BM") => "bmp",
        _ if &b[4..12] == b"ftypavif" || &b[4..12] == b"ftypavis" => "avif",
        _ => return None,
    })
}

fn store(game: i64, kind: &str, data: &[u8], source: &str, custom: bool) -> Result<()> {
    let ext = sniff(data).context("O arquivo não é uma imagem válida")?;
    let dir = if custom { &paths().custom } else { &paths().images }.join(game.to_string());
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{kind}-{}.{ext}", now()));
    write_atomic(&file, data)?;
    let color = matches!(kind, "cover" | "hero").then(|| load(&file).ok().and_then(|i| dominant(&i)).unwrap_or_default());
    tx(|_| {
        run("UPDATE images SET active = 0 WHERE game_id = ? AND kind = ?", params![game, kind])?;
        run(
            "INSERT INTO images (game_id, kind, path, source, active, created_at, color) VALUES (?, ?, ?, ?, 1, ?, ?)",
            params![game, kind, win::s(&file), source, now(), color],
        )?;
        Ok(())
    })
}

pub fn has(game: i64, kind: &str) -> bool {
    one::<i64>("SELECT 1 FROM images WHERE game_id = ? AND kind = ? AND active = 1", params![game, kind]).ok().flatten().is_some()
}

pub fn save_from_url(game: i64, kind: &str, url: &str, source: &str) -> Result<()> {
    if !url.starts_with("https://") {
        bail!("Somente endereços https são permitidos");
    }
    let (b, _) = net::bytes(url, MAX_BYTES)?;
    store(game, kind, &b, source, false)
}

/// Copia uma imagem local (do computador ou do cache da plataforma) para a pasta do Vortex.
pub fn save_from_file(game: i64, kind: &str, src: &Path, source: &str, custom: bool) -> Result<()> {
    store(game, kind, &read_image(src)?, source, custom)
}

pub fn save_bytes(game: i64, kind: &str, b: &[u8]) -> Result<()> {
    store(game, kind, b, "custom", true)
}

fn read_image(src: &Path) -> Result<Vec<u8>> {
    if std::fs::metadata(src)?.len() > MAX_BYTES {
        bail!("Imagem grande demais");
    }
    let b = std::fs::read(src)?;
    sniff(&b).context("O arquivo não é uma imagem válida")?;
    Ok(b)
}

pub fn import_background(src: &Path) -> Result<String> {
    let b = read_image(src)?;
    let dir = paths().custom.join("background");
    std::fs::create_dir_all(&dir)?;
    let f = dir.join(format!("bg-{}.{}", now(), sniff(&b).unwrap_or("jpg")));
    write_atomic(&f, &b)?;
    Ok(to_stored(&f))
}

// ---------------- Histórico ----------------

#[derive(Clone, Debug)]
pub struct Saved {
    pub id: i64,
    pub kind: String,
    pub path: String,
    pub active: bool,
}

pub fn history(game: i64) -> Result<Vec<Saved>> {
    all("SELECT id, kind, path, active FROM images WHERE game_id = ? ORDER BY created_at DESC", [game], |r| {
        Ok(Saved { id: r.get(0)?, kind: r.get(1)?, path: r.get(2)?, active: r.get(3)? })
    })
}

fn activate(game: i64, kind: &str, id: Option<i64>) -> Result<()> {
    tx(|_| {
        run("UPDATE images SET active = 0 WHERE game_id = ? AND kind = ?", params![game, kind])?;
        if let Some(i) = id {
            run("UPDATE images SET active = 1 WHERE id = ?", [i])?;
        }
        Ok(())
    })
}

pub fn restore(game: i64, kind: &str, hist: i64) -> Result<()> {
    let ok: Option<i64> = one("SELECT id FROM images WHERE id = ? AND game_id = ? AND kind = ?", params![hist, game, kind])?;
    activate(game, kind, Some(ok.context("Imagem não encontrada no histórico")?))
}

/// Volta para a primeira imagem automática, ou nenhuma.
pub fn reset(game: i64, kind: &str) -> Result<()> {
    let first = one(
        "SELECT id FROM images WHERE game_id = ? AND kind = ? AND source NOT IN ('custom', 'steamgriddb') ORDER BY created_at LIMIT 1",
        params![game, kind],
    )?;
    activate(game, kind, first)
}

/// Apaga artes baixadas e miniaturas; as personalizadas ficam.
pub fn clear_cache() -> Result<()> {
    for d in [&paths().images, &paths().thumbs] {
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d)?;
    }
    let ids = all("SELECT id, path FROM images", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    tx(|_| {
        ids.iter().filter(|(_, p)| is_inside(&paths().images, p)).try_for_each(|(id, _)| run("DELETE FROM images WHERE id = ?", [id]).map(drop))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn stored_paths_stay_in_image_folders() {
        assert!(resolve("vortex://data/vortex.db").is_none());
        assert!(resolve("vortex://data/cache/images/%2e%2e/%2e%2e/logs/a.png").is_none());
        assert!(resolve("http://exemplo/a.png").is_none());
        let p = resolve("vortex://data/custom/a%20b/cover-1.jpg").unwrap();
        assert_eq!(to_stored(&p), "vortex://data/custom/a%20b/cover-1.jpg");
    }

    #[test]
    fn color_ignores_gray_and_finds_hue() {
        let gray = DynamicImage::ImageRgb8(RgbImage::from_pixel(32, 32, Rgb([90, 90, 92])));
        assert_eq!(dominant(&gray), None);
        let red = DynamicImage::ImageRgb8(RgbImage::from_fn(32, 32, |x, _| if x < 8 { Rgb([200, 20, 20]) } else { Rgb([12, 12, 12]) }));
        let c = dominant(&red).unwrap();
        let v = |i: usize| u8::from_str_radix(&c[i..i + 2], 16).unwrap();
        assert!(v(1) > v(3) + 60 && v(1) > v(5) + 60, "{c}");
    }
}
