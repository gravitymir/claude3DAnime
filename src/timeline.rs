//! Лента событий разработки платы — материал для мультика (перенос timeline/build_timeline.py).
//!
//! Сводит в один JSON:
//!   - историю git проекта (коммиты, какие из них меняли плату);
//!   - журналы сеансов Claude Code (~/.claude/projects/*/*.jsonl): ваши запросы, сообщения
//!     между сеансами, правки файлов, разводку и проверки, ошибки, коммиты и пуши, показанные
//!     вам файлы, пересказы при сжатии переписки.
//!
//! В ленту попадает только то, что касается проекта: ход сеанса (от запроса до следующего
//! запроса) берётся, если в нём трогали путь с --match; события инструментов — только если в
//! их команде есть --match.
//!
//! Почта вырезается. Остальное (ваши реплики дословно, пути) остаётся: лента лежит в out/,
//! который не попадает в git. Для публичного ролика подписи отбирать руками.
//!
//!     clawd timeline --repo C:/Users/gravi/Documents/rust/drain_watcher
//!     clawd timeline --repo ... --glb          # ещё и плата в 3D на каждую версию
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

type Obj = Map<String, Value>;

macro_rules! obj {
    ($($k:expr => $v:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut m = Obj::new();
        $( m.insert($k.to_string(), Value::from($v)); )*
        m
    }};
}

/// \w в Python (str): буквы, цифры, подчёркивание — без комбинирующих знаков, в отличие от regex.
const W: &str = r"[\p{L}\p{N}_]";

struct Rx {
    email: Regex,
    peer: Regex,
    route: Regex,
    drc: Regex,
    unc: Regex,
    silk: Regex,
    brk: Regex,
    fence: Regex,
    qmark: Regex,
    reminder: Regex,
    picked: Regex,
    tmp: Regex,
    pcbs: Regex,
    in_repo_prefix: Regex,
    src_line: Regex,
    rule: Regex,
    err_line: Regex,
    git_commit: Regex,
    git_push: Regex,
    hash7: Regex,
    render: Regex,
}

impl Rx {
    fn new() -> Rx {
        let r = |p: &str| Regex::new(&p.replace("\\w", W)).unwrap();
        Rx {
            email: r(r"[\w.+-]+@[\w-]+\.[\w.-]+"),
            peer: r(r#"(?s)<cross-session-message[^>]*from-name="([^"]*)"[^>]*>(.*?)</cross-session-message>"#),
            route: r(r"complete: цепей (\d+), дорожек (\d+), via (\d+), ([\d.]+) с"),
            drc: r(r"Found (\d+) DRC violations"),
            unc: r(r"Found (\d+) unconnected (?:pads|items)"),
            silk: r(r"надписей: (\d+) \| текст-текст: (\d+) \| поверх пада: (\d+)"),
            brk: r(r"несвязных цепей: (\d+)"),
            fence: r(r"(?s)```.*?```"),
            qmark: r(r"[^.!?\n]*\?"),
            reminder: r(r"(?s)<system-reminder>.*?</system-reminder>"),
            picked: r(r#"(?s)"=\s*"(.*?)"(?:\s*(?:,|\.|$|\n|user notes))"#),
            tmp: r(r"scratchpad|[\\/]Temp[\\/]|side-session-notes"),
            pcbs: r(r#"[^\s"']+\.kicad_pcb"#),
            // (?:\bcd|-C)\s+["']?[^\s"';&]*<match>(?![\w.-]) — без опережающей проверки:
            // ищем каждое вхождение match, смотрим, чем кончается текст перед ним и что после
            in_repo_prefix: r(r#"(?:\bcd|-C)\s+["']?[^\s"';&]*$"#),
            src_line: r(r#"\becho\b|print\(|"%|%[sd]"#),
            rule: r(r"\[(\w+)\]: ([^\n]+)"),
            err_line: r(r"^\w*(Error|Exception)\b"),
            git_commit: r(r"\bgit\b[^|;&]*\bcommit\b"),
            git_push: r(r"\bgit\b[^|;&]*\bpush\b"),
            hash7: r(r"\b([0-9a-f]{7})\b[^\n]*\n?"),
            render: r(r"(kicad-cli\S*\s+pcb\s+render|kroute(\.exe)?\s+render)"),
        }
    }
}

// ---------------------------------------------------------------- строки как в Python
fn py_isspace(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

fn py_strip(s: &str) -> &str {
    s.trim_matches(py_isspace)
}

fn py_isword(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// str.splitlines()
fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let brk = matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}');
        if brk {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r' {
                if let Some(&(_, '\n')) = it.peek() {
                    it.next();
                    end += 1;
                }
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Текст в режиме universal newlines: \r\n и \r -> \n
fn universal(s: &str) -> String {
    if s.contains('\r') {
        s.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        s.to_string()
    }
}

fn char_prefix(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

fn char_suffix(s: &str, n: usize) -> &str {
    let len = s.chars().count();
    if len <= n {
        s
    } else {
        let (i, _) = s.char_indices().nth(len - n).unwrap();
        &s[i..]
    }
}

fn clean(rx: &Rx, s: &str, n: Option<usize>) -> String {
    let r = rx.email.replace_all(s, "<почта>");
    let s = py_strip(&r);
    match n {
        Some(n) if s.chars().count() > n => format!("{}…", char_prefix(s, n - 1)),
        _ => s.to_string(),
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map_or(true, |f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn get<'a>(v: &'a Value, k: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    v.get(k).unwrap_or(&NULL)
}

fn vs(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// x or y
fn or<'a>(x: &'a Value, y: &'a Value) -> &'a Value {
    if truthy(x) {
        x
    } else {
        y
    }
}

/// e["t"] or ""
fn t_or_empty(v: &Value) -> &str {
    if truthy(v) {
        vs(v)
    } else {
        ""
    }
}

fn int(s: &str) -> i64 {
    s.parse().unwrap_or(0)
}

/// round(x, 2): целые остаются целыми
fn round2(v: &Value) -> Value {
    if v.is_i64() || v.is_u64() {
        return v.clone();
    }
    match v.as_f64() {
        Some(f) => Value::from(format!("{:.2}", f).parse::<f64>().unwrap_or(f)),
        None => v.clone(),
    }
}

fn add(a: &Value, b: &Value) -> Value {
    let z = Value::from(0);
    let (a, b) = (or(a, &z), or(b, &z));
    match (a.as_i64(), b.as_i64()) {
        (Some(x), Some(y)) => Value::from(x + y),
        _ => Value::from(a.as_f64().unwrap_or(0.0) + b.as_f64().unwrap_or(0.0)),
    }
}

/// os.path.basename (Windows): после диска и последнего / или \
fn basename(p: &str) -> &str {
    let p = if p.len() >= 2 && p.as_bytes()[1] == b':' && p.is_char_boundary(2) { &p[2..] } else { p };
    match p.rfind(['/', '\\']) {
        Some(i) => &p[i + 1..],
        None => p,
    }
}

// ---------------------------------------------------------------- даты
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// datetime.fromisoformat -> микросекунды от эпохи (UTC; без пояса — как UTC)
fn parse_iso(s: &str) -> Option<i64> {
    let s = s.replace('Z', "+00:00");
    let b = s.as_bytes();
    let num = |a: usize, n: usize| -> Option<i64> {
        let t = s.get(a..a + n)?;
        if t.bytes().all(|c| c.is_ascii_digit()) {
            t.parse().ok()
        } else {
            None
        }
    };
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let mut micros = 0i64;
    let mut secs = days_from_civil(y, mo, d) * 86400;
    let mut i = 10;
    if i < b.len() {
        i += 1; // T или пробел
        let h = num(i, 2)?;
        i += 2;
        let mut mi = 0;
        let mut se = 0;
        if b.get(i) == Some(&b':') {
            mi = num(i + 1, 2)?;
            i += 3;
            if b.get(i) == Some(&b':') {
                se = num(i + 1, 2)?;
                i += 3;
                if matches!(b.get(i), Some(b'.') | Some(b',')) {
                    i += 1;
                    let st = i;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    let mut f: String = s[st..i].chars().take(6).collect();
                    while f.len() < 6 {
                        f.push('0');
                    }
                    micros = f.parse().ok()?;
                }
            }
        }
        secs += h * 3600 + mi * 60 + se;
        if i < b.len() {
            let sign = match b[i] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let oh = num(i + 1, 2)?;
            let mut j = i + 3;
            if b.get(j) == Some(&b':') {
                j += 1;
            }
            let om = num(j, 2).unwrap_or(0);
            j += 2;
            let mut os = 0;
            if b.get(j) == Some(&b':') {
                os = num(j + 1, 2).unwrap_or(0);
            }
            secs -= sign * (oh * 3600 + om * 60 + os);
        }
    }
    Some(secs * 1_000_000 + micros)
}

fn ts(s: &str) -> f64 {
    parse_iso(s).map_or(0.0, |u| u as f64 / 1e6)
}

fn fmt_utc(secs: i64) -> (i64, i64, i64, i64, i64, i64) {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    (y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

fn iso(s: &str) -> String {
    let u = parse_iso(s).unwrap_or(0);
    let (y, m, d, h, mi, se) = fmt_utc(u.div_euclid(1_000_000));
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z", y, m, d, h, mi, se, u.rem_euclid(1_000_000) / 1000)
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d, h, mi, se) = fmt_utc(secs);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00", y, m, d, h, mi, se)
}

// ---------------------------------------------------------------- git
fn git(repo: &str, a: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(repo).args(a).stdin(Stdio::null()).output();
    match o {
        Ok(o) => universal(&String::from_utf8_lossy(&o.stdout)),
        Err(_) => String::new(),
    }
}

fn git_commits(repo: &str, pcb: &str) -> Vec<Obj> {
    let out = git(repo, &["log", "--reverse", "--format=%x1e%H%x1f%aI%x1f%an%x1f%s%x1f%b", "--name-only"]);
    let mut commits = Vec::new();
    for rec in out.split('\x1e').skip(1) {
        let (head, files) = rec.split_once('\n').unwrap_or((rec, ""));
        let parts: Vec<&str> = head.split('\x1f').collect();
        if parts.len() < 4 {
            continue;
        }
        let (h, date, author, subj) = (parts[0], parts[1], parts[2], parts[3]);
        // тело коммита идёт в последнем поле до конца заголовка, имена файлов — после пустой строки
        let tail = format!("{}\n{}", parts.get(4).copied().unwrap_or(""), files);
        let names: Vec<&str> = if tail.contains("\n\n") {
            splitlines(tail.rsplit("\n\n").next().unwrap())
        } else {
            splitlines(files)
        };
        let names: Vec<String> = names.iter().map(|l| py_strip(l)).filter(|l| !l.is_empty()).map(String::from).collect();
        let areas: BTreeSet<String> =
            names.iter().map(|n| if n.contains('/') { n.split('/').next().unwrap().to_string() } else { ".".into() }).collect();
        commits.push(obj! {
            "hash" => h, "short" => char_prefix(h, 7), "t" => iso(date), "author" => author,
            "subject" => subj, "files" => names.len() as i64,
            "board_changed" => names.iter().any(|n| n == pcb),
            "areas" => areas.into_iter().collect::<Vec<_>>(),
        });
    }
    commits
}

// ---------------------------------------------------------------- журналы
/// Вопрос в конце ответа Клода (последнее предложение с «?» в последних 400 знаках) или пусто.
fn question(rx: &Rx, text: &str) -> String {
    let no_code = rx.fence.replace_all(text, " ");
    let tail = char_suffix(&no_code, 400);
    match rx.qmark.find_iter(tail).last() {
        Some(m) => clean(rx, m.as_str().trim_matches([' ', '*', '-']), Some(300)),
        None => String::new(),
    }
}

/// text_of и result_text в оригинале одинаковые
fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => {
            let out: Vec<&str> = a
                .iter()
                .filter(|x| x.is_object() && get(x, "type") == "text")
                .map(|x| vs(get(x, "text")))
                .collect();
            out.join("\n")
        }
        _ => String::new(),
    }
}

fn key_of(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

struct Sess {
    id: Option<String>,
    title: Value,
    first: Value,
    last: Value,
    cost_usd: Value,
}

/// События одного журнала. Ход сеанса копится и сбрасывается в ленту, только если
/// в нём трогали проект.
fn scan_session(rx: &Rx, text: &str, mtch: &str) -> (Sess, Vec<Obj>) {
    let mut sess = Sess { id: None, title: Value::Null, first: Value::Null, last: Value::Null, cost_usd: Value::Null };
    let mut events: Vec<Obj> = Vec::new();
    let mut turn: Vec<Obj> = Vec::new();
    let mut turn_hit = false;
    let mut pending: HashMap<String, (Value, Value, Value)> = HashMap::new(); // tool_use_id -> (t, name, input)
    let mut said = String::new(); // последний текст Клода в этом сеансе: был ли там вопрос

    fn flush(events: &mut Vec<Obj>, turn: &mut Vec<Obj>, turn_hit: &mut bool) {
        if *turn_hit {
            events.append(turn);
        } else {
            events.extend(turn.drain(..).filter(|e| truthy(e.get("tool_hit").unwrap_or(&Value::Null))));
        }
        turn.clear();
        *turn_hit = false;
    }

    for line in text.split('\n') {
        let d: Value = match serde_json::from_str(line) {
            Ok(v @ Value::Object(_)) => v,
            _ => continue,
        };
        let ty = get(&d, "type").as_str();
        let sid = get(&d, "sessionId");
        if truthy(sid) && sess.id.is_none() {
            sess.id = Some(vs(sid).to_string());
        }
        if ty == Some("custom-title") {
            sess.title = get(&d, "customTitle").clone();
            continue;
        }
        if ty == Some("cost-state") {
            // точное значение дробного числа — round(x, 2) чувствителен к последнему биту
            let exact = parse_exact(line).unwrap_or_else(|| d.clone());
            let c = exact.get("totalCostUSD").cloned().unwrap_or(Value::from(0));
            sess.cost_usd = round2(&c);
            continue;
        }
        let t = get(&d, "timestamp").clone();
        if truthy(&t) {
            if !truthy(&sess.first) {
                sess.first = t.clone();
            }
            sess.last = t.clone();
        }
        if ty == Some("file-history-delta") {
            let p = vs(or(get(&d, "trackingPath"), &Value::Null));
            if let Some((_, rest)) = p.split_once(mtch) {
                turn_hit = true;
                let file = rest.trim_start_matches(['\\', '/']).replace('\\', "/");
                turn.push(obj! {"t" => t, "kind" => "edit", "file" => file});
            }
            continue;
        }
        if truthy(get(&d, "isSidechain")) {
            continue;
        }
        let empty = Value::Object(Obj::new());
        let msg = or(get(&d, "message"), &empty);
        if ty == Some("user") {
            let c = get(msg, "content");
            if truthy(get(&d, "isCompactSummary")) {
                turn.push(obj! {"t" => t, "kind" => "chapter", "text" => clean(rx, &text_of(c), Some(6000))});
                continue;
            }
            let is_tr = |x: &Value| x.is_object() && get(x, "type") == "tool_result";
            if let Value::Array(a) = c {
                if a.iter().any(is_tr) {
                    for x in a.iter().filter(|x| is_tr(x)) {
                        if let Some(tu) = pending.remove(&key_of(get(x, "tool_use_id"))) {
                            turn.extend(tool_events(rx, &t, &tu, &text_of(get(x, "content")), mtch));
                        }
                    }
                    continue;
                }
            }
            let txt = text_of(c);
            let peers: Vec<(String, String)> =
                rx.peer.captures_iter(&txt).map(|m| (m[1].to_string(), m[2].to_string())).collect();
            if !peers.is_empty() {
                flush(&mut events, &mut turn, &mut turn_hit);
                for (name, body) in peers {
                    turn.push(obj! {"t" => t.clone(), "kind" => "peer", "from" => name, "text" => clean(rx, &body, Some(1500))});
                }
                continue;
            }
            let origin = get(or(get(&d, "origin"), &empty), "kind");
            let body = py_strip(&txt);
            if origin == "human" || (!body.is_empty() && !body.starts_with('<')) {
                let b = rx.reminder.replace_all(body, "");
                let body = py_strip(&b);
                if !body.is_empty() {
                    flush(&mut events, &mut turn, &mut turn_hit);
                    let mut ev = obj! {"t" => t, "kind" => "request", "text" => clean(rx, body, Some(1500))};
                    let q = question(rx, &said);
                    if !q.is_empty() {
                        ev.insert("asked".into(), Value::from(q)); // развилка: Клод спросил, человек ответил
                    }
                    turn.push(ev);
                    said.clear();
                }
            }
            continue;
        }
        if ty == Some("assistant") {
            if let Value::Array(a) = get(msg, "content") {
                for x in a {
                    if !x.is_object() {
                        continue;
                    }
                    if get(x, "type") == "text" && !py_strip(vs(get(x, "text"))).is_empty() {
                        said = vs(get(x, "text")).to_string();
                    }
                    if get(x, "type") == "tool_use" {
                        let inp = or(get(x, "input"), &empty).clone();
                        let raw = serde_json::to_string(&inp).unwrap_or_default();
                        pending.insert(key_of(get(x, "id")), (t.clone(), get(x, "name").clone(), inp));
                        if raw.contains(mtch) {
                            turn_hit = true;
                        }
                    }
                }
            }
        }
    }
    flush(&mut events, &mut turn, &mut turn_hit);
    for e in events.iter_mut() {
        e.shift_remove("tool_hit");
    }
    (sess, events)
}

fn tool_events(rx: &Rx, t_res: &Value, tu: &(Value, Value, Value), res: &str, mtch: &str) -> Vec<Obj> {
    let (t, name, inp) = tu;
    let raw = serde_json::to_string(inp).unwrap_or_default();
    let hit = raw.contains(mtch);
    let mut out = Vec::new();
    let name = name.as_str().unwrap_or("");
    let iget = |k: &str| get(inp, k);
    if name == "SendUserFile" {
        let files: Vec<String> = match iget("files") {
            Value::Array(a) => a.iter().map(|p| basename(vs(p)).to_string()).collect(),
            _ => vec![],
        };
        out.push(obj! {"t" => t.clone(), "kind" => "show", "files" => files,
                       "text" => clean(rx, vs(iget("caption")), Some(300)), "tool_hit" => false});
        return out;
    }
    if name == "AskUserQuestion" {
        // вопрос с кнопками: ответ человека — тоже развилка
        let q0 = match iget("questions") {
            Value::Array(a) if !a.is_empty() => vs(get(&a[0], "question")).to_string(),
            _ => String::new(),
        };
        let picked: Vec<&str> = rx.picked.captures_iter(res).map(|m| m.get(1).unwrap().as_str()).collect();
        let text = if picked.is_empty() { res.to_string() } else { picked.join("; ") };
        out.push(obj! {"t" => t_res.clone(), "kind" => "request", "asked" => clean(rx, &q0, Some(300)),
                       "text" => clean(rx, &text, Some(1500)), "tool_hit" => false});
        return out;
    }
    if name == "SendMessage" {
        let to = inp.get("to").cloned().unwrap_or(Value::from(""));
        out.push(obj! {"t" => t.clone(), "kind" => "send", "to" => to,
                       "text" => clean(rx, vs(iget("message")), Some(1500)), "tool_hit" => false});
        return out;
    }
    if !(name == "Bash" || name == "PowerShell") || !hit {
        return out;
    }
    let cmd = vs(iget("command"));
    // «плата» — сам проект; «тест» — копии платы во временных папках (стресс-тесты kroute)
    // (по самой плате в команде: рендер в Temp настоящей платы — всё равно «плата»)
    let pcbs: Vec<&str> = rx.pcbs.find_iter(cmd).map(|m| m.as_str()).collect();
    let in_repo = !mtch.is_empty()
        && cmd.match_indices(mtch).any(|(i, _)| {
            let after = cmd[i + mtch.len()..].chars().next();
            let ok_after = !matches!(after, Some(c) if py_isword(c) || c == '.' || c == '-');
            ok_after && rx.in_repo_prefix.is_match(&cmd[..i])
        })
        || mtch.is_empty() && rx.in_repo_prefix.is_match(cmd);
    let scope = if !pcbs.is_empty() {
        if pcbs.iter().all(|p| rx.tmp.is_match(p)) { "test" } else { "board" }
    } else if in_repo || !rx.tmp.is_match(cmd) {
        // check.sh в репозитории, вывод в файл во Temp — всё равно плата
        "board"
    } else {
        "test"
    };
    // строки исходников (echo/print с той же фразой) — не события: так выглядит чтение check.sh
    let res: String = splitlines(res).into_iter().filter(|l| !rx.src_line.is_match(l)).collect::<Vec<_>>().join("\n");
    let res = res.as_str();
    let mut ev = |k: Obj| {
        let mut e = obj! {"t" => t_res.clone(), "tool_hit" => true, "scope" => scope};
        e.extend(k);
        out.push(e);
    };
    for m in rx.route.captures_iter(res) {
        ev(obj! {"kind" => "route", "nets" => int(&m[1]), "tracks" => int(&m[2]), "vias" => int(&m[3]),
                 "seconds" => m[4].parse::<f64>().unwrap_or(0.0)});
    }
    let drc: Vec<i64> = rx.drc.captures_iter(res).map(|m| int(&m[1])).collect();
    let unc: Vec<i64> = rx.unc.captures_iter(res).map(|m| int(&m[1])).collect();
    if !drc.is_empty() || !unc.is_empty() {
        ev(obj! {"kind" => "check", "drc" => drc.iter().max().copied(), "unconnected" => unc.iter().max().copied()});
    }
    for m in rx.silk.captures_iter(res) {
        if int(&m[2]) != 0 || int(&m[3]) != 0 {
            ev(obj! {"kind" => "problem", "what" => "шелкография",
                     "text" => format!("текст на тексте {}, поверх пада {}", &m[2], &m[3])});
        }
    }
    for m in rx.brk.captures_iter(res) {
        if int(&m[1]) != 0 {
            ev(obj! {"kind" => "problem", "what" => "разрыв", "text" => format!("несвязных цепей: {}", &m[1])});
        }
    }
    if res.contains("РАЗВОДКА НЕ УДАЛАСЬ") {
        ev(obj! {"kind" => "problem", "what" => "разводка", "text" => "разводка не удалась"});
    }
    if let Some(&mx) = drc.iter().max() {
        if mx > 0 {
            let rule = rx.rule.captures(res).map(|r| format!(" - {}", &r[2])).unwrap_or_default();
            ev(obj! {"kind" => "problem", "what" => "DRC", "text" => format!("нарушений DRC: {}{}", mx, rule)});
        }
    }
    if res.contains("Traceback (most recent call last)") {
        let last = splitlines(res).into_iter().filter(|l| rx.err_line.is_match(py_strip(l))).last();
        ev(obj! {"kind" => "problem", "what" => "ошибка", "text" => clean(rx, last.unwrap_or("Traceback"), Some(300))});
    }
    // коммит и пуш — только в репозитории проекта (не kroute и не другие репозитории)
    if in_repo && rx.git_commit.is_match(cmd) {
        let h = rx.hash7.captures(res).map(|c| c[1].to_string());
        ev(obj! {"kind" => "commit_cmd", "hash" => h});
    }
    if in_repo && rx.git_push.is_match(cmd) && !res.contains("rejected") {
        ev(obj! {"kind" => "push"});
    }
    if cmd.contains("export.sh") && res.contains("гербера:") {
        ev(obj! {"kind" => "export"});
    }
    if rx.render.is_match(cmd) {
        ev(obj! {"kind" => "render"});
    }
    out
}

// ---------------------------------------------------------------- пути
fn abspath(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// os.path.relpath (Windows: сравнение без учёта регистра)
fn relpath(path: &Path, start: &Path) -> String {
    let comps = |p: &Path| -> Vec<String> {
        abspath(p)
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(|c| match c {
                Component::Prefix(p) => p.as_os_str().to_string_lossy().to_string(),
                Component::RootDir => "\\".into(),
                c => c.as_os_str().to_string_lossy().to_string(),
            })
            .collect()
    };
    let (a, b) = (comps(path), comps(start));
    let n = a.iter().zip(&b).take_while(|(x, y)| x.to_lowercase() == y.to_lowercase()).count();
    let mut parts: Vec<String> = vec!["..".into(); b.len() - n];
    parts.extend(a[n..].iter().cloned());
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("\\")
    }
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("timeline")
}

// ---------------------------------------------------------------- плата в 3D
// 3D-модели, которых нет в библиотеке KiCad, — похожие замены, чтобы деталь не пропадала с платы
// (ранние версии drain_watcher ставили кнопки TS-1187A: в KiCad 10 этого .step нет — кнопки исчезали)
const MODEL_SUBST: [(&str, &str); 1] = [("SW_Push_1P1T_XKB_TS-1187A", "SW_SPST_SKQG_WithoutStem")];
fn kicad_3d_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("KICAD10_3DMODEL_DIR") {
        return Some(PathBuf::from(d));
    }
    let d = PathBuf::from(r"C:\Program Files\KiCad\10.0\share\kicad\3dmodels");
    d.exists().then_some(d)
}
fn substitute_models(pcb: &Path) {
    let (Ok(text), Some(dir)) = (std::fs::read_to_string(pcb), kicad_3d_dir()) else { return };
    let mut out = text.clone();
    for (from, to) in MODEL_SUBST {
        if !out.contains(from) {
            continue;
        }
        let missing = std::fs::read_dir(&dir).ok().map_or(true, |it| {
            !it.flatten().any(|e| std::fs::read_dir(e.path()).ok().is_some_and(|mut f| f.any(|x| x.is_ok_and(|x| x.file_name().to_string_lossy().starts_with(from)))))
        });
        if missing {
            out = out.replace(from, to);
        }
    }
    if out != text {
        let _ = std::fs::write(pcb, out);
    }
}
// названия микросхем этой версии (U2 → INA228): сцена печатает их на корпусах, где у модели нет своей маркировки
fn part_values(repo: &str, hash: &str, pcb: &str, dst: &Path) {
    if dst.exists() {
        return;
    }
    let Ok(o) = Command::new("git").args(["-C", repo, "show", &format!("{}:{}", hash, pcb.replace('\\', "/"))]).stdin(Stdio::null()).stderr(Stdio::null()).output() else { return };
    let text = String::from_utf8_lossy(&o.stdout);
    let re = Regex::new(r#"(?s)\(property "Reference" "((?:U|Q|MK)\d+)".*?\(property "Value" "([^"]*)""#).unwrap();
    let mut m = Map::new();
    for cap in re.captures_iter(&text) {
        m.entry(cap[1].to_string()).or_insert(Value::from(cap[2].to_string()));
    }
    if !m.is_empty() {
        let _ = std::fs::write(dst, Value::Object(m).to_string());
    }
}
fn board_glbs(repo: &str, pcb: &str, commits: &mut [Obj], outdir: &Path, kroute: &str, style: &str) -> Result<(), String> {
    std::fs::create_dir_all(outdir).map_err(|e| format!("{}: {}", outdir.display(), e))?;
    let proj = match pcb.rfind(['/', '\\']) {
        Some(i) => &pcb[..i],
        None => "",
    };
    let here = here();
    for c in commits.iter_mut() {
        if c.get("board_changed") != Some(&Value::Bool(true)) {
            continue;
        }
        let short = vs(&c["short"]).to_string();
        let dst = outdir.join(format!("{}.glb", short));
        c.insert("glb".into(), Value::from(relpath(&dst, &here).replace('\\', "/")));
        part_values(repo, vs(&c["hash"]), pcb, &outdir.join(format!("{}.parts.json", short)));
        if dst.exists() {
            continue;
        }
        let tmp = std::env::temp_dir().join(format!(
            "tl_{}_{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let r = (|| -> Result<(), String> {
            // плата и всё рядом с ней в этой версии (правила, проект, библиотека)
            let arch = Command::new("git")
                .args(["-C", repo, "archive", vs(&c["hash"]), proj])
                .stdin(Stdio::null())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("git: {}", e))?
                .stdout;
            let mut tar = Command::new("tar")
                .arg("-x")
                .arg("-C")
                .arg(&tmp)
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|e| format!("tar: {}", e))?;
            tar.stdin.take().unwrap().write_all(&arch).map_err(|e| format!("tar: {}", e))?;
            let st = tar.wait().map_err(|e| format!("tar: {}", e))?;
            if !st.success() {
                return Err(format!("tar завершился с кодом {:?}", st.code()));
            }
            let src = tmp.join(pcb);
            substitute_models(&src);
            let r = Command::new(kroute)
                .arg("glb")
                .arg(&src)
                .arg("-o")
                .arg(&dst)
                .arg("--style")
                .arg(style)
                .stdin(Stdio::null())
                .output();
            let (code_ok, stdout, stderr) = match r {
                Ok(o) => (
                    o.status.success(),
                    universal(&String::from_utf8_lossy(&o.stdout)),
                    universal(&String::from_utf8_lossy(&o.stderr)),
                ),
                Err(e) => return Err(format!("{}: {}", kroute, e)),
            };
            let ok = code_ok && dst.exists();
            let t = vs(&c["t"]).to_string();
            println!("  плата {} {}: {}", short, char_prefix(&t, 10), if ok { "ok" } else { "не собралась" });
            if !ok {
                c.insert("glb".into(), Value::Null);
                let s = if stderr.is_empty() { &stdout } else { &stderr };
                let s = py_strip(s);
                let last = if s.is_empty() { "?" } else { splitlines(s).last().copied().unwrap_or("") };
                c.insert("glb_error".into(), Value::from(clean(&Rx::new(), last, Some(300))));
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        r?;
    }
    Ok(())
}

fn newest_kroute() -> String {
    let base = home().join("Documents").join("rust").join("autorouter");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !n.to_lowercase().starts_with("target") {
                continue;
            }
            let p = e.path().join("release").join("kroute.exe");
            if let Ok(m) = std::fs::metadata(&p).and_then(|m| m.modified()) {
                if best.as_ref().map_or(true, |(bm, _)| m > *bm) {
                    best = Some((m, p));
                }
            }
        }
    }
    best.map(|(_, p)| p.to_string_lossy().to_string()).unwrap_or_else(|| "kroute".into())
}

// ---------------------------------------------------------------- сборка
/// JSON с точным разбором дробных чисел (как float() в Python): serde_json без float_roundtrip
/// может ошибиться на последний бит, а замеры с 17 знаками копируются в ленту как есть.
fn parse_exact(s: &str) -> Option<Value> {
    fn ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r') {
            *i += 1;
        }
    }
    fn val(s: &str, i: &mut usize, depth: usize) -> Option<Value> {
        let b = s.as_bytes();
        if depth > 500 {
            return None;
        }
        ws(b, i);
        match *b.get(*i)? {
            b'{' => {
                *i += 1;
                let mut m = Obj::new();
                ws(b, i);
                if b.get(*i) == Some(&b'}') {
                    *i += 1;
                    return Some(Value::Object(m));
                }
                loop {
                    ws(b, i);
                    let k = match val(s, i, depth + 1)? {
                        Value::String(k) => k,
                        _ => return None,
                    };
                    ws(b, i);
                    if b.get(*i) != Some(&b':') {
                        return None;
                    }
                    *i += 1;
                    let v = val(s, i, depth + 1)?;
                    m.insert(k, v);
                    ws(b, i);
                    match b.get(*i)? {
                        b',' => *i += 1,
                        b'}' => {
                            *i += 1;
                            return Some(Value::Object(m));
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                *i += 1;
                let mut a = Vec::new();
                ws(b, i);
                if b.get(*i) == Some(&b']') {
                    *i += 1;
                    return Some(Value::Array(a));
                }
                loop {
                    a.push(val(s, i, depth + 1)?);
                    ws(b, i);
                    match b.get(*i)? {
                        b',' => *i += 1,
                        b']' => {
                            *i += 1;
                            return Some(Value::Array(a));
                        }
                        _ => return None,
                    }
                }
            }
            b'"' => {
                let st = *i;
                *i += 1;
                while *i < b.len() && b[*i] != b'"' {
                    *i += if b[*i] == b'\\' { 2 } else { 1 };
                }
                *i += 1;
                serde_json::from_str::<String>(s.get(st..*i)?).ok().map(Value::String)
            }
            b't' if s[*i..].starts_with("true") => {
                *i += 4;
                Some(Value::Bool(true))
            }
            b'f' if s[*i..].starts_with("false") => {
                *i += 5;
                Some(Value::Bool(false))
            }
            b'n' if s[*i..].starts_with("null") => {
                *i += 4;
                Some(Value::Null)
            }
            _ => {
                let st = *i;
                while *i < b.len() && matches!(b[*i], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    *i += 1;
                }
                let t = &s[st..*i];
                // проверка формы числа — у serde_json, значение — у str::parse
                let n: serde_json::Number = serde_json::from_str(t).ok()?;
                if n.is_f64() {
                    Some(Value::from(t.parse::<f64>().ok()?))
                } else {
                    Some(Value::Number(n))
                }
            }
        }
    }
    let mut i = 0;
    let v = val(s, &mut i, 0)?;
    ws(s.as_bytes(), &mut i);
    if i == s.len() {
        Some(v)
    } else {
        None
    }
}

/// замеры лимитов из журнала строки состояния, в пределах истории:
/// [мс, 5H %, WEEK %, сброс 5H, сброс WEEK] (проценты — израсходовано)
fn load_usage(path: &Path, events: &[Obj]) -> Vec<Value> {
    let tss: Vec<&str> = events.iter().filter_map(|e| e.get("t")).filter(|t| truthy(t)).map(vs).collect();
    if tss.is_empty() || !path.exists() {
        return vec![];
    }
    let t0 = ts(tss.iter().min().unwrap()) - 7.0 * 86400.0;
    let t1 = ts(tss.iter().max().unwrap()) + 3600.0;
    let text = match std::fs::read(path) {
        Ok(b) => universal(&String::from_utf8_lossy(&b)),
        Err(_) => return vec![],
    };
    let mut out = Vec::new();
    for line in text.split('\n') {
        let r: Value = match parse_exact(line).ok_or(()) {
            Ok(v @ Value::Object(_)) => v,
            _ => continue,
        };
        let t = r.get("t").and_then(Value::as_f64).unwrap_or(0.0);
        if t0 <= t && t <= t1 {
            let ms = match r["t"].as_i64() {
                Some(i) => Value::from(i * 1000),
                None => Value::from(t * 1000.0),
            };
            out.push(Value::Array(vec![
                ms,
                get(&r, "h5").clone(),
                get(&r, "wk").clone(),
                get(&r, "h5_reset").clone(),
                get(&r, "wk_reset").clone(),
            ]));
        }
    }
    out
}

/// float как repr() в Python: 1e+16, 1e-05
fn py_float(n: &serde_json::Number) -> String {
    let s = n.to_string(); // кратчайшие цифры (ryu), но свои правила записи
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.as_str()),
    };
    let (mant, exp) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => (s, 0),
    };
    let (ip, fp) = mant.split_once('.').unwrap_or((mant, ""));
    // цифры d1d2..dn и показатель: значение = 0.d1d2..dn * 10^point
    let all = format!("{}{}", ip, fp);
    let lead = all.len() - all.trim_start_matches('0').len();
    let digits = all.trim_matches('0');
    if digits.is_empty() {
        return format!("{}0.0", if neg { "-" } else { "" });
    }
    let point = ip.len() as i32 - lead as i32 + exp; // позиция запятой относительно первой значащей цифры
    let e10 = point - 1; // показатель в научной записи
    let mut out = String::from(if neg { "-" } else { "" });
    if (-4..16).contains(&e10) {
        if point <= 0 {
            out.push_str("0.");
            out.extend(std::iter::repeat('0').take((-point) as usize));
            out.push_str(digits);
        } else if point as usize >= digits.len() {
            out.push_str(digits);
            out.extend(std::iter::repeat('0').take(point as usize - digits.len()));
            out.push_str(".0");
        } else {
            out.push_str(&digits[..point as usize]);
            out.push('.');
            out.push_str(&digits[point as usize..]);
        }
    } else {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push_str(&format!("e{}{:02}", if e10 < 0 { '-' } else { '+' }, e10.abs()));
    }
    out
}

/// json.dump(..., ensure_ascii=False, indent=1)
fn dump(v: &Value, level: usize, out: &mut String) {
    let pad = |out: &mut String, l: usize| {
        out.push('\n');
        out.extend(std::iter::repeat(' ').take(l));
    };
    match v {
        Value::Array(a) if !a.is_empty() => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(out, level + 1);
                dump(x, level + 1, out);
            }
            pad(out, level);
            out.push(']');
        }
        Value::Object(o) if !o.is_empty() => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(out, level + 1);
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push_str(": ");
                dump(x, level + 1, out);
            }
            pad(out, level);
            out.push('}');
        }
        Value::Number(n) if n.is_f64() => out.push_str(&py_float(n)),
        v => out.push_str(&serde_json::to_string(v).unwrap()),
    }
}

const USAGE: &str = "usage: clawd timeline [-h] --repo REPO [--pcb PCB] [--match MATCH] [--projects PROJECTS] [--out OUT]\n                      [--usage USAGE] [--glb] [--kroute KROUTE] [--style STYLE]";

struct Args {
    repo: String,
    pcb: String,
    mtch: Option<String>,
    projects: String,
    out: Option<String>,
    usage: String,
    glb: bool,
    kroute: Option<String>,
    style: String,
}

fn parse_args(argv: &[String]) -> Result<Args, String> {
    const OPTS: [&str; 9] = ["--repo", "--pcb", "--match", "--projects", "--out", "--usage", "--glb", "--kroute", "--style"];
    let mut v: HashMap<&str, String> = HashMap::new();
    let mut glb = false;
    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        i += 1;
        if a == "-h" || a == "--help" {
            return Err(String::new());
        }
        if !a.starts_with("--") {
            return Err(format!("unrecognized arguments: {}", a));
        }
        let (k, inline) = match a.split_once('=') {
            Some((k, x)) => (k, Some(x.to_string())),
            None => (a.as_str(), None),
        };
        let cands: Vec<&str> = if OPTS.contains(&k) { vec![OPTS.iter().find(|o| **o == k).copied().unwrap()] } else { OPTS.iter().copied().filter(|o| o.starts_with(k)).collect() };
        let opt = match cands.as_slice() {
            [o] => *o,
            [] => return Err(format!("unrecognized arguments: {}", a)),
            _ => return Err(format!("ambiguous option: {} could match {}", k, cands.join(", "))),
        };
        if opt == "--glb" {
            if inline.is_some() {
                return Err(format!("argument --glb: ignored explicit argument '{}'", inline.unwrap()));
            }
            glb = true;
            continue;
        }
        let val = match inline {
            Some(x) => x,
            None => {
                if i >= argv.len() {
                    return Err(format!("argument {}: expected one argument", opt));
                }
                i += 1;
                argv[i - 1].clone()
            }
        };
        v.insert(opt, val);
    }
    let home = home();
    Ok(Args {
        repo: v.remove("--repo").ok_or("the following arguments are required: --repo")?,
        pcb: v.remove("--pcb").unwrap_or_else(|| "hardware/drain_watcher.kicad_pcb".into()),
        mtch: v.remove("--match"),
        projects: v.remove("--projects").unwrap_or_else(|| home.join(".claude").join("projects").to_string_lossy().into()),
        out: v.remove("--out"),
        usage: v.remove("--usage").unwrap_or_else(|| home.join(".claude").join("usage-log.jsonl").to_string_lossy().into()),
        glb,
        kroute: v.remove("--kroute"),
        style: v.remove("--style").unwrap_or_else(|| "galv".into()),
    })
}

pub fn main(argv: &[String]) -> i32 {
    let a = match parse_args(argv) {
        Ok(a) => a,
        Err(e) if e.is_empty() => {
            println!("{}", USAGE);
            return 0;
        }
        Err(e) => {
            eprintln!("{}\nclawd timeline: error: {}", USAGE, e);
            return 2;
        }
    };
    let rx = Rx::new();
    let repo = abspath(Path::new(&a.repo)).to_string_lossy().to_string();
    let name = basename(repo.trim_end_matches(['\\', '/'])).to_string();
    let mtch = a.mtch.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| name.clone());
    let out: PathBuf = match &a.out {
        Some(o) if !o.is_empty() => PathBuf::from(o),
        _ => here().join("out").join(format!("{}.json", name)),
    };
    let out_dir = out.parent().map(Path::to_path_buf).unwrap_or_default();
    if !out_dir.as_os_str().is_empty() {
        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            eprintln!("{}: {}", out_dir.display(), e);
            return 1;
        }
    }

    let mut commits = git_commits(&repo, &a.pcb);
    let changed = commits.iter().filter(|c| c.get("board_changed") == Some(&Value::Bool(true))).count();
    println!("git: коммитов {}, плата менялась в {}", commits.len(), changed);

    let mut sessions = Obj::new();
    let mut events: Vec<Obj> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new(); // (dir\file, путь)
    let visible = |n: &str| !n.starts_with('.');
    if let Ok(rd) = std::fs::read_dir(&a.projects) {
        for d in rd.flatten() {
            let dn = d.file_name().to_string_lossy().to_string();
            if !visible(&dn) || !d.path().is_dir() {
                continue;
            }
            if let Ok(rd2) = std::fs::read_dir(d.path()) {
                for f in rd2.flatten() {
                    let fname = f.file_name().to_string_lossy().to_string();
                    if visible(&fname) && fname.to_lowercase().ends_with(".jsonl") && f.path().is_file() {
                        files.push((format!("{}\\{}", dn, fname), f.path()));
                    }
                }
            }
        }
    }
    files.sort();
    // журналы читаются параллельно, сводятся по порядку
    let scanned: Vec<std::sync::Mutex<Option<(Sess, Vec<Obj>)>>> = files.iter().map(|_| Default::default()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(files.len().max(1));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= files.len() {
                    break;
                }
                let Ok(bytes) = std::fs::read(&files[i].1) else { continue };
                let text = universal(&String::from_utf8_lossy(&bytes));
                drop(bytes);
                if !text.contains(mtch.as_str()) {
                    continue; // быстрый отсев
                }
                *scanned[i].lock().unwrap() = Some(scan_session(&rx, &text, &mtch));
            });
        }
    });
    for ((rel, p), slot) in files.iter().zip(scanned) {
        let Some((s, mut ev)) = slot.into_inner().unwrap() else { continue };
        if ev.is_empty() {
            continue;
        }
        let fname = p.file_name().unwrap().to_string_lossy().to_string();
        let sid = s.id.clone().filter(|x| !x.is_empty()).unwrap_or_else(|| char_prefix(&fname, fname.chars().count().saturating_sub(6)).to_string());
        if let Some(Value::Object(old)) = sessions.get_mut(&sid) {
            // тот же сеанс в двух папках проектов
            if t_or_empty(&s.last) > t_or_empty(&old["last"]) {
                let t = or(&s.title, &old["title"]).clone();
                old.insert("title".into(), t); // название — из более позднего файла
            }
            let pick = |x: &Value, y: &Value, min: bool| -> Value {
                let c: Vec<&str> = [x, y].into_iter().filter(|v| truthy(v)).map(vs).collect();
                let r = if min { c.iter().min() } else { c.iter().max() };
                r.map_or(Value::Null, |s| Value::from(*s))
            };
            let first = pick(&old["first"], &s.first, true);
            let last = pick(&old["last"], &s.last, false);
            old.insert("first".into(), first);
            old.insert("last".into(), last);
            if let Some(Value::Array(f)) = old.get_mut("files") {
                f.push(Value::from(rel.clone()));
            }
            let cost = round2(&add(&old["cost_usd"], &s.cost_usd));
            old.insert("cost_usd".into(), cost);
        } else {
            sessions.insert(
                sid.clone(),
                Value::Object(obj! {"title" => s.title.clone(), "first" => s.first.clone(), "last" => s.last.clone(),
                                    "cost_usd" => s.cost_usd.clone(), "files" => vec![rel.clone()]}),
            );
        }
        for e in ev.iter_mut() {
            e.insert("session".into(), Value::from(sid.clone()));
        }
        let n = ev.len();
        events.extend(ev);
        let title = if truthy(&s.title) {
            match &s.title {
                Value::String(x) => x.clone(),
                v => v.to_string(),
            }
        } else {
            "?".into()
        };
        println!("сеанс {} «{}»: событий {}", char_prefix(&sid, 8), title, n);
    }

    // коммиты из git — главные вехи; кто коммитил — сеанс, чья команда git commit ближе всего
    let cmds: Vec<&Obj> = events.iter().filter(|e| e["kind"] == "commit_cmd").collect();
    let mut commit_events = Vec::new();
    for c in &commits {
        let ch = vs(&c["hash"]);
        let ct = ts(vs(&c["t"]));
        let mut who: Vec<&&Obj> =
            cmds.iter().filter(|e| e.get("hash").is_some_and(|h| truthy(h) && ch.starts_with(vs(h)))).collect();
        if who.is_empty() {
            let mut near: Vec<&&Obj> = cmds.iter().filter(|e| (ts(vs(&e["t"])) - ct).abs() < 180.0).collect();
            near.sort_by(|x, y| {
                let dx = (ts(vs(&x["t"])) - ct).abs();
                let dy = (ts(vs(&y["t"])) - ct).abs();
                dx.partial_cmp(&dy).unwrap_or(std::cmp::Ordering::Equal)
            });
            who = near.into_iter().take(1).collect();
        }
        commit_events.push(obj! {"t" => c["t"].clone(), "kind" => "commit", "scope" => "board", "hash" => c["short"].clone(),
            "text" => c["subject"].clone(), "board_changed" => c["board_changed"].clone(),
            "session" => who.first().map_or(Value::Null, |e| e["session"].clone())});
    }
    events.extend(commit_events);
    events.retain(|e| e["kind"] != "commit_cmd");
    events.sort_by(|x, y| {
        (t_or_empty(&x["t"]), x["kind"] != "request").cmp(&(t_or_empty(&y["t"]), y["kind"] != "request"))
    });
    // тот же вывод прочитан ещё раз (cat/tail файла с итогом) — одно событие
    let mut last: HashMap<String, f64> = HashMap::new();
    let mut uniq = Vec::new();
    for e in events {
        let g = |k: &str| e.get(k).cloned().unwrap_or(Value::Null);
        let k = key_of(&Value::Array(vec![
            g("session"), g("kind"), g("what"), g("text"), g("drc"), g("unconnected"), g("tracks"),
        ]));
        let kind = vs(&e["kind"]);
        let et = ts(vs(&e["t"]));
        if matches!(kind, "problem" | "check" | "route") {
            if let Some(&lt) = last.get(&k) {
                if et - lt < 300.0 {
                    continue;
                }
            }
        }
        last.insert(k, et);
        uniq.push(e);
    }
    let mut events = uniq;

    if a.glb {
        let sub = if a.style == "galv" { "boards".to_string() } else { format!("boards-{}", a.style) };
        let kroute = a.kroute.clone().filter(|k| !k.is_empty()).unwrap_or_else(newest_kroute);
        if let Err(e) = board_glbs(&repo, &a.pcb, &mut commits, &out_dir.join(sub).join(&name), &kroute, &a.style) {
            eprintln!("{}", e);
            return 1;
        }
    }

    // версия платы на момент события — чтобы сцена знала, какую плату показывать
    let bc: Vec<&Obj> = commits.iter().filter(|c| c.get("board_changed") == Some(&Value::Bool(true))).collect();
    for e in events.iter_mut() {
        let et = t_or_empty(&e["t"]).to_string();
        let prev = bc.iter().filter(|c| vs(&c["t"]) <= et.as_str()).last();
        e.insert("board".into(), prev.map_or(Value::Null, |c| c["short"].clone()));
    }

    let mut kinds = Obj::new();
    for e in &events {
        let k = vs(&e["kind"]).to_string();
        let n = kinds.get(&k).and_then(Value::as_i64).unwrap_or(0);
        kinds.insert(k, Value::from(n + 1));
    }
    let usage = load_usage(Path::new(&a.usage), &events);
    let mut sorted: Vec<(&String, &Value)> = kinds.iter().collect();
    sorted.sort_by(|x, y| x.0.cmp(y.0));
    let summary: Vec<String> = sorted.iter().map(|(k, v)| format!("{} {}", k, v)).collect();
    let n_events = events.len();
    let doc = obj! {
        "usage" => usage,
        // статистика Claude Code по дням (как вкладка Stats): токены, сообщения, сессии, стрики — clawd stats
        "stats" => super::stats::compute().map(|s| s.to_json()).unwrap_or(Value::Null),
        "project" => name.clone(), "generated" => now_iso(),
        "match" => mtch.clone(), "pcb" => a.pcb.clone(), "sessions" => sessions,
        "commits" => commits.into_iter().map(Value::Object).collect::<Vec<_>>(),
        "counts" => kinds.clone(), "events" => events.into_iter().map(Value::Object).collect::<Vec<_>>(),
    };
    let mut text = String::new();
    dump(&Value::Object(doc), 0, &mut text);
    // как open(out, "w") в Windows: \n -> \r\n (внутри строк переводы строк экранированы)
    let text = text.replace('\n', "\r\n");
    if let Err(e) = std::fs::write(&out, text) {
        eprintln!("{}: {}", out.display(), e);
        return 1;
    }
    println!("событий {}: {}", n_events, summary.join(", "));
    println!("-> {}", out.display());
    0
}
