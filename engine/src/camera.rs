//! Три камеры: за спиной, глазами героя и общий вид платы.
use crate::{act::ease, quest::Show, cast::{Actor, Seat}, gpu::View, hero::Hero, world::World};
use glam::{Mat4, Vec2, Vec3};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Behind, Eyes, Board }

#[derive(Clone)]
pub struct Camera {
    pub mode: Mode,
    /// Куда смотрит камера по горизонтали и наклон вниз, радианы
    pub yaw: f32, pub pitch: f32,
    pub dist: f32,
    pub zoom: f32,
    /// тряска от отбойного молотка
    pub shake: Vec3,
    /// показ того, что изменилось после починки, и сколько он уже идёт
    pub show: Option<(Show, f32)>,
    /// на кого ещё оглянуться и насколько уже повернулись
    pub glance: Option<(Vec3, f32)>, turned: (Vec3, f32),
    at: Vec3, lift: f32, near: f32,
    /// в ленте: насколько отъехали вбок и вверх, чтобы детали не закрывали Клода, и куда ещё едем
    aside: Vec2, goal: Vec2, speed: Vec2, wait: f32,
}

impl Camera {
    pub fn new(mode: Mode, h: &Hero) -> Camera {
        Camera { mode, yaw: h.face, pitch: 0.42, dist: 30.0, zoom: 1.0, shake: Vec3::ZERO, show: None, glance: None, turned: (Vec3::ZERO, 0.0), at: h.pos, lift: 0.0, near: 1.0, aside: Vec2::ZERO, goal: Vec2::ZERO, speed: Vec2::ZERO, wait: 0.0 }
    }
    pub fn turn(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx; 
        self.pitch = (self.pitch + dy).clamp(if self.mode == Mode::Eyes { -1.3 } else { 0.06 }, 1.4);
    }
    /// Для ленты: повыше и подальше, чтобы детали не закрывали Клода
    pub fn watch(&mut self) { if self.mode == Mode::Behind { self.pitch = 0.78; self.dist = 40.0; } if self.mode == Mode::Board { self.zoom = 1.1; } }
    /// Лента: надписи на плате читаются, а ракурс понемногу меняется туда-сюда. `t` — сколько идёт, `dt` — шаг
    pub fn sway(&mut self, t: f32, dt: f32) { if self.mode == Mode::Behind { const W: f32 = std::f32::consts::TAU / 44.0; self.yaw += (t * W).cos() * 0.6 * W * dt; } }
    /// Где камера относительно того, за кем она летит сзади
    pub fn back(&self) -> Vec3 { let c = self.pitch.cos(); Vec3::new(-self.yaw.sin() * c, self.pitch.sin(), -self.yaw.cos() * c) * self.dist + Vec3::Y * (4.5 + self.lift) }
    /// Лента: деталь встала между камерой и Клодом — объезжаем её вбок, а если не выходит, поднимаемся.
    /// `next` — куда он сейчас идёт: туда заглядываем заранее
    pub fn dodge(&mut self, w: &World, p: Vec3, next: Option<Vec3>, dt: f32) {
        if self.mode != Mode::Behind { return; }
        self.wait -= dt;
        if self.wait <= 0.0 {
            self.wait = 0.1;
            let base = Vec2::new(self.yaw, self.pitch) - self.aside;
            let price = |o: Vec2| {
                let (yaw, pitch) = (base.x + o.x, base.y + o.y);
                let back = Vec3::new(-yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()) * self.dist + Vec3::Y * 4.5;
                let see = |p: Vec3| w.covered(p, p + back);
                see(p) * 6.0 + next.map_or(0.0, |n| see(n.with_y(p.y)) * 3.0) + o.x.abs() * 0.5 + o.y * 1.2
            };
            // на новое место — только если там заметно лучше, иначе камера дёргалась бы туда-сюда
            let mut best = (price(self.goal) - 0.25, self.goal);
            for up in 0..4 { for i in -10..=10 {
                let o = Vec2::new(i as f32 * 0.15, up as f32 * 0.17);
                let c = price(o); if c < best.0 { best = (c, o); }
            } }
            self.goal = best.1;
        }
        // трогается и тормозит мягко
        const K: f32 = 5.0;
        self.speed += ((self.goal - self.aside) * K * K - self.speed * 2.0 * K) * dt;
        let d = self.speed * dt;
        self.aside += d; self.yaw += d.x; self.pitch += d.y;
    }
    pub fn wheel(&mut self, k: f32) {
        if self.mode == Mode::Board { self.zoom = (self.zoom * 0.9f32.powf(k)).clamp(0.25, 1.8); }
        else { self.dist = (self.dist * 0.9f32.powf(k)).clamp(12.0, 90.0); }
    }
    pub fn next(&mut self, h: &Hero) {
        self.mode = match self.mode { Mode::Behind => Mode::Eyes, Mode::Eyes => Mode::Board, Mode::Board => Mode::Behind };
        match self.mode { Mode::Eyes => { self.yaw = h.face; self.pitch = 0.15; } Mode::Behind => { self.yaw = h.face; self.pitch = 0.42; } _ => { self.yaw = 3.78; self.pitch = 0.75; } }
    }
    /// Переключились на другого героя — встать за ним
    pub fn follow(&mut self, h: &Hero) { if self.mode != Mode::Board { self.yaw = h.face; } self.at = h.pos; }
    /// Клавиши «вперёд/вправо» — относительно взгляда камеры
    pub fn dir(&self, fwd: f32, right: f32) -> Vec2 {
        let (s, c) = self.yaw.sin_cos();
        Vec2::new(s * fwd - c * right, c * fwd + s * right).clamp_length_max(1.0)
    }
    pub fn view(&mut self, w: &World, a: &Actor, aspect: f32, dt: f32) -> View {
        let h = &a.hero;
        let dist = self.dist * if a.seat == Seat::Riding { 1.4 } else { 1.0 + h.lift() * 0.03 };         // с облаком герой крупнее
        let look = Vec3::new(self.yaw.sin() * self.pitch.cos(), -self.pitch.sin(), self.yaw.cos() * self.pitch.cos());
        let (eye, fov) = match self.mode {
            Mode::Eyes => (h.eye_pos() + Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos()) * h.kind.eyes().1, 72.0f32),
            Mode::Behind => {
                self.at = self.at.lerp(h.pos + Vec3::Y * if a.seat == Seat::Riding { 8.0 } else { 4.5 + h.lift() * 0.7 }, (dt * 12.0).min(1.0));
                // деталь между камерой и героем — поднимаемся над ней
                let mut need = 0.0f32;
                for i in 1..=12 {
                    let k = i as f32 / 12.0;
                    let p = self.at - look * dist * k;
                    need = need.max((w.floor(p.x, p.z, 0.8, f32::MAX) + 1.2 - p.y) / k.max(0.35));
                }
                // дерево за спиной — подъезжаем ближе
                if let Some(l) = &w.land {
                    let k = (3..=24).map(|i| i as f32 / 24.0).find(|k| l.crown(self.at - look * dist * k)).map_or(1.0, |k| (k - 0.06).max(13.0 / dist).min(1.0));
                    self.near += (k - self.near) * (dt * if k < self.near { 12.0 } else { 3.0 }).min(1.0);
                }
                let dist = dist * self.near;
                self.lift += (need.max(0.0).min(dist) - self.lift) * (dt * 6.0).min(1.0);
                let mut e = self.at - look * dist + Vec3::Y * self.lift;
                e.y = e.y.max(w.floor(e.x, e.z, 1.0, f32::MAX) + 1.0);
                if let Some(l) = w.land.as_ref().filter(|l| l.wet(e.x, e.z)) { e.y = e.y.max(l.water + 2.0); }
                (e, 50.0)
            }
            Mode::Board => (w.center() - look * (w.max - w.min).length() * 1.7 * self.zoom, 32.0),
        };
        let eye = if self.mode == Mode::Board { eye } else { eye + self.shake };
        let to = match self.mode { Mode::Behind => self.at, Mode::Eyes => eye + look, Mode::Board => w.center() };
        let (mut eye, mut to, mut fov) = (eye, to, fov);
        // гость говорит — чуть поворачиваемся к нему и отходим, чтобы был виден и он, и Клод
        let on = self.glance.filter(|g| self.mode == Mode::Behind && a.seat != Seat::Riding && g.0.distance(eye) < 170.0);
        if let Some((g, _)) = on { self.turned.0 = if self.turned.1 < 0.01 { g } else { self.turned.0.lerp(g, (dt * 3.0).min(1.0)) }; }
        self.turned.1 += (on.map_or(0.0, |g| g.1) - self.turned.1) * (dt * 2.5).min(1.0);
        if self.turned.1 > 0.001 { let k = self.turned.1; to = to.lerp(self.turned.0, 0.4 * k); fov += 14.0 * k; }
        if let Some((s, t)) = &mut self.show {
            *t += dt;
            let k = ease(*t / 1.1) * ease((s.sec - *t) / 1.1);
            // по дороге поднимаемся, чтобы не лететь сквозь деревья
            let hop = Vec3::Y * 30.0 * (k * (1.0 - k) * 4.0);
            (eye, to, fov) = (eye.lerp(s.eye, k) + hop, to.lerp(s.to, k), fov + (46.0 - fov) * k);
            eye.y = eye.y.max(w.height(eye.x, eye.z) + 2.0);
            if *t >= s.sec { self.show = None; }
        }
        View { vp: Mat4::perspective_rh(fov.to_radians(), aspect, if self.mode == Mode::Board { 8.0 } else { 0.3 }, 2400.0) * Mat4::look_at_rh(eye, to, Vec3::Y), cam: eye, focus: if self.mode == Mode::Board { w.center() } else { h.pos },
            reach: if self.mode == Mode::Board { (w.max - w.min).length() * 0.5 + 45.0 } else { 70.0 } }
    }
    /// Игрок пошёл дальше — досматривать не обязательно
    pub fn skip(&mut self) { if let Some((s, t)) = &mut self.show { if *t > 2.0 { s.sec = s.sec.min(*t + 1.1); } } }
    /// Встать сразу на место, без плавного подъезда (для снимков)
    pub fn settle(&mut self, w: &World, h: &Actor) { let s = self.show.take(); for _ in 0..120 { self.view(w, h, 1.0, 0.1); } self.show = s; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hero::tests::pins, models::Kind};

    /// Клод стоит за рядом штырьков: камера объезжает их плавно и потом стоит на месте
    #[test]
    fn camera_goes_around_the_pins() {
        let w = pins(); let h = Hero::new(Kind::Clawd, Vec3::new(0.0, 0.0, 12.0));
        let mut c = Camera::new(Mode::Behind, &h); c.watch(); c.yaw = 0.0;
        let seen = |c: &Camera| { let k = c.pitch.cos(); w.covered(h.pos, h.pos + Vec3::new(-c.yaw.sin() * k, c.pitch.sin(), -c.yaw.cos() * k) * c.dist + Vec3::Y * 4.5) };
        assert!(seen(&c) > 0.15, "{}", seen(&c));
        for _ in 0..360 { let was = (c.yaw, c.pitch); c.dodge(&w, h.pos, None, 1.0 / 120.0); assert!((c.yaw - was.0).hypot(c.pitch - was.1) < 0.02); }
        assert!(seen(&c) < 0.1, "{}", seen(&c));
        let was = c.yaw;
        for _ in 0..240 { c.dodge(&w, h.pos, None, 1.0 / 120.0); }
        assert!((c.yaw - was).abs() < 0.02, "{was} {}", c.yaw);
    }
    /// На пустом месте камера не отвлекается, а отъехав — возвращается
    #[test]
    fn camera_comes_back_when_the_view_is_clear() {
        let w = pins(); let h = Hero::new(Kind::Clawd, Vec3::new(0.0, 0.0, -30.0));
        let mut c = Camera::new(Mode::Behind, &h); c.watch(); c.yaw = 0.0;
        for _ in 0..240 { c.dodge(&w, h.pos, None, 1.0 / 120.0); }
        assert_eq!(c.yaw, 0.0);
        for _ in 0..360 { c.dodge(&w, Vec3::new(0.0, 0.0, 12.0), None, 1.0 / 120.0); }
        assert!(c.aside.length() > 0.1);
        for _ in 0..600 { c.dodge(&w, h.pos, None, 1.0 / 120.0); }
        assert!(c.yaw.abs() < 0.2, "{}", c.yaw);
    }
}
