//! Лесные звери из треугольников, как оригами: любопытная лиса и пугливый заяц.
use crate::{fx::Work, land::loft, models::{hex, Tool}, world::{Mesh, World}};
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Beast { Fox, Hare }

#[derive(Clone)]
pub struct Animal {
    pub kind: Beast, pub pos: Vec3, pub face: f32,
    vel: Vec2, home: Vec2,
    goal: Vec2, until: f32,          // куда идёт сам по себе и до какого времени
    pub fear: f32,                   // сколько ещё бояться
    from: Vec2,                      // и чего
    phase: f32, sit: f32, watch: f32, up: f32,
}

#[derive(Clone, Default)]
pub struct Wild { pub all: Vec<Animal>, t: f32, rng: u32 }

/// Герой глазами зверя: где он и пешком ли
#[derive(Clone, Copy)]
pub struct Seen { pub pos: Vec3, pub foot: bool, pub clawd: bool }

fn v2(p: Vec3) -> Vec2 { Vec2::new(p.x, p.z) }
/// Угол к цели, −π…π
fn off(from: f32, to: f32) -> f32 { (to - from + PI).rem_euclid(TAU) - PI }

impl Wild {
    pub fn new(w: &World) -> Wild {
        let Some(l) = &w.land else { return Wild::default() };
        let mut all: Vec<Animal> = vec![];
        for (kind, a, r) in [(Beast::Fox, 1.0f32, 125.0f32), (Beast::Hare, 0.1, 118.0), (Beast::Hare, 1.75, 135.0), (Beast::Hare, -1.15, 150.0)] {
            let spot = (0..60).map(|i| l.center + Vec2::from_angle(a + i as f32 * 0.07) * (r + i as f32)).find(|p| open(w, *p));
            let Some(p) = spot else { continue };
            all.push(Animal { kind, pos: Vec3::new(p.x, l.height(p.x, p.y), p.y), face: a, vel: Vec2::ZERO, home: p, goal: p, until: 0.0, fear: 0.0, from: p, phase: a, sit: 0.0, watch: 0.0, up: 1.0 });
        }
        Wild { all, t: 0.0, rng: 0x3bd1_90e7 }
    }
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn step(&mut self, w: &World, heroes: &[Seen], work: Option<Work>, dt: f32) {
        let Some(land) = &w.land else { return };
        self.t += dt; let t = self.t;
        let foxes: Vec<Vec2> = self.all.iter().filter(|a| a.kind == Beast::Fox).map(|a| v2(a.pos)).collect();
        // страшные инструменты: искры, дуга, грохот
        let noise = work.filter(|k| !matches!(k.tool, Tool::Meter | Tool::Solder | Tool::Wipe | Tool::Scope)).map(|k| v2(k.at));
        for i in 0..self.all.len() {
            let (r1, r2) = (self.rand(), self.rand());
            let a = &mut self.all[i]; let p = v2(a.pos); let hare = a.kind == Beast::Hare;
            let near = |s: &&Seen| { let d = v2(s.pos).distance(p); (d, s.pos) };
            let walker = heroes.iter().filter(|s| s.foot).map(|s| near(&s)).min_by(|a, b| a.0.total_cmp(&b.0));
            a.fear -= dt;
            let mut scare = |at: Vec2, r: f32, sec: f32| if at.distance(p) < r { a.fear = a.fear.max(sec); a.from = at; };
            if let Some(n) = noise { scare(n, if hare { 105.0 } else { 42.0 }, 1.6); }
            if hare {
                for f in &foxes { scare(*f, 20.0, 1.2); }
                if let Some((_, h)) = walker { scare(v2(h), 27.0, 1.5); }
            } else if let Some((_, h)) = walker { scare(v2(h), 8.5, 0.5); }
            let scared = a.fear > 0.0;

            // куда и как быстро; `look` — на что смотреть, стоя
            let (mut dir, mut speed, mut look, mut sit) = (Vec2::ZERO, 0.0, None, false);
            if scared {
                let away = (p - a.from).normalize_or(Vec2::X);
                let zig = if hare { (t * 5.0 + i as f32).sin() * 0.6 } else { 0.0 };          // петляет
                dir = Vec2::from_angle(zig).rotate(away); speed = if hare { 34.0 } else { 26.0 };
                a.goal = p; a.until = t + 1.0;
            } else if let (false, Some((d, h))) = (hare, heroes.iter().find(|s| s.clawd).map(|s| near(&s)).filter(|n| n.0 < 190.0)) {
                // лиса держится поодаль за Клодом: он встал — садится и смотрит
                let on_board = w.board_near(h, 0.0);
                let far = if on_board { 1e9 } else { 17.0 };
                if on_board {
                    // Клод на плате: ждёт на траве напротив него
                    let q = land.center + (v2(h) - land.center).normalize_or(Vec2::Y) * 400.0;
                    let edge = Vec2::new(q.x.clamp(w.min.x - 13.0, w.max.x + 13.0), q.y.clamp(w.min.z - 13.0, w.max.z + 13.0));
                    if edge.distance(p) > 9.0 && (a.sit < 0.2 || edge.distance(p) > 26.0) { dir = edge - p; speed = 13.0; } else { sit = true; }
                } else if d > far + if a.sit > 0.2 { 9.0 } else { 0.0 } { dir = v2(h) - p; speed = (d - far).clamp(6.0, 21.0); }
                else { sit = true; }
                look = Some(v2(h));
            } else {
                if t > a.until {
                    a.until = t + 1.2 + r1 * 4.0;
                    let q = a.home + Vec2::from_angle(r2 * TAU) * (r1 * 97.0).fract() * 34.0;
                    if r1 < 0.6 && open(w, q) { a.goal = q; }
                }
                if a.goal.distance(p) > 2.5 { dir = a.goal - p; speed = if hare { 9.0 } else { 8.0 }; }
                if let (true, Some((_, h))) = (hare, walker.filter(|n| n.0 < 62.0)) { dir = Vec2::ZERO; look = Some(v2(h)); }      // замер и слушает
            }
            a.watch += (look.is_some() as u8 as f32 - a.watch) * (dt * 5.0).min(1.0);
            a.sit += (sit as u8 as f32 - a.sit) * (dt * 4.0).min(1.0);

            // обходит воду, плату, деревья: берёт ближайшее свободное направление
            let dir = dir.normalize_or_zero();
            let mut go = Vec2::ZERO;
            if speed > 0.0 && dir != Vec2::ZERO {
                let clear = |d: Vec2| open(w, p + d * 2.0) && open(w, p + d * 5.0) && open(w, p + d * 9.0);
                go = [0.0, 0.4, -0.4, 0.8, -0.8, 1.3, -1.3, 1.9, -1.9, 2.6, -2.6].into_iter().map(|t| Vec2::from_angle(t).rotate(dir)).find(|d| clear(*d)).unwrap_or(Vec2::ZERO);
                if go == Vec2::ZERO { a.until = 0.0; a.goal = p; }
            }
            a.vel = a.vel.lerp(go * speed, (dt * 7.0).min(1.0));
            let q = p + a.vel * dt;
            if open(w, q) || !open(w, p) { a.pos.x = q.x; a.pos.z = q.y; } else { a.vel = Vec2::ZERO; }
            let s = a.vel.length();
            if let Some(f) = if s > 1.5 { Some(a.vel.x.atan2(a.vel.y)) } else { look.map(|l| (l - p).x.atan2((l - p).y)) } { a.face += off(a.face, f) * (dt * 7.0).min(1.0); }
            a.phase += dt * if s < 0.8 { 0.0 } else if hare { 7.0 + s * 0.22 } else { 5.0 + s * 0.6 };
            if s < 0.8 { let k = (a.phase / PI).round() * PI; a.phase += (k - a.phase) * (dt * 10.0).min(1.0); }      // допрыгивает до земли
            let y = land.height(a.pos.x, a.pos.z); a.pos.y += (y - a.pos.y) * (dt * 18.0).min(1.0);
            // уши: торчком, когда слушает; прижаты на бегу
            let up = if scared && s > 8.0 { 0.0 } else { 1.0 }; a.up += (up - a.up) * (dt * 9.0).min(1.0);
        }
    }

    pub fn draw(&self, o: &mut Mesh) {
        for (i, a) in self.all.iter().enumerate() {
            let m = Mat4::from_translation(a.pos) * Mat4::from_rotation_y(a.face);
            let run = (a.vel.length() / 9.0).min(1.0); let t = self.t + i as f32 * 1.7;
            match a.kind { Beast::Fox => fox(o, m, a, run, t), Beast::Hare => hare(o, m, a, run, t) }
        }
    }
}

/// Зверь может здесь стоять: не вода, не плата, не дерево, не обрыв
fn open(w: &World, p: Vec2) -> bool {
    let Some(l) = &w.land else { return false };
    if p.distance(l.center) > crate::land::EDGE - 10.0 || w.board_near(Vec3::new(p.x, 0.0, p.y), 5.0) { return false; }
    let y = l.height(p.x, p.y);
    !(y < l.full + 0.3 && p.distance(l.lake) < l.shore * 1.5) && !l.wall(p.x, p.y, 2.2, y + 1.6)
}

const FUR: [f32; 4] = [0.0, 0.85, 0.0, 0.0];
const EYE: [f32; 4] = [0.0, 0.25, 0.0, 0.0];
fn mv(x: f32, y: f32, z: f32) -> Mat4 { Mat4::from_translation(Vec3::new(x, y, z)) }
/// Сечение поперёк оси Z: гребень, бока, брюхо
fn rib(z: f32, y: f32, w: f32, up: f32, down: f32) -> Vec<Vec3> {
    vec![Vec3::new(0.0, y + up, z), Vec3::new(w, y + up * 0.35, z), Vec3::new(w * 0.6, y - down, z), Vec3::new(-w * 0.6, y - down, z), Vec3::new(-w, y + up * 0.35, z)]
}
/// Ножка: сужается книзу; `c`, `sock` — цвет сверху и у лапы
fn leg(o: &mut Mesh, m: Mat4, long: f32, w: f32, c: [f32; 3], sock: [f32; 3]) {
    let sq = |y: f32, w: f32, z: f32| vec![Vec3::new(-w, y, z - w), Vec3::new(w, y, z - w), Vec3::new(w, y, z + w), Vec3::new(-w, y, z + w)];
    loft(o, m, &[sq(0.4, w * 1.35, 0.0), sq(-long * 0.55, w * 0.8, -0.1)], FUR, |_, _| c);
    loft(o, m, &[sq(-long * 0.55, w * 0.8, -0.1), sq(-long, w * 0.75, 0.12)], FUR, |_, _| sock);
}
/// Ухо: четырёхгранный лепесток, внутри светлее, кончик `tip`
fn ear(o: &mut Mesh, m: Mat4, h: f32, w: f32, c: [f32; 3], inner: [f32; 3], tip: [f32; 3]) {
    let r = |y: f32, w: f32, d: f32| vec![Vec3::new(-w, y, 0.0), Vec3::new(0.0, y, d), Vec3::new(w, y, 0.0), Vec3::new(0.0, y, -d)];
    let paint = |n: Vec3, _: Vec3| if n.z > 0.2 { inner } else { c };
    loft(o, m, &[r(0.0, w * 0.75, w * 0.3), r(h * 0.4, w, w * 0.35), r(h * 0.75, w * 0.5, w * 0.22)], FUR, paint);
    loft(o, m, &[r(h * 0.75, w * 0.5, w * 0.22), r(h, 0.02, 0.02)], FUR, |_, _| tip);
}

fn fox(o: &mut Mesh, m: Mat4, a: &Animal, run: f32, t: f32) {
    let (red, white, dark) = (hex(0xe07a2c), hex(0xf6ead8), hex(0x33241f));
    let coat = |n: Vec3, _: Vec3| if n.y < -0.45 { white } else { red };
    let bob = run * (a.phase * 2.0).sin().abs() * 0.35; let sit = a.sit;
    // сидя зад опускается, грудь поднимается
    let body = m * mv(0.0, 3.1 + bob - sit * 0.45, 0.0) * Mat4::from_rotation_x(-0.62 * sit + run * 0.08 * (a.phase * 2.0).sin());
    loft(o, body, &[rib(-2.7, 0.1, 0.55, 0.5, 0.4), rib(-1.6, 0.15, 1.15, 0.95, 0.9), rib(0.6, 0.1, 0.95, 0.9, 0.95), rib(2.0, 0.35, 1.05, 0.95, 1.15), rib(2.9, 0.8, 0.6, 0.6, 0.6)], FUR,
        |n, e| if n.y < -0.45 || (e.z > 1.9 && n.z > 0.3) { white } else { red });
    for (i, (x, z)) in [(-0.75, 1.9), (0.75, 1.9), (-0.8, -1.7), (0.8, -1.7)].into_iter().enumerate() {
        let back = i > 1; let ph = a.phase + if i == 0 || i == 3 { 0.0 } else { PI };
        let hip = body.transform_point3(Vec3::new(x, -0.3, z)); let ground = m.transform_point3(Vec3::ZERO).y;
        let long = (hip.y - ground).max(0.7); let swing = run * ph.sin() * 0.65;
        let fold = if back { -sit * 0.9 } else { 0.0 };
        let base = Mat4::from_translation(hip) * Mat4::from_rotation_y(a.face) * Mat4::from_rotation_x(swing + fold);
        leg(o, base, long - run * ph.cos().max(0.0) * 0.5, 0.34, red, dark);
    }
    // хвост: пышный, с белым кончиком; сидя им постукивает
    let wag = (t * (2.0 + run * 5.0)).sin() * (0.22 + 0.25 * sit);
    let tail = body * mv(0.0, 0.3, -2.5) * Mat4::from_rotation_y(wag) * Mat4::from_rotation_x(-0.3 + run * 0.35 + sit * 0.75);
    loft(o, tail, &[rib(0.3, 0.0, 0.3, 0.3, 0.3), rib(-1.6, 0.0, 0.85, 0.75, 0.7), rib(-3.1, 0.1, 0.9, 0.8, 0.7)], FUR, coat);
    loft(o, tail, &[rib(-3.1, 0.1, 0.9, 0.8, 0.7), rib(-4.9, 0.35, 0.04, 0.04, 0.04)], FUR, |_, _| white);
    // голова смотрит вперёд и чуть вверх, на Клода
    let neck = body.transform_point3(Vec3::new(0.0, 1.25, 2.9));
    let tilt = (t * 0.6).sin().powi(5) * 0.35 * a.watch;             // любопытно: склоняет голову
    let head = Mat4::from_translation(neck + Vec3::Y * 0.55) * Mat4::from_rotation_y(a.face) * Mat4::from_rotation_z(tilt) * Mat4::from_rotation_x(-0.12 * a.watch);
    loft(o, head, &[rib(-0.9, 0.1, 0.8, 0.7, 0.6), rib(0.25, 0.1, 1.35, 0.8, 0.75), rib(1.2, -0.2, 0.55, 0.4, 0.4), rib(2.5, -0.38, 0.16, 0.14, 0.16)], FUR,
        |n, e| if n.y < 0.12 && e.z > -0.3 { white } else { red });
    loft(o, head, &[rib(2.42, -0.34, 0.24, 0.22, 0.12), rib(2.75, -0.34, 0.1, 0.1, 0.06)], EYE, |_, _| dark);
    for s in [-1.0f32, 1.0] {
        ear(o, head * mv(s * 0.78, 0.55, -0.15) * Mat4::from_rotation_z(-s * 0.22) * Mat4::from_rotation_x((1.0 - a.up) * -0.8), 1.7, 0.55, red, white, dark);
        o.cube(head * mv(s * 0.72, 0.18, 0.93) * Mat4::from_rotation_y(s * 0.7) * Mat4::from_scale(Vec3::new(0.3, 0.34, 0.14)), dark, EYE);
    }
}

fn hare(o: &mut Mesh, m: Mat4, a: &Animal, run: f32, t: f32) {
    let (fur, white, pink) = (hex(0xa89a88), hex(0xf4efe6), hex(0xe0a79a));
    let coat = |n: Vec3, _: Vec3| if n.y < -0.4 { white } else { fur };
    // скачок: сжался, вытянулся, приземлился
    let k = a.phase.rem_euclid(PI); let hop = k.sin() * run; let lean = -k.cos() * 0.4 * run;
    let rear = a.watch * (1.0 - run);                                 // слушает — привстаёт столбиком
    let y = 1.22 + hop * 2.3; let long = 1.0 + hop * 0.22;
    let body = m * mv(0.0, y + rear * 0.55, 0.0) * Mat4::from_rotation_x(lean - rear * 0.75) * Mat4::from_scale(Vec3::new(1.0, 1.0, long));
    loft(o, body, &[rib(-1.9, 0.1, 0.5, 0.5, 0.5), rib(-1.0, 0.2, 1.15, 1.15, 1.0), rib(0.5, 0.05, 0.9, 0.85, 0.85), rib(1.6, 0.25, 0.5, 0.5, 0.45)], FUR, coat);
    loft(o, body * mv(0.0, 0.5, -1.9), &[rib(-0.65, 0.0, 0.2, 0.2, 0.2), rib(-0.1, 0.0, 0.5, 0.5, 0.45), rib(0.3, 0.0, 0.2, 0.2, 0.2)], FUR, |_, _| white);
    for s in [-1.0f32, 1.0] {
        // задние — большие, толкаются; передние тянутся вперёд
        let hip = body * mv(s * 0.85, -0.2, -0.75) * Mat4::from_rotation_x(hop * 0.95 + rear * 0.75);
        loft(o, hip, &[rib(-0.75, 0.0, 0.25, 0.5, 0.5), rib(0.1, 0.0, 0.42, 0.8, 0.7), rib(0.85, -0.2, 0.2, 0.3, 0.4)], FUR, |_, _| fur);
        loft(o, hip * mv(0.0, -0.78, 0.25), &[rib(-0.8, 0.0, 0.22, 0.2, 0.25), rib(1.0, 0.0, 0.26, 0.15, 0.25)], FUR, |_, _| white);
        leg(o, body * mv(s * 0.45, -0.3, 1.0) * Mat4::from_rotation_x(-hop * 1.0 - rear * 0.2), 0.95, 0.2, fur, white);
    }
    let neck = body.transform_point3(Vec3::new(0.0, 0.75, 1.7));
    let nib = if a.watch < 0.3 && run < 0.1 { (t * 0.5).sin().max(0.0) * 0.5 } else { 0.0 };        // щиплет траву
    let head = Mat4::from_translation(neck + Vec3::Y * 0.45) * Mat4::from_rotation_y(a.face) * Mat4::from_rotation_x(nib);
    loft(o, head, &[rib(-0.75, 0.1, 0.5, 0.55, 0.4), rib(0.1, 0.1, 0.78, 0.65, 0.6), rib(0.85, -0.12, 0.45, 0.35, 0.4), rib(1.2, -0.2, 0.15, 0.12, 0.15)], FUR, |n, e| if n.y < -0.3 || e.z > 0.95 { white } else { fur });
    o.cube(head * mv(0.0, -0.12, 1.2) * Mat4::from_scale(Vec3::new(0.2, 0.16, 0.12)), pink, EYE);
    for s in [-1.0f32, 1.0] {
        let twitch = (t * 0.9 + s).sin().powi(9) * 0.35;
        ear(o, head * mv(s * 0.36, 0.55, -0.35) * Mat4::from_rotation_z(-s * 0.16) * Mat4::from_rotation_x(-0.12 - (1.0 - a.up) * 1.2 + twitch), 2.9, 0.36, fur, pink, hex(0x4b4038));
        o.cube(head * mv(s * 0.62, 0.2, 0.42) * Mat4::from_rotation_y(s * 1.0) * Mat4::from_scale(Vec3::new(0.24, 0.3, 0.12)), hex(0x1c1412), EYE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero::tests::{meadow, world};

    fn man(p: Vec2, w: &World) -> Seen { Seen { pos: Vec3::new(p.x, w.height(p.x, p.y), p.y), foot: true, clawd: true } }
    fn run(z: &mut Wild, w: &World, s: &[Seen], k: Option<Work>, sec: f32) {
        for _ in 0..(sec * 120.0) as u32 { z.step(w, s, k, 1.0 / 120.0); for a in &z.all { let p = v2(a.pos); assert!(open(w, p), "{:?} не там: {}", a.kind, a.pos); } }
    }

    #[test]
    fn hare_runs_from_clawd_and_from_sparks() {
        let w = meadow(); let mut z = Wild::new(&w); assert_eq!(z.all.len(), 4);
        let p = v2(z.all[1].pos); let s = [man(p + Vec2::new(14.0, 0.0), &w)];
        run(&mut z, &w, &s, None, 3.0);
        assert!(v2(z.all[1].pos).distance(p) > 14.0, "{}", z.all[1].pos);
        let mut z = Wild::new(&w); let h = z.all[2].pos; let at = h + Vec3::X * 60.0;
        run(&mut z, &w, &[], Some(Work { tool: Tool::Meter, at, dir: Vec3::X, who: 0, aim: None }), 2.0); assert!(z.all[2].fear <= 0.0);
        run(&mut z, &w, &[], Some(Work { tool: Tool::Grind, at, dir: Vec3::X, who: 0, aim: None }), 3.0);
        assert!(z.all[2].pos.distance(at) > h.distance(at) + 20.0, "{}", z.all[2].pos);
    }
    #[test]
    fn fox_follows_clawd_sits_and_keeps_away() {
        let w = meadow(); let mut z = Wild::new(&w); let f = v2(z.all[0].pos);
        let to = f + Vec2::from_angle(1.0) * 45.0; let s = [man(to, &w)];
        run(&mut z, &w, &s, None, 9.0);
        let d = v2(z.all[0].pos).distance(to); assert!(d > 9.0 && d < 28.0 && z.all[0].sit > 0.8, "{d} {}", z.all[0].sit);
        // Клод на плате — ждёт рядом с ней
        run(&mut z, &w, &[man(Vec2::new(0.0, 30.0), &w)], None, 25.0);
        assert!(w.board_near(z.all[0].pos, 24.0) && z.all[0].sit > 0.8, "{}", z.all[0].pos);
    }
    #[test]
    fn left_alone_they_stay_on_the_grass_and_repeat_exactly() {
        let w = meadow(); let go = || { let mut z = Wild::new(&w); run(&mut z, &w, &[], None, 60.0); let mut m = Mesh::default(); z.draw(&mut m); bytemuck::cast_slice::<_, u8>(&m.v).to_vec() };
        assert!(go() == go());
        assert!(Wild::new(&world()).all.is_empty());
    }
}
