//! Строка состояния Claude Code (settings.json → statusLine.command = "…\clawd.exe statusline"):
//! показывает остаток лимитов 5H / WEEK и дописывает замер в ~/.claude/usage-log.jsonl —
//! {"t": сек, "h5": % израсходовано, "wk": %, "h5_reset": сек, "wk_reset": сек}.
//! Пишет, только если цифры изменились или прошло 10 минут с прошлой записи.
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

pub fn log_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
    PathBuf::from(home).join(".claude").join("usage-log.jsonl")
}

fn last_record(p: &PathBuf) -> Option<Value> {
    let mut f = std::fs::File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(400))).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    serde_json::from_str(s.trim().lines().last()?).ok()
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// дописать замер, если цифры поменялись или прошло 10 минут с прошлой записи
fn append(rec: &Value) -> std::io::Result<bool> {
    let p = log_path();
    let last = last_record(&p);
    let same = last.as_ref().is_some_and(|l| l["h5"] == rec["h5"] && l["wk"] == rec["wk"]);
    let old = last.as_ref().and_then(|l| l["t"].as_u64()).unwrap_or(0);
    if same && rec["t"].as_u64().unwrap_or(0).saturating_sub(old) < 600 {
        return Ok(false);
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&p)?;
    writeln!(f, "{rec}")?;
    Ok(true)
}

/// дни от 1970-01-01 для даты (григорианский календарь)
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// смещение от UTC в часах для зоны /usage (Европа/Дублин, Лондон — летнее время с последнего воскресенья марта
/// по последнее воскресенье октября, 01:00 UTC); незнакомая зона — None
pub fn tz_offset(tz: &str, utc: i64) -> Option<i64> {
    match tz {
        "UTC" | "Etc/UTC" | "GMT" => Some(0),
        "Europe/Dublin" | "Europe/London" | "Europe/Lisbon" => {
            let y = 1970 + utc / 31_556_952;   // год с запасом — проверим соседние
            for yy in [y - 1, y, y + 1] {
                let last_sun = |m: i64| { let d31 = days(yy, m, 31); d31 - (d31 + 4).rem_euclid(7) };   // 1970-01-01 — четверг
                let (a, b) = (last_sun(3) * 86400 + 3600, last_sun(10) * 86400 + 3600);
                if utc >= a && utc < b { return Some(1); }
            }
            Some(0)
        }
        _ => None,
    }
}

/// «Dec 12, 3pm» / «Dec 16, 6am» / «Dec 12, 3:30pm» / «3pm» в зоне tz -> unix-секунды (ближайшее будущее к now)
fn parse_reset(s: &str, tz: &str, now: i64) -> Option<i64> {
    let re = regex::Regex::new(r"^(?:([A-Z][a-z]{2}) (\d{1,2}), )?(\d{1,2})(?::(\d{2}))?\s*(am|pm)$").ok()?;
    let c = re.captures(s.trim())?;
    let mut h: i64 = c[3].parse().ok()?;
    let mi: i64 = c.get(4).map_or(Some(0), |m| m.as_str().parse().ok())?;
    if &c[5] == "pm" && h != 12 { h += 12; }
    if &c[5] == "am" && h == 12 { h = 0; }
    let (ny, nm, nd) = { let z = now.div_euclid(86400) + 719468; let era = z.div_euclid(146097); let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153; let d = doy - (153 * mp + 2) / 5 + 1; let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d) };
    let (m, d) = match (c.get(1), c.get(2)) {
        (Some(mo), Some(dd)) => {
            let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|x| *x == mo.as_str())? as i64 + 1;
            (m, dd.as_str().parse().ok()?)
        }
        _ => (nm, nd),
    };
    for y in [ny, ny + 1] {
        let local = days(y, m, d) * 86400 + h * 3600 + mi * 60;
        let off = tz_offset(tz, local)?;
        let t = local - off * 3600;
        if t > now - 86400 { return Some(t); }
    }
    None
}

/// clawd usage без цифр: спросить сам Claude Code (`claude -p /usage` — бесплатно, 0 тёрнов) и записать замер.
/// Кроме 5H/WEEK в замер идут недельный лимит Fable и запросы/сеансы за 24 ч и 7 дней.
pub fn poll() -> Result<Value, String> {
    let o = std::process::Command::new("cmd")
        .args(["/C", "claude", "-p", "/usage", "--output-format", "json"])
        // свой логин из ~/.claude, а не изолированный токен сессии, из которой запущены
        .env_remove("CLAUDE_CONFIG_DIR").env_remove("CLAUDE_CODE_OAUTH_TOKEN").env_remove("CLAUDECODE")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("claude не запустился: {e}"))?;
    let j: Value = serde_json::from_slice(&o.stdout).map_err(|_| format!("claude ответил не JSON: {}", String::from_utf8_lossy(&o.stdout).chars().take(200).collect::<String>()))?;
    if j["num_turns"].as_u64().unwrap_or(0) > 0 {
        return Err("claude потратил тёрн на /usage — опрос выключен, проверь вызов".into());
    }
    let r = j["result"].as_str().unwrap_or("");
    // CLI без входа в подписку: логин истёк (is_error, «Failed to authenticate») или его нет — тогда /usage отдаёт только стоимость сеанса
    if r.contains("Failed to authenticate") || r.contains("Not logged in") {
        return Err("Claude Code CLI не вошёл в аккаунт (логин истёк) — в терминале: claude auth login".into());
    }
    if j["is_error"].as_bool() == Some(true) {
        return Err(format!("claude -p /usage вернул ошибку: {}", r.chars().take(200).collect::<String>()));
    }
    let now = now_secs() as i64;
    let line = |label: &str| -> (Value, Value) {
        let re = regex::Regex::new(&format!(r"{}: ([\d.]+)% used[^\n]*?resets ([^(\n]+?)\s*\(([^)]+)\)", regex::escape(label))).unwrap();
        match re.captures(r) {
            Some(c) => (c[1].parse::<f64>().map(Value::from).unwrap_or(Value::Null),
                        parse_reset(&c[2], &c[3], now).map(Value::from).unwrap_or(Value::Null)),
            None => (Value::Null, Value::Null),
        }
    };
    let ((h5, r5), (wk, rw), (fb, rf)) = (line("Current session"), line("Current week (all models)"), line("Current week (Fable)"));
    if h5.is_null() && wk.is_null() {
        let hint = if r.contains("Estimated cost") { " (похоже, CLI не вошёл в подписку: проверь claude auth status, вход — claude auth login)" } else { "" };
        return Err(format!("в ответе /usage нет процентов{hint}: {}", r.chars().take(200).collect::<String>()));
    }
    let act = |span: &str| -> (Value, Value) {
        let re = regex::Regex::new(&format!(r"{} · (\d+) requests · (\d+) sessions", regex::escape(span))).unwrap();
        re.captures(r).map_or((Value::Null, Value::Null), |c| (c[1].parse::<u64>().map(Value::from).unwrap_or(Value::Null), c[2].parse::<u64>().map(Value::from).unwrap_or(Value::Null)))
    };
    let ((rq24, ss24), (rq7, ss7)) = (act("Last 24h"), act("Last 7d"));
    Ok(json!({"t": now, "h5": h5, "wk": wk, "h5_reset": r5, "wk_reset": rw, "src": "cli",
              "fable": fb, "fable_reset": rf, "req24h": rq24, "sess24h": ss24, "req7d": rq7, "sess7d": ss7}))
}

/// опрос раз в `every` секунд в фоне (clawd serve)
pub fn poll_loop(every: u64) {
    std::thread::spawn(move || loop {
        match poll() {
            Ok(rec) => {
                let _ = append(&rec);
                println!("лимиты: 5H {}%, WEEK {}% израсходовано", rec["h5"], rec["wk"]);
            }
            Err(e) => eprintln!("лимиты: {e}"),
        }
        std::thread::sleep(std::time::Duration::from_secs(every));
    });
}

/// clawd usage <5H %> <WEEK %> — замер вручную (цифры из «Plan usage limits»: сколько израсходовано).
/// Когда окна сбросятся, мультик знает сам: 5H — через 5 часов, неделя — в среду в 6:00.
pub fn manual(args: &[String]) -> i32 {
    if args.is_empty() {
        return match poll() {
            Ok(rec) => {
                let w = append(&rec).map_err(|e| e.to_string());
                println!("{rec}");
                match w { Ok(true) => println!("записал в {}", log_path().display()), Ok(false) => println!("цифры те же — не записывал"), Err(e) => eprintln!("не записал: {e}") }
                0
            }
            Err(e) => { eprintln!("{e}"); 1 }
        };
    }
    let num = |i: usize| args.get(i).and_then(|s| s.trim_end_matches('%').replace(',', ".").parse::<f64>().ok());
    let (Some(h5), Some(wk)) = (num(0), num(1)) else {
        eprintln!("clawd usage — спросить claude /usage; clawd usage <5H %> <WEEK %> — вручную, например: clawd usage 4 25");
        return 2;
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let rec = json!({"t": now, "h5": h5, "wk": wk, "h5_reset": null, "wk_reset": null, "src": "manual"});
    let p = log_path();
    match std::fs::OpenOptions::new().create(true).append(true).open(&p).and_then(|mut f| writeln!(f, "{rec}")) {
        Ok(_) => {
            println!("записал в {}: 5H {h5}%, WEEK {wk}% израсходовано", p.display());
            0
        }
        Err(e) => {
            eprintln!("не записал {}: {e}", p.display());
            1
        }
    }
}

pub fn main(_args: &[String]) -> i32 {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let d: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let rl = &d["rate_limits"];
    let (h5, wk) = (&rl["five_hour"], &rl["seven_day"]);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let rec = json!({"t": now, "h5": h5["used_percentage"], "wk": wk["used_percentage"],
                     "h5_reset": h5["resets_at"], "wk_reset": wk["resets_at"]});
    if !rec["h5"].is_null() || !rec["wk"].is_null() {
        let p = log_path();
        let last = last_record(&p);
        let same = last.as_ref().is_some_and(|l| l["h5"] == rec["h5"] && l["wk"] == rec["wk"]);
        let old = last.as_ref().and_then(|l| l["t"].as_u64()).unwrap_or(0);
        if !same || now.saturating_sub(old) >= 600 {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
                let _ = writeln!(f, "{rec}");
            }
        }
    }
    let fmt = |v: &Value| v.as_f64().map(|p| format!("{:.0}%", 100.0 - p)).unwrap_or("-".into());
    let model = d["model"]["display_name"].as_str().unwrap_or("");
    println!("{}", format!("{model}  5H {}  WEEK {}", fmt(&rec["h5"]), fmt(&rec["wk"])).trim());
    0
}

#[cfg(test)]
mod tests {
    use super::parse_reset;
    #[test]
    fn dublin_winter_and_summer() {
        let now = 1797071000; // 2026-12-12 10:23 UTC
        assert_eq!(parse_reset("Dec 12, 3pm", "Europe/Dublin", now), Some(1797087600));
        assert_eq!(parse_reset("3pm", "Europe/Dublin", now), Some(1797087600));
        // 1 июля 2027, 15:30 по Дублину = 14:30 UTC
        assert_eq!(parse_reset("Jul 1, 3:30pm", "Europe/Dublin", now), Some(1814452200));
        assert_eq!(parse_reset("Jan 2, 12am", "Europe/Dublin", now), Some(1798848000));
        assert_eq!(parse_reset("Dec 12, 3pm", "America/Nowhere", now), None);
    }
}
