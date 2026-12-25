//! Снять сценарий в mp4 без окна:
//!
//!   clawd render scripts/demo.json [имя] [--fps 60] [--w 1280 --h 720] [--bg pcb|dark|green] [--glasses 0|1]
//!                [--jelly 0.5] [--octo] [--term] [--commit b45a75c | --commit HEAD --repo путь] [--dur сек]
//!                [--q ключ=значение ...] [--gpu] [--timeout сек] [--page city.html]
//!
//! Поднимает сервер на свободном порту, открывает страницу в headless Chrome (свой временный профиль —
//! обычный Chrome не трогается), ждёт recordings/<имя>.mp4 и закрывает браузер. Нужен ffmpeg.
//! Сценарий `-` — без сценария (например, лента из --q timeline=timeline/out/x.json).
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Страница шлёт кадры каждые секунды; столько молчания значит, что рендер оборвался.
const STALL: Duration = Duration::from_secs(600);

const CHROMES: [&str; 2] = [
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
];

/// как urllib.parse.urlencode: пробел — «+», остальное не из [A-Za-z0-9_.-~] — %XX
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn main(args: &[String]) -> i32 {
    let mut pos: Vec<String> = vec![];
    let (mut fps, mut w, mut h) = ("60".to_string(), "1280".to_string(), "720".to_string());
    let (mut bg, mut glasses, mut jelly, mut commit, mut repo, mut dur) =
        (String::new(), String::new(), None::<String>, String::new(), String::new(), String::new());
    let (mut octo, mut term, mut gpu, mut timeout) = (false, false, false, 900.0f64);
    let mut extra: Vec<(String, String)> = vec![];
    let mut page = "index.html".to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().unwrap_or_default();
        match a.as_str() {
            "--fps" => fps = val(),
            "--w" => w = val(),
            "--h" => h = val(),
            "--bg" => bg = val(),
            "--timeout" => timeout = val().parse().unwrap_or(900.0),
            "--glasses" => glasses = val(),
            "--jelly" => jelly = Some(val()),
            "--octo" => octo = true,
            "--term" => term = true,
            "--commit" => commit = val(),
            "--dur" => dur = val(),
            "--gpu" => gpu = true,
            "--page" => page = val(),
            "--repo" => repo = val(),
            "--q" => {
                let kv = val();
                let (k, v) = kv.split_once('=').unwrap_or((&kv, ""));
                extra.push((k.into(), v.into()));
            }
            s if s.starts_with("--") => {
                eprintln!("неизвестный флаг {s}");
                return 2;
            }
            _ => pos.push(a.clone()),
        }
    }
    let Some(script) = pos.first().cloned() else {
        eprintln!("clawd render <сценарий.json|-> [имя] [опции]");
        return 2;
    };
    let root = super::serve::root();
    let name = pos.get(1).cloned().unwrap_or_else(|| {
        Path::new(&script).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or("clawd".into())
    });
    let out = super::serve::out_dir().join(format!("{name}.mp4"));
    let _ = std::fs::remove_file(&out);

    let mut params: Vec<(String, String)> =
        vec![("render".into(), name.clone()), ("fps".into(), fps), ("w".into(), w.clone()), ("h".into(), h.clone())];
    if !bg.is_empty() { params.push(("bg".into(), bg)); }
    if !glasses.is_empty() { params.push(("glasses".into(), glasses)); }
    if let Some(j) = jelly { params.push(("jelly".into(), j)); }
    if octo { params.push(("octo".into(), "1".into())); }
    if term { params.push(("term".into(), "1".into())); }
    if !commit.is_empty() {
        if !repo.is_empty() {
            match Command::new("git").args(["-C", &repo, "rev-parse", "--short=7", &commit]).output() {
                Ok(o) if o.status.success() => commit = String::from_utf8_lossy(&o.stdout).trim().to_string(),
                _ => {
                    eprintln!("git rev-parse {commit} не удался");
                    return 1;
                }
            }
        }
        params.push(("commit".into(), commit));
    }
    if !dur.is_empty() && dur != "0" { params.push(("dur".into(), dur)); }
    for (k, v) in extra {
        match params.iter_mut().find(|(pk, _)| *pk == k) {
            Some(p) => p.1 = v,
            None => params.push((k, v)),
        }
    }
    if script != "-" {
        let abs = std::fs::canonicalize(&script).unwrap_or_else(|_| PathBuf::from(&script));
        let rootc = std::fs::canonicalize(&root).unwrap_or(root.clone());
        let rel = abs.strip_prefix(&rootc).map(|p| p.to_path_buf()).unwrap_or(PathBuf::from(&script));
        params.push(("scriptfile".into(), rel.to_string_lossy().replace('\\', "/")));
    }
    let q: Vec<String> = params.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect();

    let port = match super::serve::spawn() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("сервер не поднялся: {e}");
            return 1;
        }
    };
    let url = format!("http://127.0.0.1:{port}/{page}?{}", q.join("&"));
    let Some(exe) = CHROMES.iter().find(|p| Path::new(p).exists()) else {
        eprintln!("не нашёл Chrome/Edge");
        return 1;
    };
    let prof = std::env::temp_dir().join(format!("clawd-chrome-{}-{}", std::process::id(), port));
    let mut cmd = Command::new(exe);
    cmd.args(["--headless=new", &format!("--user-data-dir={}", prof.display()), "--no-first-run", "--no-default-browser-check"]);
    if gpu {
        cmd.args(["--use-angle=d3d11", "--enable-gpu"]);
    } else {
        cmd.args(["--enable-unsafe-swiftshader", "--use-angle=swiftshader"]);
    }
    cmd.args(["--disable-background-timer-throttling", "--disable-renderer-backgrounding", &format!("--window-size={w},{h}"), &url]);
    let t0 = Instant::now();
    let mut child = match cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Chrome не запустился: {e}");
            return 1;
        }
    };
    let frames = super::serve::out_dir().join(format!("_{name}"));
    let mut code = 1;
    let mut why = "timeout".to_string();
    while t0.elapsed().as_secs_f64() < timeout {
        if out.exists() && !frames.is_dir() {
            println!("{} {:.1} s", out.display(), t0.elapsed().as_secs_f64());
            code = 0;
            break;
        }
        if let Some(e) = super::serve::encode_error() {
            why = e;
            break;
        }
        if super::serve::idle() > STALL {
            why = format!("страница молчит {} мин, рендер остановлен", STALL.as_secs() / 60);
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    if code != 0 {
        println!("{why}");
    }
    let _ = child.kill();
    let _ = child.wait();
    std::thread::sleep(Duration::from_millis(500));   // профиль освобождается не сразу
    let _ = std::fs::remove_dir_all(&prof);
    code
}
