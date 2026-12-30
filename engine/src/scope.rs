//! Осциллограф: какой сигнал у какой детали и большое окошко с графиком над Клодом.
use crate::{models::hex, text, world::{Mesh, World}};
use glam::{Mat4, Vec3};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sig { Voice, Tone, Clock, Pwm, Data, Ripple, Sine }

/// Ширина и высота окошка
pub const SIZE: (f32, f32) = (15.0, 8.6);
const LIT: [f32; 4] = [0.0, 0.6, 0.6, 0.0];

/// Буквы в имени детали: «U4» → «U»
fn kind(name: &str) -> &str { &name[..name.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(name.len())] }
impl Sig {
    pub fn of(name: &str) -> Sig {
        match kind(name) {
            "MK" | "MIC" | "M" => Sig::Voice, "LS" | "BZ" | "SP" | "SPK" => Sig::Tone, "Y" | "X" | "XTAL" => Sig::Clock,
            "L" | "Q" => Sig::Pwm, "U" | "IC" | "J" | "P" => Sig::Data, "C" | "BT" => Sig::Ripple, _ => Sig::Sine,
        }
    }
    /// Такое интереснее всего смотреть на графике
    pub fn lively(name: &str) -> bool { matches!(Sig::of(name), Sig::Voice | Sig::Tone | Sig::Clock | Sig::Pwm) }
    fn label(self) -> &'static str { match self { Sig::Voice => "MIC", Sig::Tone => "TONE", Sig::Clock => "CLK", Sig::Pwm => "PWM", Sig::Data => "DATA", Sig::Ripple => "RIPPLE", Sig::Sine => "SIG" } }
    /// Уровень от −1 до 1; `x` — по экрану от 0 до 1, `t` — секунды
    pub fn level(self, x: f32, t: f32) -> f32 {
        let sq = |v: f32, duty: f32| if v.rem_euclid(1.0) < duty { 0.75 } else { -0.75 };
        match self {
            // голос: слоги набегают, дрожат и стихают
            Sig::Voice => { let p = x * 2.0 + t * 1.1; let loud = (p * 2.3).sin().max(0.0) * (0.55 + 0.45 * (p * 5.1).sin()); (loud * ((p * 47.0).sin() * 0.6 + (p * 83.0).sin() * 0.4) + (p * 131.0).sin() * 0.04).clamp(-1.0, 1.0) }
            Sig::Tone => ((x * 6.0 + t * 0.8) * TAU).sin() * (0.65 + 0.3 * (t * 3.0).sin()),
            Sig::Clock => sq(x * 7.0 + t * 0.7, 0.5),
            Sig::Pwm => sq(x * 5.0 + t * 0.6, 0.5 + 0.35 * (t * 1.3).sin()),
            Sig::Data => { let i = (x * 18.0 + t * 7.0).floor() as i32 as u32; let h = i.wrapping_mul(0x9e37_79b1); if (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d) >> 31 == 1 { 0.75 } else { -0.75 } }
            Sig::Ripple => { let p = (x * 5.0 + t * 0.6).rem_euclid(1.0); 0.25 + if p < 0.2 { p / 0.2 } else { 1.0 - (p - 0.2) / 0.8 } * 0.5 }
            Sig::Sine => ((x * 2.5 + t * 0.6) * TAU).sin() * 0.8,
        }
    }
}

/// Деталь, на которой стоит щуп
pub fn part(w: &World, p: Vec3) -> Option<&str> {
    let far = |(a, b): &(Vec3, Vec3)| (p.clamp(a.min(*b), a.max(*b)) - p).with_y(0.0).length();
    w.parts.iter().map(|(n, q)| (n, far(q))).filter(|x| x.1 < 5.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0.as_str())
}

/// График: середина в начале координат, лицом к +z, ширина `w`, высота `h`
pub fn trace(o: &mut Mesh, m: Mat4, sig: Sig, (w, h): (f32, f32), t: f32, thick: f32, n: usize) {
    let at = |i: usize| { let x = i as f32 / n as f32; Vec3::new((x - 0.5) * w, sig.level(x, t) * h * 0.5, 0.0) };
    for i in 0..n {
        let (a, b) = (at(i), at(i + 1)); let d = b - a;
        o.cube(m * Mat4::from_translation((a + b) * 0.5) * Mat4::from_rotation_z(d.y.atan2(d.x)) * Mat4::from_scale(Vec3::new(d.length() + thick * 0.7, thick, 0.08)), hex(0x8dff9a), LIT);
    }
}
/// Большое окошко: рамка, сетка, график, имя детали и вид сигнала
pub fn panel(o: &mut Mesh, m: Mat4, name: Option<&str>, t: f32) {
    let sig = name.map_or(Sig::Sine, Sig::of); let (w, h) = SIZE;
    let mut cube = |x: f32, y: f32, z: f32, a: f32, b: f32, c: u32, k: [f32; 4]| o.cube(m * Mat4::from_translation(Vec3::new(x, y, z)) * Mat4::from_scale(Vec3::new(a, b, 0.2)), hex(c), k);
    cube(0.0, 0.0, -0.12, w + 0.7, h + 0.7, 0xd9dde2, [0.1, 0.5, 0.0, 0.0]);
    cube(0.0, 0.0, 0.0, w, h, 0x0c2016, [0.2, 0.45, 0.0, 0.0]);
    for i in 1..10 { cube((i as f32 / 10.0 - 0.5) * w, -0.6, 0.04, if i == 5 { 0.1 } else { 0.05 }, h - 1.6, 0x2c6b46, [0.0, 0.7, 0.25, 0.0]); }
    for i in 0..7 { cube(0.0, -0.6 + (i as f32 / 6.0 - 0.5) * (h - 1.6), 0.04, w - 0.4, if i == 3 { 0.1 } else { 0.05 }, 0x2c6b46, [0.0, 0.7, 0.25, 0.0]); }
    trace(o, m * Mat4::from_translation(Vec3::new(0.0, -0.6, 0.24)), sig, (w - 0.6, h - 2.4), t, 0.2, 110);
    let head = format!("{} {}", name.unwrap_or(""), sig.label());
    text::draw(o, m * Mat4::from_translation(Vec3::new(0.0, h * 0.5 - 1.3, 0.2)) * Mat4::from_scale(Vec3::new(1.0, 1.0, 0.2)), head.trim(), 0.13, 0xffe27a, 0x0c2016);
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Sig; 7] = [Sig::Voice, Sig::Tone, Sig::Clock, Sig::Pwm, Sig::Data, Sig::Ripple, Sig::Sine];
    #[test]
    fn every_signal_moves_and_stays_on_screen() {
        for s in ALL {
            let v: Vec<f32> = (0..2000).map(|i| s.level((i % 100) as f32 / 100.0, i as f32 * 0.01)).collect();
            assert!(v.iter().all(|x| x.abs() <= 1.0), "{s:?}");
            assert!(v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min) > 0.4, "{s:?} — ровная линия");
        }
    }
    #[test]
    fn signal_by_part_name() {
        for (n, s) in [("MK1", Sig::Voice), ("MIC2", Sig::Voice), ("Y1", Sig::Clock), ("U4", Sig::Data), ("L3", Sig::Pwm), ("C12", Sig::Ripple), ("R7", Sig::Sine), ("LS1", Sig::Tone)] { assert_eq!(Sig::of(n), s, "{n}"); }
    }
}
