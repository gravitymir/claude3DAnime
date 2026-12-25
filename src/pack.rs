//! Ролик на другой машине: всё, что нужно рендеру, одним файлом.
//!
//!   clawd pack <пакет.tar> <сценарий|-> [имя] [опции render]   — собрать пакет
//!   clawd render-pack <пакет.tar> <папка>                      — снять ролик из пакета, mp4 — в папку
//!
//! В пакете страницы, three.min.js, сценарии и то, на что ссылаются опции: лента с её платами, плата,
//! город. Поэтому на той машине нужны только clawd, Chrome (или Edge) и ffmpeg, а версия страницы — отсюда.
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ARGS: &str = "render-args.json";
const PAGES: [&str; 3] = ["index.html", "city.html", "three.min.js"];
const DEFAULT_BOARD: &str = "board/board-galv.glb";
const DEFAULT_CITY: &str = "timeline/out/city/zerocad.json";

/// Файл проекта как путь от его папки через «/»; None — не файл или снаружи.
fn inside(root: &Path, s: &str) -> Option<String> {
    let rootc = fs::canonicalize(root).ok()?;
    let abs = fs::canonicalize(root.join(s)).ok().filter(|p| p.is_file())?;
    Some(abs.strip_prefix(&rootc).ok()?.to_string_lossy().replace('\\', "/"))
}

/// boards/x.glb -> boards-<стиль>/x.glb, как restyle в index.html
fn restyle(glb: &str, style: &str) -> String {
    let dirs: Vec<String> = glb
        .split('/')
        .map(|d| if d == "boards" || d.starts_with("boards-") { format!("boards-{style}") } else { d.into() })
        .collect();
    dirs.join("/")
}

/// Модели плат, которые откроет лента: в стиле ролика и запасные, с подписями деталей.
fn timeline_files(root: &Path, timeline: &str, style: &str) -> Result<BTreeSet<String>, String> {
    let text = fs::read_to_string(root.join(timeline)).map_err(|e| format!("{timeline}: {e}"))?;
    let data: Value = serde_json::from_str(&text).map_err(|e| format!("{timeline}: {e}"))?;
    // пути .glb — от папки над лентой: timeline/out/x.json -> timeline/
    let base = Path::new(timeline).parent().and_then(Path::parent).unwrap_or(Path::new("")).to_path_buf();
    let mut files = BTreeSet::new();
    for commit in data["commits"].as_array().into_iter().flatten() {
        let Some(glb) = commit["glb"].as_str() else { continue };
        let mut variants = vec![glb.to_string()];
        if !style.is_empty() && style != "galv" {
            variants.push(restyle(glb, style));
        }
        for v in variants {
            for f in [v.clone(), v.replace(".glb", ".parts.json")] {
                files.extend(inside(root, &base.join(f).to_string_lossy()));
            }
        }
    }
    Ok(files)
}

/// Опции render без того, что есть только здесь: --repo не едет, хэш коммита уже подставлен.
fn portable(args: &[String]) -> Result<Vec<String>, String> {
    let at = |name: &str| args.iter().position(|a| a == name);
    let Some(r) = at("--repo") else { return Ok(args.to_vec()) };
    let repo = args.get(r + 1).ok_or("--repo: нужен путь")?;
    let mut out = args.to_vec();
    if let Some(c) = at("--commit") {
        let commit = args.get(c + 1).ok_or("--commit: нужен хэш")?;
        let o = Command::new("git").args(["-C", repo, "rev-parse", "--short=7", commit]).output().map_err(|e| format!("git: {e}"))?;
        if !o.status.success() {
            return Err(format!("git rev-parse {commit} не удался"));
        }
        out[c + 1] = String::from_utf8_lossy(&o.stdout).trim().into();
    }
    out.drain(r..r + 2);
    Ok(out)
}

fn files_for(root: &Path, args: &[String]) -> Result<BTreeSet<String>, String> {
    let mut files: BTreeSet<String> = PAGES.iter().filter_map(|p| inside(root, p)).collect();
    let has = |k: &str, v: &str| args.windows(2).any(|w| w[0] == k && w[1] == v);
    let q = |k: &str| args.windows(2).filter(|w| w[0] == "--q").find_map(|w| w[1].strip_prefix(k)?.strip_prefix('='));
    // сценарий и всё остальное, что названо в опциях и лежит в проекте
    for a in args {
        files.extend(inside(root, a));
        if let Some((_, v)) = a.split_once('=') {
            files.extend(inside(root, v));
        }
    }
    match q("timeline") {
        Some(t) => files.extend(timeline_files(root, t, q("style").unwrap_or(""))?),
        None if has("--bg", "board") || q("bg") == Some("board") => files.extend(inside(root, DEFAULT_BOARD)),
        None => {}
    }
    if has("--page", "city.html") && q("city").is_none() {
        files.extend(inside(root, DEFAULT_CITY));
    }
    Ok(files)
}

/// tar из Windows: тот, что идёт с Git, принимает «C:» за имя машины
fn tar() -> Command {
    let sys = Path::new(r"C:\Windows\System32\tar.exe");
    Command::new(if sys.exists() { sys } else { Path::new("tar") })
}

fn run(mut cmd: Command) -> Result<(), String> {
    let o = cmd.output().map_err(|e| format!("tar: {e}"))?;
    if o.status.success() { Ok(()) } else { Err(format!("tar: {}", String::from_utf8_lossy(&o.stderr).trim())) }
}

fn pack(out: &Path, args: &[String]) -> Result<(), String> {
    let root = super::serve::root();
    let script = args.first().ok_or("нужен сценарий или «-»")?;
    if script != "-" && inside(&root, script).is_none() {
        return Err(format!("{script}: сценария нет в папке проекта"));
    }
    let args = portable(args)?;
    let files = files_for(&root, &args)?;
    let tmp = std::env::temp_dir().join(format!("clawd-pack-{}", std::process::id()));
    fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let list = tmp.join("files.txt");
    let result = (|| {
        fs::write(tmp.join(ARGS), Value::from(args).to_string()).map_err(|e| e.to_string())?;
        fs::write(&list, files.iter().map(|f| format!("{f}\n")).collect::<String>()).map_err(|e| e.to_string())?;
        // в два приёма: после первого имени файла tar уже не понимает -T
        let mut cmd = tar();
        cmd.arg("-cf").arg(out).arg("-C").arg(&root).arg("-T").arg(&list);
        run(cmd)?;
        let mut cmd = tar();
        cmd.arg("-rf").arg(out).arg("-C").arg(&tmp).arg(ARGS);
        run(cmd)
    })();
    let _ = fs::remove_dir_all(&tmp);
    if result.is_err() {
        let _ = fs::remove_file(out);
    }
    result?;
    let size = fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    println!("{}: файлов {}, {:.1} МБ", out.display(), files.len(), size as f64 / 1e6);
    Ok(())
}

fn render_pack(pack: &Path, to: &Path) -> Result<(), String> {
    let to = std::path::absolute(to).map_err(|e| e.to_string())?;
    let dir: PathBuf = std::env::temp_dir().join(format!("clawd-render-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = (|| {
        let mut cmd = tar();
        cmd.arg("-xf").arg(pack).arg("-C").arg(&dir);
        run(cmd)?;
        let text = fs::read_to_string(dir.join(ARGS)).map_err(|e| format!("{ARGS}: {e}"))?;
        let args: Vec<String> = serde_json::from_str(&text).map_err(|e| format!("{ARGS}: {e}"))?;
        if !dir.join(PAGES[0]).is_file() {
            return Err(format!("в пакете нет {}", PAGES[0]));
        }
        super::serve::set_root(dir.clone());
        if super::render::main(&args) != 0 {
            return Err("ролик не снят".into());
        }
        fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        for f in fs::read_dir(super::serve::out_dir()).map_err(|e| e.to_string())?.flatten() {
            if f.path().extension().is_some_and(|e| e == "mp4") {
                fs::copy(f.path(), to.join(f.file_name())).map_err(|e| format!("{}: {e}", to.display()))?;
            }
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

fn report(r: Result<(), String>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

pub fn main(args: &[String]) -> i32 {
    match args {
        [out, rest @ ..] if !rest.is_empty() => report(pack(Path::new(out), rest)),
        _ => {
            eprintln!("clawd pack <пакет.tar> <сценарий|-> [имя] [опции render]");
            2
        }
    }
}

pub fn render_main(args: &[String]) -> i32 {
    match args {
        [pack, to] => report(render_pack(Path::new(pack), Path::new(to))),
        _ => {
            eprintln!("clawd render-pack <пакет.tar> <папка>");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn style_replaces_the_boards_folder() {
        assert_eq!(restyle("out/boards/dw/a.glb", "xray"), "out/boards-xray/dw/a.glb");
        assert_eq!(restyle("out/boards-kicad/dw/a.glb", "cyber"), "out/boards-cyber/dw/a.glb");
    }

    #[test]
    fn pack_takes_the_script_and_never_leaves_the_project() {
        let root = super::super::serve::root();
        let files = files_for(&root, &args("scripts/hops.json x --q a=../wb55/Cargo.toml --q b=src/main.rs")).unwrap();
        assert!(files.contains("scripts/hops.json") && files.contains("index.html") && files.contains("src/main.rs"));
        assert!(files.iter().all(|f| !f.contains("..")), "{files:?}");
    }

    #[test]
    fn repo_path_stays_home() {
        assert_eq!(portable(&args("s.json x --repo C:/r --octo")).unwrap(), args("s.json x --octo"));
    }
}
