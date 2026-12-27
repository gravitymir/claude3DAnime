//! Подбор разрешения сцены: видеокарта должна успевать к обновлению монитора.

const MIN: f32 = 0.4;
const STEP: f32 = 0.05;

pub struct Pace {
    pub scale: f32,
    /// сколько миллисекунд можно тратить на кадр
    budget: f32,
    /// встроенная видеокарта: с большого окна сразу начинаем осторожнее
    weak: bool,
    got: Vec<f32>,
    /// сколько ближайших замеров не считать (запуск, смена размера)
    skip: u32,
    t: f32,
    /// раньше этого времени не повышать, с
    hold: f32,
    /// этот масштаб недавно не потянула: (масштаб, до какого времени помнить)
    failed: (f32, f32),
}

impl Pace {
    /// `hz` — частота монитора; запас — пятая часть кадра, чтобы не срываться от мелочей
    pub fn new(hz: f32, weak: bool) -> Pace {
        Pace { scale: 1.0, budget: 0.82 * 1000.0 / hz.clamp(24.0, 75.0), weak, got: vec![], skip: 0, t: 0.0, hold: 0.0, failed: (9.0, 0.0) }
    }
    /// Окно стало другого размера
    pub fn window(&mut self, (w, h): (u32, u32)) {
        let k = if self.weak { (2.7e6 / (w as f32 * h as f32)).sqrt().min(1.0) } else { 1.0 };
        self.set((k / STEP).floor() * STEP);
        self.failed = (9.0, 0.0);
    }
    fn set(&mut self, k: f32) { self.scale = if k > 0.99 { 1.0 } else { k.max(MIN) }; self.got.clear(); self.skip = 5; self.hold = self.t + 1.5; }

    /// Новый замер видеокарты; вернёт true, если разрешение изменилось.
    pub fn measure(&mut self, ms: f32, dt: f32) -> bool {
        self.t += dt;
        if self.skip > 0 { self.skip -= 1; return false; }
        self.got.push(ms);
        if self.got.len() < 9 { return false; }
        // середина из девяти: одиночные заминки не считаются
        self.got.sort_by(f32::total_cmp);
        let ms = self.got[4];
        self.got.clear();
        let old = self.scale;
        if ms > self.budget * 1.12 && old > MIN {
            self.failed = (old, self.t + 40.0);
            // часть времени от числа точек не зависит, поэтому снижаем не больше чем на четверть за раз
            let k = (old * (self.budget / ms).sqrt()).clamp(old * 0.75, old - STEP);
            self.set((k / STEP).round() * STEP);
        } else if old < 1.0 && self.t > self.hold {
            let up = old + STEP;
            let fits = ms * (up / old).powi(2) < self.budget;
            if fits && (up < self.failed.0 - 0.01 || self.t > self.failed.1) { self.set(up); }
        }
        self.scale != old
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Видеокарта: 12 мс всегда и ещё `full` за полное разрешение
    fn play(p: &mut Pace, full: f32, frames: u32) -> u32 {
        (0..frames).filter(|_| { let ms = 12.0 + full * p.scale * p.scale; p.measure(ms, 0.033) }).count() as u32
    }
    #[test]
    fn heavy_scene_gets_smaller_and_settles() {
        let mut p = Pace::new(30.0, false);
        play(&mut p, 44.0, 600);
        let ms = 12.0 + 44.0 * p.scale * p.scale;
        assert!(ms <= p.budget * 1.12 && p.scale > 0.5, "{} {ms}", p.scale);
        assert!(play(&mut p, 44.0, 1000) <= 1, "не должно дёргаться");
    }
    #[test]
    fn light_scene_stays_sharp_and_recovers() {
        let mut p = Pace::new(30.0, false);
        play(&mut p, 8.0, 300); assert_eq!(p.scale, 1.0);
        play(&mut p, 80.0, 600); assert!(p.scale < 0.6);
        play(&mut p, 8.0, 3000); assert_eq!(p.scale, 1.0);
    }
    #[test]
    fn single_hitch_changes_nothing() {
        let mut p = Pace::new(30.0, false);
        for i in 0..500 { assert!(!p.measure(if i % 10 == 0 { 300.0 } else { 15.0 }, 0.033)); }
    }
}
