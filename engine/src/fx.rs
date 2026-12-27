//! Искры, капли металла, дымок и вспышка от инструмента.
use crate::{models::{hex, Tool}, world::{Mesh, Vertex, World}};
use glam::{Mat3, Mat4, Vec3};

const MAX: usize = 900;

struct Spark { p: Vec3, v: Vec3, t: f32, life: f32 }
struct Smoke { p: Vec3, t: f32 }
/// Раскалённый след на плате, остывает
struct Mark { p: Vec3, heat: f32 }

/// Где и чем сейчас работают
#[derive(Clone, Copy)]
pub struct Work { pub tool: Tool, pub at: Vec3, pub dir: Vec3, pub who: usize }

pub struct Fx { sparks: Vec<Spark>, smoke: Vec<Smoke>, marks: Vec<Mark>, due: f32, puff: f32, flash: f32, lamp: Vec3, tint: Vec3, rng: u32 }

impl Fx {
    pub fn new() -> Fx { Fx { sparks: vec![], smoke: vec![], marks: vec![], due: 0.0, puff: 0.0, flash: 0.0, lamp: Vec3::ZERO, tint: Vec3::ONE, rng: 0x9e37_79b9 } }
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }
    fn ball(&mut self) -> Vec3 { Vec3::new(self.rand() - 0.5, self.rand() - 0.5, self.rand() - 0.5) * 2.0 }
    #[cfg(test)]
    fn count(&self) -> usize { self.sparks.len() }
    /// Свет от дуги или снопа: место и цвет с яркостью
    pub fn light(&self) -> (Vec3, Vec3) { (self.lamp, self.tint * self.flash) }

    pub fn step(&mut self, w: &World, work: Option<Work>, dt: f32) {
        let goal = if let Some(k) = work {
            let (rate, tint) = match k.tool { Tool::Weld => (90.0, Vec3::new(0.62, 0.80, 1.25)), Tool::Grind => (340.0, Vec3::new(1.25, 0.62, 0.20)) };
            self.lamp = k.at + Vec3::Y * 0.8; self.tint = tint;
            self.due += rate * dt;
            while self.due >= 1.0 {
                self.due -= 1.0;
                if self.sparks.len() >= MAX { continue; }
                let b = self.ball();
                let (v, life) = match k.tool {
                    Tool::Weld => (Vec3::new(b.x * 14.0, 8.0 + b.y.abs() * 16.0, b.z * 14.0), 0.35 + self.rand() * 0.6),
                    // болгарка: плотный сноп вперёд через всю плату
                    Tool::Grind => { let s = 50.0 + self.rand() * 55.0; ((k.dir + Vec3::Y * 0.40 + b * Vec3::new(0.14, 0.2, 0.14)) * s, 0.7 + self.rand() * 1.1) }
                };
                self.sparks.push(Spark { p: k.at + b * 0.2, v, t: 0.0, life });
            }
            self.puff -= dt;
            if self.puff <= 0.0 && k.tool == Tool::Weld { self.puff = 0.09; let b = self.ball(); self.smoke.push(Smoke { p: k.at + b * 0.5 + Vec3::Y * 0.6, t: 0.0 }); }
            if self.marks.last().is_none_or(|m| m.p.distance(k.at) > 0.45) { self.marks.push(Mark { p: k.at, heat: 1.0 }); if self.marks.len() > 80 { self.marks.remove(0); } }
            else if let Some(m) = self.marks.last_mut() { m.heat = 1.0; }
            // дуга мерцает, сноп светит ровнее
            let r = self.rand(); if k.tool == Tool::Weld { 0.45 + r * 0.9 } else { 0.35 + r * 0.2 }
        } else { self.due = 0.0; 0.0 };
        self.flash += (goal - self.flash) * (dt * if goal > 0.0 { 45.0 } else { 14.0 }).min(1.0);

        for s in &mut self.sparks {
            s.t += dt; s.v.y -= 42.0 * dt; s.v *= 1.0 - 0.5 * dt;
            let q = s.p + s.v * dt;
            let h = w.height(q.x, q.z);
            if q.y >= h { s.p = q; }
            else if s.p.y >= h - 0.3 { s.v = Vec3::new(s.v.x * 0.7, s.v.y.abs() * 0.42, s.v.z * 0.7); s.p = Vec3::new(q.x, h + 0.02, q.z); }   // отскок от платы
            else { s.v.x *= -0.35; s.v.z *= -0.35; }                                                                                              // ударилась в стенку детали
        }
        self.sparks.retain(|s| s.t < s.life);
        for s in &mut self.smoke { s.t += dt; s.p += Vec3::new(0.6, 4.5, 0.3) * dt; }
        self.smoke.retain(|s| s.t < 1.4);
        for m in &mut self.marks { m.heat -= dt * 0.22; }
        self.marks.retain(|m| m.heat > 0.0);
    }

    /// `solid` — кубики, `glow` — свечение (складывается с картинкой), `cam` — где камера
    pub fn draw(&self, solid: &mut Mesh, glow: &mut Mesh, cam: Vec3) {
        for m in &self.marks {
            let k = m.heat.min(1.0);
            let c = [0.10 + 0.9 * k, 0.10 + 0.35 * k * k, 0.11 + 0.1 * k * k * k];
            solid.cube(Mat4::from_translation(m.p) * Mat4::from_scale(Vec3::new(0.6, 0.16, 0.6)), c, [0.5, 0.5, 2.5 * k * k, 0.0]);
        }
        for s in &self.smoke {
            let k = s.t / 1.4;
            solid.cube(Mat4::from_translation(s.p) * Mat4::from_rotation_y(s.t * 2.0) * Mat4::from_scale(Vec3::splat(0.9 * (k * 4.0).min(1.0) * (1.0 - k))), hex(0xc4c8d2), [0.0, 1.0, 0.1, 0.0]);
        }
        for s in &self.sparks {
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
        let k = Work { tool: Tool::Grind, at: Vec3::new(0.0, 1.0, -30.0), dir: Vec3::Z, who: 0 };
        for _ in 0..180 { f.step(&w, Some(k), 1.0 / 120.0); }
        assert!(f.count() > 200 && f.count() <= MAX);
        assert!(f.sparks.iter().any(|s| s.p.z > 10.0), "долетают далеко");
        let bad = f.sparks.iter().filter(|s| s.p.y < w.table - 0.1).count(); assert_eq!(bad, 0);
        assert!(f.light().1.length() > 0.1);
        for _ in 0..400 { f.step(&w, None, 1.0 / 120.0); }
        assert_eq!(f.count(), 0); assert!(f.light().1.length() < 0.01);
    }
}
