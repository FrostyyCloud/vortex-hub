//! Marca: blocos brancos sobre azul puro, em uma malha de 9 x 3 unidades.
use egui::{Color32, Painter, Pos2, Rect, vec2};

pub const BLUE: Color32 = Color32::from_rgb(0, 0, 255);
const W: f32 = 478.0;
const H: f32 = 159.0;

/// (x, y, largura, altura, ordem de entrada)
const BLOCKS: [(f32, f32, f32, f32, f32); 8] = [
    (0.0, 0.0, 53.0, 53.0, 0.0),
    (0.0, 106.0, 53.0, 53.0, 0.5),
    (88.5, 0.0, 53.0, 159.0, 1.2),
    (177.0, 0.0, 53.0, 159.0, 2.0),
    (265.5, 0.0, 53.5, 53.0, 2.8),
    (265.5, 106.0, 53.5, 53.0, 3.2),
    (319.0, 53.0, 159.0, 53.0, 4.0),
    (372.0, 0.0, 53.0, 159.0, 4.6),
];

/// `progress` de 0 a 1 faz os blocos entrarem em sequência, cada um crescendo na vertical.
pub fn paint(p: &Painter, center: Pos2, width: f32, progress: f32, color: Color32) {
    let k = width / W;
    let origin = center - vec2(W, H) * k / 2.0;
    for (x, y, w, h, order) in BLOCKS {
        let t = (progress * 6.0 - order).clamp(0.0, 1.0);
        let t = 1.0 - (1.0 - t).powi(3);
        if t <= 0.0 {
            continue;
        }
        let c = origin + vec2(x + w / 2.0, y + h / 2.0) * k;
        // O braço horizontal da cruz cresce para os lados; o resto, para cima e para baixo.
        let size = if w > h { vec2(w * t, h) } else { vec2(w, h * t) } * k;
        p.rect_filled(Rect::from_center_size(c, size), 0.0, color);
    }
}

/// Ícone do app em pixels (janela, bandeja e arquivo .ico).
pub fn icon(size: u32) -> Vec<u8> {
    const Q: u32 = 8;
    let n = size as f32;
    // Em tamanhos pequenos a marca ocupa quase toda a largura, para continuar legível.
    let width = if size <= 32 { 0.9 } else { 0.72 } * n;
    let k = width / W;
    let (ox, oy) = ((n - W * k) / 2.0, (n - H * k) / 2.0);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut white, mut inside) = (0, 0);
            for i in 0..Q * Q {
                let px = x as f32 + ((i % Q) as f32 + 0.5) / Q as f32;
                let py = y as f32 + ((i / Q) as f32 + 0.5) / Q as f32;
                let r = n * 0.18;
                let (dx, dy) = ((px - n / 2.0).abs() - (n / 2.0 - r), (py - n / 2.0).abs() - (n / 2.0 - r));
                if dx.max(0.0).hypot(dy.max(0.0)) > r {
                    continue;
                }
                inside += 1;
                let (u, v) = ((px - ox) / k, (py - oy) / k);
                white += BLOCKS.iter().any(|b| u >= b.0 && u < b.0 + b.2 && v >= b.1 && v < b.1 + b.3) as u32;
            }
            let c = (white * 255 / inside.max(1)) as u8;
            out.extend([c, c, 255, (inside * 255 / (Q * Q)) as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// Regrava os ícones do projeto: `cargo test make_icon -- --ignored`
    #[test]
    #[ignore]
    fn make_icon() {
        use image::codecs::ico::{IcoEncoder, IcoFrame};
        let png = |n| image::RgbaImage::from_raw(n, n, super::icon(n)).unwrap();
        png(512).save("assets/vortex.png").unwrap();
        let sizes = [16u32, 24, 32, 48, 64, 128, 256];
        let frames: Vec<_> = sizes.iter().map(|n| IcoFrame::as_png(&png(*n), *n, *n, image::ExtendedColorType::Rgba8).unwrap()).collect();
        IcoEncoder::new(std::fs::File::create("assets/vortex.ico").unwrap()).encode_images(&frames).unwrap();
    }
}
