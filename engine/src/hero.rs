//! Герой: ходьба, прыжки, пружинистое тело и моргание — как на странице. Облик — в models.rs.
use crate::{models::{self, Kind, Pose, Tool}, world::{Mesh, World}};
use glam::{Mat4, Vec2, Vec3};

const G: f32 = 60.0;
const JELLY: f32 = 0.5;
const STEP: f32 = 0.9;          // такую ступеньку перешагивает без прыжка
const R_WALL: f32 = 2.6;        // ближе к стене не подойти
const R_FLOOR: f32 = 1.4;       // на что опираются ножки

/// Чего хочет игрок (или, позже, сценарий)
#[derive(Clone, Copy, Default)]
pub struct Intent { pub dir: Vec2, pub run: bool, pub jump: bool, pub high: bool, pub crouch: bool, pub up: bool, pub tool: Option<Tool> }

#[derive(Clone)]
pub struct Hero {
    pub kind: Kind,
    pub pos: Vec3,
    pub face: f32,
    vel: Vec3,
    ground: bool,
    pre: f32, jump_h: f32,
    sq: f32, sq_v: f32,
    crouch: f32,
    phase: f32,
    t: f32, blink: f32, next_blink: f32,
    closed: f32,
    look: Vec2, look_t: Vec2,
    arms: f32, arms_t: f32,
    /// жмурится, машет руками — реакция на чужую работу
    pub squint: bool, pub scared: bool,
    /// в сценке: руки вверх, куда смотреть, дремлет
    pub raise: f32, /** 1 — виден, 0 — растаял; во сколько раз вытянут вверх */ pub fade: f32, pub tall: f32,
    /// машет одной рукой
    pub wave: bool, waved: f32,
    /// глаза стали большими от удивления
    pub wide: bool, widened: f32, pub shades: f32, pub gaze: Option<Vec2>, pub doze: bool,
    /// читает письмо: взгляд вниз, водит глазами по строчкам
    pub reads: bool,
    tool: Option<Tool>, hold: f32, working: bool, spin: f32,
    meter: Vec3, pub read: &'static str,
    rng: u32,
}

fn lerp(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k.clamp(0.0, 1.0) }

impl Hero {
    /// Свободное место для старта
    pub fn spot(w: &World) -> Vec3 {
        // свободное место на плате поближе к середине
        let c = w.center();
        let mut best = (f32::MAX, Vec2::new(c.x, c.z));
        let mut z = w.min.z + 5.0;
        while z < w.max.z - 5.0 {
            let mut x = w.min.x + 5.0;
            while x < w.max.x - 5.0 {
                let d = Vec2::new(x - c.x, z - c.z).length();
                if d < best.0 && !w.wall(x, z, 5.0, 0.8) && w.height(x, z) > -0.5 { best = (d, Vec2::new(x, z)); }
                x += 1.0;
            }
            z += 1.0;
        }
        let p = best.1;
        Vec3::new(p.x, w.floor(p.x, p.y, R_FLOOR, 5.0), p.y)
    }
    pub fn new(kind: Kind, pos: Vec3) -> Hero {
        Hero { kind, pos, face: 0.6, vel: Vec3::ZERO, ground: true, pre: 0.0, jump_h: 0.0,
            sq: 1.0, sq_v: 0.0, crouch: 0.0, phase: 0.0, t: 0.0, blink: 0.0, next_blink: 1.5, closed: 0.0, look: Vec2::ZERO, look_t: Vec2::ZERO, arms: 0.0, arms_t: 0.0, squint: false, scared: false, reads: false, raise: 0.0, fade: 1.0, tall: 1.0, wave: false, waved: 0.0, wide: false, widened: 0.0, shades: 0.0, gaze: None, doze: false, tool: None, hold: 0.0, working: false, spin: 0.0, meter: Vec3::ZERO, read: "0.00",
            rng: 0x2f6e2b1 + kind as u32 * 7919 }
    }

    /// Своя случайность с зерном: одинаковый ввод — одинаковая сцена.
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn eye_pos(&self) -> Vec3 { self.pos + Vec3::Y * (self.kind.eyes().0 * (0.5 + 0.5 * self.sq) - self.crouch * 0.8 + self.lift()) }
    /// Насколько его поднял отбойный молоток
    pub fn lift(&self) -> f32 {
        if self.tool != Some(Tool::Jack) { return 0.0; }
        let k = self.hold.clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) * models::JACK
    }

    pub fn step(&mut self, w: &World, want: Intent, dt: f32) {
        self.look_t = Vec2::ZERO; self.arms_t = 0.0;
        if self.reads { self.look_t = Vec2::new((self.t * 3.2).sin() * 0.7, -0.9); self.arms_t = 0.3; }
        // другой инструмент — сперва убрать прежний
        let swap = self.tool.is_some() && want.tool != self.tool && self.hold > 0.05;
        self.working = want.tool.is_some() && self.ground && !swap;
        if self.working { self.tool = want.tool; }
        if self.working && matches!(self.tool, Some(Tool::Meter | Tool::Scope)) && (self.hold < 0.05 || self.meter.distance(self.pos) > 10.0) {
            let side = Vec3::new(-self.face.cos(), 0.0, self.face.sin()) * 6.5;               // прибор ставит справа, на то, что там есть
            let p = self.pos + side; self.meter = p.with_y(w.floor(p.x, p.z, 1.6, f32::MAX));
        }
        let up = self.lift() > 1.0;
        let speed = if up { 2.0 } else if self.working { 3.5 } else if want.crouch { 4.0 } else if want.run { 22.0 } else { 11.0 };
        let speed = if w.land.as_ref().is_some_and(|l| l.wet(self.pos.x, self.pos.z) && self.pos.y < l.water) { speed * 0.6 } else { speed };     // плывёт
        let v = want.dir.clamp_length_max(1.0) * speed;
        self.vel.x = lerp(self.vel.x, v.x, dt * 12.0);
        self.vel.z = lerp(self.vel.z, v.y, dt * 12.0);

        // стены: сначала целиком, потом вдоль каждой оси — скользим вдоль деталей
        let (x, z) = (self.pos.x, self.pos.z);
        let c = w.center(); let c = Vec2::new(c.x, c.z);
        let q = c + (Vec2::new(x + self.vel.x * dt, z + self.vel.z * dt) - c).clamp_length_max(w.edge() - 5.0);
        let (nx, nz) = (q.x, q.y);
        let cap = self.pos.y + STEP;
        let stuck = w.wall(x, z, R_WALL, cap);            // уже зацепились краем (упал рядом с деталью) — дадим уйти туда, где свободнее
        let free = |x: f32, z: f32| !w.wall(x, z, if stuck { R_FLOOR } else { R_WALL }, cap);
        if free(nx, nz) { self.pos.x = nx; self.pos.z = nz; }
        else if free(nx, z) { self.pos.x = nx; self.vel.z = 0.0; }
        else if free(x, nz) { self.pos.z = nz; self.vel.x = 0.0; }
        else { self.vel.x = 0.0; self.vel.z = 0.0; }

        let sp = Vec2::new(self.vel.x, self.vel.z).length();
        if sp > 1.0 && want.dir.length() > 0.1 {
            let to = self.vel.x.atan2(self.vel.z);
            let d = (to - self.face + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            self.face += d * (dt * 14.0).min(1.0);
        }

        // прыжок: присел, оттолкнулся, приземлился — тело пружинит
        if want.jump && !up && self.ground && self.pre <= 0.0 { self.pre = 0.07; self.jump_h = if want.high { 10.0 } else { 4.5 }; }
        let floor = w.floor(self.pos.x, self.pos.z, R_FLOOR, self.pos.y + STEP);
        if self.pre > 0.0 {
            self.pre -= dt;
            if self.pre <= 0.0 { self.vel.y = (2.0 * G * self.jump_h).sqrt(); self.ground = false; self.sq_v += 7.0; }
        }
        if self.ground {
            if self.pos.y > floor + STEP { self.ground = false; self.vel.y = 0.0; }
            else { self.pos.y = lerp(self.pos.y, floor, dt * 25.0); }
        } else {
            self.vel.y -= G * dt; self.pos.y += self.vel.y * dt;
            if self.pos.y <= floor && self.vel.y <= 0.0 {
                self.pos.y = floor; self.sq_v -= (self.vel.y.abs() * 0.35).min(9.0); self.vel.y = 0.0; self.ground = true;
            }
        }
        let sq_t = if self.pre > 0.0 { 0.78 } else if !self.ground { 1.0 + (self.vel.y * 0.012).clamp(-0.12, 0.14) } else { 1.0 };
        self.crouch = lerp(self.crouch, want.crouch as u8 as f32, dt * 14.0);
        self.animate(sp, sq_t, dt);
    }

    fn animate(&mut self, sp: f32, sq_t: f32, dt: f32) {
        self.t += dt;
        self.sq_v += (180.0 * (sq_t - self.sq) - 14.0 * self.sq_v) * dt; self.sq += self.sq_v * dt;
        self.phase += dt * (6.0 + sp * 1.4);

        if self.t > self.next_blink { self.blink = 0.13; self.next_blink = self.t + 2.0 + self.rand() * 3.5; }
        self.blink -= dt;
        self.closed = lerp(self.closed, (self.blink > 0.0 || self.squint || self.doze) as u8 as f32, dt * 30.0);
        if self.scared { self.arms_t = 0.75 + 0.25 * (self.t * 24.0).sin(); }
        self.arms_t = self.arms_t.max(self.raise); if let Some(g) = self.gaze { self.look_t = g; }
        self.widened = lerp(self.widened, self.wide as u8 as f32, dt * 14.0);
        self.waved = lerp(self.waved, self.wave as u8 as f32, dt * 12.0);
        self.hold = lerp(self.hold, self.working as u8 as f32, dt * if self.tool == Some(Tool::Jack) { 6.0 } else if self.working { 14.0 } else { 9.0 });
        if !self.working && self.hold < 0.02 { self.tool = None; }
        self.spin = (self.spin + dt * 55.0) % std::f32::consts::TAU;
        self.look = self.look.lerp(self.look_t, (dt * 8.0).min(1.0));
        self.arms = lerp(self.arms, self.arms_t, dt * 12.0);
    }

    /// Едет на облаке или в кресле: место и поворот даёт седло
    pub fn ride(&mut self, pos: Vec3, face: f32, look: Vec2, dt: f32) {
        self.pos = pos; self.face = face; self.vel = Vec3::ZERO; self.ground = true; self.look_t = look; self.arms_t = 0.0;
        self.crouch = lerp(self.crouch, 0.0, dt * 14.0);
        self.animate(0.0, 1.0, dt);
    }
    /// Летит по чужой дуге (запрыгивает на облако)
    pub fn fly(&mut self, pos: Vec3, face: f32, dt: f32) {
        self.pos = pos; self.face = face; self.vel = Vec3::ZERO; self.ground = false; self.arms_t = 1.0;
        self.animate(0.0, 1.05, dt);
    }
    pub fn launch(&mut self, v: Vec3) { self.vel = v; self.ground = false; self.pre = 0.0; self.sq_v += 7.0; }
    /// Подбросило: ход сохраняется
    pub fn bump(&mut self, up: f32) { self.vel.y = up; self.ground = false; self.pre = 0.0; self.sq_v += 5.0; }
    /// Тело сжалось (минус) или вытянулось
    pub fn kick(&mut self, v: f32) { self.sq_v += v; }
    pub fn land(&mut self) { self.ground = true; self.sq_v -= 6.0; self.arms_t = 0.0; }
    pub fn grounded(&self) -> bool { self.ground }

    /// Инструмент включён и уже у платы: где касается
    pub fn contact(&self, w: &World) -> Option<(Tool, Vec3, Vec3)> {
        if !self.working || self.hold < 0.8 { return None; }
        let d = Vec3::new(self.face.sin(), 0.0, self.face.cos());
        let t = self.tool?;
        if t == Tool::Ext { return Some((t, self.pos + d * 6.6 + Vec3::Y * 4.5, d)); }       // раструб
        let p = self.pos + d * if t == Tool::Jack { 0.0 } else { models::REACH };
        Some((t, p.with_y(w.height(p.x, p.z).clamp(self.pos.y - 0.5, self.pos.y + 3.0) + 0.15), d))
    }

    /// `body` = false — видим его глазами: только инструмент в руках
    pub fn draw(&self, out: &mut Mesh, glass: &mut Mesh, body: bool) {
        let s = (1.0 + (self.sq - 1.0) * JELLY) * (1.0 - self.crouch * 0.06);
        let root = Mat4::from_translation(self.pos) * Mat4::from_rotation_y(self.face)
            * Mat4::from_scale(Vec3::new(1.0 / s.sqrt(), s, 1.0 / s.sqrt()) * Vec3::new(self.fade, self.fade * self.tall, self.fade).max(Vec3::splat(0.001)));
        let pose = Pose { run: (Vec2::new(self.vel.x, self.vel.z).length() / 5.0).min(1.0), phase: self.phase,
            ground: self.ground, crouch: self.crouch, closed: self.closed, look: self.look, arms_up: self.arms, wave: self.waved, wide: self.widened, shades: self.shades, t: self.t, tool: self.tool, hold: self.hold, spin: self.spin, meter: self.meter, read: self.read };
        let jolt = if self.lift() > 1.0 { (self.spin * 2.0).sin().abs() * 0.5 } else { 0.0 };
        if body { models::draw(self.kind, out, Mat4::from_translation(Vec3::Y * (self.lift() + jolt)) * root, &pose); }
        if self.kind == Kind::Clawd { models::tool(out, glass, root, &pose, body); }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::glb::{Glb, Material, Part};

    fn block(node: &str, min: Vec3, max: Vec3) -> Part {
        let mut m = Mesh::default();
        m.cube(Mat4::from_translation((min + max) * 0.5) * Mat4::from_scale(max - min), [1.0; 3], [0.0; 4]);
        let k = 1.0 / crate::world::SCALE;
        Part { node: node.into(), material: 0, pos: m.v.iter().map(|v| Vec3::from(v.pos) * k).collect(), nrm: m.v.iter().map(|v| v.nrm.into()).collect(),
            uv: vec![Vec2::ZERO; m.v.len()], idx: m.i }
    }
    /// Плата 100×100, посередине — низкая деталь (1) и высокая стена (12)
    pub fn world() -> World { build(false) }
    /// Та же плата на поляне
    pub fn meadow() -> World { build(true) }
    /// Плата с разъёмом: два ряда высоких штырьков на низком основании
    pub fn pins() -> World {
        let mat = Material { name: String::new(), color: [1.0; 4], metal: 0.0, rough: 1.0, emissive: [0.0; 3], image: None, blend: false };
        let mut parts = vec![block("board", Vec3::new(-50.0, -3.0, -50.0), Vec3::new(50.0, 0.0, 50.0)), block("J1", Vec3::new(-18.2, 0.0, -5.2), Vec3::new(18.2, 5.2, 5.2))];
        for i in 0..14 { let p = Vec3::new((i / 2) as f32 * 5.2 - 15.6, 0.0, if i % 2 == 0 { -2.6 } else { 2.6 }); parts.push(block("J1", p - Vec3::new(0.65, 0.0, 0.65), p + Vec3::new(0.65, 17.0, 0.65))); }
        World::new(Glb { materials: vec![mat], images: vec![], parts }, false, false).unwrap()
    }
    fn build(forest: bool) -> World {
        let mat = Material { name: String::new(), color: [1.0; 4], metal: 0.0, rough: 1.0, emissive: [0.0; 3], image: None, blend: false };
        World::new(Glb { materials: vec![mat], images: vec![], parts: vec![
            block("board", Vec3::new(-50.0, -3.0, -50.0), Vec3::new(50.0, 0.0, 50.0)),
            block("low", Vec3::new(-40.0, 0.0, 10.0), Vec3::new(-10.0, 3.0, 20.0)),
            block("wall", Vec3::new(10.0, 0.0, 10.0), Vec3::new(40.0, 12.0, 14.0)),
        ].into_iter().chain(["Q1", "U1", "D1"].into_iter().enumerate().filter(|_| forest).map(|(i, n)| {
            let p = Vec3::new(i as f32 * 30.0 - 30.0, 0.0, -30.0); block(n, p, p + Vec3::new(4.0, 1.5, 4.0))
        })).collect() }, false, forest).unwrap()
    }
    fn go(h: &mut Hero, w: &World, dir: Vec2, sec: f32, jump: bool) {
        for i in 0..(sec * 120.0) as u32 { h.step(w, Intent { dir, jump: jump && i % 60 == 20, high: true, run: true, ..Default::default() }, 1.0 / 120.0); }
    }
    fn at(w: &World, x: f32, z: f32) -> Hero { let _ = w; Hero::new(Kind::Clawd, Vec3::new(x, 0.0, z)) }

    #[test]
    fn wall_stops_and_hero_slides_along() {
        let w = world();
        let mut h = at(&w, 25.0, 0.0);
        go(&mut h, &w, Vec2::Y, 2.0, false);
        assert!(h.pos.z < 10.0 && h.pos.z > 5.0, "{}", h.pos);
        go(&mut h, &w, Vec2::new(-0.7, 0.7), 3.0, false);
        assert!(h.pos.z > 14.0, "обошёл стену: {}", h.pos);
    }
    #[test]
    fn low_part_needs_a_jump() {
        let w = world();
        let mut h = at(&w, -25.0, 0.0);
        go(&mut h, &w, Vec2::Y, 1.0, false);
        assert!(h.pos.z < 10.0, "{}", h.pos);
        go(&mut h, &w, Vec2::Y, 0.75, true);
        go(&mut h, &w, Vec2::ZERO, 1.0, false);
        assert!((h.pos.y - 3.0).abs() < 0.1, "на крыше: {}", h.pos);
    }
    #[test]
    fn falls_to_the_table_and_jumps_back() {
        let w = world();
        let mut h = at(&w, 0.0, -45.0);
        go(&mut h, &w, -Vec2::Y, 1.0, false);
        assert!((h.pos.y - w.table).abs() < 0.1, "на столе: {}", h.pos);
        go(&mut h, &w, Vec2::Y, 2.0, true);
        go(&mut h, &w, Vec2::ZERO, 1.0, false);
        assert!(h.pos.y.abs() < 0.1, "снова на плате: {}", h.pos);
    }
    #[test]
    fn same_input_gives_same_result() {
        let w = world();
        let run = || { let mut h = at(&w, 0.0, 0.0); go(&mut h, &w, Vec2::new(0.3, 0.9), 6.0, true); let mut m = Mesh::default(); h.draw(&mut m, &mut Mesh::default(), true); bytemuck::cast_slice::<_, u8>(&m.v).to_vec() };
        assert!(run() == run());
    }
}
