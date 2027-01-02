//! Все герои сразу: Клод на плате, осьминожек на облаке, Мозг в кресле. Одним управляет игрок, остальные живут сами.
use crate::{act::{Order, Props}, fx::{foam_time, Fx, Work}, gpu::Live, guest::Guests, hero::{Hero, Intent}, models::{self, Kind, Tool}, scope, story::Lang, text, world::{Mesh, World}};
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::{PI, TAU};

const TOP: f32 = 0.8;            // верх облака и сиденья над его серединой
const CLEAR: f32 = 6.0;          // ниже над деталями не опускается
const LEAP: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seat { Riding, Foot, Calling, Leaping(f32, Vec3) }

/// На чём летают: облако или кресло
#[derive(Clone)]
pub struct Mount { pub pos: Vec3, pub yaw: f32, pub vel: Vec3, orbit: f32, spin: f32, wide: f32, stick: Vec2, phase: f32 }

#[derive(Clone)]
pub struct Actor {
    pub hero: Hero,
    pub mount: Option<Mount>,
    pub seat: Seat,
    pub idle: f32,                   // сколько уже без управления
    walk: (f32, Vec2),           // прогулка: до какого времени и куда
    job: Option<Tool>,           // решил поработать, пока им не управляют
    shy: (f32, Vec3),            // отшатывается от дыма или пены: сколько ещё и куда
    /// при сварке: успел надеть тёмные очки (смотрит) или нет (отворачивается); насколько они надеты
    cool: Option<bool>, shades: f32,
    twist: f32,                     // насколько седок повёрнут относительно своего облака
    shock: f32,                  // машет руками
    word: (&'static str, f32),   // реплика и сколько она уже висит
    /// поручение по ленте и сколько раз подпрыгнуть от радости
    pub order: Option<Order>, pub cheer: u32,
    /// перепрыгивает на свободное место: доля пути, откуда, куда; и сколько уже стоит в тесноте
    pub leap: Option<(f32, Vec3, Vec3)>, cramped: f32,
    /// подлетел к Клоду в кадр: сколько ещё побудет; и сколько прошло с прошлого раза
    visit: f32, away: f32,
}
const VISIT: f32 = 6.0;

const TALK: f32 = 1.3;           // столько висит реплика
const QUIET: f32 = 3.0;          // и столько потом молчит

#[derive(Clone)]
pub struct Cast { pub all: Vec<Actor>, pub active: usize, pub fx: Fx, pub work: Option<Work>, prank: f32, probe: (Vec3, f32), pub t: f32, high: f32, rng: u32,
    /// никем не управляют: все живут сами (лента)
    pub auto: bool, pub props: Props, pub guests: Guests }

/// Табличка в точке `p` лицом к камере
pub fn facing(p: Vec3, cam: Vec3) -> Mat4 {
    let z = (cam - p).normalize_or(Vec3::Z); let x = Vec3::Y.cross(z).normalize_or(Vec3::X);
    Mat4::from_cols(x.extend(0.0), z.cross(x).extend(0.0), z.extend(0.0), p.extend(1.0))
}
fn turn(from: f32, to: f32, k: f32) -> f32 { from + ((to - from + PI).rem_euclid(TAU) - PI) * k.clamp(0.0, 1.0) }

impl Actor {
    /// Сказать; `now` — важное, перебивает. Осьминожек, как и в мультике, молчит.
    pub fn say(&mut self, word: &'static str, now: bool) {
        if self.hero.kind != Kind::Octo && (now || self.word.1 > TALK + QUIET) { self.word = (word, 0.0); }
    }
}

impl Cast {
    pub fn new(w: &World) -> Cast {
        let start = Hero::spot(w);
        let foot = Actor { hero: Hero::new(Kind::Clawd, start), mount: None, seat: Seat::Foot, idle: 0.0, walk: (0.0, Vec2::ZERO), job: None, shy: (0.0, Vec3::ZERO), shock: 0.0, cool: None, shades: 0.0, twist: 0.0, word: ("", 99.0), order: None, cheer: 0, leap: None, cramped: 0.0, visit: 0.0, away: 0.0 };
        let high = w.top() + 8.0;
        let fly = |kind, orbit: f32, spin, wide| {
            let mut m = Mount { pos: Vec3::ZERO, yaw: 0.0, vel: Vec3::ZERO, orbit, spin, wide, stick: Vec2::ZERO, phase: orbit * 2.0 };
            m.pos = m.wish(w, high);
            let c = w.center(); m.yaw = (c.x - m.pos.x).atan2(c.z - m.pos.z);
            Actor { hero: Hero::new(kind, m.pos), mount: Some(m), seat: Seat::Riding, idle: 0.0, walk: (0.0, Vec2::ZERO), job: None, shy: (0.0, Vec3::ZERO), shock: 0.0, cool: None, shades: 0.0, twist: 0.0, word: ("", 99.0), order: None, cheer: 0, leap: None, cramped: 0.0, visit: 0.0, away: if kind == Kind::Octo { 12.0 } else { 4.0 } }
        };
        Cast { all: vec![foot, fly(Kind::Octo, 0.6, 0.12, 1.35), fly(Kind::Brain, 3.6, -0.16, 1.0)], active: 0, fx: Fx::new(), work: None, prank: 0.0, probe: (Vec3::ZERO, 0.0), t: 0.0, high, rng: 0x51f2_77a3, auto: false, props: Props::default(), guests: Guests::new() }
    }
    pub fn me(&self) -> &Actor { &self.all[self.active] }
    pub fn next(&mut self) { self.active = (self.active + 1) % self.all.len(); }

    /// Позвать летающего героя к Клоду, в кадр; только что улетел — не зовём
    pub fn invite(&mut self, i: usize) { let a = &mut self.all[i]; if a.visit <= 0.0 && a.away > 9.0 { a.visit = VISIT; a.away = 0.0; } }
    /// Место рядом с Клодом, где гостя видно: осьминожку слева, Мозгу справа; и куда оттуда смотреть
    pub fn beside(&self, i: usize) -> (Vec3, Vec3) {
        let (s, c) = self.guests.yaw.sin_cos(); let me = self.all[0].hero.pos;
        let (ahead, right) = (Vec3::new(s, 0.0, c), Vec3::new(-c, 0.0, s));
        (me + ahead * 4.0 + right * if i == 1 { -20.0 } else { 20.0 } + Vec3::Y * 5.0, me - ahead * 14.0)
    }

    /// Куда лететь из `p`, чтобы попасть в гости в обход кадра: сначала вбок от взгляда камеры, потом вперёд
    fn route(&self, i: usize, p: Vec3) -> Vec3 {
        let (s, c) = self.guests.yaw.sin_cos(); let me = self.all[0].hero.pos; let to = self.beside(i).0;
        let (ahead, right) = (Vec3::new(s, 0.0, c), Vec3::new(-c, 0.0, s));
        let (a, r) = ((p - me).dot(ahead), (p - me).dot(right));
        let (g, own) = (if r < 0.0 { -1.0 } else { 1.0 }, if i == 1 { -1.0 } else { 1.0 });
        let need = 20.0 + 0.6 * -a;                     // чем ближе к камере, тем дальше вбок
        let at = |a: f32, r: f32| me + ahead * a + right * r + Vec3::Y * (to.y - me.y);
        if a < -4.0 && r.abs() < need { at((a + 8.0).min(4.0), g * (need + 14.0)) }
        else if a < 4.0 && g != own { at(14.0, g * 30.0) }          // не с той стороны — облетает Клода сзади
        else { to }
    }

    /// Какую долю Клода и места над ним, где висят реплики, закрывают от глаза `eye` облако и кресло
    pub fn shaded(&self, eye: Vec3) -> f32 { self.shade(eye, &self.all[1..].iter().filter_map(|a| a.mount.as_ref()).map(|m| m.pos + Vec3::Y * 2.5).collect::<Vec<_>>(), 9.5) }
    /// То же про ревизора
    pub fn shaded_by_guest(&self, eye: Vec3) -> f32 { self.shade(eye, &self.guests.here().into_iter().collect::<Vec<_>>(), 6.5) }
    fn shade(&self, eye: Vec3, by: &[Vec3], r: f32) -> f32 {
        let me = self.all[0].hero.pos; let d = (eye - me).with_y(0.0).normalize_or_zero(); let side = Vec3::new(d.z, 0.0, -d.x);
        let hit = (0..20).filter(|i| {
            let from = me + side * ((i % 5) as f32 - 2.0) * 1.3 + Vec3::Y * ((i / 5) as f32 * 2.6 + 1.4); let ray = eye - from;
            by.iter().any(|c| { let k = ((*c - from).dot(ray) / ray.length_squared()).clamp(0.0, 1.0); (from + ray * k).distance(*c) < r })
        }).count();
        hit as f32 / 20.0
    }

    /// Куда Клод сейчас направляется: прыжком, на тарелке или бегом
    pub fn heading(&self) -> Option<Vec3> {
        let a = &self.all[0];
        a.leap.map(|l| l.2).or_else(|| self.props.gift.as_ref().and_then(|g| g.goal())).or_else(|| a.order.as_ref().map(|o| o.to))
    }

    /// Насколько `p` заслоняет камере Клода (0 — в стороне) и где от взгляда: справа — плюс
    fn blocks(&self, p: Vec3) -> (f32, f32) {
        let (s, c) = self.guests.yaw.sin_cos(); let d = p - self.all[0].hero.pos;
        let eye = Vec3::new(-s * self.guests.eye.x, self.guests.eye.y, -c * self.guests.eye.x);
        let k = (d.dot(eye) / eye.length_squared()).min(1.3);
        let right = -d.x * c + d.z * s;
        (if k > -0.1 {
            // вплотную к Клоду хватает и небольшого зазора, а у камеры кресло занимает полкадра
            let room = if k > 0.15 { 24.0 + 10.0 * k } else { 16.0 + 63.0 * k };
            (room - d.distance(eye * k)).max(0.0)
        } else { 0.0 }, right)
    }

    /// Высота полёта над этой платой
    pub fn settle(&mut self, w: &World) { self.high = w.top() + 8.0; }
    pub fn rand(&mut self) -> f32 {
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
        let (inspector, talker) = (self.guests.here(), self.guests.speaking());
        for i in 0..self.all.len() {
            let mine = i == self.active && !self.auto;
            let (r1, r2) = (self.rand(), self.rand());
            let (t, high) = (self.t, self.high);
            let near = (0..self.all.len()).filter(|&k| k != i).filter_map(|k| self.all[k].mount.as_ref().map(|m| m.pos)).collect::<Vec<_>>();
            let spot = self.beside(i); let route = self.all[i].mount.as_ref().map_or(spot.0, |m| self.route(i, m.pos)); // смотрит и на то, где окажется через миг: сворачивает заранее
            let block = { let p = self.all[i].hero.pos; let soon = self.all[i].mount.as_ref().map_or(p, |m| p + m.vel * 0.35); let (a, b) = (self.blocks(p), self.blocks(soon)); if b.0 > a.0 { b } else { a } }; let right = Vec3::new(-self.guests.yaw.cos(), 0.0, self.guests.yaw.sin());
            let work = self.work.filter(|k| k.who != i);
            let fire = self.fx.fire(self.all[i].hero.pos).filter(|f| f.distance(self.all[i].hero.pos) < 70.0);
            let prank = (t < self.prank).then(|| self.nearest(i)).flatten();
            let mime = if self.auto { self.mime(i) } else { Default::default() }; let carried = self.carried().filter(|_| i == 0);
            let a = &mut self.all[i];
            (a.hero.raise, a.hero.gaze, a.hero.doze) = (mime.raise, mime.gaze, mime.doze);
            a.hero.fade = if i == 0 { self.props.jump.as_ref().map_or(1.0, |j| j.seen()) } else { 1.0 }; a.hero.tall = if i == 0 { self.props.jump.as_ref().map_or(1.0, |j| j.tall()) } else { 1.0 }; a.hero.wave = mime.wave; a.hero.wide = mime.wide;
            if let Some((p, f)) = carried { a.leap = None; a.job = None; a.hero.fly(p, f, dt); continue; }
            // чужая работа рядом: от дуги отворачивается и жмурится, от снопа болгарки шарахается вбок
            let off = work.map(|k| a.hero.pos - k.at);
            let arc = !mine && work.is_some_and(|k| k.tool == Tool::Weld) && off.is_some_and(|d| d.length() < 170.0);
            let dodge = work.zip(off).filter(|(k, _)| !mine && k.tool == Tool::Grind).and_then(|(k, d)| {
                let (f, side) = (d.dot(k.dir), Vec3::Y.cross(k.dir)); let s = d.dot(side);
                (f > -4.0 && f < 120.0 && s.abs() < 14.0 + f.max(0.0) * 0.3).then(|| side * if s >= 0.0 { 1.0 } else { -1.0 })
            });
            // успел надеть тёмные очки — смотрит на сварку, не успел — отворачивается
            let glare = arc;
            if glare && a.cool.is_none() { a.cool = Some(r1 < 0.5); }
            let watch = glare && a.cool == Some(true); let arc = glare && !watch;
            a.shades += (watch as i32 as f32 - a.shades) * (dt * if watch { 9.0 } else { 3.0 }).min(1.0);
            if !glare && a.shades < 0.05 { a.cool = None; a.shades = 0.0; }
            a.hero.shades = a.shades;
            a.shy.0 -= dt; a.shock -= dt;
            let dodge = dodge.or((!mine && a.shy.0 > 0.0).then_some(a.shy.1));
            a.word.1 += dt;
            if dodge.is_some() && a.shy.0 <= 0.0 { a.say("WOA!", false); }
            a.hero.squint = arc; a.hero.scared = dodge.is_some() || a.shock > 0.0;
            a.idle = if mine { 0.0 } else { a.idle + dt };
            if a.visit > 0.0 { a.visit -= dt; } else { a.away += dt; }
            // давно не показывался — заглядывает сам
            if self.auto && a.away > 26.0 && a.mount.is_some() { a.visit = VISIT; a.away = 0.0; }
            let visit = self.auto && a.visit > 0.0;
            if let Some((k, from, to)) = a.leap {
                let k = k + dt / 0.6;
                let e = k.min(1.0); let d = to - from;
                a.hero.fly(from.lerp(to, e) + Vec3::Y * (4.0 * e * (1.0 - e) * (7.0 + d.length() * 0.15)), turn(a.hero.face, d.x.atan2(d.z), dt * 10.0), dt);
                a.leap = if k >= 1.0 { a.hero.land(); None } else { Some((k, from, to)) };
                continue;
            }
            if let Some(m) = &mut a.mount {
                // своё облако ждёт недолго: брошенный на плате герой сам зовёт его и улетает
                if a.seat == Seat::Foot && a.idle > 6.0 { a.seat = Seat::Calling; }
                let v = match a.seat {
                    Seat::Riding if mine => Vec3::new(want.dir.x, 0.0, want.dir.y) * if want.run { 46.0 } else { 26.0 }
                        + Vec3::Y * (want.up as i32 - want.crouch as i32) as f32 * 18.0,
                    Seat::Riding => {
                        m.orbit += m.spin * dt;
                        let mut p = if visit { route } else { m.wish(w, high) };
                        for q in &near { let d = m.pos - *q; let l = d.length(); if l < 30.0 { p += d / l.max(0.1) * (30.0 - l); } }     // разлетаются
                        let v = ((p - m.pos) * 1.6).clamp_length_max(if visit { 55.0 } else { 30.0 });
                        // не лезет между камерой и Клодом
                        let side = block.1 > 0.0;
                        let v = if mime.hold { v * 0.25 } else { v };
                        let v = if self.auto && i != 0 { v + (right * if side { 7.0 } else { -7.0 } * block.0).clamp_length_max(60.0) } else { v };
                        dodge.map_or(v, |s| s * 42.0 + Vec3::Y * 14.0)
                    }
                    // пустое кресло отъезжает за спину героям, чтобы никого не закрывать
                    Seat::Foot if self.auto && a.leap.is_none() => {
                        let deep = Vec3::new(self.guests.yaw.sin(), 0.0, self.guests.yaw.cos());
                        ((a.hero.pos + deep * 26.0 + right * if (m.pos - a.hero.pos).dot(right) >= 0.0 { 12.0 } else { -12.0 } + Vec3::Y * CLEAR - m.pos) * 1.6).clamp_length_max(40.0)
                    }
                    Seat::Foot => Vec3::ZERO,
                    Seat::Calling | Seat::Leaping(..) => {
                        let away = (m.pos - a.hero.pos).with_y(0.0).normalize_or(Vec3::X);
                        let away = if self.auto && i != 0 { (away + Vec3::new(self.guests.yaw.sin(), 0.0, self.guests.yaw.cos())).normalize_or(away) } else { away };
                        ((a.hero.pos + away * 11.0 + Vec3::Y * CLEAR - m.pos) * 2.0).clamp_length_max(55.0)
                    }
                };
                m.vel = m.vel.lerp(v, (dt * if a.seat == Seat::Foot { 1.4 } else { 3.5 }).min(1.0));
                m.pos += m.vel * dt;
                let e = w.edge() - 20.0; m.pos.x = m.pos.x.clamp(-e, e); m.pos.z = m.pos.z.clamp(-e, e);
                let low = w.floor(m.pos.x, m.pos.z, 8.0, f32::MAX) + CLEAR;           // над деталями приподнимается
                if m.pos.y < low { m.pos.y += (low - m.pos.y) * (dt * 10.0).min(1.0); m.vel.y = m.vel.y.max(0.0); }
                m.pos.y = m.pos.y.min(110.0);
                // куда смотрит: ведёт игрок — по ходу, сам — на плату, без седока — на своего героя
                let face = match a.seat {
                    Seat::Riding if mine => (want.dir.length() > 0.1).then(|| want.dir.x.atan2(want.dir.y)),
                    Seat::Riding => { let c = if let Some(p) = mime.face { p - m.pos } else if visit { spot.1 - m.pos } else { w.center() - m.pos }; Some(c.x.atan2(c.z)) }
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
                        if k >= 1.0 { a.seat = Seat::Riding; a.twist = a.hero.face - m.yaw; a.hero.land(); }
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
                if a.cheer > 0 && a.seat == Seat::Riding { a.cheer = 0; m.vel.y += 26.0; }      // на облаке — подскок вместе с ним
                if a.seat == Seat::Riding {
                    let look = if mine { Vec2::ZERO } else { Vec2::new((t * 0.7 + m.phase).sin() * 0.8, -0.8) };     // разглядывает плату
                    // к дуге или от неё поворачивается только сам седок: облако летит своей дорогой
                    let to = off.filter(|_| glare).map_or(0.0, |d| { let d = if watch { -d } else { d }; d.x.atan2(d.z) - m.yaw });
                    a.twist = turn(a.twist, to, dt * 6.0);
                    a.hero.ride(seat, m.yaw + a.twist, look, dt);
                    continue;
                }
            }
            // застрял между деталями или скрылся за высокой — без дела там не стоит, выбирается прыжком
            let back = Vec3::new(-self.guests.yaw.sin(), 0.0, -self.guests.yaw.cos());
            let among = !mine && self.auto && i == 0 && a.hero.grounded() && w.among(a.hero.pos);
            let bad = among || !mine && self.auto && i == 0 && a.order.is_none() && a.job.is_none() && a.hero.grounded() && (w.tight(a.hero.pos) || w.hidden(a.hero.pos, back));
            a.cramped = if bad { a.cramped + dt } else { 0.0 };
            if a.cramped > if among { 0.25 } else { 0.5 } {
                a.cramped = 0.0; a.job = None;
                // бежал по делу — прыгает сразу туда
                a.leap = a.order.as_ref().map(|o| o.to).filter(|to| !w.among(*to)).or_else(|| w.open(a.hero.pos, back).or_else(|| w.free(a.hero.pos))).filter(|to| to.distance(a.hero.pos) > 1.5).map(|to| (0.0, a.hero.pos, to));
            }
            let mail = self.auto && i == 0 && self.props.mail.is_some();
            a.hero.reads = false;
            // пешком
            let go = if mine { a.job = None; want }
            else if let Some(s) = dodge { Intent { dir: Vec2::new(s.x, s.z), run: true, ..Default::default() } }
            else if let (true, Some(d)) = (arc, off) {
                a.hero.face = turn(a.hero.face, d.x.atan2(d.z), dt * 8.0); Intent { crouch: true, ..Default::default() }
            } else if let (Kind::Clawd, Some(f)) = (a.hero.kind, fire.or(prank)) {
                // пожар — бежит тушить; потушил — иногда балуется пеной
                a.job = None; a.walk = (t + 0.5, Vec2::ZERO);
                let d = (f - a.hero.pos).with_y(0.0);
                if fire.is_some() && d.length() > 12.0 { let d = d.normalize(); Intent { dir: Vec2::new(d.x, d.z), run: true, jump: r1 > 0.985, high: true, ..Default::default() } }
                else { a.hero.face = turn(a.hero.face, d.x.atan2(d.z), dt * 9.0); Intent { tool: Some(Tool::Ext), ..Default::default() } }
            } else if let Some(p) = mime.face {
                // занят в сценке: стоит лицом к другому
                a.job = None; a.walk = (t + 0.4, Vec2::ZERO);
                let d = p - a.hero.pos; a.hero.face = turn(a.hero.face, d.x.atan2(d.z), dt * 10.0);
                Intent { crouch: mime.crouch, ..Default::default() }
            } else if let Some(o) = &mut a.order {
                a.job = None; a.walk = (t + 0.4, Vec2::ZERO);
                if let Some((dir, jump)) = o.way(a.hero.pos, dt) { Intent { dir, run: true, jump, high: true, ..Default::default() } }
                else {
                    let d = o.face - a.hero.pos;
                    if o.tool != Some(Tool::Wipe) { a.hero.face = turn(a.hero.face, d.x.atan2(d.z), dt * 12.0); }
                    o.left -= dt; let tool = o.tool;
                    if o.left <= 0.0 { a.order = None; }
                    // протирает — ходит кругами у детали
                    let mut dir = if tool == Some(Tool::Wipe) { Vec2::from_angle(t * 1.6) } else { Vec2::ZERO };
                    let p = a.hero.pos + Vec3::new(dir.x, 0.0, dir.y) * 4.0; if w.height(p.x, p.z) < a.hero.pos.y - 1.5 { dir = Vec2::ZERO; }
                    Intent { dir, tool, ..Default::default() }
                }
            } else if mail {
                // письмо читает лицом к зрителю
                a.job = None; a.walk = (t + 0.4, Vec2::ZERO);
                a.hero.reads = self.props.mail.as_ref().is_some_and(|m| m.open());
                a.hero.face = turn(a.hero.face, self.guests.yaw + PI + 0.35 + (t * 0.8).sin() * 0.12, dt * 7.0);
                Intent::default()
            } else if a.cheer > 0 {
                a.job = None; a.walk = (t + 0.4, Vec2::ZERO);
                let jump = a.hero.grounded(); if jump && r1 < 0.12 { a.cheer -= 1; Intent { jump: true, ..Default::default() } } else { Intent::default() }
            } else {
                if t > a.walk.0 {
                    // Клод без дела иногда берётся за инструмент
                    a.job = (a.hero.kind == Kind::Clawd && a.job.is_none() && a.idle > 4.0 && r2 > 0.86).then_some([Tool::Weld, Tool::Grind, Tool::Solder, Tool::Jack, Tool::Meter, Tool::Wipe, Tool::Wipe, Tool::Scope][(r1 * 8.0) as usize % 8]);
                    if i == 0 { self.guests.aimed = a.job == Some(Tool::Grind) && inspector.is_some() && r1 * 100.0 % 1.0 < 0.6; }
                }
                if t > a.walk.0 { a.walk = (t + 1.0 + r1 * 2.5, if r2 < 0.5 { Vec2::ZERO } else { Vec2::from_angle(r1 * 97.0) * 0.45 }); if a.job.is_some() { a.walk = (t + 3.0 + r1 * 2.0, if a.job == Some(Tool::Wipe) { Vec2::from_angle(r2 * 97.0) } else { Vec2::ZERO }); } }
                let p = a.hero.pos + Vec3::new(a.walk.1.x, 0.0, a.walk.1.y) * 14.0;
                if w.height(p.x, p.z) < a.hero.pos.y - 1.5 { a.walk.1 = -a.walk.1; a.walk.0 = t + 0.6; }     // к краю платы не ходит
                // шлифует иногда прямо в сторону ревизора: у того щит
                if let (true, Some(g)) = (self.guests.aimed && a.job.is_some(), inspector) { let d = g - a.hero.pos; a.hero.face = turn(a.hero.face, d.x.atan2(d.z), dt * 8.0); }
                // с гостем здороваются
                if let (None, Some(g)) = (a.job, talker) { let d = g - a.hero.pos; a.hero.face = turn(a.hero.face, d.x.atan2(d.z), dt * 6.0); a.walk.1 = Vec2::ZERO; }
                Intent { dir: if a.seat == Seat::Calling { Vec2::ZERO } else { a.walk.1 }, tool: a.job, ..Default::default() }
            };
            a.hero.step(w, go, dt);
        }
        self.apart(w);
        self.step_props(w, dt);
        self.work = self.all.iter().enumerate().filter(|(_, a)| a.hero.kind == Kind::Clawd)
            .find_map(|(who, a)| a.hero.contact(w).map(|(tool, at, dir)| Work { tool, at, dir, who, aim: None }));
        if let Some(mut k) = self.work {
            match k.tool {
                Tool::Ext => k.aim = self.fx.fire(k.at).filter(|f| { let d = (*f - k.at).with_y(0.0); d.length() < 22.0 && d.normalize_or(k.dir).dot(k.dir) > 0.3 })
                    .or_else(|| self.nearest_where(k.who, |p| { let d = p - k.at; d.length() < 75.0 && d.with_y(0.0).normalize_or(k.dir).dot(k.dir) > 0.85 })),
                Tool::Meter => self.measure(k),
                _ => {}
            }
            self.work = Some(k);
            if k.tool == Tool::Jack { self.quake(k); }
        }
        let had = self.fx.burning();
        let body = self.bodies();
        self.fx.shield = self.guests.shield();
        self.fx.step(w, self.work, &body, dt);
        self.guests.film = self.auto;
        self.guests.step(w, self.work, self.all[0].hero.pos, self.fx.struck, dt);
        if self.all[0].job != Some(Tool::Grind) { self.guests.aimed = false; }
        let now = self.fx.burning();
        if now > had { for a in &mut self.all { if a.hero.kind == Kind::Clawd { a.say("!!", true); } } }
        if let (true, Some(k)) = (now < had, self.work.filter(|k| k.tool == Tool::Ext)) {
            self.all[k.who].say("OK!", true);
            if now == 0 && self.rand() < 0.5 { self.prank = self.t + 2.0; }
        }
        for (i, d, fume) in std::mem::take(&mut self.fx.hits) {
            let mine = i == self.active && !self.auto; let a = &mut self.all[i];
            a.shock = 0.9; a.say(if fume { if self.guests.lang == Lang::Ru { "КХЕ!" } else { "COUGH!" } } else { "WOA!" }, false);
            if mine || a.shy.0 > 0.0 { continue; }
            let d = d.with_y(0.0).normalize_or(Vec3::X);
            a.shy = (0.9, d);
            if let (Seat::Riding, Some(m)) = (a.seat, &mut a.mount) { m.vel += d * 20.0; }
        }
    }

    /// Середины героев
    fn bodies(&self) -> Vec<Vec3> { self.all.iter().map(|a| a.hero.pos + Vec3::Y * (3.2 + a.hero.lift())).collect() }
    /// Где окажется ближайший к `i` герой, когда до него долетит пена
    fn nearest(&self, i: usize) -> Option<Vec3> { self.nearest_where(i, |_| true) }
    fn nearest_where(&self, i: usize, ok: impl Fn(Vec3) -> bool) -> Option<Vec3> {
        let me = self.all[i].hero.pos;
        self.all.iter().enumerate().filter(|(k, a)| *k != i && ok(a.hero.pos)).min_by(|a, b| a.1.hero.pos.distance(me).total_cmp(&b.1.hero.pos.distance(me))).map(|(_, a)| {
            let v = if a.seat == Seat::Riding { a.mount.as_ref().map_or(Vec3::ZERO, |m| m.vel) } else { Vec3::ZERO };
            a.hero.pos + Vec3::Y * 3.2 + v * foam_time(a.hero.pos.distance(me))
        })
    }
    /// Мультиметр: у каждого места своё показание; иногда щупы коротят
    fn measure(&mut self, k: Work) {
        const R: [&str; 8] = ["3.30", "5.02", "0.00", "12.1", "1.80", "0L", "4.70", "0.62"];
        if self.probe.0.distance(k.at) > 1.5 { self.probe = (k.at, self.t); }
        let n = (k.at.x * 1.3).round() as i32 * 31 + (k.at.z * 1.3).round() as i32 * 17;
        self.all[k.who].hero.read = if self.t - self.probe.1 < 0.35 { "----" } else { R[n.rem_euclid(8) as usize] };
        if self.t - self.probe.1 > 1.8 && self.rand() < 0.3 / 120.0 {
            let a = &mut self.all[k.who];
            a.hero.bump(24.0); a.shock = 1.3; a.say("!!", true); self.probe.1 = self.t;
            self.fx.zap(k.at, a.hero.pos + Vec3::Y * 5.0);
        }
    }
    /// Отбойный молоток подбрасывает тех, кто стоит на плате; облакам и креслу всё равно
    fn quake(&mut self, k: Work) {
        for i in 0..self.all.len() {
            let r = self.rand();
            let a = &mut self.all[i];
            if i == k.who || !matches!(a.seat, Seat::Foot | Seat::Calling) || !a.hero.grounded() || (a.hero.pos.y - k.at.y).abs() > 14.0 || a.hero.pos.distance(k.at) > 70.0 { continue; }
            if r < 5.0 / 120.0 { a.hero.bump(8.0 + r * 200.0); a.shock = 0.7; a.say("WOA!", false); }
        }
    }
    /// Насколько сейчас трясёт камеру: только если герой сам на плате
    pub fn shake(&self) -> Vec3 {
        let Some(k) = self.work.filter(|k| k.tool == Tool::Jack && self.me().seat != Seat::Riding) else { return Vec3::ZERO };
        let a = 0.22 * (1.0 - self.me().hero.pos.distance(k.at) / 80.0).max(0.0);
        Vec3::new((self.t * 71.0).sin(), (self.t * 97.0).sin(), (self.t * 83.0).cos()) * a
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
    /// `base` — остальное живое, что отбрасывает тень
    pub fn live(&self, w: &World, hide: Option<usize>, cam: Vec3, base: Mesh) -> Live {
        let mut l = Live { lamp: self.fx.light(), wash: self.fx.wash, solid: base, ..Default::default() };
        self.draw(&mut l.solid, &mut l.glow, hide);
        self.guests.draw(&mut l.solid);
        l.shade = l.solid.i.len() as u32;
        self.fx.draw(&mut l.solid, &mut l.glow, &self.bodies(), cam);
        self.draw_props(&mut l.solid, cam); self.draw_brain(&mut l.solid, &mut l.glow, cam, hide); self.draw_jump(&mut l.solid, &mut l.glow, cam);
        self.guests.draw_glow(w, &mut l.solid, &mut l.glow, cam);
        // показание — табличкой к зрителю: над Клодом, а его глазами — над щупами
        if let Some(k) = self.work.filter(|k| k.tool == Tool::Meter) {
            let h = &self.all[k.who].hero;
            let (p, s) = if hide == Some(k.who) { (k.at + Vec3::Y * 4.2, 0.55) } else { (h.pos + Vec3::Y * 9.6, 1.1) };
            let m = facing(p, cam);
            l.solid.cube(m * Mat4::from_scale(Vec3::new(6.4, 3.1, 0.2) * s), models::hex(0x16301c), [0.2, 0.45, 0.0, 0.0]);
            models::digits(&mut l.solid, m * Mat4::from_translation(Vec3::Z * 0.2 * s), h.read, s, 0x8dff9a);
        }
        // осциллограф — окошко побольше, с графиком
        if let Some(k) = self.work.filter(|k| k.tool == Tool::Scope) {
            let (p, s) = if hide == Some(k.who) { (k.at + Vec3::Y * 5.5, 0.45) } else { (self.all[k.who].hero.pos + Vec3::Y * 15.0, 1.0) };
            scope::panel(&mut l.solid, facing(p, cam) * Mat4::from_scale(Vec3::splat(s)), scope::part(w, k.at), self.t);
        }
        for (i, a) in self.all.iter().enumerate() {
            let (word, t) = a.word;
            if t >= TALK || hide == Some(i) { continue; }
            // выскакивает с перелётом, в конце сжимается
            let k = (t / 0.18).min(1.0) - 1.0; let pop = (1.0 + 2.7 * k * k * k + 1.7 * k * k) * ((TALK - t) / 0.15).min(1.0);
            let panel = match self.work.filter(|w| w.who == i).map(|w| w.tool) { Some(Tool::Meter) => 4.2, Some(Tool::Scope) => 13.5, _ => 0.0 };
            let p = a.hero.pos + Vec3::Y * (a.hero.kind.head() + a.hero.lift() + panel);
            let s = 1.3 * (p.distance(cam) / 45.0).clamp(0.3, 5.0);                     // на экране всегда одного размера: издалека читается, вблизи не закрывает кадр
            text::bubble(&mut l.solid, facing(p, cam) * Mat4::from_scale(Vec3::splat((s * pop).max(0.01))), word);
        }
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
    pub fn at(&self, t: f32) -> Vec3 { self.pos + Vec3::Y * (t * 1.3 + self.phase).sin() * 0.4 }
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
    fn flyers_keep_out_of_the_shot() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        let (mut bad, n) = (0, 120 * 180);
        for i in 0..n {
            c.guests.yaw = PI + (i as f32 / 120.0 * 0.14).sin() * 0.6;
            if i % 900 == 0 { c.invite(1 + i / 900 % 2); }
            c.step(&w, Intent::default(), 1.0 / 120.0);
            bad += (1..3).filter(|&k| c.blocks(c.all[k].hero.pos).0 > 12.0).count();
        }
        assert!(bad * 100 < n, "{bad} из {n}");
    }
    #[test]
    fn visitor_from_behind_the_camera_goes_around_the_shot() {
        let w = world();
        for i in [1, 2] { for x in [-30.0, -8.0, 0.0, 8.0, 30.0] {
            let mut c = Cast::new(&w); c.auto = true; c.guests.yaw = PI; c.all[0].hero.pos = Vec3::ZERO;
            c.all[i].mount.as_mut().unwrap().pos = Vec3::new(x, 40.0, 50.0); c.all[i].away = 99.0; c.invite(i);
            let eye = Vec3::new(0.0, 33.0, 28.0); let look = (Vec3::Y * 4.5 - eye).normalize();
            let mut near = f32::MAX;
            for _ in 0..600 {
                c.all[0].order = None; c.step(&w, Intent::default(), 1.0 / 120.0);
                let d = c.all[i].hero.pos - eye;
                // в кадре и ближе, чем Клод
                let k = d.dot(look); if k > 2.0 && d.x.abs() < k * 0.7 { near = near.min(k); }
            }
            assert!(near > 24.0, "герой {i} от {x}: {near}");
            let me = c.all[0].hero.pos; assert!(c.all[i].hero.pos.distance(me) < 34.0, "герой {i} от {x}: не долетел, {}", c.all[i].hero.pos - me);
        }}
    }
    /// Завис над самым Клодом, и даже «держит» взгляд на детали — всё равно уходит из-под взгляда камеры
    #[test]
    fn chair_does_not_hang_over_clawd() {
        let w = world();
        for x in [-3.0, 0.5, 4.0] { for z in [0.0, 5.0, 10.0] {
            let mut c = Cast::new(&w); c.auto = true; c.guests.yaw = PI; c.all[0].hero.pos = Vec3::ZERO;
            let eye = Vec3::new(0.0, 32.0, 28.0);
            c.all[2].mount.as_mut().unwrap().pos = Vec3::new(x, 10.0 + z, z);
            assert!(c.shaded(eye) > 0.15);
            for _ in 0..180 { c.props.beam = Some(crate::brain::Beam { to: Vec3::new(10.0, 0.0, 0.0), k: 1.0, left: 9.0 }); c.all[0].hero.pos = Vec3::ZERO; c.step(&w, Intent::default(), 1.0 / 120.0); }
            assert!(c.shaded(eye) < 0.1, "{x} {z}: {}", c.shaded(eye));
        }}
    }
    #[test]
    fn never_stays_among_the_pins() {
        let w = crate::hero::tests::pins();
        let at = Vec3::new(-2.6 + 2.6 * 2.0 - 2.6, 5.2, 0.0) + Vec3::X * 2.6;
        assert!(!w.tight(at) && w.among(at) && !w.among(Vec3::new(0.0, 0.0, 9.0)) && !w.among(Vec3::new(30.0, 0.0, 0.0)));
        let mut c = Cast::new(&w); c.auto = true; c.guests.yaw = PI;
        c.all[0].hero.pos = at;
        go(&mut c, &w, 1.2, Intent::default());
        assert!(!w.among(c.all[0].hero.pos) && c.all[0].hero.pos.y < 1.0, "{}", c.all[0].hero.pos);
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
            // в тёмных очках смотрит, без очков отворачивается
            if a.cool == Some(true) { assert!(f.dot(d) < -0.8 && !a.hero.squint && a.hero.shades > 0.9, "{:?} в очках не смотрит", a.hero.kind); }
            else { assert!(f.dot(d) > 0.8 && a.hero.squint && a.hero.shades < 0.1, "{:?} не отвернулся", a.hero.kind); }
        }
        assert!(c.fx.wash > 0.9);
        go(&mut c, &w, 1.0, Intent::default());
        assert!(c.work.is_none() && !c.all[1].hero.squint);
        go(&mut c, &w, 2.0, Intent::default());
        assert!(c.fx.wash == 0.0 && c.all.iter().all(|a| a.hero.shades == 0.0));
    }
    #[test]
    fn cloud_keeps_its_way_when_the_rider_turns_from_the_arc() {
        let w = world(); let (mut c, mut calm) = (Cast::new(&w), Cast::new(&w));
        let mut turned = 0.0f32;
        for _ in 0..8 {
            for a in &mut c.all[1..] { if a.cool.is_some() { a.cool = Some(false); } }      // очки надеть не успели
            go(&mut c, &w, 0.5, Intent { tool: Some(Tool::Weld), ..Default::default() }); go(&mut calm, &w, 0.5, Intent::default());
            for (a, b) in c.all[1..].iter().zip(&calm.all[1..]) {
                let (m, n) = (a.mount.as_ref().unwrap(), b.mount.as_ref().unwrap());
                assert!(m.pos.distance(n.pos) < 0.01 && turn(0.0, m.yaw - n.yaw, 1.0).abs() < 0.01, "{:?}: облако свернуло", a.hero.kind);
                turned = turned.max(turn(0.0, a.hero.face - m.yaw, 1.0).abs());
            }
        }
        assert!(turned > 2.0, "никто не повернулся: {turned}");
        go(&mut c, &w, 4.0, Intent::default());
        for a in &c.all[1..] { assert!(turn(0.0, a.hero.face - a.mount.as_ref().unwrap().yaw, 1.0).abs() < 0.05, "{:?} не повернулся обратно", a.hero.kind); }
    }
    #[test]
    fn wipes_the_board_walking() {
        let w = world(); let mut c = Cast::new(&w); c.auto = true;
        let to = Vec3::new(-30.0, 0.0, -30.0);
        c.all[0].order = Some(crate::act::Order::new((to, to - Vec3::Z * 6.0), Some(Tool::Wipe), 2.4));
        let (mut path, mut last, mut t) = (0.0, None, 0.0);
        while c.all[0].order.is_some() && t < 10.0 {
            c.step(&w, Intent::default(), 1.0 / 120.0); t += 1.0 / 120.0;
            if c.work.is_some_and(|k| k.tool == Tool::Wipe) { let p = c.all[0].hero.pos; if let Some(q) = last { path += p.distance(q); } last = Some(p); }
        }
        assert!(path > 4.0 && t < 10.0 && c.all[0].hero.pos.distance(to) < 8.0, "{path} {t}");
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
    fn jackhammer_lifts_clawd_and_shakes_only_the_board() {
        let w = world(); let mut c = Cast::new(&w);
        c.all[1].seat = Seat::Foot; c.all[1].hero.pos = Vec3::new(-20.0, 0.0, -20.0);
        let (mut hop, mut sky) = (0.0f32, 0.0f32);
        for _ in 0..480 {
            c.step(&w, Intent { tool: Some(Tool::Jack), ..Default::default() }, 1.0 / 120.0);
            if c.all[1].seat == Seat::Foot { hop = hop.max(c.all[1].hero.pos.y); }
            sky = sky.max(c.all[2].mount.as_ref().unwrap().vel.length()); assert!(!c.all[2].hero.scared);
        }
        assert!(c.me().hero.lift() > 18.0 && hop > 0.4, "{} {hop}", c.me().hero.lift());
        assert!(sky < 31.0 && c.shake().length() > 0.0);
        go(&mut c, &w, 2.0, Intent::default()); assert_eq!(c.me().hero.lift(), 0.0); assert_eq!(c.shake(), Vec3::ZERO);
    }
    #[test]
    fn foam_reaches_a_flyer() {
        let w = world(); let mut c = Cast::new(&w); let mut hit = false;
        for _ in 0..480 {
            let d = c.nearest(0).unwrap() - c.all[0].hero.pos; c.all[0].hero.face = d.x.atan2(d.z);
            c.step(&w, Intent { tool: Some(Tool::Ext), ..Default::default() }, 1.0 / 120.0); hit |= c.all[1..].iter().any(|a| a.hero.scared);
        }
        assert!(hit);
    }
    #[test]
    fn foam_goes_to_the_one_in_front() {
        let w = world(); let mut c = Cast::new(&w);
        c.all[0].hero.pos = Vec3::new(0.0, 0.0, -40.0); c.all[0].hero.face = 0.0;
        c.all[1].mount.as_mut().unwrap().pos = Vec3::new(0.0, 20.0, -65.0);      // ближе, но за спиной
        c.all[2].mount.as_mut().unwrap().pos = Vec3::new(0.0, 20.0, 0.0);
        go(&mut c, &w, 0.4, Intent { tool: Some(Tool::Ext), ..Default::default() });
        assert!(c.work.unwrap().aim.is_some_and(|a| a.z > -20.0));
        go(&mut c, &w, 1.2, Intent { tool: Some(Tool::Ext), ..Default::default() });
        assert!(c.all[2].word.0 == "WOA!" && c.all[1].word.0.is_empty());
    }
    #[test]
    fn words_come_from_what_happens() {
        let w = world(); let mut c = Cast::new(&w); c.next(); c.next();
        c.fx.ignite(Vec3::new(-20.0, 0.0, -30.0));
        let (mut words, mut octo) = (vec![], false);
        for _ in 0..1800 { c.step(&w, Intent::default(), 1.0 / 120.0); octo |= c.all[1].word.1 < TALK; if c.all[0].word.1 == 0.0 { words.push(c.all[0].word.0); } }
        assert!(words.contains(&"OK!") && !octo, "{words:?}");
        // в облачке что-то есть, и потом оно пропадает
        let n = |c: &Cast| c.live(&w, None, Vec3::new(0.0, 40.0, 90.0), Mesh::default()).solid.i.len();
        c.fx = Fx::new(); c.all[0].word = ("WOA!", 0.5); let a = n(&c); c.all[0].word.1 = 9.0; assert!(a > n(&c) + 1000);
    }
    #[test]
    fn idle_clawd_puts_the_fire_out() {
        let w = world(); let mut c = Cast::new(&w); c.next();
        c.fx.ignite(Vec3::new(-20.0, 0.0, -30.0));
        go(&mut c, &w, 14.0, Intent::default());
        assert!(c.fx.fire(Vec3::ZERO).is_none(), "сам бы горел 25 с");
    }
    #[test]
    fn meter_shows_and_sometimes_zaps() {
        let w = world(); let mut c = Cast::new(&w); let (mut read, mut zap) = (false, false);
        for _ in 0..3600 { c.step(&w, Intent { tool: Some(Tool::Meter), ..Default::default() }, 1.0 / 120.0); read |= c.me().hero.read != "----"; zap |= c.me().shock > 0.0; }
        assert!(read && zap);
    }
    #[test]
    fn idle_clawd_stays_on_the_board() {
        let w = world(); let mut c = Cast::new(&w); c.next();
        for _ in 0..60 { go(&mut c, &w, 1.0, Intent::default()); assert!(c.all[0].hero.pos.y > -0.5, "{}", c.all[0].hero.pos); }
    }
}
