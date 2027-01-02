//! Пульт ленты в окне: пауза, шкала времени, скорость. Сцена назад не отматывается, поэтому отдельный поток проживает
//! всю ленту вперёд без рисования и раз в несколько секунд запоминает её состояние; переход — ближайший снимок и
//! честная досчётка до нужного места.
use crate::{camera::Camera, cast::Cast, hud::Bar, story::{Kind, Mark}, wild::Wild, Sim, DT};
use std::sync::mpsc::{channel, Receiver};

/// Как часто запоминать, секунд
const EVERY: f32 = 3.0;
pub const SPEEDS: [f32; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];
/// Сколько пульт виден после движения мыши
const SHOWN: f32 = 2.5;

/// Всё, что меняется по ходу ленты; сама плата — по имени, её читаем с диска
pub struct Snap { pub t: f32, mark: Mark, cast: Cast, cam: Camera, wild: Wild, time: f32, board: String }
impl Snap {
    pub fn of(s: &Sim) -> Snap {
        let story = s.story.as_ref().expect("пульт бывает только у ленты");
        Snap { t: story.time(), mark: story.mark(), cast: s.cast.clone(), cam: s.cam.clone(), wild: s.wild.clone(), time: s.time, board: s.board.clone() }
    }
    /// Вернуть сцену в это место; плата к этому времени уже нужная. Выбранные герой, вид и отдаление остаются.
    pub fn put(&self, s: &mut Sim) {
        let active = s.cast.active;
        (s.cast, s.wild, s.time, s.board) = (self.cast.clone(), self.wild.clone(), self.time, self.board.clone());
        s.cast.active = active;
        if active == self.cast.active && s.cam.mode == self.cam.mode { let d = s.cam.dist; s.cam = self.cam.clone(); s.cam.dist = d; }
        (s.acc, s.hands, s.jump) = (0.0, 0.0, false);
        if let Some(t) = &mut s.story { t.back(&self.mark); }
    }
}

enum News { Snap(Box<Snap>), Commit(f32), End(f32) }

pub struct Player {
    snaps: Vec<Snap>, news: Receiver<News>, commits: Vec<f32>, pub end: Option<f32>,
    pub paused: bool, pub speed: usize,
    goal: Option<f32>,
    /// тянут ползунок: куда, и какой снимок уже показан
    drag: Option<(f32, usize)>,
    shown: f32,
}

/// Два шага мира и кадр камеры — как при съёмке ролика, поэтому и картина та же
fn live(s: &mut Sim) { s.tick(); s.tick(); s.cam.view(&s.world, s.cast.me(), 16.0 / 9.0, DT * 2.0); }

impl Player {
    pub fn new(mut s: Sim) -> Player {
        let (tx, news) = channel();
        std::thread::spawn(move || {
            let (mut next, mut event) = (0.0, 0);
            loop {
                let Some(st) = &s.story else { return };
                let (t, done, n) = (st.time(), st.done(), st.progress().0);
                if n != event { event = n; if st.events[n - 1].kind == Kind::Commit && tx.send(News::Commit(t)).is_err() { return; } }
                if t >= next || done { next = t + EVERY; if tx.send(News::Snap(Box::new(Snap::of(&s)))).is_err() { return; } }
                if done { let _ = tx.send(News::End(t)); return; }
                live(&mut s);
            }
        });
        Player { snaps: vec![], news, commits: vec![], end: None, paused: false, speed: 1, goal: None, drag: None, shown: SHOWN }
    }
    fn ready(&self) -> f32 { self.snaps.last().map_or(0.0, |s| s.t) }
    /// Длина ленты; пока она не прожита до конца — прикидка
    fn total(&self, s: &Sim) -> f32 { self.end.unwrap_or_else(|| self.ready().max(s.story.as_ref().map_or(0.0, |s| s.fit().max(s.time())))).max(1.0) }
    fn now(&self, s: &Sim) -> f32 { self.drag.map(|d| d.0).or(self.goal).unwrap_or_else(|| s.story.as_ref().map_or(0.0, |s| s.time())) }

    pub fn wake(&mut self) { self.shown = SHOWN; }
    pub fn toggle(&mut self, s: &Sim) {
        self.wake();
        if s.story.as_ref().is_some_and(|s| s.done()) && self.goal.is_none() { self.goal = Some(0.0); self.paused = false; } else { self.paused = !self.paused; }
    }
    pub fn jump(&mut self, t: f32) { self.wake(); self.goal = Some(t.max(0.0)); }
    pub fn skip(&mut self, s: &Sim, d: f32) { let t = self.now(s); self.jump((t + d).min(self.total(s))); }
    pub fn faster(&mut self, d: i32) { self.wake(); self.speed = (self.speed as i32 + d).clamp(0, SPEEDS.len() as i32 - 1) as usize; }
    /// Сколько прожить за кадр длиной `dt`
    pub fn step(&self, dt: f32) -> f32 { if self.paused || self.drag.is_some() { 0.0 } else { dt * SPEEDS[self.speed] } }

    /// Забрать новые снимки и, если просили, перейти. Место ещё не прожито или плата не прочитана — подождём.
    pub fn update(&mut self, s: &mut Sim, dt: f32) {
        for n in self.news.try_iter() { match n { News::Snap(x) => self.snaps.push(*x), News::Commit(t) => self.commits.push(t), News::End(t) => self.end = Some(t) } }
        self.shown -= dt;
        let Some(goal) = self.drag.map(|d| d.0).or(self.goal) else { return };
        let goal = self.end.map_or(goal, |e| goal.min(e));
        if self.end.is_none() && goal > self.ready() { return; }
        let i = self.snaps.partition_point(|x| x.t <= goal).saturating_sub(1);
        let Some(snap) = self.snaps.get(i) else { return };
        if self.drag.is_some_and(|d| d.1 == i) { return; }
        if !s.board_ready(&snap.board) { return; }
        snap.put(s);
        if let Some(d) = &mut self.drag { d.1 = i; return; }         // пока тянут — без досчётки
        while s.story.as_ref().is_some_and(|s| s.time() < goal && !s.done()) { live(s); }
        self.goal = None;
    }

    /// Пульт для окна такого размера; `mouse` — где указатель
    pub fn bar(&self, s: &Sim, (w, h): (u32, u32), mouse: Option<(i32, i32)>) -> Option<Bar> {
        if self.shown <= 0.0 && !self.paused && self.drag.is_none() && self.goal.is_none() { return None; }
        let st = s.story.as_ref()?;
        let total = self.total(s);
        let mut b = Bar { play: self.paused || st.done(), now: self.now(s) as u32, total: total as u32, speed: format!("{}x", SPEEDS[self.speed]), ..Default::default() };
        let (x0, x1) = b.track(w, h);
        let at = |t: f32| x0 + ((x1 - x0) as f32 * (t / total).clamp(0.0, 1.0)) as i32;
        (b.pos, b.ready) = (at(self.now(s)), at(self.ready()));
        b.marks = self.commits.iter().map(|t| at(*t)).collect(); b.marks.dedup();
        b.hover = mouse.filter(|m| m.0 >= x0 && m.0 <= x1 && m.1 >= h as i32 - Bar::height(h)).map(|m| {
            let t = self.time_at(s, m.0, (x0, x1));
            let day = self.snaps.get(self.snaps.partition_point(|x| x.t <= t).saturating_sub(1)).filter(|_| t <= self.ready()).map_or(String::new(), |x| format!("  {}", st.stamp(x.mark.clock())));
            (m.0, format!("{}{day}", crate::hud::mmss(t as u32)))
        });
        Some(b)
    }
    fn time_at(&self, s: &Sim, x: i32, (x0, x1): (i32, i32)) -> f32 { (x - x0) as f32 / (x1 - x0).max(1) as f32 * self.total(s) }
    /// Нажали на пульт; ложь — мимо него
    pub fn press(&mut self, s: &Sim, size: (u32, u32), (x, y): (i32, i32)) -> bool {
        let Some(b) = self.bar(s, size, None).filter(|_| y >= size.1 as i32 - Bar::height(size.1)) else { return false };
        self.wake();
        let (x0, x1) = b.track(size.0, size.1);
        let gap = (x0 - Bar::height(size.1)) / 2;
        if x > x1 + Bar::height(size.1) / 3 { self.speed = (self.speed + 1) % SPEEDS.len(); }
        else if x >= x0 - gap.min(8) { self.drag = Some((self.time_at(s, x.clamp(x0, x1), (x0, x1)), usize::MAX)); }
        else { self.toggle(s); }
        true
    }
    /// Указатель сдвинулся; истина — тянут ползунок
    pub fn moved(&mut self, s: &Sim, size: (u32, u32), x: i32) -> bool {
        self.wake();
        if self.drag.is_none() { return false; }
        let Some(r) = self.bar(s, size, None).map(|b| b.track(size.0, size.1)) else { return false };
        let t = self.time_at(s, x.clamp(r.0, r.1), r);
        if let Some(d) = &mut self.drag { d.0 = t; }
        true
    }
    pub fn release(&mut self) { if let Some(d) = self.drag.take() { self.jump(d.0); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hero::tests::pins, story::{tests::sample, Lang, Opts}};
    fn play(t: f32) -> Sim { let mut s = Sim::tape(pins(), sample(&Opts::default(), Lang::En)); while s.story.as_ref().unwrap().time() < t { live(&mut s); } s }
    fn wait(p: &mut Player, s: &mut Sim) { for _ in 0..3000 { p.update(s, 0.0); if p.end.is_some() && p.goal.is_none() { return; } std::thread::sleep(std::time::Duration::from_millis(5)); } panic!("не дождались"); }
    fn same(a: &Sim, b: &Sim) {
        for (x, y) in a.cast.all.iter().zip(&b.cast.all) { assert_eq!((x.hero.pos, x.hero.face), (y.hero.pos, y.hero.face), "{:?}", x.hero.kind); }
        assert_eq!((a.time, a.cam.yaw, a.story.as_ref().unwrap().time(), a.story.as_ref().unwrap().progress()), (b.time, b.cam.yaw, b.story.as_ref().unwrap().time(), b.story.as_ref().unwrap().progress()));
    }
    /// Переход вперёд и назад приводит ровно туда же, что и просмотр подряд
    #[test]
    fn jumps_land_exactly_where_playing_leads() {
        let mut s = play(0.0); let mut p = Player::new(s.twin());
        for t in [10.0, 4.0, 0.0, 7.5] { p.jump(t); wait(&mut p, &mut s); same(&s, &play(t)); }
        let end = p.end.unwrap(); p.jump(1e6); wait(&mut p, &mut s);
        assert!(s.story.as_ref().unwrap().done() && s.story.as_ref().unwrap().time() == end && p.commits.len() == 1);
        p.toggle(&s); wait(&mut p, &mut s); assert!(!p.paused && s.story.as_ref().unwrap().time() == 0.0, "в конце пуск — с начала");
    }
    #[test]
    fn mouse_works_the_bar() {
        let mut s = play(0.0); let mut p = Player::new(s.twin()); wait(&mut p, &mut s);
        let size = (1280, 720); let (x0, x1) = p.bar(&s, size, None).unwrap().track(size.0, size.1);
        assert!(!p.press(&s, size, (600, 300)), "мимо пульта");
        assert!(p.press(&s, size, (4, 712)) && p.paused && p.step(0.1) == 0.0);
        assert!(p.press(&s, size, (1275, 712)) && p.speed == 2);
        assert!(p.press(&s, size, (x0, 712)) && p.moved(&s, size, (x0 + x1) / 2));
        p.update(&mut s, 0.0); p.release(); wait(&mut p, &mut s);
        let t = s.story.as_ref().unwrap().time(); assert!((t - p.end.unwrap() / 2.0).abs() < 0.1, "{t}");
        p.paused = false; p.update(&mut s, 9.0); assert!(p.bar(&s, size, None).is_none(), "сам прячется");
        assert!(!p.moved(&s, size, 5) && p.bar(&s, size, None).is_some());
    }
}
