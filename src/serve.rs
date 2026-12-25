//! Сервер мультика на стандартной библиотеке: отдаёт файлы из папки проекта и принимает кадры рендера.
//!
//!   clawd serve [порт] [--no-usage]      (по умолчанию 9023; раз в 10 минут пишет лимиты 5H/WEEK — clawd usage)
//!
//! GET  — файлы из папки проекта ("/" — index.html).
//! POST /save?name=clip.mp4      — тело пишется в recordings/clip.mp4 (ролик из MediaRecorder)
//! POST /frame?name=x&i=N        — один кадр рендера (jpeg)
//! POST /frames?name=x&i=N       — пачка кадров: [4 байта длины, big endian][jpeg]...
//! POST /log                     — строка из страницы в консоль сервера
//! POST /encode?name=x&fps=60    — кадры -> recordings/x.mp4 (ffmpeg, H.264 4:2:0)
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static ROOT: OnceLock<PathBuf> = OnceLock::new();
static LAST_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);
static ENCODING: AtomicBool = AtomicBool::new(false);
static ENCODE_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Папка проекта: рядом с Cargo.toml (там index.html, timeline/, recordings/).
pub fn root() -> PathBuf {
    ROOT.get().cloned().unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

/// Работать с другой папкой: распакованным пакетом (clawd render-pack).
pub fn set_root(dir: PathBuf) {
    let _ = ROOT.set(dir);
}

/// Сколько страница молчит. Пока ffmpeg собирает ролик — ноль: ей и нечего присылать.
pub fn idle() -> Duration {
    if ENCODING.load(Ordering::Relaxed) {
        return Duration::ZERO;
    }
    LAST_REQUEST.lock().unwrap().map_or(Duration::ZERO, |t| t.elapsed())
}

pub fn encode_error() -> Option<String> {
    ENCODE_ERROR.lock().unwrap().clone()
}

pub fn out_dir() -> PathBuf {
    root().join("recordings")
}

pub fn main(args: &[String]) -> i32 {
    let port: u16 = args.iter().find_map(|s| s.parse().ok()).unwrap_or(9023);
    let l = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("порт {port} занят? {e}");
            return 1;
        }
    };
    println!("http://127.0.0.1:{port}/");
    // лимиты 5H/WEEK раз в 10 минут, пока сервер работает (&--no-usage — не опрашивать)
    if !args.iter().any(|a| a == "--no-usage") {
        super::statusline::poll_loop(600);
    }
    run(l);
    0
}

/// Поднять сервер на свободном порту в фоне (для render). Возвращает порт.
pub fn spawn() -> std::io::Result<u16> {
    let l = TcpListener::bind(("127.0.0.1", 0))?;
    let port = l.local_addr()?.port();
    std::thread::spawn(move || run(l));
    Ok(port)
}

fn run(l: TcpListener) {
    ffmpeg_path();
    for s in l.incoming().flatten() {
        std::thread::spawn(move || {
            if let Err(e) = handle(s) {
                if e.kind() != std::io::ErrorKind::ConnectionAborted && e.kind() != std::io::ErrorKind::ConnectionReset {
                    eprintln!("ошибка: {e}");
                }
            }
        });
    }
}

/// ffmpeg не в PATH — берём из папки ffmpeg\bin пользователя, если есть
fn ffmpeg_path() {
    let dir = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("ffmpeg").join("bin");
    let found = Command::new("ffmpeg").arg("-version").output().is_ok();
    if !found && dir.is_dir() {
        let p = std::env::var_os("PATH").unwrap_or_default();
        let mut v = vec![dir.to_path_buf()];
        v.extend(std::env::split_paths(&p));
        if let Ok(j) = std::env::join_paths(v) {
            std::env::set_var("PATH", j);
        }
    }
}

struct Req {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_req(s: &mut TcpStream) -> std::io::Result<Option<Req>> {
    let mut r = BufReader::new(s);
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut it = line.split_whitespace();
    let method = it.next().unwrap_or("").to_string();
    let target = it.next().unwrap_or("/").to_string();
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    let (p, q) = target.split_once('?').unwrap_or((&target, ""));
    let query = q
        .split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (decode(k), decode(v))
        })
        .collect();
    Ok(Some(Req { method, path: decode(p), query, body }))
}

/// %xx и + из адреса
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn respond(s: &mut TcpStream, code: u16, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        404 => "Not Found",
        _ => "Error",
    };
    write!(
        s,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)?;
    s.flush()
}

fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "css" => "text/css; charset=utf-8",
        "md" | "txt" => "text/plain; charset=utf-8",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn handle(mut s: TcpStream) -> std::io::Result<()> {
    let Some(req) = read_req(&mut s)? else { return Ok(()) };
    *LAST_REQUEST.lock().unwrap() = Some(Instant::now());
    let code;
    match req.method.as_str() {
        "GET" | "HEAD" => {
            // путь внутри папки проекта, без выхода наверх
            let rel = req.path.trim_start_matches('/');
            if rel.split(['/', '\\']).any(|c| c == "..") {
                code = 404;
                respond(&mut s, code, "text/plain", b"not found")?;
            } else {
                let mut p = root().join(rel);
                if p.is_dir() {
                    p = p.join("index.html");
                }
                match fs::read(&p) {
                    Ok(b) => {
                        code = 200;
                        let body: &[u8] = if req.method == "HEAD" { &[] } else { &b };
                        respond(&mut s, code, mime(&p), body)?;
                    }
                    Err(_) => {
                        code = 404;
                        respond(&mut s, code, "text/plain", b"not found")?;
                    }
                }
            }
        }
        "POST" => {
            let (c, msg) = post(&req);
            code = c;
            respond(&mut s, code, "text/plain; charset=utf-8", msg.as_bytes())?;
        }
        _ => {
            code = 404;
            respond(&mut s, code, "text/plain", b"?")?;
        }
    }
    println!("{} {} {}", req.method, req.path, code);
    Ok(())
}

fn post(req: &Req) -> (u16, String) {
    let q = |k: &str| req.query.get(k).cloned().unwrap_or_default();
    // имя — без папок
    let name = Path::new(&q("name")).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or("clip".into());
    let out = out_dir();
    let _ = fs::create_dir_all(&out);
    let frames = out.join(format!("_{name}"));
    let i0: usize = q("i").parse().unwrap_or(0);
    let fresh = |d: &Path| {
        if i0 == 0 {
            let _ = fs::remove_dir_all(d);
        }
        let _ = fs::create_dir_all(d);
    };
    match req.path.as_str() {
        "/save" => {
            let p = out.join(&name);
            match fs::write(&p, &req.body) {
                Ok(_) => (200, p.display().to_string()),
                Err(e) => (500, e.to_string()),
            }
        }
        "/frame" => {
            fresh(&frames);
            let _ = fs::write(frames.join(format!("{i0:05}.jpg")), &req.body);
            (200, "ok".into())
        }
        "/frames" => {
            fresh(&frames);
            let (b, mut p, mut i) = (&req.body, 0usize, i0);
            while p + 4 <= b.len() {
                let l = u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
                p += 4;
                let end = (p + l).min(b.len());
                let _ = fs::write(frames.join(format!("{i:05}.jpg")), &b[p..end]);
                p = end;
                i += 1;
            }
            (200, format!("ok {i}"))
        }
        "/log" => {
            println!("page: {}", String::from_utf8_lossy(&req.body));
            (200, "ok".into())
        }
        "/encode" => {
            let fps = Some(q("fps")).filter(|f| !f.is_empty()).unwrap_or("60".into());
            let p = out.join(format!("{name}.mp4"));
            ENCODING.store(true, Ordering::Relaxed);
            let r = Command::new("ffmpeg")
                .args(["-y", "-loglevel", "error", "-framerate", &fps, "-i"])
                .arg(frames.join("%05d.jpg"))
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-movflags", "+faststart"])
                .arg(&p)
                .output();
            *LAST_REQUEST.lock().unwrap() = Some(Instant::now());
            ENCODING.store(false, Ordering::Relaxed);
            let res = match r {
                Ok(o) if o.status.success() => {
                    let _ = fs::remove_dir_all(&frames);
                    (200, p.display().to_string())
                }
                Ok(o) => {
                    let e = String::from_utf8_lossy(&o.stderr);
                    let tail: String = e.chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect();
                    (200, format!("ffmpeg failed: {tail}"))
                }
                Err(e) => (200, format!("ffmpeg failed: {e}")),
            };
            if res.1.starts_with("ffmpeg failed") {
                *ENCODE_ERROR.lock().unwrap() = Some(res.1.clone());
            }
            res
        }
        _ => (404, "not found".into()),
    }
}
