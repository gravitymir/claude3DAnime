//! Модели из кубиков — те же размеры и цвета, что на странице: Клод, осьминожек, Мозг, облако и кресло.
use crate::world::Mesh;
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Clawd, Octo, Brain }

impl Kind {
    pub fn name(self) -> &'static str { match self { Kind::Clawd => "Клод", Kind::Octo => "Осьминожек", Kind::Brain => "Мозг" } }
    /// Высота глаз над ступнями и насколько лицо впереди середины
    pub fn eyes(self) -> (f32, f32) { match self { Kind::Clawd => (3.6, 2.2), Kind::Octo => (5.4, 2.1), Kind::Brain => (3.6, 2.8) } }
}

/// Всё, что меняется в облике от кадра к кадру
pub struct Pose {
    pub run: f32, pub phase: f32, pub ground: bool, pub crouch: f32,
    pub closed: f32,           // 0 — глаза открыты, 1 — закрыты
    pub look: Vec2,
    pub arms_up: f32,
    /// инструмент в руках и насколько уже поднят (0…1), `spin` — поворот диска
    pub tool: Option<Tool>, pub hold: f32, pub spin: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool { Weld, Grind }
/// Насколько рабочая точка впереди героя
pub const REACH: f32 = 6.6;

type Mat = [f32; 4];
const SKIN: Mat = [0.0, 0.75, 0.0, 0.0];
const PAINT: Mat = [0.0, 0.6, 0.25, 0.0];           // глаза и рисунок на лице: чуть светятся, чтобы читались в тени
const STEEL: Mat = [0.85, 0.3, 0.0, 0.0];

pub fn hex(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| { let v = ((c >> s) & 255) as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } })
}
fn at(x: f32, y: f32, z: f32) -> Mat4 { Mat4::from_translation(Vec3::new(x, y, z)) }
fn bx(o: &mut Mesh, m: Mat4, p: [f32; 3], d: [f32; 3], c: u32, k: Mat) {
    o.cube(m * Mat4::from_translation(p.into()) * Mat4::from_scale(d.into()), hex(c), k);
}
/// Прямоугольник [x, y, ширина, высота] на передней грани, слой `i` впереди предыдущих
fn flat(o: &mut Mesh, m: Mat4, r: [f32; 4], z: f32, i: f32, c: u32) {
    bx(o, m, [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, z + 0.08 + i * 0.04], [r[2], r[3], 0.16], c, PAINT);
}
/// Полоски из строк '#', сверху вниз: (x, y, ширина) в клетках, низ — y = 0
fn runs(rows: &[&str], mut f: impl FnMut(f32, f32, f32)) {
    for (r, row) in rows.iter().enumerate() {
        let (b, y) = (row.as_bytes(), (rows.len() - 1 - r) as f32);
        let mut k = 0;
        while k < b.len() {
            let s = k; while k < b.len() && b[k] == b'#' { k += 1; }
            if k > s { f(s as f32 - b.len() as f32 / 2.0, y, (k - s) as f32); } else { k += 1; }
        }
    }
}
fn rows(o: &mut Mesh, m: Mat4, r: &[&str], p: f32, d: f32, c: u32, k: Mat) {
    runs(r, |x, y, w| bx(o, m, [(x + w / 2.0) * p, (y + 0.5) * p, 0.0], [w * p, p, d], c, k));
}
/// Глаз сплющивается по высоте, когда закрыт
fn lid(m: Mat4, x: f32, y: f32, k: f32) -> Mat4 { m * at(x, y, 0.0) * Mat4::from_scale(Vec3::new(1.0, k, 1.0)) }

pub fn draw(kind: Kind, o: &mut Mesh, root: Mat4, p: &Pose) {
    let (leg_h, body_h, arm) = match kind { Kind::Clawd => (1.0, 5.0, 4.5), Kind::Octo => (1.8, 6.05, 0.0), Kind::Brain => (1.1, 4.8, 5.25) };
    let squat = 1.0 - p.crouch * 0.7;
    let legs: &[f32] = match kind { Kind::Clawd => &[-3.5, -1.9, 1.9, 3.5], Kind::Octo => &[-2.5, -0.85, 0.85, 2.5], Kind::Brain => &[-1.5, 1.5] };
    for (i, &x) in legs.iter().enumerate() {
        let ph = p.phase + if i % 2 == 1 { PI } else { 0.0 };
        let (lift, swing) = if p.ground { (p.run * ph.sin().max(0.0) * 0.45, p.run * ph.cos() * 0.5) } else { (0.0, 0.0) };
        let h = leg_h * squat + if p.ground { 0.0 } else { 0.15 };
        let top = leg_h * squat + lift;
        match kind {
            Kind::Clawd => bx(o, root, [x, top - h / 2.0, swing], [0.98, h, 2.9], 0xd97757, SKIN),
            Kind::Octo => {
                bx(o, root, [x, top - h / 2.0, swing], [0.7, h, 2.4], 0x2d333b, SKIN);
                bx(o, root, [x + x.signum() * 0.55, top - h + 0.22, swing], [0.55, 0.45, 2.4], 0x2d333b, SKIN);
            }
            Kind::Brain => bx(o, root, [x, top - h / 2.0, swing], [1.1, h, 2.2], 0xd96a8c, SKIN),
        }
    }
    let m = root * at(0.0, leg_h * squat + p.run * p.phase.sin().abs() * 0.25, 0.0) * Mat4::from_rotation_x(p.run * 0.06);
    if arm > 0.0 {
        let (d, y0, c) = if kind == Kind::Clawd { ([1.0, 1.5, 3.0], 1.75, 0xd97757) } else { ([0.9, 1.3, 2.0], 1.6, 0xf08aa6) };
        for (i, s) in [-1.0f32, 1.0].into_iter().enumerate() {
            let (u, wave) = (p.arms_up, p.run * (p.phase + i as f32 * PI).sin() * 0.18 + if p.ground { 0.0 } else { 0.5 });
            let h = if p.tool.is_some() { p.hold } else { 0.0 };                     // руки вперёд, к инструменту
            bx(o, m, [s * (arm + (2.3 - arm) * u - 1.9 * h), (y0 + wave) * (1.0 - u) + (body_h + 0.45) * u, 2.4 * h], d, c, SKIN);
        }
    }
    let open = 1.0 - p.closed;
    match kind {
        Kind::Clawd => {
            bx(o, m, [0.0, 2.5, 0.0], [8.0, 5.0, 4.0], 0xd97757, SKIN);
            for s in [-1.0, 1.0] {
                bx(o, m, [s * 1.9 + p.look.x * 0.75, 2.4 + p.look.y * 0.6, 2.03], [1.35 - 0.75 * open, 0.28 + 1.02 * open, 0.12], 0x1c1412, [0.0, 0.35, 0.0, 0.0]);
            }
        }
        Kind::Octo => {
            const P: f32 = 0.55;
            rows(o, m, &[".##..........##.", ".###........###.", ".##############.", "################", "################", "################",
                "################", "################", ".##############.", "..############..", "....########...."], P, 3.6, 0x2d333b, SKIN);
            runs(&["...##########...", "..############..", "..############..", "...##########...", ".....######....."],
                |x, y, w| flat(o, m, [x * P, (y + 3.0) * P, w * P, P], 1.8, 0.0, 0xf2d2bf));
            for s in [-1.0, 1.0] {
                let e = lid(m, s * (2.2 * P + 0.25) + p.look.x * 0.45, 6.5 * P + p.look.y * 0.35, 0.22 + 0.78 * open);
                flat(o, e, [-P, -P, 2.0 * P, 2.0 * P], 1.85, 0.0, 0x2d333b);
                flat(o, e, [-P * 0.85, P * 0.25, P * 0.6, P * 0.6], 1.85, 1.0, 0xffffff);
            }
            flat(o, m, [-0.2, 4.0 * P + 0.1, 0.4, 0.3], 1.85, 0.0, 0xc98f86);
        }
        Kind::Brain => {
            const P: f32 = 0.6; const H: f32 = 4.8;
            rows(o, m, &["..#####..#####..", ".######..######.", "################", "################", "################", "################",
                ".##############.", "..############.."], P, 5.0, 0xf08aa6, SKIN);
            let mut ridge = |d: [f32; 3], q: [f32; 3]| bx(o, m, q, d, 0xd96a8c, SKIN);
            for s in [-1.0, 1.0] {                               // извилины
                let cx = s * 2.4;
                for (z, x, l) in [(-1.6, 0.9, 1.7), (0.3, -0.7, 1.9), (1.7, 0.6, 1.2), (-0.2, 1.4, 1.0)] { ridge([l * 0.55, 0.22, l], [cx + x * s, H + 0.1, z]); }
                for (z, x) in [(-1.3, -0.3), (1.2, 0.9)] { ridge([1.6, 0.22, 0.5], [cx + x * s, H + 0.1, z]); }
                for (y, z, l) in [(0.7, -1.2, 2.2), (0.45, 0.6, 2.6), (0.22, -0.4, 1.8)] { ridge([0.22, 0.5, l], [s * 4.85, H * y, z]); }
            }
            ridge([0.18, H * 0.55, 0.3], [0.0, H * 0.72, 2.55]);
            for s in [-1.0, 1.0] {
                let e = lid(m, s * 1.55, H * 0.5, 0.15 + 0.85 * open);
                flat(o, e, [-0.75, -0.75, 1.5, 1.5], 2.5, 0.0, 0xffffff);
                let e = e * at(p.look.x * 0.3, p.look.y * 0.25, 0.0);
                flat(o, e, [-0.45, -0.5, 0.9, 1.0], 2.54, 0.0, 0x2a1622);
                flat(o, e, [-0.35, 0.1, 0.3, 0.3], 2.54, 1.0, 0xffffff);
                flat(o, m, [if s < 0.0 { -3.3 } else { 2.4 }, H * 0.27, 0.9, 0.45], 2.5, 0.0, 0xff6f9c);
            }
            flat(o, m, [-0.45, H * 0.22, 0.9, 0.25], 2.5, 1.0, 0x8a2c4a);
        }
    }
}

const DARK: Mat = [0.2, 0.45, 0.0, 0.0];

/// Инструмент в руках Клода и защита на лице (`face` — рисовать ли её: глазами героя она бы всё закрыла); `glass` — прозрачное (щиток болгарки)
pub fn tool(o: &mut Mesh, glass: &mut Mesh, root: Mat4, p: &Pose, face: bool) {
    let Some(t) = p.tool else { return };
    let k = p.hold.clamp(0.0, 1.0);
    if k < 0.02 { return; }
    let m = root * at(0.0, 1.0 - p.crouch * 0.7, 0.0);
    let up = (1.0 - k) * 4.5;                                    // маска опускается сверху
    // рабочая точка — у самой платы, руки держат выше
    let (p0, size) = if face { ([0.0, 1.9, 3.6], 1.0) } else { ([-1.1, 1.0, 5.1], 0.6) };      // своими глазами — ниже и правее
    let g = m * at(p0[0], p0[1], p0[2]) * Mat4::from_rotation_x(0.42) * Mat4::from_scale(Vec3::splat(k * size));
    match t {
        Tool::Weld => {
            if face {
                bx(o, m, [0.0, 2.6 + up, 2.35], [6.4, 4.2, 0.5], 0x16181d, DARK);
                bx(o, m, [0.0, 3.0 + up, 2.65], [4.4, 1.3, 0.14], 0x1f5a3c, [0.4, 0.12, 0.15, 0.0]);
            }
            bx(o, g, [0.0, 0.0, 0.2], [0.9, 0.9, 2.4], 0x20242c, DARK);
            bx(o, g, [0.0, 0.0, 1.5], [1.2, 1.2, 0.4], 0xd8462e, SKIN);
            bx(o, g, [0.0, 0.0, 2.3], [0.26, 0.26, 1.6], 0xc9ced8, STEEL);
        }
        Tool::Grind => {
            bx(o, g, [0.0, 0.2, 0.3], [1.5, 1.5, 3.0], 0xf2b01e, SKIN);
            bx(o, g, [0.0, 0.2, -1.4], [1.1, 1.1, 0.6], 0x20242c, DARK);
            bx(o, g, [1.5, 0.3, 0.9], [1.8, 0.5, 0.5], 0x20242c, DARK);
            let d = g * at(0.0, 0.1, 2.4) * Mat4::from_rotation_x(p.spin);
            for i in 0..4 { let d = d * Mat4::from_rotation_x(i as f32 * PI / 4.0); bx(o, d, [0.0, 0.0, 0.0], [0.24, 2.5, 1.04], 0x8b8f98, STEEL); }
            bx(o, g, [0.0, 0.95, 2.0], [0.8, 0.9, 2.2], 0x2b2f37, DARK);                    // кожух
            if !face { return; }
            bx(o, m, [0.0, 4.75 + up, 2.3], [7.0, 0.5, 0.7], 0x2f6fd0, SKIN);              // ободок щитка
            let s = m * at(0.0, 2.7 + up, 3.0) * Mat4::from_scale(Vec3::new(6.8, 3.8, 0.12));
            glass.cube(s, [0.05, 0.075, 0.09], [0.0; 4]);
        }
    }
}

const PUFF: Mat = [0.0, 0.9, 0.08, 0.0];

pub fn cloud(o: &mut Mesh, m: Mat4) {
    for (p, d, c) in [([0.0, 0.0, 0.0], [19.2, 1.6, 12.0], 0xf4f6ff), ([0.0, -1.1, 0.0], [14.4, 1.0, 9.0], 0xd6dcf4), ([-0.8, -2.0, 0.5], [11.2, 1.0, 7.0], 0xd6dcf4),
        ([0.8, -2.9, -0.5], [7.2, 1.0, 5.0], 0xd6dcf4), ([0.0, -3.7, 0.0], [4.0, 0.8, 3.0], 0xd6dcf4),
        ([-9.2, -0.2, 2.0], [3.2, 1.4, 5.0], 0xf4f6ff), ([9.4, -0.3, -2.0], [3.2, 1.4, 5.0], 0xf4f6ff)] { bx(o, m, p, d, c, PUFF); }
}

/// Кресло; `stick` — наклон джойстика вперёд и вбок
pub fn chair(o: &mut Mesh, m: Mat4, stick: Vec2) {
    for (d, p, c) in [([15.0, 1.6, 11.0], [0.0, 0.0, 0.0], 0xf4f6ff), ([11.0, 1.0, 8.0], [0.0, -1.1, 0.0], 0xd6dcf4), ([6.0, 1.2, 5.0], [-4.0, -1.6, 1.0], 0xd6dcf4),
        ([15.0, 7.0, 2.6], [0.0, 3.8, -5.2], 0xf4f6ff), ([11.0, 1.6, 2.2], [0.0, 7.6, -5.2], 0xf4f6ff),
        ([2.6, 2.2, 9.5], [-8.4, 1.8, 0.0], 0xf4f6ff), ([2.6, 2.2, 9.5], [8.4, 1.8, 0.0], 0xf4f6ff)] { bx(o, m, p, d, c, PUFF); }
    bx(o, m, [8.4, 3.2, 3.0], [1.4, 0.6, 1.4], 0xc9ced8, STEEL);
    let j = m * at(8.4, 3.5, 3.0) * Mat4::from_rotation_x(stick.x) * Mat4::from_rotation_z(stick.y);
    bx(o, j, [0.0, 1.2, 0.0], [0.32, 2.4, 0.32], 0xc9ced8, STEEL);
    for d in [[1.24, 0.75, 0.75], [0.75, 1.24, 0.75], [0.75, 0.75, 1.24], [1.0, 1.0, 1.0]] { bx(o, j, [0.0, 2.55, 0.0], d, 0xe8202a, [0.1, 0.25, 0.1, 0.0]); }
}
