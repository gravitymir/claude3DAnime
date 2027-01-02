//! Три поломки на плате: найти деталь в лесу, принести, припаять — и поляна оживает.
use crate::{act::ease, cast::Cast, fx::halo, gpu::Mood, hud::Caption, land::{loft, Land}, models::{hex, Tool, REACH}, story::Lang, world::{Mesh, Vertex, World}};
use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::TAU;

pub const COUNT: usize = 3;
/// Сколько секунд держать паяльник
const SOLDER: f32 = 2.2;
/// Ручей добегает до озера, озеро наполняется, трава начинает зеленеть
const FLOW: f32 = 4.0;
const FULL: f32 = 10.5;
const GREEN: f32 = 5.0;
/// После починки фонарей: сумерки, ночь, рассвет, день — и снова
const DUSK: f32 = 6.0;
const NIGHT: f32 = 60.0;
const DAY: f32 = 150.0;

struct Fault { part: String, at: Vec3, lo: Vec3, hi: Vec3, item: Vec3 }

pub struct Quest { faults: Vec<Fault>, pub now: usize, pub held: bool, solder: f32, since: [f32; COUNT], t: f32, pub lang: Lang }

/// Куда камере посмотреть после починки: откуда, куда и сколько секунд
#[derive(Clone)]
pub struct Show { pub eye: Vec3, pub to: Vec3, pub sec: f32 }

fn flat(a: Vec3, b: Vec3) -> f32 { Vec2::new(a.x - b.x, a.z - b.z).length() }

impl Quest {
    /// `None` — чинить негде: нет поляны или на плате мало деталей
    pub fn new(w: &World, lang: Lang) -> Option<Quest> {
        let l = w.land.as_ref()?;
        let from = w.center();
        // чинить только там, куда Клод дойдёт от мостика (обычных прыжков хватает)
        let path = w.walkable(l.ramp.map_or(from, |r| r.0));
        let near = |p: Vec3| { let c = World::cell_of(p); path.is_empty() || (-1..=1).any(|i| (-1..=1).any(|k| path.contains(&(c.0 + i, c.1 + k)))) };
        let mut faults: Vec<Fault> = vec![];
        let items = [Vec3::new(l.lake.x, 0.0, l.lake.y), l.near_spring(), l.near_mill()];
        for (kinds, item) in [["Q", "J", "U"], ["U", "D", "C"], ["BZ", "SW", "D"]].into_iter().zip(items) {
            let good = |p: &str, gap: f32| {
                let (lo, hi) = w.parts[p]; let at = ((lo + hi) * 0.5).with_y(hi.y);
                (faults.iter().all(|f| f.part != p && f.at.distance(at) > gap) && w.beside(p, from, REACH).is_some_and(|s| near(s.0))).then_some(Fault { part: p.into(), at, lo, hi, item: item.with_y(l.height(item.x, item.z)) })
            };
            let mut found = None;
            for k in kinds { found = found.or_else(|| w.parts.keys().filter(|p| p.starts_with(k)).find_map(|p| good(p, 25.0))); }
            let f = found.or_else(|| w.parts.keys().find_map(|p| good(p, 12.0))).or_else(|| w.parts.keys().find_map(|p| good(p, 0.0)))?;
            faults.push(f);
        }
        Some(Quest { faults, now: 0, held: false, solder: 0.0, since: [0.0; COUNT], t: 0.0, lang })
    }
    pub fn list(&self) -> String { self.faults.iter().map(|f| f.part.as_str()).collect::<Vec<_>>().join(", ") }
    /// Уже починено `n`, последнее — `sec` секунд назад
    pub fn skip(&mut self, n: usize, sec: f32) {
        self.now = n.min(COUNT);
        for i in 0..self.now { self.since[i] = if i + 1 == self.now { sec } else if i == 1 { DUSK + NIGHT + DUSK * 2.0 } else { 500.0 }; }
    }
    pub fn show(&self, w: &World, i: usize) -> Option<Show> {
        let l = w.land.as_ref()?; let c = w.center();
        let view = |to: Vec3, d: Vec3, far: f32, up: f32, sec| Show { eye: to + d.with_y(0.0).normalize_or(Vec3::Z) * far + Vec3::Y * up, to, sec };
        Some(match i {
            0 => { let k = Vec3::new(l.lake.x, w.table, l.lake.y); let s = l.spring(); let to = k.lerp(s, 0.3); view(to, c - k, 125.0, 95.0, 12.5) }
            1 => view(c, Vec3::new(0.6, 0.0, 0.8), 150.0, 62.0, 9.5),
            _ => view(l.mill.0 - Vec3::Y * 6.0, l.mill.1, 78.0, 14.0, 7.5),
        })
    }

    /// Вернёт, что показать, если только что починили
    pub fn step(&mut self, w: &mut World, cast: &mut Cast, dt: f32) -> Option<Show> {
        self.t += dt;
        for i in 0..self.now { self.since[i] += dt; }
        if let Some(l) = &mut w.land { l.water = self.water(l); }
        let f = self.faults.get(self.now)?;
        let ru = self.lang == Lang::Ru;
        if !self.held {
            let a = &mut cast.all[0];
            if flat(a.hero.pos, f.item) < 5.0 && (a.hero.pos.y - f.item.y).abs() < 8.0 { self.held = true; a.say(if ru { "НАШЁЛ!" } else { "GOT IT!" }, true); }
            return None;
        }
        let near = |p: Vec3| { let q = p.clamp(f.lo, f.hi); flat(p, q) < 3.5 };
        if cast.work.is_some_and(|k| k.tool == Tool::Solder && near(k.at)) { self.solder += dt; }
        if self.solder < SOLDER { return None; }
        let a = &mut cast.all[0]; a.say(if ru { "ГОТОВО!" } else { "FIXED!" }, true); a.cheer = 2;
        (self.held, self.solder) = (false, 0.0); self.since[self.now] = 0.0; self.now += 1;
        self.show(w, self.now - 1)
    }

    fn done(&self, i: usize) -> Option<f32> { (i < self.now).then(|| self.since[i]) }
    fn water(&self, l: &Land) -> f32 { let dry = l.full - 15.0; self.done(0).map_or(dry, |s| dry + (l.full - dry) * ease((s - FLOW + 0.5) / (FULL - FLOW))) }
    /// Какую часть ручья уже прошла вода
    pub fn flow(&self) -> f32 { self.done(0).map_or(0.0, |s| (s / FLOW).min(1.0)) }
    pub fn night(&self) -> f32 {
        let Some(s) = self.done(1).map(|s| s - 2.5).filter(|s| *s > 0.0) else { return 0.0 };
        let s = s % (NIGHT + DAY + DUSK * 2.0);
        ease(s / DUSK) * (1.0 - ease((s - DUSK - NIGHT) / DUSK))
    }
    fn lit(&self, i: usize) -> bool { self.done(1).is_some_and(|s| s > 1.5 + i as f32 * 0.5 && (s < 9.0 || self.night() > 0.12)) }
    pub fn mood(&self, l: &Land) -> Mood {
        let mut m = Mood { lake: l.lake, green: self.done(0).map_or(0.0, |s| ((s - GREEN) * 55.0).clamp(0.0, 1500.0)), night: self.night(), lamps: [[0.0; 4]; 8] };
        for (i, p) in l.lamps.iter().enumerate().take(8) { if self.lit(i) { m.lamps[i] = p.extend(0.25 + 0.75 * m.night).into(); } }
        m
    }

    /// Подсказка внизу экрана
    pub fn caption(&self, clawd: Vec3) -> Option<Caption> {
        let ru = self.lang == Lang::Ru; let say = |r: &str, e: &str| if ru { r.to_string() } else { e.to_string() };
        const COLOR: [[u8; 3]; COUNT] = [[92, 200, 245], [255, 206, 92], [160, 225, 120]];
        let name = |i: usize| match i { 0 => say("НАСОС", "PUMP"), 1 => say("ФОНАРИ", "LIGHTS"), _ => say("МОТОР", "MOTOR") };
        // что изменилось — несколько секунд после починки
        if let Some(i) = self.now.checked_sub(1).filter(|&i| self.since[i] < if i + 1 == COUNT { 14.0 } else { 12.5 }) {
            let text = match i {
                0 => say("Насос заработал: ручей побежал, озеро наполняется, трава зеленеет.", "The pump works again: the stream runs, the lake fills and the grass turns green."),
                1 => say("Питание есть: фонари горят. Теперь ночь не страшна, а утром снова будет день.", "Power is back and the lanterns glow. Night is no longer scary, and morning will come."),
                _ => say("Мотор крутится: мельница работает, птицы вернулись. Поляна ожила!", "The motor turns: the mill works and the birds are back. The meadow is alive!"),
            };
            return Some(Caption { head: name(i), color: COLOR[i], meta: say("починено", "fixed"), text });
        }
        let f = self.faults.get(self.now)?; let i = self.now; let p = &f.part;
        let steps = |to: Vec3| (flat(clawd, to) / 30.0).round() as i32 * 10;
        let text = if self.held { say(&format!("Деталь у Клода. Отнеси её на плату к {p}, встань лицом к месту и держи 3 — припаять."), &format!("Clawd has the part. Take it to {p} on the board, face the spot and hold 3 to solder.")) } else {
            match i {
                0 => say(&format!("Озеро высохло, трава пожелтела: на плате сгорела {p}. Новая деталь лежит на дне озера, под столбом света."), &format!("The lake is dry and the grass is yellow: {p} burned out on the board. A new part lies on the lake bed, under the beam of light.")),
                1 => say(&format!("Фонари не горят: нет питания, сгорела {p}. Новая деталь — у истока ручья, под столбом света."), &format!("The lanterns are dark: no power, {p} burned out. A new part is at the source of the stream, under the beam of light.")),
                _ => say(&format!("Мельница стоит: сломалась {p}. Новая деталь — у мельницы, под столбом света."), &format!("The mill stands still: {p} is broken. A new part is by the mill, under the beam of light.")),
            }
        };
        let to = if self.held { f.at } else { f.item };
        let meta = say(&format!("{} из {COUNT} · шагов: {}", i + 1, steps(to)), &format!("{} of {COUNT} · steps: {}", i + 1, steps(to)));
        Some(Caption { head: name(i), color: COLOR[i], meta, text })
    }

    pub fn draw(&self, w: &World, clawd: Vec3, o: &mut Mesh, glow: &mut Mesh, cam: Vec3) {
        let Some(l) = &w.land else { return }; let t = self.t;
        if let Some(f) = self.faults.get(self.now) {
            // сгоревшая деталь мигает и дымит
            let k = 0.5 + 0.5 * (t * 6.0).sin();
            halo(glow, f.at + Vec3::Y * 0.6, 4.5, Vec3::new(1.0, 0.12, 0.05) * (0.25 + 0.6 * k), cam);
            for i in 0..6 {
                let a = (t * 0.35 + i as f32 / 6.0).fract(); let s = (0.5 + a * 1.5) * (1.0 - a).sqrt();
                let p = f.at + Vec3::new((i as f32 * 2.1 + t).sin() * a * 1.5 + a * 2.0, a * 11.0, (i as f32 * 3.7).cos() * a * 1.5);
                o.cube(Mat4::from_translation(p) * Mat4::from_rotation_y(i as f32 + t) * Mat4::from_scale(Vec3::splat(s)), hex(0x4a4a50), [0.0, 1.0, 0.0, 0.0]);
            }
            let spin = Mat4::from_rotation_y(t * 1.6); let bob = (t * 2.4).sin() * 0.4;
            if self.held {
                chip(o, Mat4::from_translation(clawd + Vec3::Y * (9.0 + bob)) * spin);
                beam(glow, f.at, 60.0, 1.6, Vec3::new(1.0, 0.55, 0.12) * 0.7, cam);
                let m = Mat4::from_translation(f.at + Vec3::Y * (13.0 + bob * 2.5)) * spin;
                let sq = |r: f32, y: f32| (0..4).map(|i| { let a = i as f32 * TAU / 4.0; Vec3::new(a.cos() * r, y, a.sin() * r) }).collect::<Vec<_>>();
                loft(o, m, &[sq(0.05, -2.2), sq(1.6, 0.4), sq(0.05, 1.2)], [0.0, 0.5, 0.35, 0.0], |_, _| hex(0xffb02e));
                if self.solder > 0.0 { halo(glow, f.at + Vec3::Y * 1.0, 3.0 + 6.0 * self.solder / SOLDER, Vec3::new(1.0, 0.7, 0.25) * 0.8, cam); }
            } else {
                chip(o, Mat4::from_translation(f.item + Vec3::Y * (3.0 + bob)) * spin);
                beam(glow, f.item - Vec3::Y, 95.0, 2.6, Vec3::new(0.25, 0.75, 1.0) * 0.75, cam);
            }
        }
        for (i, p) in l.lamps.iter().enumerate() {
            let on = self.lit(i);
            let m = Mat4::from_translation(*p) * Mat4::from_scale(Vec3::new(1.5, 1.9, 1.5));
            o.cube(m, if on { hex(0xffd98a) } else { hex(0x59605f) }, [0.0, 0.4, if on { 2.2 } else { 0.0 }, 0.0]);
            if on { halo(glow, *p, 3.6 + 1.6 * self.night(), Vec3::new(1.0, 0.62, 0.22) * (0.2 + 0.3 * self.night()), cam); }
        }
        // светлячки
        let night = self.night();
        if night > 0.3 { for i in 0..46 {
            let a = i as f32 * 2.4; let base = if i % 2 == 0 { l.lake + Vec2::from_angle(a) * l.shore * (1.15 + (i % 7) as f32 * 0.06) } else { l.center + Vec2::from_angle(a) * (110.0 + (i * 37 % 60) as f32) };
            let p = base + Vec2::new((t * 0.5 + a).sin(), (t * 0.37 + a * 2.0).cos()) * 5.0;
            let y = l.height(p.x, p.y).max(l.water) + 3.5 + (t * 0.8 + a).sin() * 1.8;
            let k = ((t * 1.3 + a * 5.0).sin() * 0.5 + 0.5) * (night - 0.3);
            halo(glow, Vec3::new(p.x, y, p.y), 0.8, Vec3::new(0.75, 1.0, 0.25) * k * 1.6, cam);
        }}
        l.sails(o, self.done(2).map_or(0.4, |s| { let r = 0.9; 0.4 + if s < 4.0 { r * s * s / 8.0 } else { r * (s - 2.0) } }));
        if let Some(s) = self.done(2).filter(|_| night < 0.7) { for i in 0..9 { bird(o, l, i, s, t); } }
    }
}

/// Новая микросхема с ножками
fn chip(o: &mut Mesh, m: Mat4) {
    let put = |o: &mut Mesh, p: Vec3, s: Vec3, c, mat| o.cube(m * Mat4::from_translation(p) * Mat4::from_scale(s), hex(c), mat);
    put(o, Vec3::ZERO, Vec3::new(3.2, 1.0, 2.4), 0x24262c, [0.0, 0.5, 0.05, 0.0]);
    put(o, Vec3::new(-1.1, 0.52, 0.7), Vec3::new(0.4, 0.06, 0.4), 0xe8e8e8, [0.0, 0.6, 0.2, 0.0]);
    for i in 0..3 { for s in [-1.0f32, 1.0] { put(o, Vec3::new((i as f32 - 1.0) * 1.05, -0.4, s * 1.5), Vec3::new(0.42, 0.25, 0.9), 0xd8dade, [0.9, 0.3, 0.1, 0.0]); } }
}
/// Столб света: виден издалека, кверху тает
fn beam(o: &mut Mesh, p: Vec3, h: f32, r: f32, c: Vec3, cam: Vec3) {
    let side = Vec3::Y.cross(cam - p).normalize_or(Vec3::X) * r; let i = o.v.len() as u32;
    for (a, b) in [(-1.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (-1.0, 1.0)] {
        o.v.push(Vertex { pos: (p + side * a + Vec3::Y * h * b).into(), nrm: [0.0, 1.0, 0.0], uv: [a, b], col: [c.x, c.y, c.z, 1.0], mat: [0.0; 4] });
    }
    o.i.extend([0, 1, 2, 0, 2, 3].map(|k| i + k));
}
/// Птица: клин из треугольников, машет крыльями; прилетают издалека и кружат между мельницей и озером
fn bird(o: &mut Mesh, l: &Land, i: usize, s: f32, t: f32) {
    let k = i as f32; let r = (62.0 + (k * 1.7).sin() * 14.0) * (1.0 + 5.0 * (-s * 0.6).exp());
    let at = |t: f32| { let a = t * 0.28 + k * 0.17 + (i % 2) as f32 * 0.09; let m = l.mill.0;
        Vec3::new((m.x + l.lake.x) * 0.5 + a.cos() * r * 1.3, m.y + 22.0 + (t * 0.5 + k).sin() * 4.0 + (i % 3) as f32 * 3.0, (m.z + l.lake.y) * 0.5 + a.sin() * r) };
    let p = at(t); let d = at(t + 0.1) - p;
    let m = Mat4::from_translation(p) * Mat4::from_rotation_y(d.x.atan2(d.z)) * Mat4::from_rotation_z(-0.25) * Mat4::from_scale(Vec3::splat(1.5));
    let sq = |z: f32, r: f32| vec![Vec3::new(0.0, r, z), Vec3::new(r, 0.0, z), Vec3::new(0.0, -r, z), Vec3::new(-r, 0.0, z)];
    const M: [f32; 4] = [0.0, 0.9, 0.05, 0.0];
    loft(o, m, &[sq(-2.0, 0.12), sq(-0.3, 0.55), sq(1.0, 0.42), sq(1.7, 0.05)], M, |n, _| if n.y < 0.0 { hex(0xf4f4f0) } else { hex(0x5a7ea6) });
    let flap = (t * 9.0 + k * 1.3).sin() * 0.7;
    for s in [-1.0f32, 1.0] {
        let q = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(s * x, y, z));
        let (a, b, c, e) = (q(0.3, 0.1, 0.8), q(0.3, 0.1, -0.7), q(2.0, 0.1 + flap * 1.5, 0.1), q(3.4, 0.1 + flap * 1.9, -0.9));
        for t in [[a, c, b], [b, c, e]] { let t = if s > 0.0 { t } else { [t[0], t[2], t[1]] }; o.tri(t[0], t[1], t[2], hex(0x486c95), M); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hero::{tests::{meadow, world}, Intent}, wild::Wild};
    const DT: f32 = 1.0 / 120.0;

    fn run(q: &mut Quest, w: &mut World, c: &mut Cast, sec: f32, i: Intent) -> bool {
        let mut shown = false;
        for _ in 0..(sec * 120.0) as u32 { c.step(w, i, DT); shown |= q.step(w, c, DT).is_some(); }
        shown
    }
    fn stand(c: &mut Cast, w: &World, p: Vec3, face: Vec3) { let h = &mut c.all[0].hero; h.pos = p.with_y(w.floor(p.x, p.z, 1.4, f32::MAX)); let d = face - p; h.face = d.x.atan2(d.z); }

    #[test]
    fn three_repairs_bring_the_meadow_to_life() {
        let mut w = meadow(); let mut c = Cast::new(&w); let mut q = Quest::new(&w, Lang::Ru).unwrap();
        run(&mut q, &mut w, &mut c, 0.1, Intent::default());
        let l = w.land.as_ref().unwrap(); assert!(!l.wet(l.lake.x, l.lake.y), "сначала озеро сухое");
        let solder = Intent { tool: Some(Tool::Solder), ..Default::default() };
        for i in 0..COUNT {
            let (part, item) = (q.faults[i].part.clone(), q.faults[i].item);
            let (at, face) = w.beside(&part, w.center(), REACH).unwrap();
            stand(&mut c, &w, at, face);
            assert!(!run(&mut q, &mut w, &mut c, 4.0, solder) && q.now == i, "без детали не чинится");
            stand(&mut c, &w, item, face); run(&mut q, &mut w, &mut c, 0.2, Intent::default()); assert!(q.held, "{i}");
            stand(&mut c, &w, at + Vec3::Y, face); run(&mut q, &mut w, &mut c, 0.5, Intent::default());
            stand(&mut c, &w, at, face);
            assert!(run(&mut q, &mut w, &mut c, 4.0, solder) && q.now == i + 1, "{i} не починилось");
            run(&mut q, &mut w, &mut c, 13.0, Intent::default());
            let l = w.land.as_ref().unwrap(); let m = q.mood(l);
            assert!(l.wet(l.lake.x, l.lake.y) && (l.water - l.full).abs() < 0.01 && m.green > 100.0);
            assert_eq!(m.lamps.iter().any(|p| p[3] > 0.0), i > 0);
            if i == 1 { assert!(m.night > 0.9); }
        }
        assert!(q.caption(Vec3::ZERO).is_none() || q.since[2] < 14.0);
    }
    #[test]
    fn parts_lie_where_clawd_can_walk() {
        let w = meadow(); let q = Quest::new(&w, Lang::En).unwrap();
        for f in &q.faults { assert!(!w.wall(f.item.x, f.item.z, 2.6, f.item.y + 0.9), "{}: {}", f.part, f.item); }
        let parts: std::collections::BTreeSet<_> = q.faults.iter().map(|f| &f.part).collect(); assert_eq!(parts.len(), COUNT);
        assert!(Quest::new(&world(), Lang::Ru).is_none());
    }
    #[test]
    fn clawd_climbs_out_of_the_dry_lake() {
        let mut w = meadow(); let mut c = Cast::new(&w); let mut q = Quest::new(&w, Lang::Ru).unwrap();
        let item = q.faults[0].item; let l = w.land.as_ref().unwrap(); let u = (Vec2::new(l.ramp.unwrap().1.x, l.ramp.unwrap().1.z) - l.lake).normalize(); let shore = l.shore;
        run(&mut q, &mut w, &mut c, 0.1, Intent::default()); stand(&mut c, &w, item, item + Vec3::X);
        run(&mut q, &mut w, &mut c, 6.0, Intent { dir: u, run: true, ..Default::default() });
        assert!(q.held && flat(c.all[0].hero.pos, item) > shore, "{}", c.all[0].hero.pos);
    }
    /// Кратчайший путь по клеткам 1,5: по плате — где можно пройти, по траве — где не стена
    fn route(w: &World, from: Vec3, to: Vec3, board: &std::collections::HashSet<(i32, i32)>) -> Vec<Vec2> {
        let l = w.land.as_ref().unwrap(); let (a, b) = (World::cell_of(from), World::cell_of(to));
        let ramp = |p: Vec2, side: f32, end: f32| { let (t, e) = l.ramp.unwrap(); let d = (e - t).with_y(0.0); let q = Vec3::new(p.x, 0.0, p.y) - t.with_y(0.0); let k = q.dot(d) / d.length_squared(); k > -0.2 && k < end && (q - d * k).length() < side };
        let ok = |c: (i32, i32)| { let p = Vec2::new(c.0 as f32, c.1 as f32) * 1.5; board.contains(&c) || ramp(p, 3.0, 1.2) || (!ramp(p, 8.5, 1.0) && !w.board_near(Vec3::new(p.x, 0.0, p.y), 4.0) && !l.wall(p.x, p.y, 2.7, l.height(p.x, p.y) + 0.9)) };
        let mut prev = std::collections::HashMap::from([(a, a)]); let mut q = std::collections::VecDeque::from([a]);
        while let Some(c) = q.pop_front() {
            if (c.0 - b.0).abs() <= 1 && (c.1 - b.1).abs() <= 1 {
                let mut v = vec![Vec2::new(to.x, to.z)]; let mut c = c; while prev[&c] != c { v.push(Vec2::new(c.0 as f32, c.1 as f32) * 1.5); c = prev[&c]; } v.reverse(); return v;
            }
            for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] { let n = (c.0 + d.0, c.1 + d.1); if n.0.abs() < 260 && n.1.abs() < 260 && !prev.contains_key(&n) && ok(n) { prev.insert(n, c); q.push_back(n); } }
        }
        panic!("нет пути {from} → {to}")
    }
    /// Вся игра на настоящей плате: ходьба и обычные прыжки. Нет файла платы — проверять нечего.
    #[test]
    fn real_board_can_be_played_to_the_end() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(); let file = crate::default_board(root);
        if !file.is_file() { return; }
        let mut w = crate::open_world(&file, true).unwrap(); let mut c = Cast::new(&w); let mut q = Quest::new(&w, Lang::Ru).expect("есть что чинить");
        let board = w.walkable(w.land.as_ref().unwrap().ramp.unwrap().0);
        let top = w.land.as_ref().unwrap().ramp.unwrap().0; stand(&mut c, &w, top, top + Vec3::X);
        let solder = Intent { tool: Some(Tool::Solder), ..Default::default() };
        for i in 0..COUNT {
            let (spot, face) = w.beside(&q.faults[i].part.clone(), w.center(), REACH).unwrap();
            for to in [q.faults[i].item, spot] {
                let from = c.all[0].hero.pos; let path = route(&w, from, to, &board); let (mut k, mut t) = (0, 0);
                while k < path.len() {
                    let p = c.all[0].hero.pos; let me = Vec2::new(p.x, p.z);
                    if me.distance(path[k]) < 1.2 { k += 1; continue; }
                    let d = (path[k] - me).normalize();
                    let jump = c.all[0].hero.grounded() && w.board_near(p, 0.0) && [0.1, 0.5, 1.0, 2.0].iter().any(|s| { let a = me + d * *s; w.wall(a.x, a.y, 2.6, p.y + 0.9) });
                    run(&mut q, &mut w, &mut c, 1.01 / 120.0, Intent { dir: d, jump, ..Default::default() });
                    t += 1; assert!(t < 120 * 120, "{i}: застрял у {p}, шёл к {}", path[k]);
                }
            }
            assert!(q.held, "{i}: детали нет"); let p = c.all[0].hero.pos; let d = face - p; c.all[0].hero.face = d.x.atan2(d.z);
            assert!(run(&mut q, &mut w, &mut c, 4.0, solder), "{i}: не припаялось у {p}"); run(&mut q, &mut w, &mut c, 3.0, Intent::default());
        }
        assert_eq!(q.now, COUNT);
    }
    #[test]
    fn day_follows_night() {
        let w = meadow(); let mut q = Quest::new(&w, Lang::Ru).unwrap(); assert_eq!(q.night(), 0.0);
        q.now = 2; let mut seen = (0, 0);
        for s in 0..500 { q.since[1] = s as f32; let n = q.night(); assert!((0.0..=1.0).contains(&n)); if n > 0.99 { seen.0 += 1 } if n < 0.01 { seen.1 += 1 } }
        assert!(seen.0 > 90 && seen.1 > 200, "{seen:?}");
        assert_eq!(Wild::new(&w).all.len(), 4);
    }
}
