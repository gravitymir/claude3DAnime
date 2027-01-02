//! Лента событий: что происходило с проектом, по порядку. Читает timeline/out/*.json, отбирает события по тем же
//! правилам, что и страница, ведёт часы и решает, что сейчас показывать. Надписи — по-русски и по-английски.
use crate::hud::{Caption, Top, BAR};
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use serde_json::Value;
use std::{collections::{BTreeMap, HashMap}, path::{Path, PathBuf}};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang { Ru, En }
impl Lang {
    pub fn code(self) -> &'static str { match self { Lang::Ru => "ru", Lang::En => "en" } }
    pub fn other(self) -> Lang { match self { Lang::Ru => Lang::En, Lang::En => Lang::Ru } }
    pub fn pick(self, ru: &'static str, en: &'static str) -> &'static str { match self { Lang::Ru => ru, Lang::En => en } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Request, Peer, Problem, Fix, Edit, Route, Commit, Push, Export, Show }
use Kind::*;
/// Имя в файле, подпись по-русски и по-английски, цвет, сколько секунд на экране
const KINDS: [(Kind, &str, &str, &str, u32, f32); 10] = [
    (Request, "request", "ЗАПРОС", "REQUEST", 0xffd36e, 2.4), (Peer, "peer", "ПИСЬМО ОТ", "MAIL FROM", 0x8fd0ff, 1.8),
    (Problem, "problem", "ПРОБЛЕМА", "PROBLEM", 0xff6a6a, 1.8), (Fix, "fix", "ИСПРАВЛЕНО", "FIXED", 0x7dff9a, 1.6),
    (Edit, "edit", "ПРАВКА", "EDIT", 0x9fe0ff, 1.0), (Route, "route", "РАЗВОДКА", "ROUTING", 0xc9a2ff, 1.6),
    (Commit, "commit", "КОММИТ", "COMMIT", 0xffffff, 2.0), (Push, "push", "ПУШ", "PUSH", 0xffffff, 1.2),
    (Export, "export", "ФАЙЛЫ НА ЗАВОД", "FAB FILES", 0xc9a2ff, 1.2), (Show, "show", "ПОКАЗАЛ", "SHOWN", 0xb8c0e0, 1.2),
];

#[derive(Clone, Debug)]
pub struct Event { pub t: i64, pub kind: Kind, pub text: String, /** ответ на вопрос Клода */ pub asked: bool, pub hash: String, from: String, who: String, pub board: Option<String>, nums: [String; 3] }

/// Что отобрать и как быстро показывать. `fit` — уложить всё в столько секунд (0 — как получится)
#[derive(Clone)]
pub struct Opts { pub from: String, pub to: String, pub kinds: Vec<String>, pub speed: f32, pub fit: f32 }
impl Default for Opts { fn default() -> Opts { Opts { from: String::new(), to: "~".into(), kinds: vec![], speed: 1.0, fit: 0.0 } } }

/// Замер лимитов: когда, сколько процентов съедено за 5 часов и неделю, когда они сбросятся
type Usage = (i64, [Option<f32>; 2], [Option<i64>; 2]);
#[derive(Clone)]
struct Day { date: String, before: f64, tokens: f64, streak: u32, times: Vec<i64> }

#[derive(Clone)]
enum Phase { Wait, Show(f32), Gap { t: f32, len: f32 }, End }

#[derive(Clone)]
pub struct Story {
    pub events: Vec<Event>,
    boards: HashMap<String, PathBuf>,
    usage: Vec<Usage>, days: Vec<Day>,
    /// вес событий для прикидки сил, пока нет настоящих замеров
    load: Vec<(i64, f32)>, limit: [f32; 2],
    words: HashMap<&'static str, HashMap<String, String>>,
    pub lang: Lang,
    speed: f32, fit: f32,
    i: usize, shown: Option<usize>, phase: Phase, t: f32,
    clock: i64, fast: bool,
}

/// Место в ленте: какое событие идёт и который час
#[derive(Clone)]
pub struct Mark { i: usize, shown: Option<usize>, phase: Phase, t: f32, clock: i64, fast: bool }
impl Mark { pub fn clock(&self) -> i64 { self.clock } }

/// Реплика без служебного: теги вставок, пометки картинок, лишние пробелы; длинная — обрезается
fn clean(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['<', '[']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = if ["<pasted_content", "</pasted_content"].iter().any(|p| tail.starts_with(p)) { tail.find('>') }
            else if tail.starts_with("[Image") { tail.find(']') } else { None };
        match end { Some(e) => { out.push(' '); rest = &tail[e + 1..]; } None => { out.push_str(&tail[..1]); rest = &tail[1..]; } }
    }
    out.push_str(rest);
    let one = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= 260 { one } else { one.chars().take(259).collect::<String>().trim_end().to_string() + "…" }
}
fn time(s: &str) -> Option<i64> { DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis()) }
fn local(ms: i64) -> DateTime<Local> { Local.timestamp_millis_opt(ms).single().unwrap_or_default() }
/// Последний сброс недели — среда, 6:00
fn week(ms: i64) -> i64 {
    let d = local(ms);
    let back = (d.weekday().num_days_from_sunday() as i64 - 3).rem_euclid(7);
    let day = d.date_naive() - chrono::Days::new(back as u64);
    let at = day.and_hms_opt(6, 0, 0).and_then(|n| Local.from_local_datetime(&n).earliest()).map_or(ms, |d| d.timestamp_millis());
    if at > ms { at - 7 * 86_400_000 } else { at }
}
const H5: i64 = 5 * 3_600_000;

/// «U4», «C12» в тексте — на какую деталь смотреть
pub fn part_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| {
        let n = w.chars().take_while(|c| c.is_ascii_uppercase()).count();
        (1..=3).contains(&n) && (1..=3).contains(&(w.len() - n)) && w[n..].chars().all(|c| c.is_ascii_digit())
    })
}

impl Story {
    /// `boards` в пути каждой платы меняется на `boards-kicad`, если такая версия есть
    pub fn load(file: &Path, o: &Opts, lang: Lang) -> Result<Story, String> {
        let j: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut s = Story::new(&j, o, lang)?;
        let base = file.parent().and_then(Path::parent).unwrap_or(Path::new("."));      // пути плат — от папки timeline/
        for p in s.boards.values_mut() {
            let k = base.join(p.to_string_lossy().replace("/boards/", "/boards-kicad/"));
            *p = if k.is_file() { k } else { base.join(&*p) };
        }
        s.boards.retain(|_, p| p.is_file());
        for l in [Lang::Ru, Lang::En] {
            if let Ok(b) = std::fs::read(file.with_extension(format!("{}.json", l.code()))) {
                s.words.insert(l.code(), serde_json::from_slice(&b).map_err(|e| format!("перевод {}: {e}", l.code()))?);
            }
        }
        Ok(s)
    }

    fn new(j: &Value, o: &Opts, lang: Lang) -> Result<Story, String> {
        let str = |v: &Value| v.as_str().unwrap_or("").to_string();
        let boards: HashMap<_, _> = j["commits"].as_array().into_iter().flatten().filter_map(|c| Some((c["short"].as_str()?.to_string(), PathBuf::from(c["glb"].as_str()?)))).collect();
        let all = j["events"].as_array().ok_or("в ленте нет событий")?;
        let (mut events, mut bad, mut load, mut times) = (Vec::<Event>::new(), HashMap::<String, bool>::new(), vec![], BTreeMap::<String, Vec<i64>>::new());
        for e in all {
            let (at, name, session) = (str(&e["t"]), str(&e["kind"]), str(&e["session"]));
            let Some(t) = time(&at) else { continue };
            if let Some(w) = [("request", 1.0), ("problem", 0.6), ("edit", 0.5), ("commit", 0.3), ("route", 0.8), ("show", 0.3)].iter().find(|w| w.0 == name) { load.push((t, w.1)); }
            times.entry(local(t).format("%Y-%m-%d").to_string()).or_default().push(t);
            if at < o.from || at > o.to || e["scope"] == "test" { continue; }
            let (mut kind, mut text) = (KINDS.iter().find(|k| k.1 == name).map(|k| k.0), clean(&str(&e["text"])));
            if name == "problem" { bad.insert(session.clone(), true); }
            if name == "check" {                                   // чистая проверка интересна только сразу после проблемы
                if !bad.get(&session).copied().unwrap_or(false) || e["drc"].as_f64() != Some(0.0) || e["unconnected"].as_f64().unwrap_or(0.0) != 0.0 { continue; }
                bad.insert(session.clone(), false); kind = Some(Fix); text.clear();
            }
            let Some(kind) = kind else { continue };
            let id = KINDS.iter().find(|k| k.0 == kind).unwrap().1;
            if !o.kinds.is_empty() && !o.kinds.iter().any(|k| k == id) { continue; }
            if kind == Request && (text.is_empty() || ["Your response above was cut off", "This session is being continued"].iter().any(|p| text.starts_with(p))) { continue; }    // одна картинка или служебная реплика программы
            if events.last().is_some_and(|p| p.kind == kind && p.text == text && (t - p.t).abs() < 120_000 && !matches!(kind, Commit | Push)) { continue; }
            if text.is_empty() && kind == Show { text = e["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).collect::<Vec<_>>().join(", "); }
            if text.is_empty() && kind == Edit { text = str(&e["file"]); }
            let who = j["sessions"][&session]["title"].as_str().map_or_else(|| if session.is_empty() { "git".into() } else { session.chars().take(8).collect() }, clean);
            let num = |k: &str| match &e[k] { Value::Null => String::new(), v => v.to_string() };
            events.push(Event { t, kind, text, asked: !e["asked"].is_null(), hash: str(&e["hash"]), from: clean(&str(&e["from"])), who, board: e["board"].as_str().map(Into::into),
                nums: [num("tracks"), num("vias"), num("seconds")] });
        }
        if events.is_empty() { return Err("в ленте не осталось событий: проверьте --from, --to, --kinds".into()); }
        let usage = j["usage"].as_array().into_iter().flatten().filter_map(|u| Some((u[0].as_i64()?, [1, 2].map(|k| u[k].as_f64().map(|v| v as f32)), [3, 4].map(|k| u[k].as_i64().map(|s| s * 1000))))).collect();
        let (mut days, mut sum, mut run) = (Vec::<Day>::new(), 0.0, 0u32);
        for d in j["stats"]["daily"].as_array().into_iter().flatten() {
            let (date, tokens) = (str(&d["date"]), d["tokens"].as_f64().unwrap_or(0.0));
            let day = |s: &str| s.parse::<chrono::NaiveDate>().ok();
            let next = days.last().and_then(|p| Some((day(&date)? - day(&p.date)?).num_days() == 1)).unwrap_or(false);
            run = if tokens <= 0.0 && d["messages"].as_f64().unwrap_or(0.0) <= 0.0 { 0 } else if next { run + 1 } else { 1 };
            days.push(Day { before: sum, tokens, streak: run, times: times.remove(&date).unwrap_or_default(), date }); sum += tokens;
        }
        let clock = events[0].t;
        let mut s = Story { events, boards, usage, days, load, limit: [1.0; 2], words: HashMap::new(), lang, speed: o.speed.max(0.05), fit: o.fit, i: 0, shown: None, phase: Phase::Wait, t: 0.0, clock, fast: false };
        for k in (0..s.load.len()).step_by(3) {
            let t = s.load[k].0;
            s.limit = [s.limit[0].max(s.spent(t - H5, t) / 0.92), s.limit[1].max(s.spent(week(t) - 1, t) / 0.85)];
        }
        Ok(s)
    }

    fn spent(&self, a: i64, b: i64) -> f32 { self.load.iter().filter(|l| l.0 > a && l.0 <= b).map(|l| l.1).sum() }
    /// Сколько осталось сил за 5 часов и за неделю: по замерам, а до первого замера — прикидка по событиям
    fn stamina(&self, ms: i64) -> [f32; 2] {
        let Some((t, used, reset)) = self.usage.iter().rev().find(|u| u.0 <= ms) else {
            return [1.0 - self.spent(ms - H5, ms) / self.limit[0], 1.0 - self.spent(week(ms) - 1, ms) / self.limit[1]].map(|v| v.clamp(0.0, 1.0));
        };
        let gone = [reset[0].map_or(ms - t >= H5, |r| ms >= r), reset[1].map_or(week(ms) > *t, |r| ms >= r)];
        [0, 1].map(|k| if gone[k] { 1.0 } else { used[k].map_or(1.0, |p| (1.0 - p / 100.0).clamp(0.0, 1.0)) })
    }
    fn tokens(&self, ms: i64) -> Option<(f64, u32)> {
        let key = local(ms).format("%Y-%m-%d").to_string();
        let d = self.days.iter().rev().find(|d| d.date <= key)?;
        if d.date != key { return Some((d.before + d.tokens, 0)); }
        // внутри дня набегают вместе с событиями
        let k = if d.times.is_empty() { local(ms).num_seconds_from_midnight() as f64 / 86400.0 } else { d.times.iter().filter(|t| **t <= ms).count() as f64 / d.times.len() as f64 };
        Some((d.before + d.tokens * k, d.streak))
    }

    pub fn first_board(&self) -> Option<&str> { self.events.iter().filter_map(|e| e.board.as_deref()).find(|b| self.boards.contains_key(*b)) }
    pub fn board(&self, name: &str) -> Option<&PathBuf> { self.boards.get(name) }
    /// Какая плата понадобится после `now` — её грузим заранее
    pub fn next_board(&self, now: &str) -> Option<&str> {
        self.events[self.i.min(self.events.len())..].iter().filter_map(|e| e.board.as_deref()).find(|b| *b != now && self.boards.contains_key(*b))
    }
    pub fn mark(&self) -> Mark { Mark { i: self.i, shown: self.shown, phase: self.phase.clone(), t: self.t, clock: self.clock, fast: self.fast } }
    pub fn back(&mut self, m: &Mark) { (self.i, self.shown, self.phase, self.t, self.clock, self.fast) = (m.i, m.shown, m.phase.clone(), m.t, m.clock, m.fast); }
    /// Во сколько секунд просили уложить; 0 — не просили
    pub fn fit(&self) -> f32 { self.fit }
    /// Сколько секунд уже идёт
    pub fn time(&self) -> f32 { self.t }
    pub fn done(&self) -> bool { matches!(self.phase, Phase::End) }

    /// Продвинуть ленту; `busy` — герои ещё не доиграли. Возвращает событие, которое началось.
    pub fn step(&mut self, dt: f32, busy: bool, board: &str) -> Option<Event> {
        if !self.done() { self.t += dt; }
        let n = self.events.len();
        let behind = |s: &Story, i: usize| s.fit > 0.0 && s.t > s.fit * i as f32 / n as f32 + 1.5;
        match self.phase {
            Phase::End => {}
            Phase::Show(left) => {
                let left = left - dt;
                self.phase = Phase::Show(left);
                if left > 0.0 || busy && left > -8.0 { return None; }
                self.i += 1;
                let Some(e) = self.events.get(self.i) else { self.phase = Phase::End; return None };
                // пауза по настоящему времени: минута — почти ничего, ночь — перемотка часов
                let min = (e.t - self.clock).max(0) as f32 / 60e3;
                let k = if behind(self, self.i) { 0.2 } else { 1.0 };
                let len = if min > 90.0 { (2.0 + min / 100.0).min(6.0) } else { (0.6 * (1.0 + min).log10()).min(3.0) } * k / self.speed;
                self.fast = min > 90.0;
                self.phase = Phase::Gap { t: 0.0, len };
            }
            Phase::Gap { t, len } => {
                let (a, b) = (self.events[self.i - 1].t, self.events[self.i].t);
                let k = ((t + dt) / len.max(1e-3)).min(1.0);
                self.clock = a + ((b - a) as f64 * k as f64) as i64;
                self.phase = if k >= 1.0 { self.fast = false; Phase::Wait } else { Phase::Gap { t: t + dt, len } };
            }
            Phase::Wait => {
                // отстаём от --fit — рядовое пропускаем, но коммиты, пуши и новые платы показываем все
                while self.i < n && behind(self, self.i) && !self.key(self.i, board) { self.i += 1; }
                let Some(e) = self.events.get(self.i).cloned() else { self.phase = Phase::End; return None };
                self.clock = e.t; self.shown = Some(self.i);
                let base = KINDS.iter().find(|k| k.0 == e.kind).unwrap().5;
                // подпись должна успеть прочитаться
                let read = e.text.chars().count() as f32 / 45.0;
                self.phase = Phase::Show(base.max(read) / self.speed * if behind(self, self.i) { 0.5 } else { 1.0 });
                return Some(e);
            }
        }
        None
    }
    fn key(&self, i: usize, board: &str) -> bool {
        let e = &self.events[i];
        matches!(e.kind, Commit | Push) || e.board.as_deref().is_some_and(|b| b != board && self.boards.contains_key(b))
    }

    fn tr<'a>(&'a self, s: &'a str) -> &'a str { self.words.get(self.lang.code()).and_then(|w| w.get(s)).map_or(s, |v| v) }
    /// Что ещё не переведено на текущий язык: русские буквы в английской версии
    pub fn missing(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.events.iter().flat_map(|e| [e.text.as_str(), &e.who, &e.from]).filter(|s| self.lang == Lang::En && self.tr(s).chars().any(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(c)))).collect();
        let mut seen = std::collections::HashSet::new(); v.retain(|s| seen.insert(*s)); v
    }

    pub fn caption(&self) -> Option<Caption> { Some(self.describe(&self.events[self.shown?])) }
    fn describe(&self, e: &Event) -> Caption {
        let l = self.lang;
        let k = KINDS.iter().find(|k| k.0 == e.kind).unwrap();
        let mut head = l.pick(k.2, k.3).to_string();
        if e.kind == Peer { head += &if l == Lang::Ru { format!(" «{}»", self.tr(&e.from)) } else { format!(" \"{}\"", self.tr(&e.from)) }; }
        let mut meta = format!("{} · {}", self.stamp(e.t), self.tr(&e.who));
        if let Some(b) = &e.board { meta += &format!(" · {} {b}", l.pick("плата", "board")); }
        let text = match e.kind {
            Fix => l.pick("DRC 0, несоединённых 0", "DRC 0, unconnected 0").into(),
            Route if e.text.is_empty() => format!("{} {}, {} {}, {} {}", l.pick("дорожек", "tracks"), e.nums[0], l.pick("переходов", "vias"), e.nums[1], l.pick("секунд", "seconds"), e.nums[2]),
            Push if e.text.is_empty() => "git push".into(),
            Export if e.text.is_empty() => l.pick("файлы для завода готовы", "fabrication files are ready").into(),
            Commit => format!("{}  {}", e.hash, self.tr(&e.text)),
            _ => self.tr(&e.text).to_string(),
        };
        Caption { head, color: [(k.4 >> 16) as u8, (k.4 >> 8) as u8, k.4 as u8], meta, text }
    }
    /// 08:34 ВС 06.12.2026
    pub fn stamp(&self, ms: i64) -> String {
        let d = local(ms);
        let w = self.lang.pick("ВСПНВТСРЧТПТСБ", "SUNMONTUEWEDTHUFRISAT");
        let n = w.chars().count() / 7;
        let day: String = w.chars().skip(d.weekday().num_days_from_sunday() as usize * n).take(n).collect();
        format!("{:02}:{:02} {day} {:02}.{:02}.{}", d.hour(), d.minute(), d.day(), d.month(), d.year())
    }
    pub fn top(&self) -> Top {
        let (l, s) = (self.lang, self.stamina(self.clock));
        let bar = |v: f32| (v * BAR as f32).round() as u8;
        let tok = self.tokens(self.clock);
        Top { bars: [(l.pick("5Ч", "5H").into(), bar(s[0])), (l.pick("НЕДЕЛЯ", "WEEK").into(), bar(s[1]))],
            tokens: (l.pick("ТОК", "TOK").into(), tok.map_or(String::new(), |t| short(t.0))),
            days: tok.filter(|t| t.1 > 1).map(|t| (l.pick("ДЕНЬ", "DAY").into(), t.1)), clock: self.stamp(self.clock), fast: self.fast }
    }
    pub fn progress(&self) -> (usize, usize) { (self.shown.map_or(0, |i| i + 1), self.events.len()) }
}
fn short(v: f64) -> String {
    if v >= 1e9 { format!("{:.2}B", v / 1e9) } else if v >= 1e6 { format!("{:.1}M", v / 1e6) } else if v >= 1e3 { format!("{:.0}K", v / 1e3) } else { format!("{v:.0}") }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    pub fn sample(o: &Opts, lang: Lang) -> Story {
        let e = |m: u32, k: &str, t: &str| json!({"t": format!("2026-12-01T10:{m:02}:00Z"), "kind": k, "text": t, "session": "s", "board": "aaa"});
        let mut ev = vec![e(0, "request", "<pasted_content id=\"1\">\nПроверь  U4 [Image: source: x.png] сейчас"), e(1, "check", ""), e(2, "problem", "мешает C12"),
            e(3, "check", ""), e(4, "check", ""), e(5, "problem", "тест"), e(6, "chapter", "глава"), e(7, "request", "[Image: source: y.png]"), e(8, "commit", "Готово"), e(9, "push", "")];
        for k in [1, 3, 4] { ev[k]["drc"] = json!(0); }
        ev[5]["scope"] = json!("test"); ev[8]["hash"] = json!("abc1234"); ev[8]["board"] = json!("bbb");
        ev[9]["t"] = json!("2026-12-02T09:00:00Z");
        let j = json!({"events": ev, "commits": [{"short": "aaa", "glb": "a.glb"}, {"short": "bbb", "glb": "b.glb"}], "sessions": {"s": {"title": "Плата"}},
            "usage": [[time("2026-12-01T10:05:00Z").unwrap(), 50, 25, null, null]],
            "stats": {"daily": [{"date": "2026-11-30", "tokens": 1000}, {"date": "2026-12-01", "tokens": 2e6}]}});
        Story::new(&j, o, lang).unwrap()
    }
    #[test]
    fn picks_what_the_page_picks() {
        let s = sample(&Opts::default(), Lang::Ru);
        assert_eq!(s.events.iter().map(|e| e.kind).collect::<Vec<_>>(), [Request, Problem, Fix, Commit, Push]);
        assert_eq!(s.events[0].text, "Проверь U4 сейчас");
        assert_eq!(part_in("см. U4, C12 и U4a, TCAN332G, A1234").collect::<Vec<_>>(), ["U4", "C12"]);
        let s = sample(&Opts { from: "2026-12-01T10:03".into(), kinds: vec!["push".into()], ..Default::default() }, Lang::Ru);
        assert_eq!(s.events.len(), 1);
    }
    #[test]
    fn speaks_both_languages() {
        let mut s = sample(&Opts::default(), Lang::Ru);
        s.shown = Some(3);
        let c = s.caption().unwrap(); assert!(c.head == "КОММИТ" && c.text == "abc1234  Готово" && c.meta.contains("ВТ 01.12.2026 · Плата · плата bbb"), "{c:?}");
        s.lang = Lang::En;
        s.words.insert("en", HashMap::from([("Готово".into(), "Done".into())]));
        let c = s.caption().unwrap(); assert!(c.head == "COMMIT" && c.text == "abc1234  Done" && c.meta.contains("TUE 01.12.2026 · Плата · board bbb"), "{c:?}");
        assert_eq!(s.missing(), ["Проверь U4 сейчас", "Плата", "мешает C12"]);
        assert_eq!(s.top().bars[0].0, "5H");
    }
    #[test]
    fn plays_to_the_end_and_fits() {
        let play = |fit| {
            let mut s = sample(&Opts { fit, ..Default::default() }, Lang::Ru); let (mut t, mut seen, mut fast, mut last) = (0.0, vec![], false, 0);
            while !s.done() && t < 200.0 { if let Some(e) = s.step(1.0 / 120.0, false, "aaa") { seen.push(e.kind); } fast |= s.fast; assert!(s.clock >= last); last = s.clock; t += 1.0 / 120.0; }
            (t, seen, fast)
        };
        let (t, seen, fast) = play(0.0); assert!(seen.len() == 5 && t < 30.0 && fast, "{t} {seen:?}");
        let (q, seen, _) = play(3.0); assert!(q < t * 0.8 && seen.contains(&Commit) && seen.contains(&Push), "{q} {t} {seen:?}");
    }
    #[test]
    fn counters_follow_the_clock() {
        let s = sample(&Opts::default(), Lang::Ru);
        let at = |t: &str| time(t).unwrap();
        assert_eq!(s.stamina(at("2026-12-01T10:06:00Z")), [0.5, 0.75]);
        assert_eq!(s.stamina(at("2026-12-01T16:06:00Z"))[0], 1.0);           // пять часов прошло
        assert_eq!(s.tokens(at("2026-12-01T20:00:00Z")).unwrap(), (2_001_000.0, 2));
        assert_eq!(short(2_001_000.0), "2.0M");
        assert!(s.next_board("aaa") == Some("bbb") && s.next_board("bbb") == Some("aaa"));
    }
}
