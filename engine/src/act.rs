//! Игра по ленте: какое событие — какая сценка. Поручения Клоду, идея Мозга, пачка с коммитом и сейф осьминожка.
use crate::{brain::{answer, pop, Beam, Gift, Idle, Mime, Reply, Way}, cast::{facing, Cast, Seat}, jump::Jump, models::{hex, Tool}, scope::Sig, story::{part_in, Event, Kind, Lang}, text, world::{Mesh, World}};
use glam::{Mat4, Vec2, Vec3};

/// Поручение: добежать до места и поработать там, глядя на деталь
#[derive(Clone, Copy, Debug)]
pub struct Order { pub to: Vec3, pub face: Vec3, pub tool: Option<Tool>, pub left: f32, pub limit: f32, stuck: (f32, f32), side: f32, there: bool }
impl Order {
    pub fn new((to, face): (Vec3, Vec3), tool: Option<Tool>, left: f32) -> Order { Order { to, face, tool, left, limit: 7.0, stuck: (f32::MAX, 0.0), side: 1.0, there: false } }
    /// Куда бежать из `p`; `None` — уже на месте. Второе — пора прыгать.
    pub fn way(&mut self, p: Vec3, dt: f32) -> Option<(Vec2, bool)> {
        self.limit -= dt;
        let d = Vec2::new(self.to.x - p.x, self.to.z - p.z);
        let l = d.length();
        if self.there || l < 1.0 || self.limit < self.left { self.there = true; return None; }
        // не приближается — прыгает, а потом обходит то одной, то другой стороной
        if l < self.stuck.0 - 0.5 { self.stuck = (l, 0.0); } else { self.stuck.1 += dt; }
        let (n, s) = (d / l, self.stuck.1);
        if s > 1.6 { self.stuck = (l, 0.0); self.side = -self.side; }
        Some((if s > 0.7 { (n * 0.4 + Vec2::new(n.y, -n.x) * self.side).normalize() } else { n }, s > 0.12))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum At { Hands(f32), Air(f32, Toss), Octo, Safe(f32) }
/// Бросок: откуда, насколько выше прямой, сколько секунд, сколько оборотов
#[derive(Clone, Copy, PartialEq, Debug)]
struct Toss { from: Vec3, up: f32, sec: f32, turns: f32 }
#[derive(Clone)]
struct Pack { hash: String, at: At }

/// Письмо от другой сессии: прилетает конвертом, Клод разворачивает и читает
#[derive(Clone)]
pub struct Mail { t: f32, sec: f32, from: Vec3, word: &'static str }
const POST: f32 = 0.8;
impl Toss {
    /// Дуга выше всех деталей по пути, чем дальше — тем круче
    fn new(w: &World, from: Vec3, to: Vec3) -> Toss {
        let d = (to - from).with_y(0.0).length();
        let up = (2..24).map(|i| { let k = i as f32 / 25.0; let p = from.lerp(to, k); (w.height(p.x, p.z) + 3.0 - p.y) / (4.0 * k * (1.0 - k)) }).fold((d * 0.3).max(6.0), f32::max);
        Toss { from, up, sec: 0.55 + up.sqrt() * 0.12 + d / 60.0, turns: (d / 25.0).round().max(1.0) }
    }
}
/// Пачка кода: семь листов с цветными строками под красной резинкой; `t` — листы ещё слетаются
fn sheets(o: &mut Mesh, m: Mat4, t: f32) {
    const INK: [u32; 6] = [0xd97757, 0x5b8def, 0x3fa46a, 0xa55ec9, 0xd4a72c, 0x8a90b0];
    let (w, d, h) = (3.6, 2.6, 0.17);
    let mut cube = |m: Mat4, p: Vec3, s: Vec3, c, glow| o.cube(m * Mat4::from_translation(p) * Mat4::from_scale(s), hex(c), [0.0, 0.8, glow, 0.0]);
    for i in 0..7 {
        let k = (t - i as f32 * 0.09) / 0.36; if k <= 0.0 { continue; }
        let (far, side) = ((1.0 - k.min(1.0)).powi(3), if i % 2 == 0 { -1.0 } else { 1.0 });
        let x = m * Mat4::from_translation(Vec3::new(((i * 37) % 5) as f32 * 0.05 - 0.1 + side * (7.0 + ((i * 3) % 4) as f32) * far, (i as f32 + 0.5) * h + (6.0 + (i % 3) as f32 * 2.0) * far, 0.0))
            * Mat4::from_rotation_y(((i * 5) % 3) as f32 * 0.05 - 0.05 + side * 2.5 * far) * Mat4::from_rotation_z(side * 0.8 * far);
        cube(x, Vec3::ZERO, Vec3::new(w, h - 0.02, d), 0xf4f1e8, 0.06);
        for r in 0..6 {
            let ind = [0.0, 0.3, 0.6, 0.6, 0.3, 0.0][(r + i) % 6]; let len = (0.5 + ((r * 7 + i * 3) % 5) as f32 * 0.45f32).min(w - 0.5 - ind);
            for (s, on) in [(1.0, i == 6 || far > 0.0), (-1.0, i == 0)] { if on { cube(x, Vec3::new(-w / 2.0 + 0.25 + ind + len / 2.0, h / 2.0 * s, -d / 2.0 + 0.35 + r as f32 * 0.38), Vec3::new(len, 0.05, 0.19), INK[(r + i * 2) % 6], 0.2); } }
        }
    }
    if t > PACKED - 0.25 { let k = pop((t - PACKED + 0.25) / 0.25); cube(m, Vec3::Y * 3.5 * h, Vec3::new(0.4, (7.0 * h + 0.1) * k, (d + 0.12) * k), 0xd94f3d, 0.1); }
}
impl Mail { pub fn open(&self) -> bool { self.t > POST && self.t < POST + self.sec } }

/// Что летает между героями
#[derive(Clone, Default)]
pub struct Props { packs: Vec<Pack>, last: String, pub mail: Option<Mail>,
    /// идея Мозга в пути, какой была прошлая и как давно; прожектор на деталь; чем он занят без дела
    pub gift: Option<Gift>, pub way: Option<Way>, pub since: f32, pub beam: Option<Beam>, /** чем Клод ответил на идею */ pub reply: Option<(Reply, f32)>, pub replies: u32, /** Клод телепортируется */ pub jump: Option<Jump>, pub idle: Option<Idle>, pub rest: f32 }
/// Клод собрал листы в пачку, затянул резинкой и замахнулся
const PACKED: f32 = 1.2;
const THROW: f32 = 1.55;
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
        let pick = |c: &mut Cast, tool: Tool| -> Option<(Vec3, Vec3)> {
            // осциллографу интереснее микрофон, кварц, катушка
            let live: Vec<&String> = w.parts.keys().filter(|n| tool != Tool::Scope || Sig::lively(n)).collect();
            let all: Vec<&String> = if live.is_empty() { w.parts.keys().collect() } else { live };
            for n in 0..12 {
                let p = match &named { Some(p) if n == 0 => p.clone(), _ => {
                    let k = (c.rand() * all.len() as f32) as usize; all.get(k)?.to_string() } };
                if n > 0 && p == c.props.last { continue; }
                if let Some(s) = w.beside(&p, me, crate::models::REACH) { c.props.last = p; return Some(s); }
            }
            None
        };
        let work = |c: &mut Cast, s: Option<(Vec3, Vec3)>, tool, sec| { c.all[0].order = s.map(|s| Order::new(s, tool, sec)); c.maybe_jump(); };
        // следующее событие — дочитанное письмо складывает
        if let Some(m) = &mut self.props.mail { m.t = m.t.max(POST + m.sec); }
        match e.kind {
            Kind::Request => {
                // получил идею — часто сразу бежит её делать
                let then = if named.is_some() || self.rand() < 0.5 { let t = self.any_tool(); pick(self, t.0).map(|s| (s, t.0, t.1)) } else { None };
                let mark = if e.asked { answer(&e.text) } else { None };
                self.gift(w, lang, e.asked, mark, then);
            }
            Kind::Problem => { self.all[0].say(say("ОЙ!", "OOPS!"), true); let t = if self.rand() < 0.35 { (Tool::Scope, 2.4) } else { (Tool::Meter, 1.4) }; let s = pick(self, t.0); work(self, s, Some(t.0), t.1); }
            Kind::Edit => { let t = if self.rand() < 0.5 { (Tool::Solder, 1.0) } else { self.any_tool() }; let s = pick(self, t.0); work(self, s, Some(t.0), t.1); }
            Kind::Route => { let s = pick(self, Tool::Weld); work(self, s, Some(Tool::Weld), 1.8); }
            Kind::Export => { let s = pick(self, Tool::Grind); work(self, s, Some(Tool::Grind), 1.2); }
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
                self.all[0].order = None;
                self.stash();                                     // прошлую пачку так и не запушили — сначала её в сейф
                self.props.packs.push(Pack { hash: e.hash.chars().take(7).collect(), at: At::Hands(0.0) });
            }
            Kind::Push => self.stash(),
        }
    }
    /// Чем поработать и сколько секунд: паяльник и мультиметр чаще, сварка, болгарка и отбойный молоток реже
    fn any_tool(&mut self) -> (Tool, f32) {
        match self.rand() { r if r < 0.28 => (Tool::Solder, 1.2), r if r < 0.42 => (Tool::Meter, 1.2), r if r < 0.52 => (Tool::Wipe, 2.4), r if r < 0.62 => (Tool::Scope, 2.6), r if r < 0.78 => (Tool::Weld, 2.0), r if r < 0.88 => (Tool::Grind, 1.7), _ => (Tool::Jack, 2.2) }
    }
    fn stash(&mut self) { for p in &mut self.props.packs { if !matches!(p.at, At::Safe(_)) { p.at = At::Safe(0.0); } } }
    /// Новая плата: стоявшие на ней подпрыгивают и приземляются уже на новую
    pub fn moved(&mut self, w: &World) {
        self.settle(w); self.guests.moved();
        self.props.gift = None; self.props.beam = None; self.props.jump = None; self.props.reply = None; self.all[0].hero.fade = 1.0; self.all[0].hero.tall = 1.0;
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
    pub fn busy(&self) -> bool { self.props.gift.is_some() || self.props.jump.is_some() || self.props.reply.is_some() || self.all.iter().any(|a| a.order.is_some() || a.cheer > 0) || self.props.packs.iter().any(|p| p.at != At::Octo) }

    pub fn step_props(&mut self, w: &World, dt: f32) {
        self.step_brain(w, dt); self.step_jump(dt);
        if let Some(m) = &mut self.props.mail {
            let was = m.t; m.t += dt;
            let end = POST + m.sec; let word = m.word;
            if was < end && m.t >= end { self.all[0].say(word, true); }
            if m.t > end + 0.35 { self.props.mail = None; }
        }
        let (from, to) = (self.hold(0), self.hold(1));
        let mut kick = [0.0; 2];
        for p in &mut self.props.packs {
            p.at = match p.at {
                At::Hands(t) if t + dt > THROW => { kick[0] = 5.0; At::Air(0.0, Toss::new(w, from, to)) }
                At::Hands(t) => At::Hands(t + dt),
                At::Air(t, f) if t + dt > f.sec => { kick[1] = -8.0; At::Octo }
                At::Air(t, f) => At::Air(t + dt, f),
                At::Safe(t) => At::Safe(t + dt),
                At::Octo => At::Octo,
            };
        }
        for i in 0..2 { if kick[i] != 0.0 { self.all[i].hero.kick(kick[i]); } }
        self.props.packs.retain(|p| !matches!(p.at, At::Safe(t) if t > SAFE));
    }
    fn hands(&self) -> Vec3 { let h = &self.all[0].hero; h.pos + Vec3::Y * (9.5 + h.lift()) }
    /// Пачка над головой: у Клода на поднятых руках, у осьминожка на макушке
    fn hold(&self, i: usize) -> Vec3 { let h = &self.all[i].hero; h.pos + Vec3::Y * (if i == 0 { 7.0 } else { 9.2 } + h.lift()) }
    /// Бросок: оба повернулись друг к другу, один замахивается, другой ждёт
    pub fn toss(&self, i: usize) -> Mime {
        let mut m = Mime::default();
        for p in &self.props.packs {
            match (i, p.at) {
                (0, At::Hands(t)) => m = Mime { raise: 1.0, gaze: Some(Vec2::new(0.0, if t < PACKED { 0.9 } else { 0.4 })), face: Some(self.all[1].hero.pos), crouch: t > PACKED + 0.08, ..m },
                (0, At::Air(t, _)) => m = Mime { raise: (t < 0.2) as i32 as f32, gaze: Some(Vec2::new(0.0, 0.7)), face: Some(self.all[1].hero.pos), ..m },
                (1, At::Air(..)) | (1, At::Hands(_)) => m = Mime { gaze: Some(Vec2::new(0.0, 0.7)), face: Some(self.all[0].hero.pos), hold: true, ..m },
                _ => {}
            }
        }
        m
    }
    /// Перед осьминожком, чуть сбоку: `far` — на сколько впереди
    fn octo(&self, far: f32) -> (Vec3, f32) { let h = &self.all[1].hero; (h.pos + Vec3::new(h.face.sin(), 0.0, h.face.cos()) * far + Vec3::Y * 3.0, h.face) }

    pub fn draw_props(&self, o: &mut Mesh, cam: Vec3) {
        if let Some(m) = &self.props.mail { self.letter(o, m); }
        let mut safe = false;
        for p in &self.props.packs {
            // место и поворот пачки, размер; t — сколько её уже собирают
            let (at, turn, size, made) = match p.at {
                At::Hands(t) => (self.hold(0), Mat4::from_rotation_y(self.all[0].hero.face), 1.0, t),
                At::Air(t, f) => {
                    let (k, to) = (t / f.sec, self.hold(1)); let d = to - f.from;
                    // крутится вокруг оси поперёк полёта, как мяч
                    (f.from.lerp(to, k) + Vec3::Y * 4.0 * f.up * k * (1.0 - k), Mat4::from_rotation_y(d.x.atan2(d.z)) * Mat4::from_rotation_x(-k * f.turns * std::f32::consts::TAU), 1.0, 9.0)
                }
                At::Octo => (self.hold(1), Mat4::from_rotation_y(self.all[1].hero.face), 1.0, 9.0),
                At::Safe(t) => {
                    let (a, (b, y)) = (self.hold(1), self.octo(8.5));
                    if !safe { self.safe(o, b, y, t); safe = true; }
                    let k = ease((t - 0.4) / 0.6);
                    (a.lerp(b, k) + Vec3::Y * 5.0 * k * (1.0 - k), Mat4::from_rotation_y(y) * Mat4::from_rotation_x(k * std::f32::consts::TAU), 1.0 - k * 0.3, 9.0)
                }
            };
            if matches!(p.at, At::Safe(t) if t > SAFE - 0.35) { continue; }
            sheets(o, Mat4::from_translation(at) * turn * Mat4::from_scale(Vec3::splat(1.35 * size)), made);
            if made < PACKED - 0.2 { continue; }
            if matches!(p.at, At::Safe(t) if t > 0.9) { continue; }
            let up = at + Vec3::Y * 2.8 * size; let far = (up.distance(cam) / 45.0).clamp(1.0, 4.5);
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
        while c.busy() && t < 10.0 { c.step(&w, Intent::default(), 1.0 / 120.0); worked |= c.work.is_some_and(|k| matches!(k.tool, Tool::Meter | Tool::Scope) && k.at.distance(Vec3::new(k.at.x, k.at.y, 12.0)) < 8.0); t += 1.0 / 120.0; }
        assert!(worked && !c.busy() && c.all[0].hero.pos.distance(to) < 2.5, "{t} {} {to}", c.all[0].hero.pos);
    }
    #[test]
    fn commit_goes_to_octo_and_push_to_the_safe() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        let ev = sample(&Opts::default(), Lang::Ru).events;
        c.play(&w, &ev[3], Lang::Ru); run(&mut c, &w, 5.0);
        assert!(c.props.packs.len() == 1 && c.props.packs[0].at == At::Octo && c.props.packs[0].hash == "abc1234");
        assert!(c.all[1].hero.pos.distance(c.all[0].hero.pos) > 20.0, "кинул издалека");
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
        c.invite(1);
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
