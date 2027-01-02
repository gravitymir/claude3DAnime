//! Поляна вокруг платы из плоских треугольников (low-poly): холмы, озеро, ёлки, камни, грибы и мостик на плату.
use crate::{models::hex, world::{Mesh, Vertex}};
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::{PI, TAU};

/// Дальше от середины не уйти, и докуда нарисована земля
pub const EDGE: f32 = 340.0;
const FAR: f32 = 620.0;
const TILE: f32 = 11.0;
/// Ровная земля вокруг платы
const FLAT: f32 = 34.0;
/// Насколько пловец погружён
pub const DRAFT: f32 = 2.2;
/// 2 — зелёное здесь желтеет, пока нет воды
const GRASS: [f32; 4] = [0.0, 0.95, 0.0, 2.0];

/// Дерево или камень: круглый ствол и крона пошире
#[derive(Clone)]
pub struct Solid { pub at: Vec2, pub r: f32, pub crown: f32, pub base: f32, pub top: f32 }

#[derive(Clone)]
pub struct Land {
    g: Vec<f32>, n: usize,
    pub center: Vec2,
    pub lake: Vec2, pub shore: f32,
    /// уровень воды сейчас и в полном озере
    pub water: f32, pub full: f32,
    /// ручей от истока к озеру: берег, середина, берег
    pub brook: Vec<[Vec3; 3]>,
    pub lamps: Vec<Vec3>,
    /// ось мельницы и куда она смотрит
    pub mill: (Vec3, Vec3),
    pub solids: Vec<Solid>,
    pub mesh: Mesh,
    /// мостик: у платы и на траве
    pub ramp: Option<(Vec3, Vec3)>,
    /// сетка воды: точки и треугольники с глубиной
    net: Vec<Vec2>, tris: Vec<([u32; 3], f32)>,
}

struct Rng(u32);
impl Rng {
    fn f(&mut self) -> f32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; (self.0 >> 8) as f32 / (1u32 << 24) as f32 }
    fn r(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.f() }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn hash(i: i32, k: i32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x9E37_79B1) ^ (k as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15; h = h.wrapping_mul(0x2C1B_3C6D); h ^= h >> 12; h = h.wrapping_mul(0x297A_2D39); h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}
/// Плавный шум 0…1
fn noise(p: Vec2) -> f32 {
    let c = p.floor(); let f = p - c; let f = f * f * (Vec2::splat(3.0) - f * 2.0);
    let (i, k) = (c.x as i32, c.y as i32);
    let (a, b) = (hash(i, k) + (hash(i + 1, k) - hash(i, k)) * f.x, hash(i, k + 1) + (hash(i + 1, k + 1) - hash(i, k + 1)) * f.x);
    a + (b - a) * f.y
}
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t) }
fn dim(c: [f32; 3], k: f32) -> [f32; 3] { c.map(|v| v * k) }

/// Тело, натянутое на сечения (многоугольники с равным числом углов); `paint` красит грань по её нормали и середине
pub fn loft(o: &mut Mesh, m: Mat4, rings: &[Vec<Vec3>], mat: [f32; 4], paint: impl Fn(Vec3, Vec3) -> [f32; 3]) {
    let mid = |r: &[Vec3]| r.iter().sum::<Vec3>() / r.len() as f32;
    let mut face = |a: Vec3, b: Vec3, c: Vec3, core: Vec3| {
        let n = (b - a).cross(c - a); if n.length_squared() < 1e-9 { return; }
        let e = (a + b + c) / 3.0; let out = n.dot(e - core) >= 0.0;
        let col = paint(if out { n } else { -n }.normalize(), e);
        let (a, b, c) = (m.transform_point3(a), m.transform_point3(b), m.transform_point3(c));
        if out { o.tri(a, b, c, col, mat) } else { o.tri(a, c, b, col, mat) }
    };
    for w in rings.windows(2) {
        let (a, b) = (&w[0], &w[1]); let core = (mid(a) + mid(b)) * 0.5; let n = a.len();
        for i in 0..n { let j = (i + 1) % n; face(a[i], b[i], b[j], core); face(a[i], b[j], a[j], core); }
    }
    let all = rings.iter().map(|r| mid(r)).sum::<Vec3>() / rings.len() as f32;
    for r in [&rings[0], &rings[rings.len() - 1]] { let c = mid(r); for i in 0..r.len() { face(c, r[i], r[(i + 1) % r.len()], all); } }
}
/// Правильный многоугольник поперёк оси Y
fn ngon(n: usize, r: f32, y: f32, turn: f32) -> Vec<Vec3> { (0..n).map(|i| { let a = turn + i as f32 * TAU / n as f32; Vec3::new(a.cos() * r, y, a.sin() * r) }).collect() }
/// Комок: многогранник с неровными вершинами
fn lump(rng: &mut Rng, n: usize, r: Vec3) -> Vec<Vec<Vec3>> {
    [(-0.55, 0.75), (0.1, 1.0), (0.65, 0.72), (1.0, 0.25)].map(|(y, w)| { let t = rng.f(); ngon(n, w, y, t).into_iter().map(|p| p * rng.r(0.85, 1.12) * r).collect() }).to_vec()
}

/// Прямоугольник платы и что внутри него на высоте платы свободно
pub struct Site<'a> { pub min: Vec3, pub max: Vec3, pub table: f32, pub height: &'a dyn Fn(f32, f32) -> f32 }

/// `path` — ручей от озера к истоку: место и высота
struct Shape { min: Vec2, max: Vec2, center: Vec2, lake: Vec2, shore: f32, table: f32, path: Vec<(Vec2, f32)> }
impl Shape {
    /// 0 — середина озера, 1 — берег
    fn lake_at(&self, p: Vec2) -> f32 {
        let d = p - self.lake; let a = d.y.atan2(d.x);
        d.length() / (self.shore * (1.0 + 0.13 * (a * 3.0 + 1.0).sin() + 0.07 * (a * 5.0).cos()))
    }
    fn board(&self, p: Vec2) -> f32 { (self.min - p).max(p - self.max).max(Vec2::ZERO).length() }
    /// Расстояние до ручья и его высота там
    fn brook(&self, p: Vec2) -> (f32, f32) {
        self.path.windows(2).map(|w| {
            let (a, d) = (w[0].0, w[1].0 - w[0].0); let k = ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            ((a + d * k).distance(p), w[0].1 + (w[1].1 - w[0].1) * k)
        }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f32::MAX, 0.0))
    }
    fn trace(&mut self) {
        let dir = Vec2::new(-0.5, 0.86); let mut p = self.lake + dir * self.shore * 0.8; let mut y = self.table - 1.0; let mut path = vec![];
        for i in 0..27 {
            path.push((p, y));
            p += Vec2::from_angle((i as f32 * 0.42).sin() * 0.55).rotate(dir) * 7.0;
            if self.lake_at(p) > 1.1 { y = (self.base(p) - 0.8).clamp(y + 0.15, y + 1.5); }
        }
        self.path = path;
    }
    fn height(&self, p: Vec2) -> f32 {
        let h = self.base(p); let (d, y) = self.brook(p);
        h + (y - h) * smooth(30.0, 13.0, d) * smooth(1.0, 1.2, self.lake_at(p))
    }
    fn base(&self, p: Vec2) -> f32 {
        let (d, r) = (self.board(p), p.distance(self.center));
        let mut h = smooth(FLAT, 130.0, d) * (noise(p / 62.0) * 24.0 + noise(p / 23.0) * 5.0 - 5.0);
        let ridge = noise(p / 85.0 + Vec2::splat(9.0)) * 0.7 + noise(p / 36.0) * 0.3;
        h += smooth(EDGE - 60.0, FAR - 90.0, r) * (45.0 + 130.0 * ridge);
        let l = self.lake_at(p);
        h *= smooth(1.0, 1.9, l);
        self.table + h - 15.0 * smooth(1.08, 0.35, l)
    }
}

impl Land {
    pub fn new(site: Site) -> Land {
        let mut rng = Rng(0x7a11_5eed);
        let (min, max) = (Vec2::new(site.min.x, site.min.z), Vec2::new(site.max.x, site.max.z));
        let center = (min + max) * 0.5; let shore = 64.0;
        // озеро — за платой, если смотреть общей камерой
        let dir = Vec2::new(-0.86, -0.5); let half = (max - min) * 0.5;
        let edge = (half.x / dir.x.abs()).min(half.y / dir.y.abs());
        let mut s = Shape { min, max, center, lake: center + dir * (edge + shore * 1.2 + 26.0), shore, table: site.table, path: vec![] };
        s.trace();
        let water = site.table - 1.3;

        // земля: неровная сетка треугольников, каждая грань своего цвета
        let n = (FAR * 2.0 / TILE) as usize + 1;
        let mut pts = vec![Vec3::ZERO; n * n];
        for k in 0..n { for i in 0..n {
            let p = center + Vec2::new(i as f32, k as f32) * TILE - Vec2::splat(FAR) + Vec2::new(rng.r(-0.3, 0.3), rng.r(-0.3, 0.3)) * TILE;
            pts[k * n + i] = Vec3::new(p.x, s.height(p), p.y);
        }}
        let gn = FAR as usize * 2 + 1;
        let mut land = Land { g: vec![site.table; gn * gn], n: gn, center, lake: s.lake, shore, water, full: water, brook: vec![], lamps: vec![], mill: (Vec3::ZERO, Vec3::Z), solids: vec![], mesh: Mesh::default(), ramp: None, net: vec![], tris: vec![] };
        let (green, dark, dry, sand, stone, snow) = (hex(0x6d8f3f), hex(0x4c7238), hex(0x97964a), hex(0xd9c48a), hex(0x8b8a83), hex(0xeef3f7));
        for k in 0..n - 1 { for i in 0..n - 1 {
            let (a, b, c, d) = (pts[k * n + i], pts[k * n + i + 1], pts[(k + 1) * n + i], pts[(k + 1) * n + i + 1]);
            let two = if (i + k) % 2 == 0 { [[a, c, b], [b, c, d]] } else { [[a, c, d], [a, d, b]] };
            for t in two {
                let nrm = (t[1] - t[0]).cross(t[2] - t[0]).normalize(); let e = (t[0] + t[1] + t[2]) / 3.0; let p = Vec2::new(e.x, e.z);
                let up = e.y - site.table;
                let mut col = mix(mix(green, dark, noise(p / 45.0 + Vec2::splat(3.0))), dry, smooth(0.55, 0.9, noise(p / 30.0)) * 0.6);
                col = mix(col, stone, smooth(0.86, 0.72, nrm.y));
                col = mix(col, snow, smooth(78.0, 100.0, up + noise(p / 14.0) * 18.0));
                let l = s.lake_at(p); if l < 1.22 { col = mix(sand, col, smooth(1.1, 1.22, l)); }
                land.mesh.tri(t[0], t[1], t[2], dim(col, rng.r(0.9, 1.08)), GRASS);
                land.raster(t);
            }
        }}
        land.bridge(&site);
        land.lake(&s, &mut rng);
        land.stream(&s, &mut rng);
        land.works(&s);
        land.plant(&s, &mut rng);
        land
    }

    fn raster(&mut self, t: [Vec3; 3]) {
        let o = self.center - Vec2::splat(FAR);
        let q = t.map(|v| Vec2::new(v.x, v.z) - o);
        let (lo, hi) = (q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2]));
        let (u, v) = (q[1] - q[0], q[2] - q[0]); let d = u.perp_dot(v);
        if d.abs() < 1e-6 { return; }
        let last = self.n - 1;
        for k in lo.y.max(0.0).ceil() as usize..=(hi.y.max(0.0) as usize).min(last) { for i in lo.x.max(0.0).ceil() as usize..=(hi.x.max(0.0) as usize).min(last) {
            let w = Vec2::new(i as f32, k as f32) - q[0];
            let (a, b) = (w.perp_dot(v) / d, u.perp_dot(w) / d);
            if a >= -1e-3 && b >= -1e-3 && a + b <= 1.002 { self.g[k * self.n + i] = t[0].y + a * (t[1].y - t[0].y) + b * (t[2].y - t[0].y); }
        }}
    }

    /// Доски с травы на плату: там, где у края ничего не стоит
    fn bridge(&mut self, site: &Site) {
        const HALF: f32 = 5.0;
        let rise = -site.table; let long = (rise / 0.27).max(6.0);
        let sides = [(Vec3::Z, site.max.z), (Vec3::X, site.max.x), (-Vec3::Z, -site.min.z), (-Vec3::X, -site.min.x)];
        for (d, edge) in sides {
            let along = Vec3::new(d.z.abs(), 0.0, d.x.abs()); let c = (site.min + site.max) * 0.5;
            let half = ((site.max - site.min) * 0.5).dot(along) - HALF - 2.0;
            for step in 0..40 {
                let t = (step as f32 / 2.0).ceil() * if step % 2 == 0 { 2.0 } else { -2.0 };
                if t.abs() > half { break; }
                let top = d * edge + along * (c.dot(along) + t);
                let free = (-20..=12).all(|i| (-6..=6).all(|k| {
                    let p = top + d * (i as f32 * 0.6) + along * k as f32; let h = (site.height)(p.x, p.z);
                    if i < -1 { h > -0.5 && h < 0.8 } else { h < 0.3 }
                }));
                if !free { continue; }
                let end = top + d * long + Vec3::Y * site.table;
                let planks = 9;
                for i in 0..planks {
                    let p = top.lerp(end, (i as f32 + 0.5) / planks as f32);
                    let m = Mat4::from_translation(p - Vec3::Y * 0.25) * Mat4::from_mat3(glam::Mat3::from_cols(along, d.cross(along), d)) * Mat4::from_rotation_x((rise / long).atan() * d.cross(along).y);
                    self.mesh.cube(m * Mat4::from_scale(Vec3::new(HALF * 2.0 + hash(i, 5) * 0.8, 0.5, long / planks as f32 * 0.94)), dim(hex(0xb07a45), 0.85 + 0.3 * hash(i, 1)), GRASS);
                }
                let o = self.center - Vec2::splat(FAR);
                for k in 0..self.n { for i in 0..self.n {
                    let p = Vec3::new(o.x + i as f32, 0.0, o.y + k as f32) - top.with_y(0.0);
                    let (f, s) = (p.dot(d), p.dot(along));
                    if (-1.0..=long).contains(&f) && s.abs() <= HALF { let j = k * self.n + i; self.g[j] = self.g[j].max(site.table * (f / long).clamp(0.0, 1.0)); }
                }}
                self.ramp = Some((top, end));
                return;
            }
        }
    }

    fn lake(&mut self, s: &Shape, rng: &mut Rng) {
        const W: f32 = 6.0;
        let n = (s.shore * 2.8 / W) as usize;
        for k in 0..=n { for i in 0..=n { self.net.push(s.lake + (Vec2::new(i as f32, k as f32) - Vec2::splat(n as f32 / 2.0) + Vec2::new(rng.r(-0.28, 0.28), rng.r(-0.28, 0.28))) * W); } }
        let at = |k: usize, i: usize| (k * (n + 1) + i) as u32;
        for k in 0..n { for i in 0..n {
            let (a, b, c, d) = (at(k, i), at(k, i + 1), at(k + 1, i), at(k + 1, i + 1));
            for t in if (i + k) % 2 == 0 { [[a, c, b], [b, c, d]] } else { [[a, c, d], [a, d, b]] } {
                let p = t.map(|j| self.net[j as usize]); let h = p.map(|p| self.height(p.x, p.y));
                if h.iter().all(|h| *h > self.water + 0.6) || s.lake_at(p[0]) > 1.4 { continue; }
                self.tris.push((t, self.water - (h[0] + h[1] + h[2]) / 3.0));
            }
        }}
    }

    /// Русло, камни по берегам и труба насоса у истока
    fn stream(&mut self, s: &Shape, rng: &mut Rng) {
        let mut pts: Vec<Vec2> = vec![];
        for w in s.path.windows(2) { pts.push(w[0].0); pts.push((w[0].0 + w[1].0) * 0.5); }
        pts.reverse();
        let row = |me: &Land, i: usize, half: f32, up: f32| {
            let d = (pts[(i + 1).min(pts.len() - 1)] - pts[i.saturating_sub(1)]).normalize(); let n = Vec2::new(-d.y, d.x);
            [-1.0f32, 0.0, 1.0].map(|k| { let p = pts[i] + n * k * half; Vec3::new(p.x, me.height(p.x, p.y) + up, p.y) })
        };
        let bed: Vec<_> = (0..pts.len()).map(|i| row(self, i, 5.2, 0.14)).collect();
        for w in bed.windows(2) { for k in 0..2 { for t in [[w[0][k], w[0][k + 1], w[1][k]], [w[0][k + 1], w[1][k + 1], w[1][k]]] {
            let t = if (t[1] - t[0]).cross(t[2] - t[0]).y > 0.0 { t } else { [t[0], t[2], t[1]] };
            self.mesh.tri(t[0], t[1], t[2], dim(hex(0xb59a6c), rng.r(0.85, 1.05)), GRASS);
        }}}
        self.brook = (0..pts.len()).map(|i| row(self, i, 4.3 + rng.r(-0.5, 0.5), 0.5)).collect();
        for r in bed.iter().skip(1) { if s.lake_at(Vec2::new(r[1].x, r[1].z)) < 1.12 { continue; } for e in [r[0], r[2]] {
            let k = Vec3::new(rng.r(0.7, 1.7), rng.r(0.5, 1.2), rng.r(0.7, 1.7)); let c = dim(hex(0x96938b), rng.r(0.8, 1.1));
            let g = lump(rng, 5, k); loft(&mut self.mesh, Mat4::from_translation(e), &g, GRASS, |_, _| c);
        }}
        let (a, b) = (bed[0][1], bed[1][1]); let d = (b - a).with_y(0.0).normalize();
        let m = Mat4::from_translation(a + Vec3::Y * 2.6 - d * 2.0) * Mat4::from_rotation_y(d.x.atan2(d.z)) * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        loft(&mut self.mesh, m, &[ngon(8, 2.1, -6.0, 0.0), ngon(8, 2.1, 1.0, 0.0)], [0.6, 0.5, 0.0, 0.0], |_, _| hex(0x7d8a92));
        loft(&mut self.mesh, m, &[ngon(8, 2.6, 0.6, 0.0), ngon(8, 2.6, 1.8, 0.0)], [0.6, 0.5, 0.0, 0.0], |_, _| hex(0x5f6a72));
        loft(&mut self.mesh, m, &[ngon(8, 1.8, 1.8, 0.0), ngon(8, 1.8, 1.85, 0.0)], GRASS, |_, _| hex(0x16191c));
        self.solids.push(Solid { at: Vec2::new(a.x, a.z) - Vec2::new(d.x, d.z) * 4.5, r: 3.2, crown: 3.2, base: a.y, top: a.y + 5.0 });
        for _ in 0..7 {
            let p = a - d * rng.r(4.0, 9.0) + Vec3::new(-d.z, 0.0, d.x) * rng.r(-6.0, 6.0); let k = Vec3::new(rng.r(2.0, 3.6), rng.r(1.8, 3.8), rng.r(2.0, 3.6));
            let g = lump(rng, 6, k); let c = dim(hex(0x8d8c86), rng.r(0.8, 1.1)); loft(&mut self.mesh, Mat4::from_translation(p), &g, GRASS, |_, _| c);
        }
    }
    /// Фонарные столбы и мельница
    fn works(&mut self, s: &Shape) {
        let half = (s.max - s.min) * 0.5; let mut at = vec![];
        if let Some((top, end)) = self.ramp { let d = (end - top).with_y(0.0).normalize(); for k in [-1.0f32, 1.0] { let p = end + Vec3::new(-d.z, 0.0, d.x) * 8.5 * k; at.push(Vec2::new(p.x, p.z)); } }
        for a in [0.35f32, 1.1, -0.75, -1.6, 3.0] { let u = Vec2::from_angle(a); let r = (1..400).map(|i| i as f32).find(|r| s.lake_at(s.lake + u * *r) > 1.17).unwrap_or(80.0); at.push(s.lake + u * r); }
        for (x, z) in [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0)] { at.push(s.center + Vec2::new(x, z) * (half + Vec2::splat(13.0))); }
        for p in at {
            if self.lamps.len() == 8 { break; }
            if s.board(p) < 7.0 || s.brook(p).0 < 9.0 { continue; }
            let y = self.height(p.x, p.y); let m = Mat4::from_translation(Vec3::new(p.x, y - 0.3, p.y)); let iron = |_: Vec3, _: Vec3| hex(0x39434a);
            loft(&mut self.mesh, m, &[ngon(6, 1.2, 0.0, 0.0), ngon(6, 0.5, 1.6, 0.0), ngon(6, 0.38, 11.0, 0.0)], [0.3, 0.6, 0.0, 0.0], iron);
            loft(&mut self.mesh, m * Mat4::from_translation(Vec3::Y * 13.2), &[ngon(6, 1.7, 0.0, 0.0), ngon(6, 0.1, 1.3, 0.0)], [0.3, 0.6, 0.0, 0.0], iron);
            self.lamps.push(Vec3::new(p.x, y + 11.9, p.y));
            self.solids.push(Solid { at: p, r: 0.6, crown: 1.6, base: y + 10.0, top: y + 14.0 });
        }
        let p = s.center + Vec2::new(0.18, -0.98) * (half.y + 105.0); let d = (s.center - p).normalize(); let face = Vec3::new(d.x, 0.0, d.y);
        let y = self.height(p.x, p.y); let m = Mat4::from_translation(Vec3::new(p.x, y - 2.0, p.y)) * Mat4::from_rotation_y(d.x.atan2(d.y));
        loft(&mut self.mesh, m, &[ngon(8, 9.0, 0.0, 0.2), ngon(8, 8.6, 7.0, 0.2)], GRASS, |_, _| hex(0x9b958a));
        loft(&mut self.mesh, m, &[ngon(8, 8.0, 7.0, 0.2), ngon(8, 5.4, 31.0, 0.2)], GRASS, |n, _| dim(hex(0xeee3cc), 0.93 + 0.07 * n.x));
        loft(&mut self.mesh, m, &[ngon(8, 6.8, 30.5, 0.2), ngon(8, 0.1, 39.0, 0.2)], GRASS, |_, _| hex(0xa8483a));
        for (x, y, z, w, h, c) in [(0.0, 5.5, 8.4, 4.0, 7.5, 0x6b4a30), (0.0, 18.5, 6.8, 2.2, 2.6, 0x3a4c5c)] { self.mesh.cube(m * Mat4::from_translation(Vec3::new(x, y, z)) * Mat4::from_scale(Vec3::new(w, h, 0.8)), hex(c), GRASS); }
        self.mill = (Vec3::new(p.x, y + 26.0, p.y) + face * 8.2, face);
        self.mesh.cube(Mat4::from_translation(self.mill.0 - face * 1.6) * Mat4::from_rotation_y(d.x.atan2(d.y)) * Mat4::from_scale(Vec3::new(1.2, 1.2, 4.0)), hex(0x5a4030), GRASS);
        self.solids.push(Solid { at: p, r: 8.4, crown: 8.4, base: y, top: y + 37.0 });
    }
    /// Крылья мельницы, повёрнутые на `a`
    pub fn sails(&self, o: &mut Mesh, a: f32) {
        let (p, d) = self.mill; let m = Mat4::from_translation(p) * Mat4::from_rotation_y(d.x.atan2(d.z)) * Mat4::from_rotation_z(a);
        for i in 0..4 {
            let m = m * Mat4::from_rotation_z(i as f32 * TAU / 4.0);
            o.cube(m * Mat4::from_translation(Vec3::Y * 9.0) * Mat4::from_scale(Vec3::new(0.7, 18.0, 0.6)), hex(0x6b4a30), GRASS);
            let q = [Vec3::new(0.2, 4.0, 0.1), Vec3::new(4.2, 4.6, -0.7), Vec3::new(4.4, 17.6, -0.7), Vec3::new(0.2, 17.6, 0.1)].map(|v| m.transform_point3(v));
            o.tri(q[0], q[1], q[2], hex(0xf3ead6), GRASS); o.tri(q[0], q[2], q[3], hex(0xe6dbc3), GRASS);
        }
    }
    pub fn spring(&self) -> Vec3 { self.brook[0][1] }
    /// Свободное место рядом с точкой
    fn free(&self, p: Vec3, r: f32) -> Vec3 {
        let toward = (self.center - Vec2::new(p.x, p.z)).to_angle();
        (0..60).map(|i| { let u = Vec2::from_angle(toward + (i / 2) as f32 * if i % 2 == 0 { 0.2 } else { -0.2 }) * (r + (i / 20) as f32 * 4.0); Vec3::new(p.x + u.x, 0.0, p.z + u.y) })
            .map(|q| q.with_y(self.height(q.x, q.z))).find(|q| !self.wall(q.x, q.z, 4.0, q.y + 1.0)).unwrap_or(p)
    }
    pub fn near_spring(&self) -> Vec3 { self.free(self.spring(), 13.0) }
    pub fn near_mill(&self) -> Vec3 { self.free(self.mill.0, 13.0) }

    fn plant(&mut self, s: &Shape, rng: &mut Rng) {
        let bridge = self.ramp.map(|r| Vec2::new(r.1.x, r.1.z));
        let mill = Vec2::new(self.mill.0.x, self.mill.0.z); let posts = self.solids.len();
        let clear = |p: Vec2, far: f32| s.board(p) > far && s.lake_at(p) > 1.2 && bridge.is_none_or(|b| b.distance(p) > 26.0) && s.brook(p).0 > if far > 20.0 { 19.0 } else { 8.0 } && mill.distance(p) > if far > 40.0 { 34.0 } else { 13.0 };
        let mut m = std::mem::take(&mut self.mesh);
        let spot = |rng: &mut Rng, r: f32| s.center + Vec2::from_angle(rng.r(-PI, PI)) * (rng.f().sqrt() * r);
        // деревья растут рощами
        let mut tries = 0;
        while self.solids.len() < 210 + posts && tries < 6000 {
            tries += 1;
            let p = spot(rng, 520.0);
            if !clear(p, 46.0) || noise(p / 58.0 + Vec2::splat(20.0)) < rng.r(0.35, 0.75) || self.solids.iter().any(|q| q.at.distance(p) < 15.0) { continue; }
            let y = self.height(p.x, p.y); if y - s.table > 95.0 { continue; }
            let k = rng.r(0.75, 1.35); let at = Mat4::from_translation(Vec3::new(p.x, y - 0.6, p.y)) * Mat4::from_rotation_y(rng.r(0.0, TAU));
            let bark = hex(0x6b4a30);
            if rng.f() < 0.78 {
                loft(&mut m, at, &[ngon(5, 1.5 * k, 0.0, 0.0), ngon(5, 1.0 * k, 9.0 * k, 0.3)], GRASS, |_, _| bark);
                let c = mix(hex(0x2f6b3a), hex(0x4f8a3c), rng.f());
                for (i, (y, r, h)) in [(6.0, 8.6, 13.0), (13.5, 6.9, 11.5), (20.5, 5.0, 11.0)].into_iter().enumerate() {
                    let t = i as f32 * 0.5 + rng.f();
                    let skirt = ngon(7, r * k, y * k, t).into_iter().map(|p| p + Vec3::Y * rng.r(-0.9, 0.9)).collect();
                    loft(&mut m, at, &[skirt, ngon(7, 0.05, (y + h) * k, t)], GRASS, |n, e| dim(c, (0.82 + 0.12 * i as f32) * (0.92 + 0.16 * hash((n.x * 9.0) as i32, (e.z * 3.0) as i32))));
                }
                self.solids.push(Solid { at: p, r: 1.7 * k, crown: 7.6 * k, base: y + 5.0 * k, top: y + 31.0 * k });
            } else {
                loft(&mut m, at, &[ngon(5, 1.3 * k, 0.0, 0.0), ngon(5, 0.9 * k, 12.0 * k, 0.3)], GRASS, |_, _| hex(0xd8d2c4));
                let c = [hex(0xd99a35), hex(0x8fb145), hex(0xc9682f)][(rng.f() * 3.0) as usize % 3];
                let r = Vec3::new(7.0, 8.0, 7.0) * k; let ball = lump(rng, 7, r);
                loft(&mut m, at * Mat4::from_translation(Vec3::Y * 15.0 * k), &ball, GRASS, |n, _| dim(c, 0.92 + 0.14 * hash((n.x * 9.0) as i32, (n.z * 9.0) as i32)));
                self.solids.push(Solid { at: p, r: 1.6 * k, crown: 7.0 * k, base: y + 10.0 * k, top: y + 23.0 * k });
            }
        }
        let trees = self.solids.len();
        for _ in 0..900 {
            if self.solids.len() >= trees + 46 { break; }
            let p = spot(rng, 330.0);
            if !clear(p, 24.0) && !(s.lake_at(p) > 1.02 && s.lake_at(p) < 1.15) || s.board(p) < 24.0 || s.brook(p).0 < 10.0 || bridge.is_some_and(|b| b.distance(p) < 22.0) || self.solids.iter().any(|q| q.at.distance(p) < 9.0) { continue; }
            let y = self.height(p.x, p.y); let r = Vec3::new(rng.r(1.6, 4.4), rng.r(1.4, 3.6), rng.r(1.6, 4.4));
            let rock = lump(rng, 6, r); let c = mix(hex(0x8d8c86), hex(0xa39a8c), rng.f());
            loft(&mut m, Mat4::from_translation(Vec3::new(p.x, y + 0.2, p.y)), &rock, GRASS, |n, _| if n.y > 0.8 && c[0] > 0.3 { mix(c, hex(0x6f9f3c), 0.35) } else { c });
            let w = r.x.max(r.z); self.solids.push(Solid { at: p, r: w * 0.9, crown: w, base: y, top: y + 0.2 + r.y * 0.85 });
        }
        // мелочь под ногами: трава, цветы, грибы
        for i in 0..1500 {
            let p = spot(rng, 300.0);
            if !clear(p, 7.0) { continue; }
            let y = self.height(p.x, p.y); let at = Mat4::from_translation(Vec3::new(p.x, y - 0.1, p.y)) * Mat4::from_rotation_y(rng.r(0.0, TAU));
            if i % 14 == 0 {
                let k = rng.r(0.7, 1.5); let red = rng.f() < 0.5;
                loft(&mut m, at, &[ngon(5, 0.35 * k, 0.0, 0.0), ngon(5, 0.25 * k, 1.3 * k, 0.0)], GRASS, |_, _| hex(0xefe6d2));
                loft(&mut m, at, &[ngon(6, 1.0 * k, 1.1 * k, 0.0), ngon(6, 0.7 * k, 1.7 * k, 0.4), ngon(6, 0.05, 2.0 * k, 0.4)], GRASS, |n, _| if n.y < -0.5 { hex(0xefe6d2) } else if red { hex(0xc8372d) } else { hex(0x9a6236) });
            } else {
                let c = dim(mix(hex(0x5f9436), hex(0x8fae45), rng.f()), 0.95);
                for j in 0..3 {
                    let a = j as f32 * TAU / 3.0 + rng.f(); let (d, h) = (Vec3::new(a.cos(), 0.0, a.sin()), rng.r(1.1, 2.4)); let side = Vec3::new(-d.z, 0.0, d.x) * 0.28;
                    let q = [d * 0.2 - side, d * 0.2 + side, d * 0.9 + Vec3::Y * h].map(|v| at.transform_point3(v));
                    m.tri(q[0], q[2], q[1], c, GRASS);
                }
                if i % 5 == 0 {
                    let c = [hex(0xf4f0e6), hex(0xf0c93a), hex(0x8f7be0)][i / 5 % 3];
                    loft(&mut m, at * Mat4::from_translation(Vec3::Y * 1.9), &[ngon(4, 0.05, -0.3, 0.0), ngon(4, 0.5, 0.0, 0.0), ngon(4, 0.05, 0.25, 0.0)], [0.0, 0.8, 0.1, 0.0], |_, _| c);
                }
            }
        }
        self.mesh = m;
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let last = (self.n - 1) as f32 - 0.01;
        let p = (Vec2::new(x, z) - self.center + Vec2::splat(FAR)).clamp(Vec2::ZERO, Vec2::splat(last));
        let (i, k) = (p.x as usize, p.y as usize); let (u, v) = (p.x - i as f32, p.y - k as f32);
        let g = |k: usize, i: usize| self.g[k * self.n + i];
        (g(k, i) * (1.0 - u) + g(k, i + 1) * u) * (1.0 - v) + (g(k + 1, i) * (1.0 - u) + g(k + 1, i + 1) * u) * v
    }
    /// На воде (а не просто ниже её уровня)
    pub fn wet(&self, x: f32, z: f32) -> bool { Vec2::new(x, z).distance(self.lake) < self.shore * 1.4 && self.height(x, z) < self.water }
    /// На чём стоит герой: земля, а на глубине — держит вода
    pub fn floor(&self, x: f32, z: f32, r: f32, cap: f32) -> f32 {
        let h = |x, z| { let h = self.height(x, z); if self.wet(x, z) { h.max(self.water - DRAFT) } else { h } };
        let mut y = h(x, z);
        if r > 2.0 { for (dx, dz) in ring(r) { y = y.max(h(x + dx, z + dz)); } }
        for s in &self.solids {
            let d = s.at.distance(Vec2::new(x, z));
            if d < s.crown + r && s.top <= cap && (r > 2.0 || d < s.r + r) { y = y.max(s.top); }
        }
        y
    }
    pub fn wall(&self, x: f32, z: f32, r: f32, cap: f32) -> bool {
        self.solids.iter().any(|s| s.top > cap && s.at.distance(Vec2::new(x, z)) < s.r + r)
            || ring(r).any(|(dx, dz)| self.height(x + dx, z + dz) > cap + r * 0.75)
    }
    /// Дерево загораживает эту точку: ствол или крона, которая кверху сужается
    pub fn crown(&self, p: Vec3) -> bool {
        self.solids.iter().any(|s| {
            let k = (p.y - s.base) / (s.top - s.base); let d = s.at.distance(Vec2::new(p.x, p.z));
            k < 1.0 && d < if k < -0.05 { s.r + 0.5 } else { s.crown * (1.15 - k).min(1.0) + 1.5 }
        })
    }

    /// Волны: каждый треугольник плоский, у пловцов расходятся круги
    pub fn waves(&self, o: &mut Mesh, t: f32, swim: &[Vec3], flow: f32) {
        // ручей: вода бежит от истока, `flow` — докуда добежала
        let n = (flow * (self.brook.len() - 1) as f32) as usize;
        let lift = |i: usize, k: usize| self.brook[i][k] + Vec3::Y * (0.22 * (i as f32 * 1.9 - t * 7.0 + k as f32 * 2.1).sin());
        for i in 0..n { for k in 0..2 { for (j, t3) in [[(i, k), (i, k + 1), (i + 1, k)], [(i, k + 1), (i + 1, k + 1), (i + 1, k)]].into_iter().enumerate() {
            let q = t3.map(|(i, k)| lift(i, k)); let q = if (q[1] - q[0]).cross(q[2] - q[0]).y > 0.0 { q } else { [q[0], q[2], q[1]] };
            let foam = ((i * 2 + j) as f32 * 0.7 - t * 5.0 + k as f32).sin().max(0.0).powi(6);
            o.tri(q[0], q[1], q[2], mix(hex(0x3f9fc4), hex(0xd8f3f6), foam * 0.7), [0.0, 0.2, 0.0, 0.0]);
        }}}
        if self.water < self.full - 14.5 { return; }
        let y: Vec<Vec3> = self.net.iter().map(|p| {
            let mut h = 0.42 * (p.x * 0.11 + t * 1.1).sin() + 0.34 * (p.y * 0.14 - t * 0.9 + p.x * 0.05).sin() + 0.16 * ((p.x - p.y) * 0.31 + t * 1.9).sin();
            for s in swim { let d = p.distance(Vec2::new(s.x, s.z)); h += 0.9 * (d * 0.55 - t * 7.0).sin() * (-d / 13.0).exp(); }
            Vec3::new(p.x, self.water + h * 0.8, p.y)
        }).collect();
        let (deep, shoal) = (hex(0x1f6f98), hex(0x6cc9c4));
        for (n, (t, d)) in self.tris.iter().enumerate() {
            let c = dim(mix(shoal, deep, smooth(0.0, 10.0, *d)), 0.93 + 0.14 * hash(n as i32, 7));
            o.tri(y[t[0] as usize], y[t[1] as usize], y[t[2] as usize], c, [0.0, 0.16, 0.0, 0.0]);
        }
    }
}

fn ring(r: f32) -> impl Iterator<Item = (f32, f32)> { (0..8).map(move |i| { let (s, c) = (i as f32 * TAU / 8.0).sin_cos(); (s * r, c * r) }) }

impl Mesh {
    /// Плоская грань; обход против часовой стрелки, если смотреть снаружи
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, col: [f32; 3], mat: [f32; 4]) {
        let nrm = (b - a).cross(c - a).normalize_or(Vec3::Y).into(); let o = self.v.len() as u32;
        for p in [a, b, c] { self.v.push(Vertex { pos: p.into(), nrm, uv: [0.0; 2], col: [col[0], col[1], col[2], 1.0], mat }); }
        self.i.extend([o, o + 1, o + 2]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero::{tests::meadow, Hero, Intent};
    use crate::models::Kind;

    fn go(h: &mut Hero, w: &crate::world::World, dir: Vec2, sec: f32) { for _ in 0..(sec * 120.0) as u32 { h.step(w, Intent { dir, run: true, ..Default::default() }, 1.0 / 120.0); } }

    #[test]
    fn walks_down_the_bridge_and_back_without_a_jump() {
        let w = meadow(); let (top, end) = w.land.as_ref().unwrap().ramp.expect("мостик есть");
        let d = (end - top).with_y(0.0).normalize(); let d2 = Vec2::new(d.x, d.z);
        let mut h = Hero::new(Kind::Clawd, top - d * 8.0);
        for _ in 0..240 { go(&mut h, &w, d2, 1.0 / 120.0 + 0.001); assert!(h.grounded(), "{}", h.pos); }
        assert!((h.pos.y - w.table).abs() < 0.2, "на траве: {}", h.pos);
        go(&mut h, &w, -d2, 3.0);
        assert!(h.pos.y.abs() < 0.2, "снова на плате: {}", h.pos);
    }
    #[test]
    fn swims_across_the_lake() {
        let w = meadow(); let l = w.land.as_ref().unwrap();
        let mut h = Hero::new(Kind::Clawd, Vec3::new(l.lake.x, l.water - DRAFT, l.lake.y));
        go(&mut h, &w, Vec2::ZERO, 1.0);
        assert!((h.pos.y - l.water + DRAFT).abs() < 0.2, "держится на воде: {}", h.pos);
        go(&mut h, &w, Vec2::new(1.0, 0.6), 14.0);
        assert!(!l.wet(h.pos.x, h.pos.z) && h.pos.y > l.water, "вышел на берег: {}", h.pos);
    }
    #[test]
    fn hills_can_be_walked_and_trees_stop() {
        let w = meadow(); let l = w.land.as_ref().unwrap(); let (mut far, mut high) = (0, f32::MIN);
        for i in 0..12 {
            let a = Vec2::from_angle(i as f32 * TAU / 12.0); let p = l.center + a * 125.0;
            let mut h = Hero::new(Kind::Clawd, Vec3::new(p.x, w.floor(p.x, p.y, 1.4, f32::MAX), p.y));
            go(&mut h, &w, a, 8.0);
            let q = Vec2::new(h.pos.x, h.pos.z); high = high.max(h.pos.y - w.table);
            if q.distance(l.center) > 200.0 { far += 1; }
            assert!(l.solids.iter().all(|s| s.top < h.pos.y + 1.0 || s.at.distance(q) > s.r + 1.2), "в дереве: {}", h.pos);
            assert!(q.distance(l.center) <= EDGE + 1.0);
        }
        assert!(far >= 6 && high > 6.0, "{far} {high}");
    }
    #[test]
    fn ground_near_the_board_is_flat_and_the_lake_is_apart() {
        let w = meadow(); let l = w.land.as_ref().unwrap();
        for i in 0..60 { let a = Vec2::from_angle(i as f32) * 78.0 + l.center; assert!(l.height(a.x, a.y) - w.table < 0.1 && l.height(a.x, a.y) - w.table > -16.0); }
        assert!(l.solids.iter().all(|s| !l.wet(s.at.x, s.at.y)) && l.solids.len() > 120);
        assert!(!w.wall(w.min.x - 10.0, w.max.z + 10.0, 2.6, w.table + 0.9));
    }
}
