//! Телепорт Клода: далеко бежать — иногда растворяется в световом дожде или в закрученном облаке и появляется у детали.
use crate::{act::ease, cast::Cast, fx::halo, models::hex, world::Mesh};
use glam::{Mat4, Vec3};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look { Rain, Cloud }
#[derive(Clone)]
pub struct Jump { pub look: Look, t: f32, from: Vec3, to: Vec3, face: f32, shown: bool }

const FAR: f32 = 40.0;           // ближе — добежит
const GONE: f32 = 1.0;           // растаял
const THERE: f32 = 1.7;          // уже у детали, ещё невидимый
const END: f32 = 2.4;

/// Своя для каждого кубика случайность, одинаковая во всех кадрах
fn dice(i: usize, k: u32) -> f32 { let h = (i as u32 + 1).wrapping_mul(0x9e37_79b1) ^ k.wrapping_mul(0x85eb_ca77); let h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d); ((h ^ h >> 12) >> 8) as f32 / (1u32 << 24) as f32 }

impl Jump {
    fn drop(&self) -> f32 { if self.look == Look::Cloud { 6.0 } else { 0.0 } }
    pub fn seen(&self) -> f32 { if self.t < THERE { 1.0 - ease((self.t - 0.55) / 0.4) } else { ease((self.t - THERE) / 0.3) } }
    /// В дожде он ещё и вытягивается вверх, как нить
    pub fn tall(&self) -> f32 { if self.look == Look::Rain { 1.0 + (1.0 - self.seen()) * 3.0 / self.seen().max(0.1) } else { 1.0 } }
    /// Невидимый Клод скользит к детали, а с ним и камера; из облака он выпадает сверху
    pub fn place(&self) -> (Vec3, f32) {
        let fall = ((self.t - THERE - 0.15) / 0.4).clamp(0.0, 1.0);
        let k = ease((self.t - GONE) / (THERE - GONE));
        (self.from.lerp(self.to, k) + Vec3::Y * self.drop() * k * (1.0 - fall * fall), self.face + ease(self.t / GONE) * std::f32::consts::TAU)
    }
}

impl Cast {
    /// Дорога до детали дальняя — в трети случаев телепорт
    pub fn maybe_jump(&mut self) {
        let a = &self.all[0]; let Some(to) = a.order.as_ref().map(|o| o.to) else { return };
        if a.hero.pos.distance(to) < FAR || !a.hero.grounded() || a.leap.is_some() || a.hero.lift() > 0.1 || self.rand() > 0.33 { return; }
        let look = if self.rand() < 0.5 { Look::Rain } else { Look::Cloud };
        self.jump(look, to);
    }
    pub fn jump(&mut self, look: Look, to: Vec3) {
        let h = &self.all[0].hero;
        self.props.jump = Some(Jump { look, t: 0.0, from: h.pos, to, face: h.face, shown: false });
    }
    pub fn step_jump(&mut self, dt: f32) {
        let Some(j) = &mut self.props.jump else { return };
        j.t += dt;
        if j.t >= THERE + 0.55 && !j.shown {
            j.shown = true; let (to, c) = (j.to, if j.look == Look::Cloud { 0xb9a8ff } else { 0xbfe9ff });
            self.all[0].hero.kick(-7.0); self.fx.puff(to + Vec3::Y * 0.4, 12, 8.0, c);
        }
        if self.props.jump.as_ref().is_some_and(|j| j.t >= END) { self.props.jump = None; let h = &mut self.all[0].hero; h.fade = 1.0; h.tall = 1.0; h.land(); }
    }
    pub fn draw_jump(&self, o: &mut Mesh, glow: &mut Mesh, cam: Vec3) {
        let Some(j) = &self.props.jump else { return };
        let t = j.t;
        // два пятна: там, где исчез, и там, где появится; сила и сколько оно уже живёт
        for (at, k, age, here) in [(j.from, ease(t / 0.4) * ease((1.5 - t) / 0.5), t, true), (j.to, ease((t - 1.2) / 0.4) * ease((END - t) / 0.45), t - 1.2, false)] {
            if k < 0.01 { continue; }
            match j.look {
                Look::Rain => {
                    for i in 0..70 {
                        // струи света: уносят вверх, а у детали льются вниз
                        let (a, r) = (dice(i, 1) * std::f32::consts::TAU, dice(i, 2).sqrt() * 5.0);
                        let f = (dice(i, 3) + age * (0.9 + dice(i, 4) * 0.9)).fract(); let f = if here { f } else { 1.0 - f };
                        let len = (1.2 + dice(i, 5) * 3.4) * k;
                        let c = [0xffffff, 0xbfe9ff, 0x7fcfff][i % 3];
                        o.cube(Mat4::from_translation(at + Vec3::new(a.cos() * r, f * 32.0 + len * 0.5, a.sin() * r)) * Mat4::from_scale(Vec3::new(0.17 * k, len * (1.0 - f * 0.6), 0.17 * k)), hex(c), [0.0, 0.8, 0.9, 0.0]);
                    }
                    halo(glow, at + Vec3::Y * 3.5, 9.0, Vec3::new(0.2, 0.42, 0.6) * k, cam);
                }
                Look::Cloud => {
                    let up = if here { 3.0 + 26.0 * ((t - 1.0) / 0.5).clamp(0.0, 1.0).powi(2) } else { 8.0 };
                    let wide = if here { 1.0 - 0.4 * ease((t - 1.0) / 0.5) } else { 1.0 + 0.6 * ease((t - THERE) / 0.6) };
                    for i in 0..90 {
                        let a = dice(i, 1) * std::f32::consts::TAU + age * (2.5 + dice(i, 2) * 4.0);
                        let (r, h) = ((0.5 + dice(i, 3) * 0.6) * 5.2 * wide * k, (dice(i, 4) - 0.5) * 8.0 * k);
                        let s = (0.4 + dice(i, 5) * 0.8) * k;
                        o.cube(Mat4::from_translation(at + Vec3::new(a.cos() * r, up + h, a.sin() * r)) * Mat4::from_rotation_y(a * 2.0) * Mat4::from_scale(Vec3::splat(s)), hex([0xb9a8ff, 0xd9ceff, 0x8f7bff][i % 3]), [0.0, 0.8, 0.8, 0.0]);
                    }
                    halo(glow, at + Vec3::Y * up, 9.0, Vec3::new(0.32, 0.26, 0.6) * k, cam);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{act::Order, hero::{tests::world, Intent}, models::Tool};
    #[test]
    fn vanishes_here_and_works_there() {
        for look in [Look::Rain, Look::Cloud] {
            let w = world(); let mut c = Cast::new(&w); c.auto = true;
            let to = Vec3::new(-35.0, 0.0, -35.0); let from = c.all[0].hero.pos;
            c.all[0].order = Some(Order::new((to, to - Vec3::Z * 6.0), Some(Tool::Solder), 0.6));
            c.jump(look, to);
            let (mut hidden, mut worked, mut t) = (false, false, 0.0);
            while c.busy() && t < 8.0 {
                c.step(&w, Intent::default(), 1.0 / 120.0); t += 1.0 / 120.0;
                hidden |= c.all[0].hero.fade < 0.01; worked |= c.work.is_some();
                if c.all[0].hero.fade > 0.5 { let p = c.all[0].hero.pos; assert!(p.distance(from) < 1.0 || p.distance(to) < 7.0, "виден в пути: {p}"); }
            }
            assert!(hidden && worked && t < 5.0 && c.all[0].hero.fade == 1.0 && c.all[0].hero.pos.distance(to) < 2.0, "{look:?} {t} {}", c.all[0].hero.pos);
        }
    }
}
