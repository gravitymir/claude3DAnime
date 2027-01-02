//! Мозг: как он передаёт Клоду идею (радуга, змейка звёздочек, большая звезда, НЛО, высадка на плату) и чем занят в кресле без дела.
use crate::{act::{ease, Order}, cast::{facing, Cast, Seat}, fx::halo, models::{hex, runs, Tool}, story::Lang, text, world::{Mesh, Vertex, World}};
use glam::{Mat3, Mat4, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way { Rainbow, Stars, Star, Ufo, Visit }

/// Что Клоду делать, когда идея дошла: место, деталь, инструмент, сколько секунд
pub type Then = Option<((Vec3, Vec3), Tool, f32)>;

#[derive(Clone)]
pub struct Gift { pub way: Way, t: f32, wait: f32, word: &'static str, mark: Option<bool>, then: Then, sent: bool, hit: bool, count: usize, trail: f32, ride: Option<Ride>, dist: f32 }
/// НЛО везёт Клода: откуда, куда, на какой высоте, сколько секунд в пути
#[derive(Clone, Copy)]
struct Ride { from: Vec3, to: Vec3, top: f32, sec: f32, face: f32 }

/// Прожектор из глаз на деталь
#[derive(Clone)]
pub struct Beam { pub to: Vec3, pub k: f32, pub left: f32 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Leisure { Sip, Eat, Nap, Gaze }
#[derive(Clone)]
pub struct Idle { pub what: Leisure, t: f32, n: usize }

/// Как герою себя вести, пока он занят в сценке
#[derive(Clone, Copy, Default)]
pub struct Mime { pub raise: f32, pub gaze: Option<Vec2>, pub doze: bool, pub face: Option<Vec3>, pub hold: bool, pub crouch: bool, pub wave: bool, pub wide: bool }

/// Ответ Клода на идею: закатил глаза, помахал рукой, кивнул, вытаращил глаза от удивления
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reply { Roll, Wave, Nod, Wow }
const REPLY: f32 = 1.3;

const RAINBOW: [u32; 6] = [0xff4d4d, 0xff9f1c, 0xffe14d, 0x4fdc6a, 0x4fa8ff, 0xa66bff];
const STARS: [u32; 4] = [0xffe14d, 0xfff4c2, 0xffb3ec, 0x9fe0ff];
const N: usize = 16;
const LIT: [f32; 4] = [0.0, 0.8, 0.75, 0.0];
const MATTE: [f32; 4] = [0.0, 0.7, 0.12, 0.0];
const LIFT: f32 = 1.75;          // НЛО: с этой секунды Клод в луче
const UP: f32 = 0.75;

/// Выскакивает с перелётом
pub fn pop(k: f32) -> f32 { let k = k.clamp(0.0, 1.0) - 1.0; 1.0 + 2.7 * k * k * k + 1.7 * k * k }
fn bx(o: &mut Mesh, m: Mat4, p: [f32; 3], d: [f32; 3], c: u32, k: [f32; 4]) { o.cube(m * Mat4::from_translation(p.into()) * Mat4::from_scale(d.into()), hex(c), k); }
/// Брусок от точки до точки
fn stick(o: &mut Mesh, a: Vec3, b: Vec3, w: f32, c: u32, k: [f32; 4]) {
    let z = (b - a).normalize_or(Vec3::Z); let x = Vec3::Y.cross(z).normalize_or(Vec3::X);
    o.cube(Mat4::from_translation((a + b) * 0.5) * Mat4::from_mat3(Mat3::from_cols(x, z.cross(x), z)) * Mat4::from_scale(Vec3::new(w, w, a.distance(b) + 0.05)), hex(c), k);
}
/// Конус света: ярче у `a`, к `b` тает
fn cone(o: &mut Mesh, (a, ra): (Vec3, f32), (b, rb): (Vec3, f32), c: Vec3) {
    let z = (b - a).normalize_or(Vec3::Y); let x = z.any_orthonormal_vector(); let y = z.cross(x);
    let i = o.v.len() as u32; const S: u32 = 24;
    for s in 0..=S {
        let (q, p) = (s as f32 / S as f32 * TAU).sin_cos(); let r = x * p + y * q;
        for (at, u) in [(a + r * ra, 0.2), (b + r * rb, 0.72)] { o.v.push(Vertex { pos: at.into(), nrm: r.into(), uv: [u, 0.0], col: [c.x, c.y, c.z, 1.0], mat: [0.0; 4] }); }
    }
    for s in 0..S { let k = i + s * 2; o.i.extend([k, k + 1, k + 3, k, k + 3, k + 2]); }
}
/// Кольцо из кубиков, лежащее на плате
fn ring(o: &mut Mesh, p: Vec3, r: f32, c: u32) {
    for i in 0..24 { let a = i as f32 / 24.0 * TAU; bx(o, Mat4::from_translation(p) * Mat4::from_rotation_y(a), [0.0, 0.0, r], [r * 0.2, 0.1, 0.22], c, LIT); }
}
/// Плоская звёздочка из кубиков: центр, четыре длинных луча и четыре коротких
pub fn star(o: &mut Mesh, m: Mat4, s: f32, c: u32) {
    bx(o, m, [0.0; 3], [s * 0.5, s * 0.5, s * 0.3], c, LIT);
    for i in 0..4 {
        let a = i as f32 * FRAC_PI_2;
        bx(o, m * Mat4::from_rotation_z(a), [0.0, s * 0.45, 0.0], [s * 0.28, s * 0.55, s * 0.22], c, LIT);
        bx(o, m * Mat4::from_rotation_z(a + PI / 4.0), [0.0, s * 0.36, 0.0], [s * 0.16, s * 0.3, s * 0.14], c, LIT);
    }
}
fn arc(a: Vec3, b: Vec3, k: f32, up: f32) -> Vec3 { a.lerp(b, k) + Vec3::Y * 4.0 * k * (1.0 - k) * a.distance(b) * up }

/// Ответ человека на вопрос: «да», «нет» или что-то подробнее
pub fn answer(text: &str) -> Option<bool> {
    let t = text.trim().to_lowercase();
    let on = |l: &[&str]| l.iter().any(|w| t.strip_prefix(w).is_some_and(|r| !r.starts_with(char::is_alphabetic)));
    if on(&["нет", "не надо", "не нужно", "стоп", "подожди", "no", "stop", "wait"]) { Some(false) }
    else if on(&["да", "давай", "делай", "ок", "хорошо", "запусти", "чини", "yes", "ok", "go"]) { Some(true) } else { None }
}

impl Gift {
    /// Когда идея вылетает и сколько летит
    fn launch(&self) -> f32 { match self.way { Way::Visit => 1.8, _ => 0.95 } }
    fn flight(&self) -> f32 { match self.way { Way::Stars => 0.9 + self.dist / 40.0, Way::Star => 0.6 + self.dist / 50.0, _ => 0.45 + self.dist / 45.0 } }
    fn lands(&self) -> Option<f32> { self.ride.map(|r| LIFT + UP + r.sec + 0.7) }
    fn end(&self) -> f32 { match self.way { Way::Ufo => self.lands().unwrap_or(0.0) + 1.3, Way::Stars => self.launch() + self.flight() + N as f32 * 0.07, _ => self.launch() + self.flight() + 0.1 } }
    /// Где Клод в луче НЛО
    /// Куда везёт тарелка
    pub fn goal(&self) -> Option<Vec3> { self.ride.map(|r| r.to) }
    fn carried(&self) -> Option<(Vec3, f32)> {
        let (r, l) = (self.ride?, self.lands()?);
        if self.t < LIFT || self.t >= l { return None; }
        let (up, go, down) = (ease((self.t - LIFT) / UP), ease((self.t - LIFT - UP) / r.sec), ease((self.t - l + 0.7) / 0.7));
        let p = r.from.lerp(r.to, go);
        let y = r.from.y + (r.top - r.from.y) * up + (r.to.y - r.top) * down;
        Some((p.with_y(y + (self.t * 5.0).sin() * 0.25), r.face + up * TAU + go * 2.0))
    }
}

impl Cast {
    /// Мозг передаёт идею; `mark` — ответ на вопрос Клода, `asked` — был ли вопрос
    pub fn gift(&mut self, w: &World, lang: Lang, asked: bool, mark: Option<bool>, then: Then) {
        self.invite(2);
        let me = &self.all[0]; let (from, ready) = (me.hero.pos, me.hero.grounded() && me.leap.is_none() && me.hero.lift() < 0.1);
        let mut ways = vec![(Way::Rainbow, 3.0), (Way::Stars, 3.0), (Way::Star, 2.0)];
        if ready && then.is_some_and(|t| t.0.0.distance(from) > 14.0) { ways.push((Way::Ufo, 1.6)); }
        for x in &mut ways { if Some(x.0) == self.props.way { x.1 *= 0.3; } }                 // подряд одно и то же — реже
        let (r, k) = (self.rand(), self.rand());
        let mut x = k * ways.iter().map(|w| w.1).sum::<f32>();
        let mut way = ways.iter().find(|w| { x -= w.1; x < 0.0 }).map_or(Way::Rainbow, |w| w.0);
        if self.all[2].seat == Seat::Riding && (asked || r < 0.15) { way = Way::Visit; }
        self.start(w, way, lang, mark, then);
    }
    pub(crate) fn start(&mut self, w: &World, way: Way, lang: Lang, mark: Option<bool>, then: Then) {
        self.finish();                                                                       // прошлая идея ещё в пути — считаем, что дошла
        let words = match (lang, mark) {
            (Lang::Ru, Some(true)) => ["ДА!", "ДЕЛАЙ!", "ДАВАЙ!"], (Lang::Ru, Some(false)) => ["НЕТ!", "СТОП!", "НЕ НАДО!"], (Lang::Ru, None) => ["ИДЕЯ!", "ЛОВИ!", "ЕСТЬ МЫСЛЬ!"],
            (Lang::En, Some(true)) => ["YES!", "DO IT!", "GO!"], (Lang::En, Some(false)) => ["NO!", "STOP!", "NOPE!"], (Lang::En, None) => ["IDEA!", "CATCH!", "GOT ONE!"],
        };
        let word = words[(self.rand() * 3.0) as usize % 3];
        let ride = (way == Way::Ufo).then(|| then.map(|((to, _), ..)| {
            let from = self.all[0].hero.pos; let d = from.distance(to);
            let top = (0..=20).map(|i| { let p = from.lerp(to, i as f32 / 20.0); w.floor(p.x, p.z, 4.0, f32::MAX) }).fold(from.y + 3.5, f32::max) + 3.5;
            Ride { from, to, top, sec: 0.5 + d / 32.0, face: self.all[0].hero.face }
        })).flatten();
        self.props.idle = None; self.props.beam = None; self.props.way = Some(way); self.props.since = 0.0;
        self.all[0].order = None;
        self.props.gift = Some(Gift { way: if way == Way::Ufo && ride.is_none() { Way::Rainbow } else { way }, t: 0.0, wait: 0.0, word, mark, then, sent: false, hit: false, count: 0, trail: 0.0, ride, dist: 0.0 });
    }
    /// Идея дошла: Клод бежит работать, Мозг подсвечивает ему деталь
    fn deliver(&mut self) {
        let Some(g) = &mut self.props.gift else { return };
        if std::mem::replace(&mut g.sent, true) { return; }
        let (then, ufo) = (g.then.take(), g.way == Way::Ufo);
        if !ufo { self.reply(then.is_some()); }
        match then {
            Some((s, tool, sec)) => { self.props.beam = Some(Beam { to: s.1, k: 0.0, left: 9.0 }); self.all[0].order = Some(Order::new(s, Some(tool), sec)); self.maybe_jump(); }
            None => {}
        }
    }
    /// Прыгает от радости редко, раз из двадцати; обычно отвечает по кругу: глаза, рука, кивок. Занят или спешит работать — может и не отвечать.
    fn reply(&mut self, busy: bool) {
        let (r, n) = (self.rand(), self.rand()); let ru = self.guests.lang == Lang::Ru;
        if r < 0.05 { if !busy { self.all[0].cheer = 1; } return; }
        if r < if busy { 0.55 } else { 0.25 } { return; }
        self.props.replies += 1;
        let (what, words) = match self.props.replies % 4 {
            0 => (Reply::Roll, if ru { ["НУ ДА…", "УГУ…"] } else { ["YEAH, YEAH…", "SURE…"] }),
            1 => (Reply::Wave, if ru { ["ОКЕЙ!", "ЛАДНО!"] } else { ["OKAY!", "ON IT!"] }),
            2 => (Reply::Wow, if ru { ["О!", "ОГО!"] } else { ["OH!", "WOW!"] }),
            _ => (Reply::Nod, if ru { ["ПОНЯЛ!", "ЯСНО!"] } else { ["GOT IT!", "RIGHT!"] }),
        };
        self.props.reply = Some((what, 0.0));
        self.all[0].say(words[(n * 2.0) as usize % 2], true);
    }
    fn finish(&mut self) {
        if self.props.gift.is_none() { return; }
        self.deliver(); self.props.gift = None;
        if self.all[2].seat == Seat::Foot && self.auto { self.all[2].seat = Seat::Calling; }
    }
    pub fn carried(&self) -> Option<(Vec3, f32)> { self.props.jump.as_ref().map(|j| j.place()).or_else(|| self.props.gift.as_ref().and_then(|g| g.carried())) }

    fn mind(&self) -> Vec3 { let h = &self.all[2].hero; h.pos + Vec3::Y * 8.8 }
    fn eyes(&self) -> Vec3 { let h = &self.all[2].hero; h.pos + Vec3::new(h.face.sin(), 0.0, h.face.cos()) * 2.8 + Vec3::Y * 3.8 }
    fn mouth(&self) -> Vec3 { let h = &self.all[0].hero; h.pos + Vec3::Y * 6.2 }

    pub fn mime(&self, i: usize) -> Mime {
        let mut m = self.toss(i);
        let (me, him) = (self.all[0].hero.pos, self.all[2].hero.pos);
        if let Some(g) = self.props.gift.as_ref().filter(|g| !g.sent) {
            let calm = g.way == Way::Visit && g.t == 0.0;
            // пока Мозг только подлетает, Клод не отворачивается от зрителя
            if i == 0 && !calm { m.face = Some(him); m.gaze = Some(Vec2::new(0.0, 0.8)); if g.way == Way::Ufo && g.t < 1.2 { m.face = None; } }
            if i == 2 && !calm { m = Mime { raise: (g.t < g.launch() + 0.3) as i32 as f32, gaze: Some(Vec2::new(0.0, if g.way == Way::Ufo && g.t < 1.3 { 1.0 } else { -0.4 })), face: Some(me), hold: true, ..m }; }
        } else if let (2, Some(b)) = (i, &self.props.beam) { m = Mime { gaze: Some(Vec2::new(0.0, -0.9)), face: Some(b.to), hold: true, ..m }; }
        if let (0, Some((what, t))) = (i, self.props.reply) {
            // лицом к зрителю, чтобы было видно глаза
            m.face = Some(me - Vec3::new(self.guests.yaw.sin(), 0.0, self.guests.yaw.cos()) * 10.0);
            let a = t / REPLY * TAU;
            m.gaze = Some(match what { Reply::Roll => Vec2::new(-(a * 1.2).cos() * 1.1, (a * 0.6).sin() * 1.5), Reply::Wave => Vec2::new(0.0, 0.3), Reply::Nod => Vec2::new(0.0, (a * 3.0).sin() * 1.0), Reply::Wow => Vec2::new(0.0, 0.2) });
            m.wide = what == Reply::Wow && t < REPLY - 0.3; if m.wide { m.raise = 0.25; }
            m.wave = what == Reply::Wave; m.crouch = what == Reply::Nod && (a * 3.0).sin() < -0.2;
        }
        if let (2, Some(d)) = (i, &self.props.idle) {
            m.hold = matches!(d.what, Leisure::Nap | Leisure::Eat);
            m.doze = match d.what { Leisure::Nap => d.t > 0.8, Leisure::Sip => (1.3..2.4).contains(&(d.t % 2.6)) && d.t < 8.0, _ => false };
            if d.what != Leisure::Gaze { m.gaze = Some(Vec2::new(-0.3, -0.2)); }
        }
        m
    }

    pub fn step_brain(&mut self, w: &World, dt: f32) {
        self.props.since += dt;
        if let Some((_, t)) = &mut self.props.reply { *t += dt; if *t > REPLY { self.props.reply = None; } }
        // прожектор горит, пока Клод работает у детали
        let work = self.all[0].order.is_some();
        if let Some(b) = &mut self.props.beam {
            b.left -= dt; if !work && self.props.idle.is_none() { b.left = b.left.min(0.4); }
            b.k += ((b.left > 0.4) as i32 as f32 - b.k) * (dt * 7.0).min(1.0);
            if b.left < 0.0 { self.props.beam = None; }
        }
        self.leisure(w, dt);
        let (a, b) = (self.mind(), self.mouth());
        let Some(g) = &mut self.props.gift else { return };
        if g.way == Way::Visit && g.t == 0.0 {
            // подлетает и спрыгивает рядом с Клодом
            g.wait += dt;
            let him = &mut self.all[2]; let d = him.hero.pos.distance(b);
            if him.seat == Seat::Riding && (d < 40.0 || g.wait > 1.6 && d < 80.0) {
                let (s, c) = self.guests.yaw.sin_cos();
                let side = Vec3::new(-c, 0.0, s) * 11.0 + Vec3::new(s, 0.0, c) * 2.0;
                let me = self.all[0].hero.pos;
                let to = [1.0, -1.0].iter().filter_map(|k| w.open(me + side * *k, -Vec3::new(s, 0.0, c))).find(|p| (7.5..26.0).contains(&p.distance(me)));
                match to { Some(to) => { let him = &mut self.all[2]; him.seat = Seat::Foot; him.idle = 0.0; him.leap = Some((0.0, him.hero.pos, to)); }, None => g.way = Way::Rainbow }
            } else if him.seat == Seat::Foot && him.leap.is_none() { him.idle = 0.0; g.t += dt; him.say(g.word, true); }
            else if g.wait > 3.5 && him.seat == Seat::Riding { g.way = Way::Rainbow; }
            return;
        }
        let was = g.t; g.t += dt;
        let (t, go) = (g.t, g.launch());
        if t < go + 0.1 || g.dist == 0.0 { g.dist = a.distance(b); }
        if g.way == Way::Visit { self.all[2].idle = 0.0; }
        else if was < go.min(0.9) && t >= go.min(0.9) { self.all[2].say(g.word, true); }
        if was < go && t >= go { self.all[2].hero.kick(5.0); }
        let k = (t - go) / g.flight();
        match g.way {
            Way::Rainbow | Way::Visit => if k >= 0.72 && !g.hit {
                g.hit = true; self.all[0].hero.kick(-6.0);
                for c in RAINBOW { self.fx.puff(b, 3, 5.0, c); }
            },
            Way::Stars => {
                let n = (((t - go - g.flight()) / 0.07).max(0.0) as usize).min(N);
                while g.count < n { self.fx.puff(b, 2, 4.0, STARS[g.count % 4]); self.all[0].hero.kick(-1.2); g.count += 1; }
            }
            Way::Star => {
                if (0.0..1.0).contains(&k) { g.trail += dt; if g.trail > 0.04 { g.trail = 0.0; let p = arc(a + Vec3::Y * 3.0, b, k * k, 0.18); self.fx.puff(p, 1, 2.0, 0xffd84a); } }
                if k >= 1.0 && !g.hit { g.hit = true; self.all[0].hero.kick(-9.0); self.fx.puff(b, 14, 12.0, 0xffd84a); self.fx.puff(b, 8, 8.0, 0xffffff); }
            }
            Way::Ufo => if let Some(l) = g.lands() { if t >= l && !g.hit {
                g.hit = true; let to = g.ride.unwrap().to;
                self.all[0].hero.land(); self.fx.puff(to + Vec3::Y * 0.5, 12, 9.0, 0x9dffb0); self.deliver();
            } }
        }
        if self.props.gift.as_ref().is_some_and(|g| g.t >= g.end()) { self.finish(); }
    }

    /// Без дела в кресле: коктейль, еда, сон под пледом или разглядывание деталей
    fn leisure(&mut self, w: &World, dt: f32) {
        let free = self.auto && self.props.gift.is_none() && self.all[2].seat == Seat::Riding && !self.all[2].hero.scared && !self.all[2].hero.squint;
        let lips = self.eyes() - Vec3::Y * 1.6;
        if let Some(d) = &mut self.props.idle {
            let was = d.t; d.t += dt;
            let sec = match d.what { Leisure::Sip => 9.0, Leisure::Eat => 5.6, Leisure::Nap => 16.0, Leisure::Gaze => 3.0 };
            if d.what == Leisure::Eat { let at = |t: f32| ((t - 0.75) / 1.2).floor(); if at(was) != at(d.t) && d.t < 5.0 { self.all[2].hero.kick(4.0); self.fx.puff(lips, 3, 3.0, 0xf0c070); } }
            if d.t > sec || !free { self.props.idle = None; self.props.rest = 5.0; }
            return;
        }
        self.props.rest -= dt;
        if !free || self.props.beam.is_some() || self.props.rest > 0.0 { return; }
        let (r, n) = (self.rand(), (self.rand() * 60.0) as usize);
        self.props.rest = 2.0;
        if r > 0.5 { return; }
        let what = if self.props.since > 30.0 && r < 0.12 { Leisure::Nap } else if r < 0.26 { Leisure::Sip } else if r < 0.38 { Leisure::Eat } else { Leisure::Gaze };
        if what == Leisure::Gaze {
            let me = self.all[2].hero.pos;
            let Some(to) = w.parts.values().map(|(a, b)| ((*a + *b) * 0.5).with_y(b.y)).filter(|p| p.y > 0.0 && p.distance(me) < 60.0).nth(n) else { return };
            self.props.beam = Some(Beam { to, k: 0.0, left: 3.2 });
        }
        self.props.idle = Some(Idle { what, t: 0.0, n });
    }

    pub fn draw_brain(&self, o: &mut Mesh, glow: &mut Mesh, cam: Vec3, hide: Option<usize>) {
        if let Some(b) = self.props.beam.as_ref().filter(|b| b.k > 0.02) {
            let c = Vec3::new(1.0, 0.62, 0.85) * 0.16 * b.k;
            if hide != Some(2) { cone(glow, (self.eyes(), 0.4), (b.to, 3.0), c); }
            ring(o, b.to + Vec3::Y * 0.12, 3.0 * b.k, 0xff9fc4);
        }
        if let Some(d) = self.props.idle.as_ref().filter(|_| hide != Some(2)) { self.draw_idle(o, d, cam); }
        let Some(g) = &self.props.gift else { return };
        let (a, b, t, go) = (self.mind(), self.mouth(), g.t, g.launch());
        let near = |p: Vec3| (p.distance(cam) / 50.0).clamp(0.3, 3.0);
        // над головой — лампочка, а в ответ на вопрос — галочка или крест
        let show = match g.way { Way::Visit => (0.55, go), Way::Rainbow | Way::Stars => (0.0, 0.85), _ => (9.0, 9.0) };
        if t > show.0 && t < show.1 + 0.2 {
            let (k, s) = (pop((t - show.0) / 0.3) * ease((show.1 + 0.2 - t) / 0.2), near(a));
            let p = a + Vec3::Y * if g.way == Way::Visit { 4.6 * 1.3 * near(a) + 0.5 } else { 0.4 };
            let m = facing(p, cam) * Mat4::from_scale(Vec3::splat((k * s).max(0.01)));
            match g.mark { Some(yes) => mark(o, m, yes), None => { bulb(o, m, ((t - show.0 - 0.25) / 0.25).clamp(0.0, 1.0)); halo(glow, p + Vec3::Y * 2.8 * s * k, 5.0 * s * k, Vec3::new(0.5, 0.35, 0.08), cam); } }
        }
        let k = (t - go) / g.flight();
        match g.way {
            Way::Rainbow | Way::Visit => {
                // отрезанный кусок радуги летит по дуге и целиком влетает в Клода
                let (head, tail) = ((k * 1.4).min(1.0), (k * 1.4 - 0.4).max(0.0));
                if k <= 0.0 || tail >= 1.0 { return; }
                let wide = (a.distance(b) * 0.025).clamp(0.2, 0.55);
                let n = 26;
                for i in 0..n {
                    let (t0, t1) = ((i as f32 / n as f32).max(tail), ((i + 1) as f32 / n as f32).min(head));
                    if t1 <= t0 { continue; }
                    let (p, q) = (arc(a, b, t0, 0.26), arc(a, b, t1, 0.26));
                    let up = (q - p).cross(Vec3::Y).cross(q - p).normalize_or(Vec3::Y);
                    for (j, c) in RAINBOW.into_iter().enumerate() { let d = up * (2.5 - j as f32) * wide; stick(o, p + d, q + d, wide, c, LIT); }
                }
            }
            Way::Stars => {
                let side = (b - a).cross(Vec3::Y).normalize_or(Vec3::X);
                for i in 0..N {
                    let k = (t - go - i as f32 * 0.07) / g.flight();
                    if !(0.0..1.0).contains(&k) { continue; }
                    let (wave, fade) = (k * PI * 4.0 - i as f32 * 0.5, (k * PI).sin());
                    let p = arc(a, b, k, 0.22) + side * wave.sin() * 2.4 * fade + Vec3::Y * wave.cos() * 0.9 * fade;
                    let s = (k * 8.0).min((1.0 - k) * 6.0 + 0.3).min(1.0) * near(p);
                    star(o, facing(p, cam) * Mat4::from_rotation_z(k * 8.0 + i as f32), (1.9 - 0.6 * i as f32 / N as f32) * s, STARS[i % 4]);
                    halo(glow, p, 1.5 * s, Vec3::from(hex(STARS[i % 4])) * 0.16, cam);
                }
            }
            Way::Star => if k < 1.0 {
                let p = arc(a + Vec3::Y * 3.0, b, k.max(0.0).powi(2), 0.18);
                let s = pop(t / 0.6) * near(p) * (1.0 + 0.15 * ((t - 0.6).clamp(0.0, 0.35) / 0.35 * PI * 3.0).sin());
                star(o, facing(p, cam) * Mat4::from_rotation_z(t * if k > 0.0 { 9.0 } else { 2.0 }), 4.6 * s, 0xffd84a);
                halo(glow, p, 6.0 * s, Vec3::new(0.7, 0.45, 0.1), cam);
            },
            Way::Ufo => {
                let (Some(r), Some(l)) = (g.ride, g.lands()) else { return };
                let green = Vec3::from(hex(0x9dffb0));
                let up = ease(t / 0.45) * ease((1.9 - t) / 0.4);
                if up > 0.01 { cone(glow, (a, 0.6), (a + Vec3::Y * 90.0 * up, 1.6), green * 0.3 * up); }
                let q = r.from.lerp(r.to, ease((t - LIFT - UP) / r.sec));
                let (away, down) = (((t - l - 0.3) / 1.0).max(0.0).powi(2), 1.0 - ease(((t - 0.3) / 1.05).min(1.0)));
                let ship = q.with_y(r.top + 12.0 + 80.0 * down + 70.0 * away + (t * 2.4).sin() * 0.25) + Vec3::X * 25.0 * away;
                saucer(o, ship, t);
                let on = ease((t - 1.35) / 0.35) * ease((l + 0.3 - t) / 0.3);
                if on > 0.01 {
                    let y0 = w_low(r, q); let foot = Vec3::new(q.x, ship.y + (y0 - ship.y) * on, q.z);
                    cone(glow, (ship - Vec3::Y, 3.2), (foot, 5.6), green * 0.13);
                    for i in 0..3 { let f = (t * 0.7 + i as f32 / 3.0).fract(); ring(o, q.with_y(y0 + 0.2 + f * (ship.y - y0) * 0.8 * on), 5.4 - f * 2.0, 0x9dffb0); }
                }
            }
        }
    }

    fn draw_idle(&self, o: &mut Mesh, d: &Idle, cam: Vec3) {
        let h = &self.all[2].hero; let Some(m) = &self.all[2].mount else { return };
        let body = Mat4::from_translation(h.pos + Vec3::Y * 1.1) * Mat4::from_rotation_y(h.face);
        match d.what {
            Leisure::Sip => {
                // огромный коктейль на подлокотнике, полосатая трубочка дугой ко рту
                let (low, mid, top, umb, tip, slice) = [(0xff8c42, 0xff8c42, 0xff6f3c, 0x2ec4b6, 0xff9f1c, 0xfff07a), (0x2f8fff, 0x3fa9ff, 0x6fd0ff, 0xff5fa2, 0xffe066, 0xffd23f), (0xb8f5a0, 0xc8f7b4, 0xe2ffd6, 0x7d5fff, 0xffffff, 0x7ed957)][d.n % 3];
                let s = 3.4 * pop(d.t / 0.45) * ease((9.0 - d.t) / 0.3); if s < 0.02 { return; }
                let g = Mat4::from_translation(m.at(self.t)) * Mat4::from_rotation_y(m.yaw) * Mat4::from_translation(Vec3::new(-8.4, 2.9, 1.2)) * Mat4::from_scale(Vec3::splat(s));
                for (p, z, c) in [([0.0, 0.0, 0.0], [0.9, 0.12, 0.9], 0xcfe8ff), ([0.0, 0.5, 0.0], [0.16, 0.9, 0.16], 0xcfe8ff), ([0.0, 1.05, 0.0], [0.5, 0.25, 0.5], low), ([0.0, 1.3, 0.0], [0.9, 0.3, 0.9], mid),
                    ([0.0, 1.62, 0.0], [1.3, 0.35, 1.3], top), ([0.62, 1.85, 0.0], [0.5, 0.5, 0.12], slice)] { bx(o, g, p, z, c, [0.0, 0.25, 0.12, 0.0]); }
                let u = g * Mat4::from_translation(Vec3::new(-0.35, 1.7, 0.0)) * Mat4::from_rotation_z(0.3);
                for (p, z, c) in [([0.0, 0.55, 0.0], [0.08, 1.1, 0.08], 0xf4f4f4), ([0.0, 1.1, 0.0], [1.1, 0.12, 1.1], umb), ([0.0, 1.2, 0.0], [0.7, 0.12, 0.7], tip)] { bx(o, u * Mat4::from_rotation_y(0.78), p, z, c, MATTE); }
                let (a, b) = (g.transform_point3(Vec3::Y * 1.5), body.transform_point3(Vec3::new(0.6, 1.2, 2.9)));
                let peak = ((a + b) * 0.5).with_y(a.y.max(b.y) + 8.0);
                let at = |k: f32| a * (1.0 - k) * (1.0 - k) + peak * 2.0 * k * (1.0 - k) + b * k * k;
                let (n, shown) = (14, (((d.t - 0.4) / 0.6).min((8.7 - d.t) / 0.4) * 14.0) as i32);
                let juice = ((d.t % 2.6 - 0.8) / 0.8 * 14.0) as i32;
                for i in 0..shown.clamp(0, n) { stick(o, at(i as f32 / n as f32), at((i + 1) as f32 / n as f32), 0.45, if d.t % 2.6 > 0.8 && d.t % 2.6 < 2.3 && i <= juice { mid } else if i % 2 == 0 { 0xff5fa2 } else { 0xffffff }, MATTE); }
            }
            Leisure::Eat => {
                let bite = ((d.t - 0.35) / 1.2).max(0.0); let (n, f) = (bite.floor(), bite.fract());
                if n >= 4.0 { return; }
                // от подлокотника ко рту и обратно
                let k = ease(f / 0.3) * ease((1.0 - f) / 0.3);
                let p = Vec3::new(4.2, 1.9, 3.0).lerp(Vec3::new(0.6, 1.3, 3.6), k);
                let s = 1.7 * pop(d.t / 0.3) * (1.0 - 0.2 * (n + (f > 0.4) as i32 as f32));
                food(o, body * Mat4::from_translation(p) * Mat4::from_scale(Vec3::splat(s.max(0.01))), d.n % 3);
            }
            Leisure::Nap => {
                let k = ease(d.t / 0.6) * ease((16.0 - d.t) / 0.4);
                let c = [0x2f5fd0, 0xc0392b, 0x3a9d4a, 0x7b4fd0][d.n % 4];
                let q = body * Mat4::from_translation(Vec3::Y * -1.5) * Mat4::from_scale(Vec3::new(1.0, k.max(0.01), 1.0));
                bx(o, q, [0.0, 1.4, 3.0], [11.8, 2.8, 0.5], c, MATTE); bx(o, q, [0.0, 2.95, 3.02], [11.9, 0.6, 0.62], 0xf4f4f4, MATTE);
                for x in [-6.1, 6.1] { bx(o, q, [x, 1.4, 0.4], [0.5, 2.8, 5.0], c, MATTE); }
                for i in 0..3 {
                    let f = (d.t * 0.4 + i as f32 / 3.0).fract(); if d.t < 1.5 || d.t > 15.0 { continue; }
                    let p = h.pos + Vec3::new((f * 6.0 + i as f32).sin() * 0.8, 8.0 + f * 6.0, 0.0);
                    text::draw(o, facing(p, cam), "z", 0.34 * ease(f * 4.0) * (1.0 - f * 0.5) * (p.distance(cam) / 45.0).clamp(0.4, 3.0), 0xffffff, 0x2a2340);
                }
            }
            Leisure::Gaze => {}
        }
    }
}
/// Нижний край луча: сначала под Клодом, потом под новым местом
fn w_low(r: Ride, q: Vec3) -> f32 { let k = (q.distance(r.from.with_y(q.y)) / r.from.with_y(0.0).distance(r.to.with_y(0.0)).max(0.1)).min(1.0); r.from.y + (r.to.y - r.from.y) * k }

fn bulb(o: &mut Mesh, m: Mat4, on: f32) {
    runs(&["..###..", ".#####.", "#######", "#######", "#######", ".#####.", "..###.."], |x, y, w| bx(o, m, [(x + w / 2.0) * 0.5, y * 0.5 + 1.35, 0.0], [w * 0.5, 0.5, 2.2], 0xffe27a, [0.0, 0.4, 0.1 + 0.9 * on, 0.0]));
    for (w, h, y) in [(1.5, 0.35, 0.95), (1.3, 0.35, 0.55), (0.8, 0.3, 0.2)] { bx(o, m, [0.0, y, 0.0], [w, h, 1.4], 0x8d94a3, [0.6, 0.4, 0.0, 0.0]); }
    if on > 0.0 { for i in 0..8 { bx(o, m * Mat4::from_translation(Vec3::Y * 2.85) * Mat4::from_rotation_z(i as f32 * TAU / 8.0), [0.0, 3.0, 0.0], [0.3, 0.9 * on, 0.3], 0xffe27a, LIT); } }
}
fn mark(o: &mut Mesh, m: Mat4, yes: bool) {
    let rows: &[&str] = if yes { &[".......#", "......##", "#....##.", "##..##..", ".####...", "..##...."] } else { &["#.....#", "##...##", ".##.##.", "..###..", ".##.##.", "##...##", "#.....#"] };
    runs(rows, |x, y, w| bx(o, m, [(x + w / 2.0) * 0.6, y * 0.6 + 0.4, 0.0], [w * 0.6, 0.6, 0.7], if yes { 0x5bd47a } else { 0xff5a5a }, LIT));
}
/// Летающая тарелка: круги из брусков, купол и бегущие огни
fn saucer(o: &mut Mesh, at: Vec3, t: f32) {
    let m = Mat4::from_translation(at) * Mat4::from_rotation_y(t * 1.6) * Mat4::from_scale(Vec3::splat(1.8));
    let hull = [0.6, 0.35, 0.12, 0.0];
    let disc = |o: &mut Mesh, y: f32, h: f32, r: f32, c: u32, k: [f32; 4]| for i in 0..6 { bx(o, m * Mat4::from_rotation_y(i as f32 * PI / 6.0), [0.0, y, 0.0], [r * 2.0, h - i as f32 * 0.004, r * 0.52], c, k); };
    disc(o, -0.2, 0.35, 2.6, 0x9aa3b8, hull); disc(o, 0.1, 0.35, 3.2, 0x9aa3b8, hull); disc(o, 0.33, 0.18, 3.5, 0x9dffb0, LIT); disc(o, 0.6, 0.4, 2.8, 0x9aa3b8, hull);
    disc(o, 1.0, 0.5, 1.45, 0x9dffb0, [0.0, 0.2, 0.4, 0.0]); disc(o, 1.45, 0.45, 1.05, 0x9dffb0, [0.0, 0.2, 0.4, 0.0]); disc(o, -0.5, 0.3, 1.2, 0xffe066, LIT);
    for i in 0..10 { if ((t * 8.0) as i32 + i) % 3 == 0 { continue; } bx(o, m * Mat4::from_rotation_y(i as f32 * TAU / 10.0), [3.45, 0.33, 0.0], [0.35, 0.35, 0.35], 0xffe066, LIT); }
}
fn food(o: &mut Mesh, m: Mat4, n: usize) {
    let v: &[([f32; 3], [f32; 3], u32)] = match n {
        0 => &[([0.0, 0.0, 0.0], [1.7, 0.4, 1.7], 0xd9954a), ([0.0, 0.28, 0.0], [1.85, 0.16, 1.85], 0x6cc04a), ([0.0, 0.48, 0.0], [1.75, 0.3, 1.75], 0x6b3a22), ([0.0, 0.7, 0.0], [1.85, 0.12, 1.85], 0xffc933), ([0.0, 0.98, 0.0], [1.7, 0.5, 1.7], 0xe0a050), ([0.0, 1.28, 0.0], [1.2, 0.16, 1.2], 0xe0a050)],
        1 => &[([0.0, 0.0, 0.0], [2.0, 0.18, 0.7], 0xe8b25c), ([0.0, 0.0, 0.65], [1.3, 0.18, 0.7], 0xe8b25c), ([0.0, 0.0, 1.25], [0.6, 0.18, 0.6], 0xe8b25c), ([0.0, 0.12, 0.15], [1.7, 0.1, 0.6], 0xffd34d), ([0.0, 0.12, 0.75], [1.0, 0.1, 0.6], 0xffd34d), ([-0.45, 0.2, 0.1], [0.4, 0.1, 0.4], 0xc63a2a), ([0.4, 0.2, 0.25], [0.4, 0.1, 0.4], 0xc63a2a), ([0.0, 0.2, 0.8], [0.4, 0.1, 0.4], 0xc63a2a), ([0.0, 0.1, -0.4], [2.2, 0.36, 0.3], 0xd9954a)],
        _ => &[([0.0, 0.0, 0.0], [1.9, 0.14, 1.9], 0xe8b25c), ([0.05, 0.16, 0.0], [1.85, 0.14, 1.85], 0xf0c070), ([-0.05, 0.32, 0.05], [1.8, 0.14, 1.8], 0xe8b25c), ([0.0, 0.48, 0.0], [1.75, 0.14, 1.75], 0xf0c070), ([0.0, 0.7, 0.0], [0.5, 0.3, 0.5], 0xfff2a0), ([0.5, 0.65, 0.4], [0.25, 0.25, 0.25], 0xc0273d)],
    };
    for (p, d, c) in v { bx(o, m, *p, *d, *c, MATTE); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero::{tests::world, Intent};
    const DT: f32 = 1.0 / 120.0;

    fn spot() -> Then { Some(((Vec3::new(-30.0, 0.0, -30.0), Vec3::new(-30.0, 0.0, -38.0)), Tool::Solder, 0.5)) }
    #[test]
    fn every_way_ends_with_clawd_at_work() {
        for way in [Way::Rainbow, Way::Stars, Way::Star, Way::Ufo, Way::Visit] {
            let w = world(); let mut c = Cast::new(&w); c.auto = true;
            c.start(&w, way, Lang::En, None, spot());
            let (mut high, mut worked, mut t, mut p) = (0.0f32, false, 0.0, Vec3::ZERO);
            while c.busy() && t < 20.0 {
                c.step(&w, Intent::default(), DT); t += DT;
                high = high.max(c.all[0].hero.pos.y); if c.work.is_some_and(|k| k.tool == Tool::Solder) { worked = true; p = c.all[0].hero.pos; }
                let (mut a, mut b) = (Mesh::default(), Mesh::default()); if (t * 120.0) as u32 % 12 == 0 { c.draw_brain(&mut a, &mut b, Vec3::new(0.0, 40.0, -40.0), None); assert!(a.v.iter().chain(&b.v).all(|v| v.pos.iter().all(|x| x.is_finite()))); }
            }
            assert!(worked && t < 12.0 && p.distance(Vec3::new(-30.0, 0.0, -30.0)) < 4.0, "{way:?}: {t} {p}");
            if way == Way::Ufo { assert!(high > 5.0, "{high}"); }
            for _ in 0..600 { c.step(&w, Intent::default(), DT); }
            assert!(c.all[2].seat != Seat::Foot, "{way:?}: Мозг остался на плате");
        }
    }
    #[test]
    fn a_new_board_in_the_middle_of_the_flight() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        c.start(&w, Way::Ufo, Lang::En, None, spot());
        for _ in 0..(2.8 / DT) as u32 { c.step(&w, Intent::default(), DT); }
        assert!(c.all[0].hero.pos.y > 3.0);
        c.moved(&w); for _ in 0..240 { c.step(&w, Intent::default(), DT); }
        assert!(c.props.gift.is_none() && c.all[0].hero.pos.y < 13.0 && c.all[0].hero.grounded());
    }
    #[test]
    fn brain_finds_things_to_do() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true; let mut seen = std::collections::BTreeSet::new();
        for _ in 0..(400.0 / DT) as u32 { c.step(&w, Intent::default(), DT); if let Some(d) = &c.props.idle { seen.insert(format!("{:?}", d.what)); } }
        assert!(["Sip", "Eat", "Nap"].iter().all(|x| seen.contains(*x)), "{seen:?}");
    }
    #[test]
    fn clawd_rarely_jumps_for_an_idea() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true; let (mut jumps, mut seen) = (0, std::collections::BTreeSet::new());
        for _ in 0..1000 { c.props.reply = None; c.all[0].cheer = 0; c.reply(false); jumps += c.all[0].cheer; if let Some((r, _)) = c.props.reply { seen.insert(format!("{r:?}")); } }
        assert!((25..80).contains(&jumps) && seen.len() == 4, "{jumps} {seen:?}");
        // ответил — и всё равно пошёл работать
        c.start(&w, Way::Rainbow, Lang::En, None, spot()); c.finish(); c.props.reply = Some((Reply::Wave, 0.0));
        let (mut waved, mut worked) = (false, false);
        for _ in 0..(9.0 / DT) as u32 { c.step(&w, Intent::default(), DT); waved |= c.all[0].hero.wave; worked |= c.work.is_some(); }
        assert!(waved && worked);
    }
    #[test]
    fn answers() {
        for (t, a) in [("Да, делай", Some(true)), ("давай", Some(true)), ("Нет", Some(false)), ("данные", None), ("no way", Some(false)), ("note", None), ("Ok", Some(true)), ("сделай шире", None)] { assert_eq!(answer(t), a, "{t}"); }
    }
}
