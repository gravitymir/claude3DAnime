//! Искры, капли металла, дымок и вспышка от инструмента.
use crate::{models::{hex, Tool}, world::{Mesh, Vertex, World}};
use glam::{Mat3, Mat4, Vec3};

const MAX: usize = 900;

/// `cold` — крошка от молотка: не светится
#[derive(Clone)]
struct Spark { p: Vec3, v: Vec3, t: f32, life: f32, cold: bool }
/// `fume` — дым от канифоли: от него кашляют
#[derive(Clone)]
struct Smoke { p: Vec3, v: Vec3, t: f32, life: f32, size: f32, col: u32, fume: bool }
/// Раскалённый след на плате, остывает
#[derive(Clone)]
struct Mark { p: Vec3, heat: f32 }
#[derive(Clone)]
struct Fire { p: Vec3, level: f32, t: f32 }
#[derive(Clone)]
struct Foam { p: Vec3, v: Vec3, t: f32 }
/// Осевшая пена: на плате или на герое (`on`, тогда `p` — относительно него)
#[derive(Clone)]
struct Blob { p: Vec3, t: f32, on: Option<usize> }

const FOAM_G: f32 = 24.0;
const BLOB: f32 = 7.0;
/// Сколько летит пена на такое расстояние
pub fn foam_time(d: f32) -> f32 { (d / 45.0).max(0.25) }

/// Где и чем сейчас работают; `aim` — куда бьёт пена
#[derive(Clone, Copy)]
pub struct Work { pub tool: Tool, pub at: Vec3, pub dir: Vec3, pub who: usize, pub aim: Option<Vec3> }

/// Щит гостя: искры отскакивают от него и быстро гаснут
#[derive(Clone, Copy)]
pub struct Shield { pub at: Vec3, pub r: f32 }

#[derive(Clone)]
pub struct Fx { pub shield: Option<Shield>, /** сколько искр в него ударило за шаг */ pub struck: usize, sparks: Vec<Spark>, smoke: Vec<Smoke>, marks: Vec<Mark>, fires: Vec<Fire>, foam: Vec<Foam>, blobs: Vec<Blob>,
    /// кого задело, куда отшатнуться и дым ли это (иначе пена)
    pub hits: Vec<(usize, Vec3, bool)>,
    /// протёртое тряпочкой блестит
    shine: Vec<(Vec3, f32)>,
    hot: (Vec3, f32), due: f32, puff: f32, flash: f32, /** засветка от сварки: нарастает и спадает плавно, без мигания */ pub wash: f32, lamp: Vec3, tint: Vec3, t: f32,
    /// откуда ни возьмись ветер: угол и сколько ещё продержится
    wind: (f32, f32), rng: u32 }

impl Fx {
    pub fn new() -> Fx { Fx { shield: None, struck: 0, sparks: vec![], smoke: vec![], marks: vec![], fires: vec![], foam: vec![], blobs: vec![], hits: vec![], hot: (Vec3::ZERO, 0.0),
        shine: vec![], due: 0.0, puff: 0.0, flash: 0.0, wash: 0.0, lamp: Vec3::ZERO, tint: Vec3::ONE, t: 0.0, wind: (0.0, 0.0), rng: 0x9e37_79b9 } }
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }
    fn ball(&mut self) -> Vec3 { Vec3::new(self.rand() - 0.5, self.rand() - 0.5, self.rand() - 0.5) * 2.0 }
    #[cfg(test)]
    fn count(&self) -> usize { self.sparks.len() }
    /// Свет от дуги, снопа или огня: место и цвет с яркостью
    pub fn light(&self) -> (Vec3, Vec3) {
        let f = self.fires.iter().max_by(|a, b| a.level.total_cmp(&b.level));
        match f { Some(f) if f.level * 0.6 > self.flash => (f.p + Vec3::Y * 2.5, Vec3::new(1.2, 0.5, 0.14) * f.level * (0.5 + 0.12 * (self.t * 23.0).sin())), _ => (self.lamp, self.tint * self.flash) }
    }
    pub fn burning(&self) -> usize { self.fires.len() }
    /// Ближайший огонь
    pub fn fire(&self, p: Vec3) -> Option<Vec3> { self.fires.iter().map(|f| f.p).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p))) }
    pub fn ignite(&mut self, p: Vec3) {
        if self.fires.len() < 3 && self.fires.iter().all(|f| f.p.distance(p) > 5.0) { self.fires.push(Fire { p, level: 0.15, t: 0.0 }); }
    }
    fn smoke(&mut self, p: Vec3, v: Vec3, life: f32, size: f32, col: u32, fume: bool) {
        if self.smoke.len() < 220 { self.smoke.push(Smoke { p, v, t: 0.0, life, size, col, fume }); }
    }
    /// Цветные брызги
    pub fn puff(&mut self, p: Vec3, n: usize, speed: f32, col: u32) {
        for _ in 0..n { let b = self.ball(); let life = 0.4 + self.rand() * 0.4; self.smoke(p + b * 0.5, b * speed + Vec3::Y * speed * 0.3, life, 0.9, col, false); }
    }
    /// Щупы коротнули
    pub fn zap(&mut self, at: Vec3, head: Vec3) {
        self.lamp = at + Vec3::Y; self.tint = Vec3::new(0.6, 0.85, 1.3); self.flash = 2.6;
        for _ in 0..40 { let b = self.ball(); let life = 0.3 + self.rand() * 0.5; self.sparks.push(Spark { p: at, v: Vec3::new(b.x * 22.0, 8.0 + b.y.abs() * 24.0, b.z * 22.0), t: 0.0, life, cold: false }); }
        for i in 0..10 { let b = self.ball(); self.smoke(head + b, b * 2.0 + Vec3::Y * (3.0 + i as f32 * 0.8), 1.3, 1.2, 0x4a4e54, false); }
    }

    /// `heroes` — середины героев: в них попадают дым и пена
    pub fn step(&mut self, w: &World, work: Option<Work>, heroes: &[Vec3], dt: f32) {
        self.t += dt; self.hits.clear(); self.struck = 0;
        // ветер дует в случайную сторону и время от времени меняется; ни на кого не наводится
        self.wind.1 -= dt;
        if self.wind.1 <= 0.0 { self.wind = (self.rand() * std::f32::consts::TAU, 6.0 + self.rand() * 8.0); }
        let wind = Vec3::new(self.wind.0.cos(), 0.0, self.wind.0.sin());
        let goal = if let Some(k) = work {
            let (rate, tint, glow) = match k.tool {
                Tool::Weld => (90.0, Vec3::new(0.62, 0.80, 1.25), 0.45), Tool::Grind => (340.0, Vec3::new(1.25, 0.62, 0.20), 0.35),
                Tool::Solder => (0.0, Vec3::new(1.2, 0.55, 0.2), 0.06), Tool::Jack => (45.0, Vec3::ONE, 0.0), Tool::Ext => (75.0, Vec3::ONE, 0.0), Tool::Meter | Tool::Wipe | Tool::Scope => (0.0, Vec3::ONE, 0.0),
            };
            if glow > 0.0 { self.lamp = k.at + Vec3::Y * 0.8; self.tint = tint; }
            self.due += rate * dt;
            while self.due >= 1.0 {
                self.due -= 1.0;
                let b = self.ball();
                if k.tool == Tool::Ext {
                    let ahead = k.at + k.dir * 11.0;
                    let to = k.aim.unwrap_or(ahead.with_y(w.height(ahead.x, ahead.z)));
                    let tf = foam_time(to.distance(k.at));
                    if self.foam.len() < 300 { self.foam.push(Foam { p: k.at, v: (to - k.at) / tf + Vec3::Y * 0.5 * FOAM_G * tf + b * 2.2, t: 0.0 }); }
                    continue;
                }
                if self.sparks.len() >= MAX { continue; }
                let (v, life) = match k.tool {
                    Tool::Weld => (Vec3::new(b.x * 14.0, 8.0 + b.y.abs() * 16.0, b.z * 14.0), 0.35 + self.rand() * 0.6),
                    Tool::Jack => (Vec3::new(b.x * 20.0, 8.0 + b.y.abs() * 18.0, b.z * 20.0), 0.5 + self.rand() * 0.7),
                    // болгарка: плотный сноп вперёд через всю плату
                    _ => { let s = 50.0 + self.rand() * 55.0; ((k.dir + Vec3::Y * 0.40 + b * Vec3::new(0.14, 0.2, 0.14)) * s, 0.7 + self.rand() * 1.1) }
                };
                self.sparks.push(Spark { p: k.at + b * 0.2, v, t: 0.0, life, cold: k.tool == Tool::Jack });
            }
            self.puff -= dt;
            if self.puff <= 0.0 {
                let b = self.ball(); let up = k.at + b * 0.5 + Vec3::Y * 0.6;
                match k.tool {
                    Tool::Weld => { self.puff = 0.09; self.smoke(up, Vec3::new(0.6, 4.5, 0.3), 1.4, 0.9, 0xc4c8d2, false); }
                    Tool::Solder => {                                                       // дым уносит ветром
                        self.puff = 0.07;
                        self.smoke(up, wind * 6.0 + Vec3::Y * 5.0 + b * 1.3, 6.0, 3.2, 0xe9edf2, true);
                    }
                    Tool::Wipe => { self.puff = 0.16; self.shine.push((k.at + b.with_y(0.0) * 2.6 + Vec3::Y * 0.5, 0.0)); }
                    Tool::Jack => { self.puff = 0.035; self.smoke(k.at + b.with_y(0.3), Vec3::new(b.x * 9.0, 1.5 + b.y.abs() * 3.0, b.z * 9.0), 0.9, 1.9, 0xa89c88, false); }
                    _ => {}
                }
            }
            if matches!(k.tool, Tool::Weld | Tool::Grind | Tool::Solder) {
                if self.marks.last().is_none_or(|m| m.p.distance(k.at) > 0.45) { self.marks.push(Mark { p: k.at, heat: 1.0 }); if self.marks.len() > 80 { self.marks.remove(0); } }
                else if let Some(m) = self.marks.last_mut() { m.heat = 1.0; }
            }
            // долго греть одно место — может загореться
            if matches!(k.tool, Tool::Weld | Tool::Grind) {
                if self.hot.0.distance(k.at) > 2.5 { self.hot = (k.at, 0.0); }
                self.hot.1 += dt;
                if self.hot.1 > 2.0 && self.rand() < dt * 0.4 { self.ignite(k.at); self.hot.1 = 0.0; }
            }
            // дуга мерцает, сноп светит ровнее
            let r = self.rand(); if k.tool == Tool::Weld { glow + r * 0.9 } else { glow * (1.0 + r * 0.6) }
        } else { self.due = 0.0; self.hot.1 = 0.0; 0.0 };
        for s in &mut self.shine { s.1 += dt; }
        self.shine.retain(|s| s.1 < 1.1);
        let arc = work.is_some_and(|k| k.tool == Tool::Weld) as i32 as f32;
        self.wash += (arc - self.wash) * (dt * if arc > 0.0 { 5.0 } else { 3.0 }).min(1.0); if self.wash < 0.004 { self.wash = 0.0; }
        self.flash += (goal - self.flash) * (dt * if goal > 0.0 { 45.0 } else { 14.0 }).min(1.0);

        for i in 0..self.fires.len() {
            let f = &mut self.fires[i];
            f.t += dt;
            f.level = (f.level + if f.t > 25.0 { -0.4 } else { 0.35 } * dt).min(1.0);
            let (p, l) = (f.p, f.level);
            if self.rand() < dt * 9.0 * l { let b = self.ball(); self.smoke(p + b + Vec3::Y * 3.0, wind * 2.5 + Vec3::Y * 6.5 + b, 2.6, 2.6, 0x2e3136, false); }
        }
        for s in &mut self.sparks {
            s.t += dt; s.v.y -= 42.0 * dt; s.v *= 1.0 - 0.5 * dt;
            let mut q = s.p + s.v * dt;
            if let Some(d) = self.shield {
                let n = q - d.at;
                if n.length() < d.r && s.v.dot(n) < 0.0 && !s.cold {
                    let n = n.normalize_or(Vec3::Y); let v = s.v - 2.0 * s.v.dot(n) * n;
                    s.v = v * 0.45 + Vec3::Y * 6.0; s.life = s.life.min(s.t + 0.4); q = d.at + n * d.r; self.struck += 1;
                }
            }
            let h = w.height(q.x, q.z);
            if q.y >= h { s.p = q; }
            else if s.p.y >= h - 0.3 { s.v = Vec3::new(s.v.x * 0.7, s.v.y.abs() * 0.42, s.v.z * 0.7); s.p = Vec3::new(q.x, h + 0.02, q.z); }   // отскок от платы
            else { s.v.x *= -0.35; s.v.z *= -0.35; }                                                                                              // ударилась в стенку детали
        }
        self.sparks.retain(|s| s.t < s.life);

        let who = work.map(|k| k.who);
        for s in &mut self.smoke {
            s.t += dt; s.p += s.v * dt;
            if s.fume && s.t > 0.6 && s.t < s.life * 0.85 {
                for (i, h) in heroes.iter().enumerate() { if Some(i) != who && s.p.distance(*h) < 4.5 { self.hits.push((i, s.v, true)); } }
            }
        }
        self.smoke.retain(|s| s.t < s.life);

        // пена: летит дугой, гасит огонь, липнет к плате и к героям
        let (foam, mut left) = (std::mem::take(&mut self.foam), vec![]);
        for mut f in foam {
            f.t += dt; f.v.y -= FOAM_G * dt; f.p += f.v * dt;
            if let Some((i, h)) = heroes.iter().enumerate().find(|(i, h)| Some(*i) != who && f.p.distance(**h) < 3.6) {
                self.hits.push((i, f.v, false));
                if self.blobs.iter().filter(|b| b.on == Some(i)).count() < 14 { self.blobs.push(Blob { p: f.p - *h, t: 0.0, on: Some(i) }); }
                continue;
            }
            let h = w.height(f.p.x, f.p.z);
            if f.p.y > h { if f.t < 5.0 { left.push(f); } continue; }
            for q in &mut self.fires { if Vec3::new(q.p.x - f.p.x, 0.0, q.p.z - f.p.z).length() < 4.5 { q.level -= 0.016; } }
            if self.blobs.len() >= 260 { self.blobs.remove(0); }
            self.blobs.push(Blob { p: f.p.with_y(if f.p.y < h - 1.0 { f.p.y } else { h }), t: 0.0, on: None });
        }
        self.foam = left;
        for i in 0..self.fires.len() { if self.fires[i].level <= 0.0 { let p = self.fires[i].p; for _ in 0..8 { let b = self.ball(); self.smoke(p + b, b * 2.0 + Vec3::Y * 5.0, 1.6, 2.2, 0xe4e9ef, false); } } }
        self.fires.retain(|f| f.level > 0.0);
        for b in &mut self.blobs { b.t += dt; }
        self.blobs.retain(|b| b.t < BLOB);
        for m in &mut self.marks { m.heat -= dt * 0.22; }
        self.marks.retain(|m| m.heat > 0.0);
    }

    /// `solid` — кубики, `glow` — свечение (складывается с картинкой), `cam` — где камера
    pub fn draw(&self, solid: &mut Mesh, glow: &mut Mesh, heroes: &[Vec3], cam: Vec3) {
        for m in &self.marks {
            let k = m.heat.min(1.0);
            let c = [0.10 + 0.9 * k, 0.10 + 0.35 * k * k, 0.11 + 0.1 * k * k * k];
            solid.cube(Mat4::from_translation(m.p) * Mat4::from_scale(Vec3::new(0.6, 0.16, 0.6)), c, [0.5, 0.5, 2.5 * k * k, 0.0]);
        }
        for (p, t) in &self.shine {
            let k = (t / 1.1 * std::f32::consts::PI).sin().max(0.01);
            crate::brain::star(solid, crate::cast::facing(*p + Vec3::Y * *t, cam) * Mat4::from_rotation_z(t * 1.5), 0.9 * k, 0xe8fbff);
        }
        for s in &self.smoke {
            let k = s.t / s.life;
            if s.p.distance(cam) < 3.0 { continue; }
            solid.cube(Mat4::from_translation(s.p) * Mat4::from_rotation_y(s.t * 2.0) * Mat4::from_scale(Vec3::splat(s.size * (k * 4.0).min(1.0) * (1.0 - k))), hex(s.col), [0.0, 1.0, 0.1, 0.0]);
        }
        let foam = |solid: &mut Mesh, p: Vec3, d: f32, i: usize| solid.cube(Mat4::from_translation(p) * Mat4::from_rotation_y(i as f32 * 1.7) * Mat4::from_scale(Vec3::splat(d)),
            hex([0xffffff, 0xeef6ff, 0xdfefff][i % 3]), [0.0, 0.9, 0.12, 0.0]);
        for (i, f) in self.foam.iter().enumerate() { foam(solid, f.p, (0.4 + f.t * 2.0).min(1.3), i); }
        for (i, b) in self.blobs.iter().enumerate() {
            let p = match b.on { Some(k) => heroes[k] + b.p, None => b.p };
            foam(solid, p, 1.5 * ((BLOB - b.t) / 1.5).min(1.0), i);
        }
        for f in &self.fires {
            for i in 0..18 {
                let a = i as f32 * 2.4; let r = (i as f32 / 18.0).sqrt() * 2.2;
                let h = (0.8 + 1.7 * (self.t * 9.0 + a * 3.0).sin().abs()) * (1.4 - r * 0.35) * f.level.max(0.0) * 1.7;
                let c = hex([0xffe27a, 0xffa12e, 0xff5a1f][i % 3]);
                let g = f.level.max(0.05);
                solid.cube(Mat4::from_translation(f.p + Vec3::new(a.cos() * r * g, h * 0.5, a.sin() * r * g)) * Mat4::from_rotation_y(a) * Mat4::from_scale(Vec3::new(1.1 * g, h, 1.1 * g)), c, [0.0, 1.0, 2.2, 0.0]);
            }
            halo(glow, f.p + Vec3::Y * 2.0, 7.0, Vec3::new(0.5, 0.2, 0.05) * f.level * (f.p.distance(cam) / 16.0).clamp(0.3, 1.0), cam);
        }
        for s in &self.sparks {
            if s.cold { solid.cube(Mat4::from_translation(s.p) * Mat4::from_rotation_y(s.t * 9.0) * Mat4::from_rotation_x(s.t * 7.0) * Mat4::from_scale(Vec3::splat(0.4)), hex(0x5a5e64), [0.0, 1.0, 0.0, 0.0]); continue; }
            let near = ((s.p.distance(cam) - 3.0) / 14.0).clamp(0.0, 1.0);          // у самых глаз не слепит
            if near == 0.0 { continue; }
            let k = 1.0 - s.t / s.life;                               // 1 — только вылетела, 0 — гаснет
            let c = Vec3::new(1.0, 0.18 + 0.62 * k, 0.03 + 0.42 * k * k);
            let l = s.v.length();
            let z = s.v / l.max(0.01);
            let x = z.any_orthonormal_vector();
            let r = Mat4::from_mat3(Mat3::from_cols(x, z.cross(x), z));
            let len = (l * 0.032).clamp(0.2, 2.6);
            solid.cube(Mat4::from_translation(s.p) * r * Mat4::from_scale(Vec3::new(0.12, 0.12, len)), c.into(), [0.0, 1.0, 1.0 + 3.0 * k, 0.0]);
            halo(glow, s.p, 0.75, c * 0.28 * k * near, cam);
        }
        if self.flash > 0.02 {
            let c = self.tint * self.flash * (self.lamp.distance(cam) / 16.0).clamp(0.35, 1.0);
            halo(glow, self.lamp, 7.0, c * 0.55, cam);
            halo(glow, self.lamp, 1.6, c * 2.0 + Vec3::splat(c.max_element()), cam);
        }
    }
}

/// Круглое пятно света лицом к камере
pub fn halo(o: &mut Mesh, p: Vec3, r: f32, c: Vec3, cam: Vec3) {
    let n = (cam - p).normalize_or(Vec3::Z);
    let x = Vec3::Y.cross(n).normalize_or(Vec3::X); let y = n.cross(x);
    let i = o.v.len() as u32;
    for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        o.v.push(Vertex { pos: (p + (x * a + y * b) * r + n * 0.4).into(), nrm: n.into(), uv: [a, b], col: [c.x, c.y, c.z, 1.0], mat: [0.0; 4] });
    }
    o.i.extend([0, 1, 2, 0, 2, 3].map(|k| i + k));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero::tests::world;
    #[test]
    fn sparks_fly_forward_stay_above_ground_and_die() {
        let w = world(); let mut f = Fx::new();
        let k = Work { tool: Tool::Grind, at: Vec3::new(0.0, 1.0, -30.0), dir: Vec3::Z, who: 0, aim: None };
        for _ in 0..180 { f.step(&w, Some(k), &[], 1.0 / 120.0); }
        assert!(f.count() > 200 && f.count() <= MAX);
        assert!(f.sparks.iter().any(|s| s.p.z > 10.0), "долетают далеко");
        let bad = f.sparks.iter().filter(|s| s.p.y < w.table - 0.1).count(); assert_eq!(bad, 0);
        assert!(f.light().1.length() > 0.1);
        for _ in 0..400 { f.step(&w, None, &[], 1.0 / 120.0); }
        assert_eq!(f.count(), 0); assert!(f.light().1.length() < 0.01);
    }
    #[test]
    fn smoke_ignores_heroes_but_makes_them_cough() {
        let w = world(); let k = Work { tool: Tool::Solder, at: Vec3::new(0.0, 0.2, -30.0), dir: Vec3::Z, who: 0, aim: None };
        let run = |h: &[Vec3]| { let mut f = Fx::new(); let mut n = 0; for _ in 0..600 { f.step(&w, Some(k), h, 1.0 / 120.0); n += f.hits.len(); } (f.smoke.iter().map(|s| s.p).collect::<Vec<_>>(), n) };
        let (path, _) = run(&[]);
        let far = Vec3::new(500.0, 10.0, 0.0);
        let (p1, n1) = run(&[Vec3::ZERO, far]); assert!(p1 == path && n1 == 0, "летит одинаково, кто бы где ни был");
        let (p2, n2) = run(&[Vec3::ZERO, path[path.len() / 2]]); assert!(p2 == path && n2 > 0, "кто в дыму — кашляет");
    }
    #[test]
    fn foam_puts_the_fire_out() {
        let w = world(); let mut f = Fx::new(); let p = Vec3::new(0.0, 0.0, -20.0);
        f.ignite(p);
        for _ in 0..360 { f.step(&w, None, &[], 1.0 / 120.0); }
        assert!(f.fire(p).is_some() && f.light().1.length() > 0.2, "разгорелся и светит");
        let k = Work { tool: Tool::Ext, at: Vec3::new(0.0, 4.5, -28.0), dir: Vec3::Z, who: 0, aim: Some(p) };
        for _ in 0..360 { f.step(&w, Some(k), &[], 1.0 / 120.0); }
        assert!(f.fire(p).is_none());
        for _ in 0..1200 { f.step(&w, None, &[], 1.0 / 120.0); }
        assert!(f.blobs.is_empty() && f.foam.is_empty(), "пена растаяла");
    }
}
