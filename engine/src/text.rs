//! Текст из пикселей 5×7, как в мультике: объёмные буквы, облачка с репликами и маркировка микросхем.
use crate::{glb::{Glb, Material, Part}, models::hex, world::{Mesh, SCALE}};
use glam::{Mat4, Vec2, Vec3};
use std::collections::BTreeMap;

/// Строки сверху вниз, старший из пяти битов — левый
const FONT: [(char, [u8; 7]); 45] = [
    ('!', [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04]), ('#', [0x0a, 0x0a, 0x1f, 0x0a, 0x1f, 0x0a, 0x0a]), ('+', [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00]),
    (',', [0x00, 0x00, 0x00, 0x00, 0x06, 0x06, 0x04]), ('-', [0x00, 0x00, 0x00, 0x0e, 0x00, 0x00, 0x00]), ('.', [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c]),
    ('/', [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10]), ('0', [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e]), ('1', [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e]),
    ('2', [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f]), ('3', [0x1e, 0x01, 0x01, 0x0e, 0x01, 0x01, 0x1e]), ('4', [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02]),
    ('5', [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e]), ('6', [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e]), ('7', [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08]),
    ('8', [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e]), ('9', [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c]), (':', [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00]),
    ('?', [0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04]), ('A', [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11]), ('B', [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e]),
    ('C', [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e]), ('D', [0x1e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1e]), ('E', [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f]),
    ('F', [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10]), ('G', [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f]), ('H', [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11]),
    ('I', [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e]), ('J', [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c]), ('K', [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11]),
    ('L', [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f]), ('M', [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11]), ('N', [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11]),
    ('O', [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e]), ('P', [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10]), ('Q', [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d]),
    ('R', [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11]), ('S', [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e]), ('T', [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04]),
    ('U', [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e]), ('V', [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04]), ('W', [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0a]),
    ('X', [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11]), ('Y', [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04]), ('Z', [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f])];

fn glyph(c: char) -> Option<&'static [u8; 7]> {
    let c = c.to_ascii_uppercase();
    FONT.binary_search_by_key(&c, |f| f.0).ok().map(|i| &FONT[i].1)
}
/// Закрашенные полоски строки: (x, y от низа, длина) в пикселях; незнакомый знак — пустое место
fn runs(text: &str, mut f: impl FnMut(usize, usize, usize)) {
    for (n, c) in text.chars().enumerate() {
        let Some(g) = glyph(c) else { continue };
        for (r, row) in g.iter().enumerate() {
            let mut k = 0;
            while k < 5 {
                let s = k; while k < 5 && row >> (4 - k) & 1 == 1 { k += 1; }
                if k > s { f(n * 6 + s, 6 - r, k - s); } else { k += 1; }
            }
        }
    }
}
/// Ширина в пикселях
pub fn width(text: &str) -> usize { (text.chars().count() * 6).saturating_sub(1) }

/// Объёмные буквы лицом к +z: низ на y = 0, середина на x = 0, `px` — размер пикселя
pub fn draw(o: &mut Mesh, m: Mat4, text: &str, px: f32, color: u32, shade: u32) {
    let (d, x0) = (0.55, width(text) as f32 * 0.5);
    runs(text, |x, y, w| {
        let p = Vec3::new(x as f32 + w as f32 * 0.5 - x0, y as f32 + 0.5, 0.0) * px;
        let s = Mat4::from_scale(Vec3::new(w as f32 * px, px, d));
        o.cube(m * Mat4::from_translation(p) * s, hex(color), [0.0, 0.7, 0.45, 0.0]);
        o.cube(m * Mat4::from_translation(p + Vec3::new(px * 0.35, -px * 0.35, -d * 0.45)) * s, hex(shade), [0.0, 0.7, 0.2, 0.0]);
    });
}

/// Облачко с репликой: хвостик у начала координат, лицом к +z
pub fn bubble(o: &mut Mesh, m: Mat4, text: &str) {
    const PX: f32 = 0.36; const H: f32 = 3.4; const R: f32 = 0.45; const D: f32 = 0.6;
    let w = (width(text) as f32 * PX + 1.8).max(2.6);
    let mut slab = |w: f32, h: f32, x: f32, y: f32| {
        for (grow, d, z, c, glow) in [(0.0, D, 0.0, 0xffffff, 0.35), (0.25, D * 0.6, -D * 0.3, 0x2a2340, 0.0)] {
            o.cube(m * Mat4::from_translation(Vec3::new(x, y, z)) * Mat4::from_scale(Vec3::new(w + grow, h + grow, d)), hex(c), [0.0, 0.8, glow, 0.0]);
        }
    };
    slab(w, H - 2.0 * R, 0.0, H * 0.5 + 0.9); slab(w - 2.0 * R, H, 0.0, H * 0.5 + 0.9);
    slab(0.8, 0.6, -0.4, 0.65); slab(0.45, 0.5, -0.75, 0.2);
    draw(o, m * Mat4::from_translation(Vec3::new(0.0, 0.9 + (H - 7.0 * PX) * 0.5, D * 0.5)), text, PX, 0xff4d6d, 0x7a1030);
}

/// Белые буквы на прозрачном — для надписей на корпусах
fn picture(text: &str) -> image::RgbaImage {
    const K: usize = 8;                       // точек на пиксель шрифта: края остаются ровными вблизи
    let mut im = image::RgbaImage::from_pixel(((width(text) + 2) * K) as u32, (9 * K) as u32, image::Rgba([255, 255, 255, 0]));
    runs(text, |x, y, w| for b in 0..K { for a in 0..w * K { im.put_pixel(((x + 1) * K + a) as u32, ((7 - y) * K + b) as u32, image::Rgba([255; 4])); } });
    im
}

pub const MARK: &str = "-marking";

/// Готовая маркировка из той же платы другого стиля: в стиле KiCad её в файле нет
pub fn borrow_marks(g: &mut Glb, from: Glb) {
    if g.materials.iter().any(|m| m.name.ends_with(MARK)) { return; }
    for p in from.parts {
        let m = &from.materials[p.material];
        let (true, Some(im)) = (m.name.ends_with(MARK), m.image) else { continue };
        let mut pic = from.images[im].clone();
        for q in pic.pixels_mut() { q.0[..3].fill(255); }
        push(g, p, m.name.clone(), pic);
    }
}
fn push(g: &mut Glb, mut p: Part, name: String, pic: image::RgbaImage) {
    p.material = g.materials.len();
    g.materials.push(Material { name, color: [1.0; 4], metal: 0.0, rough: 0.8, emissive: [0.0; 3], image: Some(g.images.len()), blend: true });
    g.images.push(pic); g.parts.push(p);
}

/// Мелким микросхемам печатаем название из схемы: `vals` — «U2» → «TCAN332G»
pub fn print_names(g: &mut Glb, vals: &BTreeMap<String, String>) {
    for (part, val) in vals {
        if g.materials.iter().any(|m| m.name.strip_suffix(MARK) == Some(part)) { continue; }
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for v in g.parts.iter().filter(|p| p.node == *part).flat_map(|p| &p.pos) { lo = lo.min(*v); hi = hi.max(*v); }
        let text: String = val.replace('_', " ").chars().take(14).collect();
        let (size, c) = (hi - lo, (lo + hi) * 0.5);
        if lo.x > hi.x || text.trim().is_empty() || size.x.max(size.z) * SCALE < 0.8 { continue; }
        let pic = picture(&text);
        let ratio = pic.width() as f32 / pic.height() as f32;
        let w = (size.x.max(size.z) * 0.72).min(size.x.min(size.z) * 0.42 * ratio);
        // вдоль длинной стороны
        let (x, up) = if size.z > size.x { (Vec3::NEG_Z, Vec3::NEG_X) } else { (Vec3::X, Vec3::NEG_Z) };
        let at = c.with_y(hi.y);
        let (x, up) = (x * w * 0.5, up * w * 0.5 / ratio);
        let p = Part { node: part.clone(), material: 0, pos: vec![at - x - up, at + x - up, at + x + up, at - x + up], nrm: vec![Vec3::Y; 4],
            uv: vec![Vec2::new(0.0, 1.0), Vec2::ONE, Vec2::new(1.0, 0.0), Vec2::ZERO], idx: vec![0, 1, 2, 0, 2, 3] };
        push(g, p, format!("{part}{MARK}"), pic);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_is_sorted_and_reads_right() {
        assert!(FONT.windows(2).all(|w| w[0].0 < w[1].0), "по порядку — иначе поиск не найдёт");
        assert!("WOA!KHE?OK0123456789-./+".chars().all(|c| glyph(c).is_some()) && glyph('w') == glyph('W'));
        let mut l = vec![]; runs("L", |x, y, w| l.push((x, y, w)));
        assert_eq!(l.first(), Some(&(0, 6, 1))); assert_eq!(l.last(), Some(&(0, 0, 5)), "низ буквы L — внизу, во всю ширину");
    }
    #[test]
    fn name_lies_on_the_lid_along_the_part() {
        let mat = Material { name: String::new(), color: [0.02; 4], metal: 0.0, rough: 1.0, emissive: [0.0; 3], image: None, blend: false };
        let k = 1.0 / SCALE;
        let mut g = Glb { materials: vec![mat], images: vec![], parts: vec![Part { node: "U2".into(), material: 0,
            pos: vec![Vec3::ZERO, Vec3::new(4.0, 2.0, 10.0) * k], nrm: vec![Vec3::Y; 2], uv: vec![Vec2::ZERO; 2], idx: vec![] }] };
        let vals = BTreeMap::from([("U2".to_string(), "TCAN332G".to_string()), ("U99".to_string(), "NONE".to_string())]);
        print_names(&mut g, &vals); print_names(&mut g, &vals);
        assert_eq!(g.parts.len(), 2, "один раз и только на то, что есть");
        let p = &g.parts[1].pos; let d = (p[1] - p[0]) * SCALE;
        assert!(d.z.abs() > 5.0 && d.z.abs() < 10.0 && d.x.abs() < 1e-3, "{d}");
        assert!(p.iter().all(|v| (v.y * SCALE - 2.0).abs() < 1e-3 && v.x > 0.0 && v.x * SCALE < 4.0));
        assert!((p[1] - p[0]).cross(p[3] - p[0]).y > 0.0, "читается сверху, не зеркально");
    }
}
