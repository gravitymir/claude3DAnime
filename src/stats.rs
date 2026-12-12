//! clawd stats — статистика Claude Code, как во вкладке Stats окна /usage, но по дням (для мультика):
//! токены (по моделям), сообщения, вызовы инструментов, новые сессии, активные дни, стрики.
//!
//! Откуда: ~/.claude/stats-cache.json — Claude Code сам копит там дни по lastComputedDate включительно
//! (старые журналы он потом удаляет, а кэш остаётся); дни после — досчитываются по журналам
//! ~/.claude/projects/**/*.jsonl так же, как это делает Stats: токены каждой строки ответа (без отсева повторов).
//!
//!   clawd stats [--json путь]     — итоги в консоль; с --json — ещё и весь ряд по дням в файл
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

fn claude_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
    PathBuf::from(home).join(".claude")
}

/// «2026-12-12T10:23:45.123Z» -> unix-секунды
fn parse_ts(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 { return None; }
    let n = |a: usize, l: usize| s.get(a..a + l)?.parse::<i64>().ok();
    let d = super::statusline::days(n(0, 4)?, n(5, 2)?, n(8, 2)?);
    Some(d * 86400 + n(11, 2)? * 3600 + n(14, 2)? * 60 + n(17, 2)?)
}

/// местная дата (часы мультика и Stats — по времени машины: Дублин/Лондон) «YYYY-MM-DD»
fn local_date(utc: i64) -> String {
    let off = super::statusline::tz_offset("Europe/London", utc).unwrap_or(0);
    let (y, m, d) = civil(( utc + off * 3600).div_euclid(86400));
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

fn day_num(date: &str) -> i64 {
    let n = |a: usize, l: usize| date.get(a..a + l).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    super::statusline::days(n(0, 4), n(5, 2), n(8, 2))
}

#[derive(Default, Clone)]
struct Day {
    tokens: u64,
    by_model: BTreeMap<String, u64>,
    messages: u64,
    sessions: u64,
    tools: u64,
}

const KINDS: [(&str, &str); 4] = [("input_tokens", "inputTokens"), ("output_tokens", "outputTokens"),
    ("cache_read_input_tokens", "cacheReadInputTokens"), ("cache_creation_input_tokens", "cacheCreationInputTokens")];

fn jsonl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() { jsonl_files(&p, out); } else if p.extension().is_some_and(|x| x == "jsonl") { out.push(p); }
    }
}

pub struct Stats {
    days: BTreeMap<String, Day>,
    by_kind: BTreeMap<String, u64>,
    by_model: BTreeMap<String, u64>,
    sessions: u64,
    first: Option<String>,
    longest_session_ms: i64,
    computed_until: String,
}

pub fn compute() -> Result<Stats, String> {
    let dir = claude_dir();
    let cache: Value = std::fs::read_to_string(dir.join("stats-cache.json")).ok()
        .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    let until = cache["lastComputedDate"].as_str().unwrap_or("").to_string();
    let mut days: BTreeMap<String, Day> = BTreeMap::new();
    for a in cache["dailyActivity"].as_array().into_iter().flatten() {
        let d = days.entry(a["date"].as_str().unwrap_or("").into()).or_default();
        d.messages = a["messageCount"].as_u64().unwrap_or(0);
        d.sessions = a["sessionCount"].as_u64().unwrap_or(0);
        d.tools = a["toolCallCount"].as_u64().unwrap_or(0);
    }
    for t in cache["dailyModelTokens"].as_array().into_iter().flatten() {
        let d = days.entry(t["date"].as_str().unwrap_or("").into()).or_default();
        for (m, n) in t["tokensByModel"].as_object().into_iter().flatten() {
            let n = n.as_u64().unwrap_or(0);
            *d.by_model.entry(m.clone()).or_default() += n;
            d.tokens += n;
        }
    }
    let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_model: BTreeMap<String, u64> = BTreeMap::new();
    for (m, u) in cache["modelUsage"].as_object().into_iter().flatten() {
        for (_, k) in KINDS {
            let n = u[k].as_u64().unwrap_or(0);
            *by_kind.entry(k.into()).or_default() += n;
            *by_model.entry(m.clone()).or_default() += n;
        }
    }
    let mut sessions = cache["totalSessions"].as_u64().unwrap_or(0);
    let mut longest = cache["longestSession"]["duration"].as_i64().unwrap_or(0);
    let mut first = cache["firstSessionDate"].as_str().and_then(parse_ts).map(local_date);

    // дни после кэша — по журналам; файлы, не менявшиеся с тех пор, не читаем
    let since = if until.is_empty() { i64::MIN } else { (day_num(&until) + 1) * 86400 - 3600 };
    let mut files = vec![];
    jsonl_files(&dir.join("projects"), &mut files);
    let mut span: HashMap<String, (i64, i64)> = HashMap::new();   // сессия -> первая и последняя метка
    let mut fresh: Vec<(String, Day)> = vec![];
    for f in files {
        let recent = std::fs::metadata(&f).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(true, |d| d.as_secs() as i64 >= since);
        if !recent { continue; }
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        for line in text.lines() {
            // быстрый отсев по метке времени до разбора JSON
            let Some(i) = line.find("\"timestamp\":\"") else { continue };
            let Some(t) = parse_ts(&line[i + 13..]) else { continue };
            // начало и конец каждой сессии — по всем строкам (и до кэша): продолженная старая сессия — не новая
            if let Some(j) = line.find("\"sessionId\":\"") {
                if let Some(sid) = line[j + 13..].split('"').next() {
                    let e = span.entry(sid.into()).or_insert((t, t));
                    e.0 = e.0.min(t);
                    e.1 = e.1.max(t);
                }
            }
            if t < since { continue; }
            let Ok(d) = serde_json::from_str::<Value>(line) else { continue };
            let date = local_date(t);
            if date.as_str() <= until.as_str() { continue; }
            let ty = d["type"].as_str().unwrap_or("");
            if ty != "user" && ty != "assistant" { continue; }
            let mut day = Day { messages: 1, ..Default::default() };
            if ty == "assistant" {
                let m = &d["message"];
                if let Some(u) = m["usage"].as_object() {
                    let model = m["model"].as_str().unwrap_or("?").to_string();
                    for (k, kk) in KINDS {
                        let n = u.get(k).and_then(Value::as_u64).unwrap_or(0);
                        day.tokens += n;
                        *by_kind.entry(kk.into()).or_default() += n;
                        *by_model.entry(model.clone()).or_default() += n;
                    }
                    if day.tokens > 0 { day.by_model.insert(model, day.tokens); }
                }
                day.tools = m["content"].as_array().map_or(0, |c| c.iter().filter(|x| x["type"] == "tool_use").count() as u64);
            }
            fresh.push((date, day));
        }
    }
    // сессии, начавшиеся после кэша, — новые; их начало — в счёт своего дня
    for (a, b) in span.values() {
        if *a >= since {
            sessions += 1;
            days.entry(local_date(*a)).or_default().sessions += 1;
            first.get_or_insert_with(|| local_date(*a));
        }
        longest = longest.max((b - a) * 1000);
    }
    for (date, x) in fresh {
        let d = days.entry(date).or_default();
        d.tokens += x.tokens;
        d.messages += x.messages;
        d.tools += x.tools;
        for (m, n) in x.by_model { *d.by_model.entry(m).or_default() += n; }
    }
    days.retain(|_, d| d.tokens > 0 || d.messages > 0);
    Ok(Stats { days, by_kind, by_model, sessions, first, longest_session_ms: longest, computed_until: until })
}

fn short(n: u64) -> String {
    let f = n as f64;
    if f >= 1e9 { format!("{:.1}b", f / 1e9) } else if f >= 1e6 { format!("{:.1}m", f / 1e6) } else if f >= 1e3 { format!("{:.1}k", f / 1e3) } else { n.to_string() }
}

impl Stats {
    /// стрики: самый длинный и текущий (до сегодня/вчера включительно)
    fn streaks(&self, today: &str) -> (u64, u64) {
        let ds: Vec<i64> = self.days.keys().map(|d| day_num(d)).collect();
        let (mut best, mut run) = (0u64, 0u64);
        for (i, d) in ds.iter().enumerate() {
            run = if i > 0 && d - ds[i - 1] == 1 { run + 1 } else { 1 };
            best = best.max(run);
        }
        let t = day_num(today);
        let cur = match ds.last() { Some(&l) if t - l <= 1 => run, _ => 0 };
        (best, cur)
    }

    pub fn to_json(&self) -> Value {
        let today = local_date(super::statusline::now_secs() as i64);
        let (best, cur) = self.streaks(&today);
        let total: u64 = self.by_kind.values().sum();
        let fav = self.by_model.iter().max_by_key(|x| x.1).map(|x| x.0.clone());
        let busiest = self.days.iter().max_by_key(|x| x.1.messages).map(|x| x.0.clone());   // как в Stats — по сообщениям
        let span_days = self.first.as_ref().map(|f| day_num(&today) - day_num(f) + 1);
        let daily: Vec<Value> = self.days.iter().map(|(date, d)| json!({
            "date": date, "tokens": d.tokens, "byModel": d.by_model, "messages": d.messages, "sessions": d.sessions, "tools": d.tools,
        })).collect();
        let mut kinds = Map::new();
        for (k, v) in &self.by_kind { kinds.insert(k.clone(), json!(v)); }
        json!({"generated": today, "cacheUntil": self.computed_until, "totalTokens": total, "tokens": kinds,
               "byModel": self.by_model, "favoriteModel": fav, "sessions": self.sessions, "activeDays": self.days.len(),
               "spanDays": span_days, "firstDay": self.first, "mostActiveDay": busiest,
               "longestStreak": best, "currentStreak": cur, "longestSessionMs": self.longest_session_ms, "daily": daily})
    }
}

pub fn main(args: &[String]) -> i32 {
    let s = match compute() {
        Ok(s) => s,
        Err(e) => { eprintln!("{e}"); return 1; }
    };
    let j = s.to_json();
    let k = &j["tokens"];
    let n = |v: &Value| short(v.as_u64().unwrap_or(0));
    let ls = j["longestSessionMs"].as_i64().unwrap_or(0) / 1000;
    println!("любимая модель: {}        всего токенов: {}", j["favoriteModel"].as_str().unwrap_or("?"), n(&j["totalTokens"]));
    println!("сессий: {}        самая длинная сессия: {}д {}ч {}м", j["sessions"], ls / 86400, ls % 86400 / 3600, ls % 3600 / 60);
    println!("активных дней: {}/{}        самый длинный стрик: {} дн.", j["activeDays"], j["spanDays"], j["longestStreak"]);
    println!("самый активный день: {}        текущий стрик: {} дн.", j["mostActiveDay"].as_str().unwrap_or("?"), j["currentStreak"]);
    println!("input {} · output {} · cache read {} · cache write {}", n(&k["inputTokens"]), n(&k["outputTokens"]),
             n(&k["cacheReadInputTokens"]), n(&k["cacheCreationInputTokens"]));
    if let Some(i) = args.iter().position(|a| a == "--json") {
        let Some(p) = args.get(i + 1) else { eprintln!("--json <путь>"); return 2; };
        if let Err(e) = std::fs::write(p, serde_json::to_string_pretty(&j).unwrap_or_default()) {
            eprintln!("{p}: {e}");
            return 1;
        }
        println!("-> {p}");
    }
    0
}
