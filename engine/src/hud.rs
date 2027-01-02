//! Надписи поверх кадра: подпись события внизу, лимиты, токены и часы вверху. Рисуются картинками в точках экрана.
use crate::text::{fill, print, tight};
use image::RgbaImage;

const BACK: [u8; 4] = [8, 10, 24, 200];
const LINE: [u8; 4] = [8, 10, 24, 255];
const TEXT: [u8; 4] = [238, 240, 250, 255];
const DIM: [u8; 4] = [150, 156, 186, 255];
const LABEL: [u8; 4] = [232, 236, 255, 255];
const GOLD: [u8; 4] = [255, 211, 110, 255];

/// Подпись события: `head` — цветное слово, `meta` — когда и где, `text` — сама реплика
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Caption { pub head: String, pub color: [u8; 3], pub meta: String, pub text: String }

/// Верхняя строка: полоски 5 часов и недели (0…1), токены, дней подряд, часы; `fast` — перемотка
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Top { pub bars: [(String, u8); 2], pub tokens: (String, String), pub days: Option<(String, u32)>, pub clock: String, pub fast: bool }
/// Делений в полоске
pub const BAR: u8 = 16;

/// Точек экрана в пикселе шрифта
fn px(h: u32) -> i32 { (h as i32 / 360).max(1) }

/// Перенос по словам, не больше `max` строк; что не влезло — многоточие
fn wrap(text: &str, width: usize, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![String::new()];
    let mut cut = false;
    'all: for word in text.split_whitespace() {
        let mut word = word.to_string();
        loop {
            let cur = lines.last_mut().unwrap();
            let next = if cur.is_empty() { word.clone() } else { format!("{cur} {word}") };
            if tight(&next) <= width { *cur = next; continue 'all; }
            if !cur.is_empty() {
                if lines.len() == max { cut = true; break 'all; }
                lines.push(String::new()); continue;
            }
            // слово длиннее строки — режем
            let mut part = String::new();
            for c in word.chars() { part.push(c); if tight(&part) > width { part.pop(); break; } }
            if part.is_empty() { cut = true; break 'all; }
            word = word[part.len()..].to_string(); *cur = part;
            if lines.len() == max { cut = true; break 'all; }
            lines.push(String::new());
        }
    }
    if cut { let l = lines.last_mut().unwrap(); while !l.is_empty() && tight(&format!("{l}…")) > width { l.pop(); } while l.ends_with([' ', ',', '.']) { l.pop(); } l.push('…'); }
    lines
}

/// Плашка внизу кадра
pub fn caption(w: u32, h: u32, c: &Caption) -> RgbaImage {
    let p = px(h);
    let mut im = RgbaImage::from_pixel(w, 44 * p as u32, image::Rgba(BACK));
    let color = [c.color[0], c.color[1], c.color[2], 255];
    fill(&mut im, [0, 0, 3 * p, 44 * p], color);
    let x = print(&mut im, 9 * p, 5 * p, p, &c.head, color);
    print(&mut im, x + 6 * p, 5 * p, p, &c.meta, DIM);
    for (i, l) in wrap(&c.text, (w as i32 / p - 18).max(20) as usize, 2).iter().enumerate() { print(&mut im, 9 * p, (18 + 12 * i as i32) * p, p, l, TEXT); }
    im
}

/// Надпись с тёмной обводкой: висит прямо над сценой
fn over(im: &mut RgbaImage, x: i32, y: i32, p: i32, t: &str, c: [u8; 4]) -> i32 {
    for (a, b) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] { print(im, x + a * p, y + b * p, p, t, LINE); }
    print(im, x, y, p, t, c)
}

pub fn top(w: u32, h: u32, t: &Top) -> RgbaImage {
    let p = px(h); let y = 7 * p;
    let mut im = RgbaImage::new(w, 20 * p as u32);
    let mut x = 9 * p;
    for (name, v) in &t.bars {
        x = over(&mut im, x, y, p, name, LABEL) + 3 * p;
        fill(&mut im, [x - p, y - p, (BAR as i32 * 4 + 1) * p, 9 * p], LINE);
        let col = match *v as f32 / BAR as f32 { k if k > 0.5 => [91, 227, 125, 255], k if k > 0.25 => GOLD, _ => [255, 95, 109, 255] };
        for k in 0..BAR { fill(&mut im, [x + k as i32 * 4 * p, y, 3 * p, 7 * p], if k < *v { col } else { [42, 47, 74, 255] }); }
        x += (BAR as i32 * 4 + 8) * p;
    }
    if !t.tokens.1.is_empty() {
        x = over(&mut im, x, y, p, &t.tokens.0, DIM) + 3 * p;
        // буква K/M/B — отдельно и своим цветом, чтобы B не сливалась с 8
        let n = t.tokens.1.trim_end_matches(['K', 'M', 'B']);
        x = over(&mut im, x, y, p, n, [127, 211, 255, 255]);
        x = over(&mut im, x + p, y, p, &t.tokens.1[n.len()..], GOLD) + 7 * p;
    }
    if let Some((name, n)) = &t.days {
        x = over(&mut im, x, y, p, name, DIM) + 3 * p;
        over(&mut im, x, y, p, &n.to_string(), [255, 178, 91, 255]);
    }
    let clock = if t.fast { format!(">> {}", t.clock) } else { t.clock.clone() };
    let x = w as i32 - (tight(&clock) as i32 + 9) * p;
    over(&mut im, x, y, p, &clock, if t.fast { GOLD } else { TEXT });
    im
}

/// Пульт ленты в окне: где играем, сколько прожито наперёд, где коммиты. Места — в точках экрана
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Bar { pub play: bool, pub now: u32, pub total: u32, pub pos: i32, pub ready: i32, pub marks: Vec<i32>, pub hover: Option<(i32, String)>, pub speed: String }

/// 9:05, 1:02:03
pub fn mmss(s: u32) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

impl Bar {
    /// Полоса пульта, без подсказки над ней
    pub fn height(h: u32) -> i32 { 16 * px(h) }
    /// Шкала: от и до
    pub fn track(&self, w: u32, h: u32) -> (i32, i32) {
        let p = px(h); let t = mmss(self.total).replace(|c: char| c.is_ascii_digit(), "0");
        let x0 = (26 + tight(&format!("{t} / {t}")) as i32) * p;
        (x0, (w as i32 - 34 * p).max(x0 + 1))
    }
    pub fn draw(&self, w: u32, h: u32) -> RgbaImage {
        let p = px(h); let up = 13 * p;
        let mut im = RgbaImage::new(w, (up + Bar::height(h)) as u32);
        fill(&mut im, [0, up, w as i32, Bar::height(h)], [8, 10, 24, 235]);
        let y = up + 4 * p;
        if self.play { for k in 0..4 { fill(&mut im, [(7 + k * 2) * p, y + k * p, 2 * p, (8 - 2 * k) * p], TEXT); } }
        else { for k in [7, 12] { fill(&mut im, [k * p, y, 3 * p, 8 * p], TEXT); } }
        let x = print(&mut im, 20 * p, y, p, &mmss(self.now), TEXT);
        print(&mut im, x + p, y, p, &format!(" / {}", mmss(self.total)), DIM);
        let (x0, x1) = self.track(w, h);
        let y = up + 6 * p;
        fill(&mut im, [x0, y, x1 - x0, 4 * p], [42, 47, 74, 255]);
        fill(&mut im, [x0, y, self.ready - x0, 4 * p], [92, 99, 138, 255]);
        fill(&mut im, [x0, y, self.pos - x0, 4 * p], GOLD);
        for m in &self.marks { fill(&mut im, [*m, y, (p / 2).max(1), 4 * p], LINE); }
        fill(&mut im, [self.pos - p, y - 3 * p, 3 * p, 10 * p], TEXT);
        print(&mut im, x1 + 9 * p, up + 4 * p, p, &self.speed, if self.speed == "1x" { DIM } else { GOLD });
        if let Some((x, t)) = &self.hover {
            let n = (tight(t) as i32 + 6) * p; let x = (x - n / 2).clamp(0, (w as i32 - n).max(0));
            fill(&mut im, [x, 0, n, 12 * p], LINE); print(&mut im, x + 3 * p, 2 * p, p, t, TEXT);
        }
        im
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_text_wraps_and_ends_with_dots() {
        let l = wrap("раз два три четыре пять шесть семь восемь", 60, 2);
        assert!(l.len() == 2 && l[1].ends_with('…') && l.iter().all(|s| tight(s) <= 60), "{l:?}");
        assert_eq!(wrap("коротко", 60, 2), ["коротко"]);
        let l = wrap("C:/очень/длинный/путь/без/пробелов/совсем", 60, 2);
        assert!(l.len() == 2 && l.iter().all(|s| tight(s) <= 60), "{l:?}");
        assert_eq!(wrap("", 60, 2), [""]);
    }
}
