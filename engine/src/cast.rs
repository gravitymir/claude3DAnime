//! Все герои сразу: Клод на плате, осьминожек на облаке, Мозг в кресле. Одним управляет игрок, остальные живут сами.
use crate::{fx::{Fx, Work}, gpu::Live, hero::{Hero, Intent}, models::{self, Kind, Tool}, world::{Mesh, World, TABLE}};
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::{PI, TAU};

const TOP: f32 = 0.8;            // верх облака и сиденья над его серединой
const CLEAR: f32 = 6.0;          // ниже над деталями не опускается
const LEAP: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seat { Riding, Foot, Calling, Leaping(f32, Vec3) }

/// На чём летают: облако или кресло
pub struct Mount { pub pos: Vec3, pub yaw: f32, pub vel: Vec3, orbit: f32, spin: f32, wide: f32, stick: Vec2, phase: f32 }

pub struct Actor {
    pub hero: Hero,
    pub mount: Option<Mount>,
    pub seat: Seat,
    idle: f32,                   // сколько уже без управления
    walk: (f32, Vec2),           // прогулка: до какого времени и куда
    job: Option<Tool>,           // решил поработать, пока им не управляют
}

pub struct Cast { pub all: Vec<Actor>, pub active: usize, pub fx: Fx, pub work: Option<Work>, t: f32, high: f32, rng: u32 }

fn turn(from: f32, to: f32, k: f32) -> f32 { from + ((to - from + PI).rem_euclid(TAU) - PI) * k.clamp(0.0, 1.0) }

impl Cast {
    pub fn new(w: &World) -> Cast {
        let start = Hero::spot(w);
        let foot = Actor { hero: Hero::new(Kind::Clawd, start), mount: None, seat: Seat::Foot, idle: 0.0, walk: (0.0, Vec2::ZERO), job: None };
        let high = w.top() + 8.0;
        let fly = |kind, orbit: f32, spin, wide| {
            let mut m = Mount { pos: Vec3::ZERO, yaw: 0.0, vel: Vec3::ZERO, orbit, spin, wide, stick: Vec2::ZERO, phase: orbit * 2.0 };
            m.pos = m.wish(w, high);
            let c = w.center(); m.yaw = (c.x - m.pos.x).atan2(c.z - m.pos.z);
            Actor { hero: Hero::new(kind, m.pos), mount: Some(m), seat: Seat::Riding, idle: 0.0, walk: (0.0, Vec2::ZERO), job: None }
        };
        Cast { all: vec![foot, fly(Kind::Octo, 0.6, 0.12, 1.35), fly(Kind::Brain, 3.6, -0.16, 1.0)], active: 0, fx: Fx::new(), work: None, t: 0.0, high, rng: 0x51f2_77a3 }
    }
    pub fn me(&self) -> &Actor { &self.all[self.active] }
    pub fn next(&mut self) { self.active = (self.active + 1) % self.all.len(); }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Слезть или позвать облако и запрыгнуть обратно
    pub fn hop(&mut self) {
        let a = &mut self.all[self.active];
        let Some(m) = &mut a.mount else { return };
        match a.seat {
            Seat::Riding => {
                a.seat = Seat::Foot;
                let v = m.vel * 0.5 + Vec3::new(m.yaw.sin(), 0.0, m.yaw.cos()) * 9.0;
                a.hero.launch(v + Vec3::Y * 16.0);
                m.vel -= Vec3::new(m.yaw.sin(), 0.0, m.yaw.cos()) * 9.0;         // толчок назад, как от лодки
            }
            Seat::Foot => a.seat = Seat::Calling,
            Seat::Calling => a.seat = Seat::Foot,
            Seat::Leaping(..) => {}
        }
    }

    pub fn step(&mut self, w: &World, want: Intent, dt: f32) {
        self.t += dt;
        for i in 0..self.all.len() {
            let mine = i == self.active;
            let (r1, r2) = (self.rand(), self.rand());
            let (t, high) = (self.t, self.high);
            let near = (0..self.all.len()).filter(|&k| k != i).filter_map(|k| self.all[k].mount.as_ref().map(|m| m.pos)).collect::<Vec<_>>();
            let work = self.work.filter(|k| k.who != i);
            let a = &mut self.all[i];
            // чужая работа рядом: от дуги отворачивается и жмурится, от снопа болгарки шарахается вбок
            let off = work.map(|k| a.hero.pos - k.at);
            let arc = !mine && work.is_some_and(|k| k.tool == Tool::Weld) && off.is_some_and(|d| d.length() < 170.0);
            let dodge = work.zip(off).filter(|(k, _)| !mine && k.tool == Tool::Grind).and_then(|(k, d)| {
                let (f, side) = (d.dot(k.dir), Vec3::Y.cross(k.dir)); let s = d.dot(side);
                (f > -4.0 && f < 120.0 && s.abs() < 14.0 + f.max(0.0) * 0.3).then(|| side * if s >= 0.0 { 1.0 } else { -1.0 })
            });
            a.hero.squint = arc; a.hero.scared = dodge.is_some();
            a.idle = if mine { 0.0 } else { a.idle + dt };
            if let Some(m) = &mut a.mount {
                // своё облако ждёт недолго: брошенный на плате герой сам зовёт его и улетает
                if a.seat == Seat::Foot && a.idle > 6.0 { a.seat = Seat::Calling; }
                let v = match a.seat {
                    Seat::Riding if mine => Vec3::new(want.dir.x, 0.0, want.dir.y) * if want.run { 46.0 } else { 26.0 }
                        + Vec3::Y * (want.up as i32 - want.crouch as i32) as f32 * 18.0,
                    Seat::Riding => {
                        m.orbit += m.spin * dt;
                        let mut p = m.wish(w, high);
                        for q in &near { let d = m.pos - *q; let l = d.length(); if l < 30.0 { p += d / l.max(0.1) * (30.0 - l); } }     // разлетаются
                        let v = ((p - m.pos) * 1.6).clamp_length_max(30.0);
                        dodge.map_or(v, |s| s * 42.0 + Vec3::Y * 14.0)
                    }
                    Seat::Foot => Vec3::ZERO,
                    Seat::Calling | Seat::Leaping(..) => {
                        let away = (m.pos - a.hero.pos).with_y(0.0).normalize_or(Vec3::X);
                        ((a.hero.pos + away * 11.0 + Vec3::Y * CLEAR - m.pos) * 2.0).clamp_length_max(55.0)
                    }
                };
                m.vel = m.vel.lerp(v, (dt * if a.seat == Seat::Foot { 1.4 } else { 3.5 }).min(1.0));
                m.pos += m.vel * dt;
                m.pos.x = m.pos.x.clamp(20.0 - TABLE, TABLE - 20.0); m.pos.z = m.pos.z.clamp(20.0 - TABLE, TABLE - 20.0);
                let low = w.floor(m.pos.x, m.pos.z, 8.0, f32::MAX) + CLEAR;           // над деталями приподнимается
                if m.pos.y < low { m.pos.y += (low - m.pos.y) * (dt * 10.0).min(1.0); m.vel.y = m.vel.y.max(0.0); }
                m.pos.y = m.pos.y.min(110.0);
                // куда смотрит: ведёт игрок — по ходу, сам — на плату, без седока — на своего героя
                let face = match a.seat {
                    Seat::Riding if mine => (want.dir.length() > 0.1).then(|| want.dir.x.atan2(want.dir.y)),
                    Seat::Riding => { let c = if let (true, Some(d)) = (arc, off) { d } else { w.center() - m.pos }; Some(c.x.atan2(c.z)) }
                    _ => { let c = a.hero.pos - m.pos; Some(c.x.atan2(c.z)) }
                };
                if let Some(f) = face { m.yaw = turn(m.yaw, f, dt * 3.5); }
                let (s, c) = m.yaw.sin_cos();
                let (side, fwd) = (m.vel.x * c - m.vel.z * s, m.vel.x * s + m.vel.z * c);
                m.stick = m.stick.lerp(Vec2::new((fwd * 0.05).clamp(-0.6, 0.6), (-side * 0.05).clamp(-0.6, 0.6)), (dt * 6.0).min(1.0));
                let seat = m.at(t) + Vec3::Y * TOP;
                match a.seat {
                    Seat::Calling if (m.pos - a.hero.pos).length() < 20.0 && a.hero.grounded() => a.seat = Seat::Leaping(0.0, a.hero.pos),
                    Seat::Leaping(k, from) => {
                        let k = k + dt / LEAP;
                        if k >= 1.0 { a.seat = Seat::Riding; a.hero.land(); }
                        else {
                            a.seat = Seat::Leaping(k, from);
                            let e = k * k * (3.0 - 2.0 * k);
                            let to = seat - a.hero.pos;
                            a.hero.fly(from.lerp(seat, e) + Vec3::Y * 24.0 * k * (1.0 - k), turn(a.hero.face, to.x.atan2(to.z), if k < 0.8 { dt * 10.0 } else { 0.0 }), dt);
                            continue;
                        }
                    }
                    _ => {}
                }
                if a.seat == Seat::Riding {
                    let look = if mine { Vec2::ZERO } else { Vec2::new((t * 0.7 + m.phase).sin() * 0.8, -0.8) };     // разглядывает плату
                    a.hero.ride(seat, m.yaw, look, dt);
                    continue;
                }
            }
            // пешком
            let go = if mine { a.job = None; want }
            else if let Some(s) = dodge { Intent { dir: Vec2::new(s.x, s.z), run: true, ..Default::default() } }
            else if let (true, Some(d)) = (arc, off) {
                a.hero.face = turn(a.hero.face, d.x.atan2(d.z), dt * 8.0); Intent { crouch: true, ..Default::default() }
            } else {
                if t > a.walk.0 {
                    // Клод без дела иногда берётся за инструмент
                    a.job = (a.hero.kind == Kind::Clawd && a.job.is_none() && a.idle > 4.0 && r2 > 0.86).then_some(if r1 < 0.5 { Tool::Weld } else { Tool::Grind });
                }
                if t > a.walk.0 { a.walk = (t + 1.0 + r1 * 2.5, if r2 < 0.5 { Vec2::ZERO } else { Vec2::from_angle(r1 * 97.0) * 0.45 }); if a.job.is_some() { a.walk = (t + 3.0 + r1 * 2.0, Vec2::ZERO); } }
                let p = a.hero.pos + Vec3::new(a.walk.1.x, 0.0, a.walk.1.y) * 14.0;
                if w.height(p.x, p.z) < a.hero.pos.y - 1.5 { a.walk.1 = -a.walk.1; a.walk.0 = t + 0.6; }     // к краю платы не ходит
                Intent { dir: if a.seat == Seat::Calling { Vec2::ZERO } else { a.walk.1 }, tool: a.job, ..Default::default() }
            };
            a.hero.step(w, go, dt);
        }
        self.apart(w);
        self.work = self.all.iter().enumerate().filter(|(_, a)| a.hero.kind == Kind::Clawd)
            .find_map(|(who, a)| a.hero.contact(w).map(|(tool, at, dir)| Work { tool, at, dir, who }));
        self.fx.step(w, self.work, dt);
    }

    /// Пешие герои не проходят друг сквозь друга
    fn apart(&mut self, w: &World) {
        for i in 0..self.all.len() { for k in 0..i {
            if ![i, k].iter().all(|&j| matches!(self.all[j].seat, Seat::Foot | Seat::Calling)) { continue; }
            let d = self.all[i].hero.pos - self.all[k].hero.pos;
            let l = Vec2::new(d.x, d.z).length();
            if d.y.abs() > 6.0 || l > 8.0 { continue; }
            let n = if l > 0.01 { Vec3::new(d.x / l, 0.0, d.z / l) } else { Vec3::X };
            for (j, s) in [(i, 0.5), (k, -0.5)] {
                let h = &mut self.all[j].hero; let p = h.pos + n * (8.0 - l) * s;
                if !w.wall(p.x, p.z, 2.6, h.pos.y + 0.9) { h.pos = p; }
            }
        }}
    }

    /// `hide` — чьё тело не рисовать (смотрим его глазами)
    pub fn live(&self, hide: Option<usize>, cam: Vec3) -> Live {
        let mut l = Live { lamp: self.fx.light(), ..Default::default() };
        self.draw(&mut l.solid, &mut l.glow, hide);
        l.shade = l.solid.i.len() as u32;
        self.fx.draw(&mut l.solid, &mut l.glow, cam);
        l
    }
    fn draw(&self, out: &mut Mesh, glass: &mut Mesh, hide: Option<usize>) {
        for (i, a) in self.all.iter().enumerate() {
            a.hero.draw(out, glass, hide != Some(i));
            if let Some(m) = &a.mount {
                let x = Mat4::from_translation(m.at(self.t)) * Mat4::from_rotation_y(m.yaw);
                if a.hero.kind == Kind::Brain { models::chair(out, x, m.stick) } else { models::cloud(out, x) }
            }
        }
    }
}

impl Mount {
    /// Своё место на круге вокруг платы
    fn wish(&self, w: &World, high: f32) -> Vec3 {
        let (c, r) = (w.center(), (w.max - w.min) * 0.5 + Vec3::splat(9.0));
        Vec3::new(c.x + self.orbit.cos() * r.x * self.wide, high, c.z + self.orbit.sin() * r.z * self.wide)
    }
    /// Где сейчас, с лёгким покачиванием
    fn at(&self, t: f32) -> Vec3 { self.pos + Vec3::Y * (t * 1.3 + self.phase).sin() * 0.4 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero::tests::world;

    fn go(c: &mut Cast, w: &World, sec: f32, i: Intent) { for _ in 0..(sec * 120.0) as u32 { c.step(w, i, 1.0 / 120.0); } }

    #[test]
    fn jumps_off_the_cloud_and_back() {
        let w = world(); let mut c = Cast::new(&w); c.next();
        assert_eq!(c.me().seat, Seat::Riding);
        c.hop(); go(&mut c, &w, 3.0, Intent::default());
        assert_eq!(c.me().seat, Seat::Foot);
        assert!(c.me().hero.grounded());
        c.hop(); go(&mut c, &w, 6.0, Intent::default());
        assert_eq!(c.me().seat, Seat::Riding);
        let a = c.me(); assert!((a.hero.pos - a.mount.as_ref().unwrap().pos).length() < 2.0);
    }
    #[test]
    fn left_alone_it_flies_away_by_itself() {
        let w = world(); let mut c = Cast::new(&w); c.next(); c.hop(); c.next();
        go(&mut c, &w, 16.0, Intent::default());
        assert_eq!(c.all[1].seat, Seat::Riding);
    }
    #[test]
    fn flight_never_goes_into_parts() {
        let w = world(); let mut c = Cast::new(&w); c.next(); c.next();
        c.all[2].mount.as_mut().unwrap().pos = Vec3::new(25.0, 8.0, -20.0);
        for _ in 0..240 { go(&mut c, &w, 1.0 / 60.0, Intent { dir: Vec2::Y, crouch: true, ..Default::default() });
            let p = c.me().mount.as_ref().unwrap().pos; assert!(p.y > w.height(p.x, p.z) + 1.0, "{p}"); }
    }
    #[test]
    fn others_turn_away_from_the_arc() {
        let w = world(); let mut c = Cast::new(&w);
        go(&mut c, &w, 3.0, Intent { tool: Some(Tool::Weld), ..Default::default() });
        let at = c.work.expect("дуга горит").at;
        for a in &c.all[1..] {
            let d = (a.hero.pos - at).with_y(0.0).normalize();
            let f = Vec3::new(a.hero.face.sin(), 0.0, a.hero.face.cos());
            assert!(f.dot(d) > 0.8 && a.hero.squint, "{:?} не отвернулся", a.hero.kind);
        }
        go(&mut c, &w, 1.0, Intent::default());
        assert!(c.work.is_none() && !c.all[1].hero.squint);
    }
    #[test]
    fn others_leave_the_stream_of_sparks() {
        let w = world(); let mut c = Cast::new(&w);
        c.all[0].hero.pos = Vec3::new(0.0, 0.0, -40.0); c.all[0].hero.face = 0.0;
        c.all[2].mount.as_mut().unwrap().pos = Vec3::new(2.0, 20.0, 10.0);
        go(&mut c, &w, 0.5, Intent { tool: Some(Tool::Grind), ..Default::default() });
        let x0 = c.all[2].hero.pos.x; assert!(c.all[2].hero.scared);
        go(&mut c, &w, 1.5, Intent { tool: Some(Tool::Grind), ..Default::default() });
        assert!((c.all[2].hero.pos.x - x0).abs() > 12.0, "{x0} {}", c.all[2].hero.pos);
    }
    #[test]
    fn idle_clawd_stays_on_the_board() {
        let w = world(); let mut c = Cast::new(&w); c.next();
        for _ in 0..60 { go(&mut c, &w, 1.0, Intent::default()); assert!(c.all[0].hero.pos.y > -0.5, "{}", c.all[0].hero.pos); }
    }
}
