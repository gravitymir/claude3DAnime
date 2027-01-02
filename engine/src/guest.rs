//! Гости: посылка JLC пролетает на облачке с новостями, а буква G и диск GPT приходят проверять плату.
//! От болгарки ревизор закрывается энергощитом, к сварке встаёт спиной. Кто пришёл — у героев никто не спрашивает:
//! гость не герой, им нельзя управлять.
use crate::{act::ease, cast::facing, fx::{halo, Shield, Work}, models::{cloud, hex, Tool}, story::Lang, text, world::{Mesh, Vertex, World}};
use glam::{Mat3, Mat4, Vec3};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who { Jlc, G, Gpt }
impl Who {
    pub fn next(self) -> Who { match self { Who::Jlc => Who::G, Who::G => Who::Gpt, Who::Gpt => Who::Jlc } }
    /// О ком речь в событии ленты
    pub fn named(text: &str) -> Option<Who> {
        let t = text.to_lowercase();
        let mut words = t.split(|c: char| !c.is_alphanumeric());
        words.find_map(|w| if w.starts_with("jlc") || w.starts_with("lcsc") { Some(Who::Jlc) } else if w.starts_with("gpt") || w.starts_with("chatgpt") { Some(Who::Gpt) } else if w.starts_with("gemini") { Some(Who::G) } else { None })
    }
    fn size(self) -> f32 { match self { Who::Jlc => 1.6, Who::G => 2.08, Who::Gpt => 1.3 } }
    /// От середины до верха
    fn top(self) -> f32 { match self { Who::Jlc => 8.3, Who::G => 7.4, Who::Gpt => 6.8 } }
    fn color(self) -> Vec3 { Vec3::from(hex(if self == Who::G { 0x4285f4 } else { 0x7fe0c4 })) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage { Pass, Arrive, Hello, Go, Scan, Doubt, Trace, Back, Verdict, Leave }

const R: f32 = 7.5;                      // щит
const STOPS: usize = 7;

#[derive(Clone)]
struct Guest { who: Who, stage: Stage, t: f32, sec: f32, pos: Vec3, low: f32, from: Vec3, to: Vec3, home: Vec3, away: Vec3,
    face: f32, tilt: f32, stops: Vec<(Vec3, f32)>, i: usize, bad: u32, shield: f32, flash: f32, shy: bool, shake: Vec3, word: (String, f32, f32), blink: f32,
    /// насколько отошёл вбок от своего пути, чтобы не задеть и не закрыть Клода, и с какой он стороны
    off: Vec3, side: f32 }

#[derive(Clone)]
pub struct Guests { now: Option<Guest>, t: f32, last: f32, check: f32, rng: u32, pub lang: Lang,
    /// куда смотрит камера: гость появляется перед ней
    pub yaw: f32,
    /// камера от Клода: насколько назад и насколько вверх
    pub eye: glam::Vec2,
    /// Клод решил шлифовать в сторону ревизора
    pub aimed: bool,
    /// снимается лента: не заслонять Клода от камеры
    pub film: bool }

fn turn(a: f32, b: f32, k: f32) -> f32 { a + ((b - a + PI).rem_euclid(TAU) - PI) * k.clamp(0.0, 1.0) }
fn yaw(d: Vec3) -> f32 { d.x.atan2(d.z) }

impl Guests {
    pub fn new() -> Guests { Guests { now: None, t: 0.0, last: -1e9, check: 30.0, rng: 0x2c1b_3c6d, lang: Lang::Ru, yaw: 0.0, eye: glam::Vec2::new(28.0, 32.0), aimed: false, film: false } }
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }
    fn pick(&mut self, ru: &[&str], en: &[&str]) -> String { let l = if self.lang == Lang::Ru { ru } else { en }; l[(self.rand() * l.len() as f32) as usize % l.len()].into() }

    /// Позвать; `near` — где Клод. Если кто-то уже здесь — не придёт.
    pub fn call(&mut self, w: &World, who: Who, near: Vec3) -> bool {
        if self.now.is_some() { return false; }
        self.last = self.t;
        let (s, c) = self.yaw.sin_cos();
        let (ahead, side) = (Vec3::new(s, 0.0, c), Vec3::new(c, 0.0, -s) * if self.rand() < 0.5 { 1.0 } else { -1.0 });
        let mut home = near + ahead * if who == Who::Jlc { 42.0 } else { 24.0 };
        home.y = (w.floor(home.x, home.z, 6.0, f32::MAX) + 10.0).max(near.y + if who == Who::Jlc { 18.0 } else { 11.0 });
        let (from, away) = (home + side * 130.0 + Vec3::Y * 8.0, home - side * 130.0 + Vec3::Y * 14.0);
        let mut g = Guest { who, stage: if who == Who::Jlc { Stage::Pass } else { Stage::Arrive }, t: 0.0, sec: if who == Who::Jlc { 9.0 } else { 2.2 }, pos: from, low: 0.0, from, to: home, home, away,
            face: yaw(-side), tilt: 0.0, stops: vec![], i: 0, bad: 0, shield: 0.0, flash: 0.0, shy: false, shake: Vec3::ZERO, word: (String::new(), 9.0, 0.0), blink: 0.0, off: Vec3::ZERO, side: 0.0 };
        if who == Who::Jlc { g.to = away; } else { g.stops = self.route(w, near); }
        self.now = Some(g);
        true
    }
    /// Обход: от детали рядом с Клодом к одной из ближайших, ещё не осмотренных
    fn route(&mut self, w: &World, near: Vec3) -> Vec<(Vec3, f32)> {
        let mut left: Vec<(Vec3, f32)> = w.parts.values().map(|(a, b)| (((*a + *b) * 0.5).with_y(b.y), ((*b - *a).length() * 0.6).clamp(2.0, 5.0))).collect();
        let (mut out, mut at) = (vec![], near);
        while out.len() < STOPS && !left.is_empty() {
            left.sort_by(|a, b| a.0.distance_squared(at).total_cmp(&b.0.distance_squared(at)));
            let p = left.remove((self.rand() * left.len().min(4) as f32) as usize);
            at = p.0; out.push(p);
        }
        out
    }
    /// Сменилась плата: осматривать больше нечего
    pub fn moved(&mut self) {
        self.aimed = false;
        if let Some(g) = &mut self.now { if matches!(g.stage, Stage::Hello | Stage::Go | Stage::Scan | Stage::Doubt | Stage::Trace) { g.stops.clear(); (g.from, g.to) = (g.pos - g.off, g.home); g.begin(Stage::Back, 1.4); } }
    }
    /// Ревизор над платой: где он
    pub fn here(&self) -> Option<Vec3> { self.now.as_ref().filter(|g| g.reviewing()).map(|g| g.pos) }
    /// Гость здоровается, сообщает новость или подводит итог: на него стоит посмотреть
    pub fn speaking(&self) -> Option<Vec3> { self.now.as_ref().filter(|g| g.word.1 < g.word.2 || matches!(g.stage, Stage::Hello | Stage::Verdict)).map(|g| g.pos) }
    pub fn shield(&self) -> Option<Shield> { self.now.as_ref().filter(|g| g.shield > 0.4).map(|g| Shield { at: g.pos, r: R * g.shield }) }

    /// `struck` — сколько искр ударило в щит, `near` — где Клод
    pub fn step(&mut self, w: &World, work: Option<Work>, near: Vec3, struck: usize, dt: f32) {
        self.t += dt;
        if self.t > self.check {
            self.check = self.t + 20.0;
            if self.now.is_none() && self.t - self.last > 150.0 && self.rand() < 0.3 { let who = [Who::Jlc, Who::G, Who::Gpt][(self.rand() * 3.0) as usize % 3]; self.call(w, who, near); }
        }
        let Some(mut g) = self.now.take() else { return };
        let on_board = g.reviewing();
        let weld = work.filter(|k| k.tool == Tool::Weld && on_board).map(|k| k.at);
        // сноп летит в нашу сторону — повернуться к нему и закрыться
        let sparks = work.filter(|k| k.tool == Tool::Grind && on_board).filter(|k| { let d = (g.pos - k.at).with_y(0.0); d.length() < 95.0 && d.normalize_or(k.dir).dot(k.dir) > 0.86 }).map(|k| k.at);
        let aimed = self.aimed && on_board;
        g.shield += (sparks.is_some() as i32 as f32 - g.shield) * (dt * if sparks.is_some() { 9.0 } else { 3.0 }).min(1.0);
        g.low += ((sparks.is_some() || aimed) as i32 as f32 - g.low) * (dt * 3.0).min(1.0);
        g.flash = (g.flash - dt * 6.0).max(0.0).max(if struck > 0 { 1.0 } else { 0.0 });
        g.shy = weld.is_some() || g.shield > 0.5;
        // отбойный молоток трясёт плату, а с ней и ревизора
        let a = if work.is_some_and(|k| k.tool == Tool::Jack && on_board) { 0.45 } else { 0.0 };
        g.shake = Vec3::new((self.t * 71.0).sin(), (self.t * 97.0).sin(), (self.t * 83.0).cos()) * a;
        let hold = weld.is_some() || aimed || g.shield > 0.3;
        g.word.1 += dt; g.blink -= dt; if g.blink < -0.13 { g.blink = 1.8 + self.rand() * 3.0; }
        if !(hold && (matches!(g.stage, Stage::Scan | Stage::Trace) || g.stage == Stage::Go && g.t == 0.0)) { g.t += dt; }
        let k = (g.t / g.sec).min(1.0);
        let fly = |g: &mut Guest, k: f32| { g.pos = g.from.lerp(g.to, k); };
        g.pos -= g.off;                                    // дальше — место на своём пути
        let mut look = near;
        match g.stage {
            Stage::Pass => {
                fly(&mut g, k); g.pos.y -= (k * PI).sin() * 6.0;
                look = g.pos + Vec3::new((self.yaw + PI).sin(), 0.0, (self.yaw + PI).cos());      // надписью к зрителю
                if k > 0.36 && g.word.0.is_empty() { let t = self.pick(&["В НАЛИЧИИ!", "ПЛАТА ГОТОВА!", "ОТПРАВЛЕНО!", "5 ПЛАТ В ПУТИ!", "ФАЙЛЫ ПРИНЯТЫ!"], &["IN STOCK!", "PCB IS READY!", "SHIPPED!", "5 PCS ON THE WAY!", "FILES ACCEPTED!"]); g.say(t, 3.0); }
            }
            Stage::Arrive | Stage::Back => { fly(&mut g, ease(k)); g.tilt = 0.22 * (k * PI).sin(); }
            Stage::Go => {
                look = g.stops[g.i].0; fly(&mut g, ease(k)); g.tilt = 0.18 * (k * PI).sin();
            }
            Stage::Scan | Stage::Doubt => look = g.stops[g.i].0,
            Stage::Trace => look = g.stops[g.i - 1].0,
            Stage::Leave => { fly(&mut g, k * k); g.tilt = 0.3 * k; look = g.to; }
            Stage::Hello | Stage::Verdict => {}
        }
        g.pos.y = g.pos.y.max(w.height(g.pos.x, g.pos.z) + if g.who == Who::Jlc { 11.0 } else { 5.0 });
        let deck = w.floor(g.pos.x, g.pos.z, 2.0, f32::MAX) + 5.5;
        if g.low > 0.01 { g.pos.y += (deck - g.pos.y) * g.low; }
        let d = if g.shield > 0.05 && sparks.is_some() { sparks.unwrap() - g.pos } else if let Some(a) = weld { g.pos - a } else { look - g.pos };
        if d.with_y(0.0).length() > 0.5 { g.face = turn(g.face, yaw(d), dt * 6.0); }
        if g.t >= g.sec {
            g.tilt = 0.0;
            match g.stage {
                Stage::Arrive => { g.begin(Stage::Hello, 1.8); let t = self.pick(&["РЕВИЗИЯ!", "ПРОВЕРКА!"], &["REVIEW!", "INSPECTION!"]); g.say(t, 1.6); }
                Stage::Hello => g.go(),
                Stage::Go => g.begin(Stage::Scan, 0.95),
                Stage::Scan => if self.rand() < 0.18 { g.bad += 1; g.say("?".into(), 0.8); g.begin(Stage::Doubt, 0.8); } else { self.after(&mut g) },
                Stage::Doubt => self.after(&mut g),
                Stage::Trace => { g.i += 1; g.go(); }
                Stage::Back => {
                    let n = g.bad;
                    let t = match (n, self.lang) { (0, _) => self.pick(&["ВСЁ ХОРОШО!", "ОТЛИЧНО!"], &["REVIEW OK!", "LGTM!"]), (1, Lang::Ru) => "1 ЗАМЕЧАНИЕ".into(), (2..=4, Lang::Ru) => format!("{n} ЗАМЕЧАНИЯ"), (_, Lang::Ru) => format!("{n} ЗАМЕЧАНИЙ"),
                        (1, _) => "1 ISSUE".into(), _ => format!("{n} ISSUES") };
                    g.say(t, 2.2); g.begin(Stage::Verdict, 2.4);
                }
                Stage::Verdict => { (g.from, g.to) = (g.pos, g.away); g.begin(Stage::Leave, 1.8); }
                Stage::Pass | Stage::Leave => { self.aimed = false; return; }
            }
        }
        if !g.reviewing() { self.aimed = false; }
        let off = if matches!(g.stage, Stage::Pass | Stage::Leave) { Vec3::ZERO } else { self.around(&mut g, near) };
        // отходя, приподнимается над высокими деталями заранее: и над той, что под ним, и над той, куда идёт
        let deck = |p: Vec3| w.floor(p.x, p.z, 7.0, f32::MAX) + 5.0;
        let lift = if off.length() > 0.1 || g.off.length() > 0.5 { (deck(g.pos + g.off).max(deck(g.pos + off)) - g.pos.y).max(0.0) } else { 0.0 };
        g.off = g.off.lerp(off + Vec3::Y * lift, (dt * 5.0).min(1.0));
        g.pos += g.off;
        g.pos.y = g.pos.y.max(w.height(g.pos.x, g.pos.z) + 2.5);
        self.now = Some(g);
    }
    /// Насколько отойти вбок от Клода, который стоит в `me`, а в ленте — и от взгляда камеры на него
    fn around(&self, g: &mut Guest, me: Vec3) -> Vec3 {
        let (s, c) = self.yaw.sin_cos(); let right = Vec3::new(-c, 0.0, s);
        let eye = Vec3::new(-s * self.eye.x, self.eye.y, -c * self.eye.x);
        let d = g.pos - me - Vec3::Y * 3.0;
        let k = if self.film { (d.dot(eye) / eye.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        let d = d - eye * k; let lat = d.dot(right);
        // у камеры гость крупнее, ему нужно больше места
        let need = ((11.0 + 12.0 * k).powi(2) - (d - right * lat).length_squared()).max(0.0).sqrt();
        // сторону без нужды не меняет, чтобы не метаться перед Клодом
        if g.side == 0.0 || lat.abs() >= need { g.side = if lat < 0.0 { -1.0 } else { 1.0 }; }
        right * (g.side * need - lat) * (lat * g.side < need) as i32 as f32
    }
    /// Деталь осмотрена: иногда проверяет ещё и сеть к прошлой
    fn after(&mut self, g: &mut Guest) {
        if g.i > 0 && self.rand() < 0.5 { let d = g.stops[g.i].0 - g.stops[g.i - 1].0; g.begin(Stage::Trace, (1.0 + (d.x.abs() + d.z.abs()) / 40.0).min(2.6)); } else { g.i += 1; g.go(); }
    }

    /// `solid` отбрасывает тень
    pub fn draw(&self, o: &mut Mesh) {
        let Some(g) = &self.now else { return };
        let mut spin = 0.0;
        // диск раз в 4 с переворачивается: надпись есть с обеих сторон
        if g.who == Who::Gpt && matches!(g.stage, Stage::Hello | Stage::Verdict) { spin = PI * ease((g.t - 0.9) / 0.7); }
        let m = Mat4::from_translation(g.at(self.t)) * Mat4::from_rotation_y(g.face + (self.t * 1.3).sin() * 0.1 + spin) * Mat4::from_rotation_x(g.tilt) * Mat4::from_scale(Vec3::splat(g.who.size()));
        let open = if g.shy { 0.3 } else if g.blink < 0.0 { 0.12 } else { 1.0 };
        match g.who { Who::Jlc => jlc(o, m, open, self.t * 22.0), Who::G => letter(o, m, open), Who::Gpt => disc(o, m, open) }
    }
    /// Луч, след по сети, щит и реплика
    pub fn draw_glow(&self, w: &World, o: &mut Mesh, glow: &mut Mesh, cam: Vec3) {
        let Some(g) = &self.now else { return };
        let (p, c) = (g.at(self.t), g.who.color());
        if g.stage == Stage::Scan {
            let (to, r) = g.stops[g.i];
            let k = (g.t / 0.15).min(1.0) * ((g.sec - g.t) / 0.15).clamp(0.0, 1.0) * (0.8 + 0.2 * (self.t * 12.0).sin());
            beam(glow, p, to, r, c * 0.5 * k, cam);
            halo(glow, to + Vec3::Y * 0.3, r * 1.4, c * 0.6 * k, cam);
        }
        if g.stage == Stage::Trace {
            // импульс бежит буквой «Г» по поверхности от этой детали к прошлой
            let (a, b) = (g.stops[g.i].0, g.stops[g.i - 1].0);
            let (l1, l2) = ((b.x - a.x).abs(), (b.z - a.z).abs());
            let len = (l1 + l2).max(0.1);
            let head = ease(g.t / (g.sec - 0.4)) * len; let fade = ((g.sec - g.t) / 0.4).min(1.0);
            let spot = |d: f32| { let q = if d < l1 { Vec3::new(a.x + (b.x - a.x).signum() * d, 0.0, a.z) } else { Vec3::new(b.x, 0.0, a.z + (b.z - a.z).signum() * (d - l1)) }; q.with_y(w.height(q.x, q.z) + 0.3) };
            for i in 0..(head / 0.9) as usize { o.cube(Mat4::from_translation(spot(i as f32 * 0.9)) * Mat4::from_scale(Vec3::splat(0.42 * fade)), c.into(), [0.0, 0.8, 1.8, 0.0]); }
            o.cube(Mat4::from_translation(spot(head)) * Mat4::from_rotation_y(self.t * 9.0) * Mat4::from_scale(Vec3::splat(0.9 * fade)), [1.0; 3], [0.0, 0.8, 1.5, 0.0]);
            halo(glow, spot(head), 2.6, c * fade, cam);
        }
        if g.shield > 0.02 { dome(glow, p, Vec3::new(g.face.sin(), 0.12, g.face.cos()).normalize(), R * g.shield, (c * 0.55 + Vec3::splat(0.05)) * (0.55 + 0.1 * (self.t * 20.0).sin() + 0.9 * g.flash) * g.shield); }
        let (word, t, sec) = (&g.word.0, g.word.1, g.word.2);
        if t < sec {
            let k = (t / 0.18).min(1.0) - 1.0; let pop = (1.0 + 2.7 * k * k * k + 1.7 * k * k) * ((sec - t) / 0.15).min(1.0);
            let q = p + Vec3::Y * (g.who.top() + 0.6);
            let s = 1.3 * (q.distance(cam) / 45.0).clamp(0.3, 5.0);
            text::bubble(o, facing(q, cam) * Mat4::from_scale(Vec3::splat((s * pop).max(0.01))), word);
        }
    }
}

impl Guest {
    fn begin(&mut self, s: Stage, sec: f32) { (self.stage, self.t, self.sec) = (s, 0.0, sec); }
    fn say(&mut self, t: String, sec: f32) { self.word = (t, 0.0, sec); }
    fn reviewing(&self) -> bool { matches!(self.stage, Stage::Hello | Stage::Go | Stage::Scan | Stage::Doubt | Stage::Trace) }
    /// К следующей детали, а когда они кончились — обратно с итогом
    fn go(&mut self) {
        self.from = self.pos;
        if let Some((p, _)) = self.stops.get(self.i) {
            self.to = *p + Vec3::new(4.0, if self.who == Who::G { 9.5 } else { 8.5 }, 4.0);              // чуть сбоку над деталью
            let d = self.to.distance(self.pos); self.begin(Stage::Go, (0.5 + d / 30.0).min(1.8));
        } else { self.to = self.home; self.begin(Stage::Back, 1.4); }
    }
    fn at(&self, t: f32) -> Vec3 { self.pos + Vec3::Y * (t * 2.1).sin() * 0.4 + self.shake }
}

const MATT: [f32; 4] = [0.0, 0.7, 0.04, 0.0];
fn bx(o: &mut Mesh, m: Mat4, p: [f32; 3], d: [f32; 3], c: u32, k: [f32; 4]) { o.cube(m * Mat4::from_translation(p.into()) * Mat4::from_scale(d.into()), hex(c), k); }
fn eye(o: &mut Mesh, m: Mat4, x: f32, y: f32, z: f32, s: f32, open: f32) {
    let m = m * Mat4::from_translation(Vec3::new(x, y, z)) * Mat4::from_scale(Vec3::new(1.0, open, 1.0));
    bx(o, m, [0.0; 3], [s, s * 1.3, 0.3], 0xffffff, [0.0, 0.6, 0.25, 0.0]);
    bx(o, m, [0.0, -s * 0.1, 0.12], [s * 0.5, s * 0.7, 0.3], 0x1a1a24, [0.0, 0.35, 0.0, 0.0]);
}
/// Лицо и надпись с обеих сторон
fn sides(m: Mat4) -> [Mat4; 2] { [m, m * Mat4::from_rotation_y(PI)] }

fn jlc(o: &mut Mesh, m: Mat4, open: f32, spin: f32) {
    bx(o, m, [0.0; 3], [9.0, 6.0, 6.0], 0xf6f7fa, MATT);
    for z in [-3.0, 3.0] { for y in [-3.0, 3.0] { bx(o, m, [0.0, y, z], [9.06, 0.28, 0.28], 0xd0d5df, MATT); } }
    bx(o, m, [0.0, 3.04, 0.0], [1.8, 0.12, 6.12], 0xc9a46a, MATT);                       // скотч
    for s in sides(m) {
        text::draw(o, s * Mat4::from_translation(Vec3::new(0.0, -2.45, 3.05)), "JLC", 0.42, 0x1f5bd8, 0x0c2c78);
        for x in [-1.4, 1.4] { eye(o, s, x, 1.4, 3.16, 1.15, open); }
    }
    let r = m * Mat4::from_translation(Vec3::Y * 4.2) * Mat4::from_rotation_y(spin);
    bx(o, r, [0.0, -0.6, 0.0], [0.45, 1.2, 0.45], 0xd0d5df, MATT);
    bx(o, r, [0.0; 3], [9.0, 0.16, 0.8], 0x8a93a6, MATT); bx(o, r, [0.0; 3], [0.8, 0.16, 9.0], 0x8a93a6, MATT);
    cloud(o, m * Mat4::from_translation(Vec3::Y * -3.6) * Mat4::from_scale(Vec3::new(0.55, 0.55, 0.6)));
}
fn letter(o: &mut Mesh, m: Mat4, open: f32) {
    const P: f32 = 0.9;
    for (j, row) in [" ##### ", "##   ##", "##     ", "##  ###", "##   ##", "##   ##", " ##### "].iter().enumerate() {
        for (i, _) in row.bytes().enumerate().filter(|c| c.1 == b'#') {
            let (x, y) = (i as f32 - 3.0, 3.0 - j as f32);
            let a = y.atan2(x).to_degrees();                                             // цвет — по сектору, если разрезать крестом
            let c = if (30.0..160.0).contains(&a) { 0xea4335 } else if !(-110.0..160.0).contains(&a) { 0xfbbc05 } else if a < -20.0 { 0x34a853 } else { 0x4285f4 };
            bx(o, m, [x * P, y * P, 0.0], [P, P, P * 1.2], c, [0.0, 0.55, 0.06, 0.0]);
        }
    }
    for x in [1.35, 2.75] { eye(o, m, x * P, 0.05, P * 0.6 + 0.12, 0.8, open); }
}
fn disc(o: &mut Mesh, m: Mat4, open: f32) {
    const N: usize = 32; const RAD: f32 = 4.6; const H: f32 = 0.8;
    let p = |i: usize, z: f32| { let a = i as f32 / N as f32 * TAU; m.transform_point3(Vec3::new(a.cos() * RAD, a.sin() * RAD, z)) };
    let (c, k) = (hex(0x2b2d33), [0.1, 0.5, 0.0, 0.0]);
    for i in 0..N {
        for (z, flip) in [(H, false), (-H, true)] { let (a, b) = if flip { (i + 1, i) } else { (i, i + 1) }; o.tri(m.transform_point3(Vec3::Z * z), p(a, z), p(b, z), c, k); }
        o.tri(p(i, -H), p(i + 1, -H), p(i + 1, H), c, k); o.tri(p(i, -H), p(i + 1, H), p(i, H), c, k);
        // кант, как у монеты
        let a = (i as f32 + 0.5) / N as f32 * TAU;
        for z in [-H, H] { bx(o, m * Mat4::from_rotation_z(a), [RAD - 0.15, 0.0, z], [0.44, 0.94, 0.36], 0xc9ced8, [0.7, 0.35, 0.0, 0.0]); }
    }
    for s in sides(m) {
        text::draw(o, s * Mat4::from_translation(Vec3::new(0.0, -2.75, H + 0.05)), "GPT", 0.36, 0xffffff, 0x8a90a0);
        for x in [-1.25, 1.25] { eye(o, s, x, 1.35, H + 0.14, 1.5, open); }
    }
}
fn quad(o: &mut Mesh, p: [Vec3; 4], uv: [[f32; 2]; 4], c: Vec3) {
    let i = o.v.len() as u32;
    for (p, uv) in p.into_iter().zip(uv) { o.v.push(Vertex { pos: p.into(), nrm: [0.0, 1.0, 0.0], uv, col: [c.x, c.y, c.z, 1.0], mat: [0.0; 4] }); }
    o.i.extend([0, 1, 2, 0, 2, 3].map(|k| i + k));
}
/// Луч: полоса, повёрнутая к камере, к концу шире
fn beam(o: &mut Mesh, a: Vec3, b: Vec3, r: f32, c: Vec3, cam: Vec3) {
    let s = (b - a).cross(cam - a).normalize_or(Vec3::X);
    quad(o, [a - s * 0.4, a + s * 0.4, b + s * r, b - s * r], [[-1.0, 0.0], [1.0, 0.0], [1.0, 0.0], [-1.0, 0.0]], c);
}
/// Купол из светящихся плиток макушкой к `dir`
fn dome(o: &mut Mesh, at: Vec3, dir: Vec3, r: f32, c: Vec3) {
    let x = dir.any_orthonormal_vector(); let b = Mat3::from_cols(x, dir, x.cross(dir));
    let p = |i: usize, j: usize| { let (a, h) = (i as f32 / 18.0 * TAU, j as f32 / 6.0 * PI * 0.45); at + b * Vec3::new(a.cos() * h.sin(), h.cos(), a.sin() * h.sin()) * r };
    for j in 0..6 { for i in 0..18 { quad(o, [p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1)], [[-0.6, -0.6], [0.6, -0.6], [0.6, 0.6], [-0.6, 0.6]], c); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cast::Cast, hero::{tests::meadow, Intent}};
    const DT: f32 = 1.0 / 120.0;

    #[test]
    fn who_is_meant() {
        assert_eq!(Who::named("заказ в JLCPCB"), Some(Who::Jlc)); assert_eq!(Who::named("спросил ChatGPT"), Some(Who::Gpt));
        assert_eq!(Who::named("Gemini: проверь"), Some(Who::G)); assert_eq!(Who::named("правка дорожек"), None);
    }
    #[test]
    fn everyone_comes_and_leaves() {
        let w = meadow();
        for who in [Who::Jlc, Who::G, Who::Gpt] {
            let mut g = Guests::new(); assert!(g.call(&w, who, Vec3::ZERO)); assert!(!g.call(&w, who, Vec3::ZERO), "двое сразу не приходят");
            let (mut t, mut seen, mut words) = (0.0, vec![], 0);
            while g.now.is_some() && t < 60.0 {
                g.step(&w, None, Vec3::ZERO, 0, DT); t += DT;
                let Some(n) = &g.now else { break };
                assert!(n.pos.y > w.height(n.pos.x, n.pos.z) + 2.0, "{:?}", n.stage);
                if n.stage == Stage::Scan && !seen.contains(&n.i) { seen.push(n.i); }
                words += (n.word.1 == 0.0) as i32;
                let (mut a, mut b) = (Mesh::default(), Mesh::default()); if (t * 120.0) as i32 % 60 == 0 { g.draw(&mut a); g.draw_glow(&w, &mut a, &mut b, Vec3::splat(60.0)); assert!(!a.i.is_empty()); }
            }
            assert!(t < 50.0 && words >= if who == Who::Jlc { 1 } else { 2 }, "{who:?} {t} {words}");
            assert_eq!(seen.len(), if who == Who::Jlc { 0 } else { w.parts.len().min(STOPS) });
        }
    }
    /// Гость над платой, а Клод работает в его сторону
    fn visit(tool: Tool, sec: f32) -> Cast {
        let w = meadow(); let mut c = Cast::new(&w); c.guests.call(&w, Who::G, c.all[0].hero.pos);
        while c.guests.here().is_none() { c.step(&w, Intent::default(), DT); }
        for _ in 0..(sec / DT) as u32 {
            let d = c.guests.here().unwrap() - c.all[0].hero.pos; c.all[0].hero.face = yaw(d);
            c.step(&w, Intent { tool: Some(tool), ..Default::default() }, DT);
        }
        c
    }
    /// Деталь прямо под Клодом, перед ним и позади него: ревизор держится сбоку и не дёргается
    #[test]
    fn inspector_keeps_clear_of_clawd() {
        let w = meadow(); let me = Vec3::ZERO;
        for film in [false, true] { for z in [-12.0, -4.0, 0.0, 6.0, 14.0] { for x in [-3.0, 1.0] {
            let mut g = Guests::new(); g.film = film; g.yaw = PI; g.call(&w, Who::G, me);
            g.now.as_mut().unwrap().stops = vec![(Vec3::new(x, 0.0, z), 2.0), (Vec3::new(-x, 0.0, z), 2.0)];
            let (mut was, mut scans) = (g.now.as_ref().unwrap().pos, 0);
            while g.now.is_some() {
                g.step(&w, None, me, 0, DT); let Some(n) = &g.now else { break };
                assert!(n.stage == Stage::Leave || n.pos.distance(was) < 1.2, "{:?} скачок {}", n.stage, n.pos.distance(was)); was = n.pos;
                if n.stage != Stage::Scan || n.t < 0.6 { continue; }
                scans += 1;
                assert!(n.pos.distance(me + Vec3::Y * 3.0) > 10.0, "{film} {x} {z}: {}", n.pos);
                let eye = Vec3::new(0.0, g.eye.y, g.eye.x); let k = ((n.pos - me).dot(eye) / eye.length_squared()).clamp(0.0, 1.0);
                if film { assert!((n.pos - me).distance(eye * k) > 9.0, "{x} {z}: {}", n.pos); }
            }
            assert!(scans > 0);
        } } }
    }
    #[test]
    fn shield_stops_the_sparks() {
        let c = visit(Tool::Grind, 2.5); let g = c.guests.now.as_ref().unwrap(); let k = c.work.unwrap();
        assert!(g.shield > 0.9 && g.flash > 0.0, "{} {}", g.shield, g.flash);
        assert!(Vec3::new(g.face.sin(), 0.0, g.face.cos()).dot((k.at - g.pos).with_y(0.0).normalize()) > 0.9, "лицом к снопу");
    }
    #[test]
    fn turns_the_back_to_welding_and_waits() {
        let c = visit(Tool::Weld, 3.0); let g = c.guests.now.as_ref().unwrap(); let k = c.work.unwrap();
        assert!(Vec3::new(g.face.sin(), 0.0, g.face.cos()).dot((g.pos - k.at).with_y(0.0).normalize()) > 0.9 && g.shy && g.shield < 0.1);
        assert!(g.i == 0 && g.stage != Stage::Trace, "ждёт");
    }
    #[test]
    fn jackhammer_shakes_the_inspector() { assert!(visit(Tool::Jack, 1.5).guests.now.unwrap().shake.length() > 0.1); }
}
