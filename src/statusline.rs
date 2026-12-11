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
