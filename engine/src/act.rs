//! Игра по ленте: какое событие — какая сценка. Поручения Клоду, идея Мозга, пачка с коммитом и сейф осьминожка.
use crate::{cast::{facing, Cast, Seat}, fx::halo, models::{hex, Tool}, story::{part_in, Event, Kind, Lang}, text, world::{Mesh, World}};
use glam::{Mat4, Vec2, Vec3};

/// Поручение: добежать до места и поработать там, глядя на деталь
#[derive(Clone, Copy, Debug)]
pub struct Order { pub to: Vec3, pub face: Vec3, pub tool: Option<Tool>, pub left: f32, pub limit: f32, stuck: (f32, f32), side: f32 }
impl Order {
    fn new((to, face): (Vec3, Vec3), tool: Option<Tool>, left: f32) -> Order { Order { to, face, tool, left, limit: 7.0, stuck: (f32::MAX, 0.0), side: 1.0 } }
    /// Куда бежать из `p`; `None` — уже на месте. Второе — пора прыгать.
    pub fn way(&mut self, p: Vec3, dt: f32) -> Option<(Vec2, bool)> {
        self.limit -= dt;
        let d = Vec2::new(self.to.x - p.x, self.to.z - p.z);
        let l = d.length();
        if l < 1.0 || self.limit < self.left { return None; }
        // не приближается — прыгает, а потом обходит то одной, то другой стороной
        if l < self.stuck.0 - 0.5 { self.stuck = (l, 0.0); } else { self.stuck.1 += dt; }
        let (n, s) = (d / l, self.stuck.1);
        if s > 1.6 { self.stuck = (l, 0.0); self.side = -self.side; }
        Some((if s > 0.7 { (n * 0.4 + Vec2::new(n.y, -n.x) * self.side).normalize() } else { n }, s > 0.12))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum At { Hands(f32), Air(f32, Vec3), Octo, Safe(f32) }
struct Pack { hash: String, at: At }

/// Письмо от другой сессии: прилетает конвертом, Клод разворачивает и читает
pub struct Mail { t: f32, sec: f32, from: Vec3, word: &'static str }
const POST: f32 = 0.8;
impl Mail { pub fn open(&self) -> bool { self.t > POST && self.t < POST + self.sec } }

/// Что летает между героями
#[derive(Default)]
pub struct Props { packs: Vec<Pack>, idea: Option<f32>, last: String, pub mail: Option<Mail> }
const FLY: f32 = 1.0;
const SAFE: f32 = 2.0;

pub fn ease(k: f32) -> f32 { let k = k.clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) }

impl Cast {
    /// Разыграть событие. Реплики — на языке ленты.
    pub fn play(&mut self, w: &World, e: &Event, lang: Lang) {
        let say = |ru, en| if lang == Lang::Ru { ru } else { en };
        let named = part_in(&e.text).find(|p| w.parts.contains_key(*p)).map(String::from);
        let me = self.all[0].hero.pos;
        if let Some(g) = crate::guest::Who::named(&e.text) { self.guests.call(w, g, me); }
        // деталь из текста, а без неё — любая другая, не та же, что в прошлый раз
        let pick = |c: &mut Cast| -> Option<(Vec3, Vec3)> {
            for n in 0..12 {
                let p = match &named { Some(p) if n == 0 => p.clone(), _ => {
                    let k = (c.rand() * w.parts.len() as f32) as usize; w.parts.keys().nth(k)?.clone() } };
                if n > 0 && p == c.props.last { continue; }
                if let Some(s) = w.beside(&p, me, crate::models::REACH) { c.props.last = p; return Some(s); }
            }
            None
        };
        let work = |c: &mut Cast, s: Option<(Vec3, Vec3)>, tool, sec| c.all[0].order = s.map(|s| Order::new(s, tool, sec));
        // следующее событие — дочитанное письмо складывает
        if let Some(m) = &mut self.props.mail { m.t = m.t.max(POST + m.sec); }
        match e.kind {
            Kind::Request => {
                self.invite(2);
                self.props.idea = Some(0.0);
                self.all[2].say(say("ИДЕЯ!", "IDEA!"), true);
                if named.is_some() || self.rand() < 0.5 { let s = pick(self); let t = [Tool::Solder, Tool::Meter][(self.rand() < 0.4) as usize]; work(self, s, Some(t), 1.2); }
            }
            Kind::Problem => { self.all[0].say(say("ОЙ!", "OOPS!"), true); let s = pick(self); work(self, s, Some(Tool::Meter), 1.4); }
            Kind::Edit => { let s = pick(self); work(self, s, Some(Tool::Solder), 1.0); }
            Kind::Route => { let s = pick(self); work(self, s, Some(Tool::Weld), 1.8); }
            Kind::Export => { let s = pick(self); work(self, s, Some(Tool::Grind), 1.2); }
            Kind::Fix => { self.all[0].say(say("ГОТОВО!", "FIXED!"), true); self.all[0].cheer = 2; }
            Kind::Show => { self.all[0].say(say("СМОТРИ!", "LOOK!"), true); self.all[0].cheer = 1; }
            Kind::Peer => {
                self.all[1].cheer = 1; self.all[0].order = None;
                self.all[0].say(say("ПИСЬМО!", "MAIL!"), false);
                let k = self.rand();
                let word = [say("АГА!", "AHA!"), say("ХМ!", "HMM!"), say("ЯСНО!", "GOT IT!")][(k * 3.0) as usize % 3];
                let (s, c) = self.guests.yaw.sin_cos();
                let from = self.hands() + Vec3::new(c, 0.0, -s) * if k < 0.5 { 34.0 } else { -34.0 } + Vec3::Y * 16.0;
                self.props.mail = Some(Mail { t: 0.0, sec: (e.text.chars().count() as f32 / 45.0).clamp(2.0, 14.0), from, word });
            }
            Kind::Commit => {
                self.invite(1);
                self.all[0].order = None;
                self.stash();                                     // прошлую пачку так и не запушили — сначала её в сейф
                self.props.packs.push(Pack { hash: e.hash.chars().take(7).collect(), at: At::Hands(0.0) });
            }
            Kind::Push => self.stash(),
        }
    }
    fn stash(&mut self) { for p in &mut self.props.packs { if !matches!(p.at, At::Safe(_)) { p.at = At::Safe(0.0); } } }
    /// Новая плата: стоявшие на ней подпрыгивают и приземляются уже на новую
    pub fn moved(&mut self, w: &World) {
        self.settle(w); self.guests.moved();
        let back = -Vec3::new(self.guests.yaw.sin(), 0.0, self.guests.yaw.cos());
        for a in &mut self.all {
            a.order = None;
            if a.seat == Seat::Riding { continue; }
            // место занято новой деталью — отпрыгивает на ближайшее свободное
            if w.tight(a.hero.pos) || w.among(a.hero.pos) { if let Some(to) = w.open(a.hero.pos, back).or_else(|| w.free(a.hero.pos)) { a.leap = Some((0.0, a.hero.pos, to)); continue; } }
            let p = &mut a.hero.pos;
            p.x = p.x.clamp(w.min.x + 4.0, w.max.x - 4.0); p.z = p.z.clamp(w.min.z + 4.0, w.max.z - 4.0);
            p.y = p.y.max(w.floor(p.x, p.z, 2.8, f32::MAX) + 1.0);
            a.hero.bump(20.0);
        }
    }
    pub fn busy(&self) -> bool { self.props.idea.is_some() || self.all.iter().any(|a| a.order.is_some() || a.cheer > 0) || self.props.packs.iter().any(|p| p.at != At::Octo) }

    pub fn step_props(&mut self, dt: f32) {
        if let Some(t) = &mut self.props.idea {
            *t += dt;
            if *t > 0.5 + FLY { self.props.idea = None; if self.all[0].order.is_none() { self.all[0].cheer = 1; } }
        }
        if let Some(m) = &mut self.props.mail {
            let was = m.t; m.t += dt;
            let end = POST + m.sec; let word = m.word;
            if was < end && m.t >= end { self.all[0].say(word, true); }
            if m.t > end + 0.35 { self.props.mail = None; }
        }
        let from = self.hands();
        for p in &mut self.props.packs {
            p.at = match p.at {
                At::Hands(t) if t + dt > 0.6 => At::Air(0.0, from),
                At::Hands(t) => At::Hands(t + dt),
                At::Air(t, _) if t + dt > FLY => At::Octo,
                At::Air(t, f) => At::Air(t + dt, f),
                At::Safe(t) => At::Safe(t + dt),
                At::Octo => At::Octo,
            };
        }
        self.props.packs.retain(|p| !matches!(p.at, At::Safe(t) if t > SAFE));
    }
    fn hands(&self) -> Vec3 { let h = &self.all[0].hero; h.pos + Vec3::Y * (9.5 + h.lift()) }
    /// Перед осьминожком, чуть сбоку: `far` — на сколько впереди
    fn octo(&self, far: f32) -> (Vec3, f32) { let h = &self.all[1].hero; (h.pos + Vec3::new(h.face.sin(), 0.0, h.face.cos()) * far + Vec3::Y * 3.0, h.face) }

    pub fn draw_props(&self, o: &mut Mesh, glow: &mut Mesh, cam: Vec3) {
        if let Some(t) = self.props.idea {
            // звезда от Мозга к Клоду: сначала разгорается над головой
            let (a, b) = (self.all[2].hero.pos + Vec3::Y * 12.5, self.hands());
            let k = ease((t - 0.5) / FLY);
            let p = a.lerp(b, k) + Vec3::Y * 14.0 * k * (1.0 - k);
            let s = (t / 0.3).min(1.0);
            let far = (p.distance(cam) / 60.0).clamp(0.3, 4.0);
            for r in 0..2 {
                o.cube(Mat4::from_translation(p) * Mat4::from_rotation_y(t * 5.0) * Mat4::from_rotation_z(r as f32 * std::f32::consts::FRAC_PI_4) * Mat4::from_scale(Vec3::splat(1.5 * s * far)), hex(0xffd84a), [0.0, 0.5, 2.0, 0.0]);
            }
            halo(glow, p, 5.0 * s * far, Vec3::new(0.9, 0.6, 0.12), cam);
        }
        if let Some(m) = &self.props.mail { self.letter(o, m); }
        let mut safe = false;
        for p in &self.props.packs {
            let (at, yaw, size) = match p.at {
                At::Hands(t) => (self.hands(), self.all[0].hero.face, ease(t / 0.25)),
                At::Air(t, f) => { let k = t / FLY; (f.lerp(self.octo(4.0).0, k) + Vec3::Y * 30.0 * k * (1.0 - k), k * 9.0, 1.0) }
                At::Octo => { let (p, y) = self.octo(4.0); (p, y, 1.0) }
                At::Safe(t) => {
                    let (a, (b, y)) = (self.octo(4.0).0, self.octo(8.5));
                    if !safe { self.safe(o, b, y, t); safe = true; }
                    let k = ease((t - 0.4) / 0.6);
                    (a.lerp(b, k) + Vec3::Y * 5.0 * k * (1.0 - k), y, 1.0 - k * 0.5)
                }
            };
            if size <= 0.01 || matches!(p.at, At::Safe(t) if t > SAFE - 0.35) { continue; }
            let m = Mat4::from_translation(at) * Mat4::from_rotation_y(yaw) * Mat4::from_scale(Vec3::splat(size));
            let mut cube = |s: Vec3, p: Vec3, c| o.cube(m * Mat4::from_translation(p) * Mat4::from_scale(s), hex(c), [0.0, 0.8, 0.05, 0.0]);
            cube(Vec3::new(3.4, 2.4, 2.6), Vec3::ZERO, 0xc99a5b); cube(Vec3::new(0.7, 2.5, 2.7), Vec3::ZERO, 0xf3e3b8); cube(Vec3::new(3.5, 2.5, 0.6), Vec3::ZERO, 0xf3e3b8);
            if matches!(p.at, At::Safe(t) if t > 0.9) { continue; }
            let up = at + Vec3::Y * 2.6 * size; let far = (up.distance(cam) / 45.0).clamp(1.0, 4.5);
            let (px, f) = (0.26 * far * size.max(0.05), facing(up, cam));
            o.cube(f * Mat4::from_translation(Vec3::new(0.0, 3.5 * px, -0.6)) * Mat4::from_scale(Vec3::new((text::width(&p.hash) as f32 + 5.0) * px, 11.0 * px, 0.3)), hex(0x1a1f38), [0.0, 0.8, 0.1, 0.0]);
            text::draw(o, f, &p.hash, px, 0xffffff, 0x2a2340);
        }
    }
    fn letter(&self, o: &mut Mesh, m: &Mail) {
        let h = &self.all[0].hero;
        let mut cube = |x: Mat4, s: Vec3, p: Vec3, c| o.cube(x * Mat4::from_translation(p) * Mat4::from_scale(s), hex(c), [0.0, 0.9, 0.08, 0.0]);
        let dir = Vec3::new(h.face.sin(), 0.0, h.face.cos());
        let held = h.pos + dir * 5.0 + Vec3::Y * 2.6;
        if m.t < POST {
            let k = ease(m.t / POST);
            let x = Mat4::from_translation(m.from.lerp(held, k) + Vec3::Y * 6.0 * k * (1.0 - k)) * Mat4::from_rotation_y(h.face + (1.0 - k) * 7.0) * Mat4::from_rotation_x(-0.7);
            cube(x, Vec3::new(5.0, 3.4, 0.4), Vec3::ZERO, 0xf4efe0);
            for (z, s) in [(0.55, -1.0), (-0.55, 1.0)] { cube(x * Mat4::from_translation(Vec3::new(s * 1.2, 0.65, 0.05)) * Mat4::from_rotation_z(z), Vec3::new(3.0, 0.3, 0.45), Vec3::ZERO, 0xb9ac8c); }
            cube(x, Vec3::new(0.9, 0.9, 0.6), Vec3::Y * 0.1, 0xd8433b);
            return;
        }
        let k = ease((m.t - POST) / 0.25) * ease((POST + m.sec + 0.35 - m.t) / 0.3);
        if k < 0.02 { return; }
        // лист лежит на руках, верхний край дальше от Клода и чуть приподнят
        let x = Mat4::from_translation(held) * Mat4::from_rotation_y(h.face) * Mat4::from_rotation_x(-0.25) * Mat4::from_scale(Vec3::new(k, 1.0, k));
        cube(x, Vec3::new(5.4, 0.2, 6.0), Vec3::ZERO, 0xf8f5ea);
        for i in 0..6 { let w = [4.2, 3.4, 4.0, 4.3, 2.9, 1.8][i]; cube(x, Vec3::new(w, 0.1, 0.36), Vec3::new((4.3 - w) * 0.5, 0.14, 2.1 - i as f32 * 0.85), if i == 0 { 0x4f8fd0 } else { 0x8a8f9c }); }
    }
    /// Сейф: выскакивает, глотает пачку, захлопывается и исчезает
    fn safe(&self, o: &mut Mesh, at: Vec3, yaw: f32, t: f32) {
        let s = ease(t / 0.35) * ease((SAFE - t) / 0.3);
        if s < 0.01 { return; }
        // дверцей к осьминожку
        let m = Mat4::from_translation(at) * Mat4::from_rotation_y(yaw + std::f32::consts::PI) * Mat4::from_scale(Vec3::splat(s));
        let mut cube = |m: Mat4, s: Vec3, p: Vec3, c, metal| o.cube(m * Mat4::from_translation(p) * Mat4::from_scale(s), hex(c), [metal, 0.45, 0.0, 0.0]);
        for x in [-2.6, 2.6] { cube(m, Vec3::new(0.6, 5.0, 4.4), Vec3::new(x, 0.0, 0.0), 0x5b6478, 0.6); }
        for y in [-2.3, 2.3] { cube(m, Vec3::new(5.8, 0.6, 4.4), Vec3::new(0.0, y, 0.0), 0x5b6478, 0.6); }
        cube(m, Vec3::new(5.8, 5.0, 0.5), Vec3::new(0.0, 0.0, -2.0), 0x3c4354, 0.6);
        let open = ease((t - 0.2) / 0.3) * ease((1.45 - t) / 0.35);
        let d = m * Mat4::from_translation(Vec3::new(-2.9, 0.0, 2.3)) * Mat4::from_rotation_y(-1.9 * open);
        cube(d, Vec3::new(5.8, 5.2, 0.5), Vec3::new(2.9, 0.0, 0.0), 0x6d778e, 0.6);
        let dial = d * Mat4::from_translation(Vec3::new(3.6, 0.0, 0.45)) * Mat4::from_rotation_z(t * 6.0);
        for s in [Vec3::new(1.9, 0.35, 0.3), Vec3::new(0.35, 1.9, 0.3)] { cube(dial, s, Vec3::ZERO, 0xe6b84a, 0.8); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hero::{tests::world, Intent}, story::{tests::sample, Opts}};

    fn run(c: &mut Cast, w: &World, sec: f32) -> f32 {
        let mut t = 0.0; while t < sec && c.busy() { c.step(w, Intent::default(), 1.0 / 120.0); t += 1.0 / 120.0; } t
    }
    #[test]
    fn runs_to_the_part_and_works_there() {
        let mut w = world(); w.parts.insert("U4".into(), (Vec3::new(10.0, 0.0, 10.0), Vec3::new(40.0, 12.0, 14.0)));
        let mut c = Cast::new(&w); c.auto = true;
        let mut e = sample(&Opts::default(), Lang::Ru).events[1].clone(); e.text = "смотри U4".into();
        c.play(&w, &e, Lang::Ru);
        let to = c.all[0].order.unwrap().to;
        let mut worked = false; let mut t = 0.0;
        while c.busy() && t < 10.0 { c.step(&w, Intent::default(), 1.0 / 120.0); worked |= c.work.is_some_and(|k| k.tool == Tool::Meter && k.at.distance(Vec3::new(k.at.x, k.at.y, 12.0)) < 8.0); t += 1.0 / 120.0; }
        assert!(worked && !c.busy() && c.all[0].hero.pos.distance(to) < 2.5, "{t} {} {to}", c.all[0].hero.pos);
    }
    #[test]
    fn commit_goes_to_octo_and_push_to_the_safe() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        let ev = sample(&Opts::default(), Lang::Ru).events;
        c.play(&w, &ev[3], Lang::Ru); run(&mut c, &w, 5.0);
        assert!(c.props.packs.len() == 1 && c.props.packs[0].at == At::Octo && c.props.packs[0].hash == "abc1234");
        c.play(&w, &ev[4], Lang::Ru); assert!(c.busy()); let t = run(&mut c, &w, 5.0);
        assert!(c.props.packs.is_empty() && t < 3.0);
    }
    #[test]
    fn hops_out_of_a_part_that_took_his_place() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        c.all[0].hero.pos = Vec3::new(25.0, 0.0, 12.0);
        c.moved(&w); assert!(c.all[0].leap.is_some());
        for _ in 0..150 { c.step(&w, Intent::default(), 1.0 / 120.0); }
        assert!(!w.tight(c.all[0].hero.pos) && c.all[0].hero.pos.y < 1.0, "{}", c.all[0].hero.pos);
        // забрёл в тесноту сам — тоже выбирается
        c.all[0].hero.pos = Vec3::new(25.0, 0.0, 12.0);
        for _ in 0..400 { c.step(&w, Intent::default(), 1.0 / 120.0); }
        assert!(!w.tight(c.all[0].hero.pos));
    }
    #[test]
    fn reads_the_letter_facing_the_viewer() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true; c.guests.yaw = std::f32::consts::PI;
        let mut e = sample(&Opts::default(), Lang::Ru).events[0].clone(); e.kind = Kind::Peer; e.text = "x".repeat(200);
        c.play(&w, &e, Lang::Ru); assert!(!c.busy() || c.all[1].cheer > 0);
        for _ in 0..240 { c.step(&w, Intent::default(), 1.0 / 120.0); }
        assert!(c.all[0].hero.reads && c.all[0].hero.face.cos() > 0.85, "{}", c.all[0].hero.face);
        for _ in 0..600 { c.step(&w, Intent::default(), 1.0 / 120.0); }
        assert!(c.props.mail.is_none() && !c.all[0].hero.reads);
    }
    #[test]
    fn friends_drop_by_and_leave() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        let e = sample(&Opts::default(), Lang::Ru).events[3].clone();
        c.play(&w, &e, Lang::Ru);
        let (mut near, mut far) = (f32::MAX, 0.0f32);
        for i in 0..1800 { c.step(&w, Intent::default(), 1.0 / 120.0); let d = c.all[1].hero.pos.distance(c.all[0].hero.pos); near = near.min(d); if i > 1000 { far = far.max(d); } }
        assert!(near < 30.0 && far > 35.0, "{near} {far}");
    }
    #[test]
    fn new_board_never_swallows_a_hero() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        c.all[0].hero.pos = Vec3::new(25.0, 0.0, 12.0);               // тут на новой плате стена
        c.moved(&w); for _ in 0..240 { c.step(&w, Intent::default(), 1.0 / 120.0); }
        assert!(c.all[0].hero.pos.y > -0.5);
    }
}
