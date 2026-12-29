//! Ролик по ленте на другой машине: всё нужное одним файлом.
//!   engine pack <пакет.tar> [параметры ролика]   — собрать здесь
//!   engine film-pack <пакет.tar> <папка>         — снять там; mp4 ляжет в папку
//! В пакете лента с переводом, её платы и параметры. Нужны только движок и ffmpeg.
use crate::story::{Lang, Opts, Story};
use std::{collections::BTreeSet, path::{Path, PathBuf}, process::Command};

const ARGS: &str = "film-args.json";
const TAPE: &str = "timeline/out/drain_watcher.json";
/// Только то, что меняет сам ролик: пакет не может назвать чужой файл или папку
const ALLOWED: [&str; 14] = ["--lang", "--place", "--from", "--to", "--kinds", "--speed", "--fit", "--fps", "--seconds", "--frames", "--size", "--cam", "--scale", "--keys"];

fn check(args: &[String]) -> Result<(), String> {
    if args.len() % 2 == 1 { return Err("у каждого параметра должно быть значение".into()); }
    args.chunks(2).try_for_each(|a| if ALLOWED.contains(&a[0].as_str()) { Ok(()) } else { Err(format!("в пакете нельзя {}", a[0])) })
}

/// tar из Windows: тот, что идёт с Git, принимает «C:» за имя машины
fn tar(args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let sys = Path::new(r"C:\Windows\System32\tar.exe");
    let o = Command::new(if sys.exists() { sys } else { Path::new("tar") }).args(args).output().map_err(|e| format!("tar: {e}"))?;
    if o.status.success() { Ok(()) } else { Err(format!("tar: {}", String::from_utf8_lossy(&o.stderr).trim())) }
}

/// Временная папка, которая убирает за собой
struct Temp(PathBuf);
impl Temp {
    fn new(at: &Path) -> Result<Temp, String> {
        let d = at.join(format!("engine-film-{}", std::process::id()));
        std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        Ok(Temp(d))
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// Лента, перевод и платы: сама модель, её двойник с маркировкой и названия деталей
fn files(root: &Path) -> Result<BTreeSet<String>, String> {
    let s = Story::load(&root.join(TAPE), &Opts::default(), Lang::Ru)?;
    let mut v: BTreeSet<PathBuf> = [Lang::Ru, Lang::En].iter().map(|l| root.join(TAPE).with_extension(format!("{}.json", l.code()))).chain([root.join(TAPE)]).collect();
    for p in s.events.iter().filter_map(|e| s.board(e.board.as_deref()?)) {
        let twin = PathBuf::from(p.to_string_lossy().replace("boards-kicad", "boards"));
        for f in [p, &twin] { v.insert(f.clone()); v.insert(f.with_extension("parts.json")); }
    }
    v.into_iter().filter(|p| p.is_file()).map(|p| Ok(p.strip_prefix(root).map_err(|_| format!("{} не в проекте", p.display()))?.to_string_lossy().replace('\\', "/"))).collect()
}

pub fn pack(root: &Path, out: &Path, args: &[String]) -> Result<(), String> {
    check(args)?;
    let list = files(root)?;
    let tmp = Temp::new(&std::env::temp_dir())?;
    let names = tmp.0.join("files.txt");
    std::fs::write(tmp.0.join(ARGS), serde_json::Value::from(args).to_string()).map_err(|e| e.to_string())?;
    std::fs::write(&names, list.iter().map(|f| format!("{f}\n")).collect::<String>()).map_err(|e| e.to_string())?;
    // в два приёма: после первого имени файла tar уже не понимает -T
    let done = tar(&["-cf".as_ref(), out.as_ref(), "-C".as_ref(), root.as_ref(), "-T".as_ref(), names.as_ref()])
        .and_then(|_| tar(&["-rf".as_ref(), out.as_ref(), "-C".as_ref(), tmp.0.as_ref(), ARGS.as_ref()]));
    if done.is_err() { let _ = std::fs::remove_file(out); }
    done?;
    println!("{}: файлов {}, {:.0} МБ", out.display(), list.len() + 1, std::fs::metadata(out).map_or(0, |m| m.len()) as f64 / 1e6);
    Ok(())
}

/// Распаковать и снять; `film` получает параметры движка. Распаковывает в текущую папку, а не в TEMP: если съёмку
/// прервут, реплики из пакета сотрутся вместе с папкой задания.
pub fn film(pack: &Path, to: &Path, film: impl Fn(Vec<String>) -> Result<(), String>) -> Result<(), String> {
    let tmp = Temp::new(&std::env::current_dir().map_err(|e| e.to_string())?)?;
    tar(&["-xf".as_ref(), pack.as_ref(), "-C".as_ref(), tmp.0.as_ref()])?;
    let args: Vec<String> = serde_json::from_slice(&std::fs::read(tmp.0.join(ARGS)).map_err(|e| format!("{ARGS}: {e}"))?).map_err(|e| format!("{ARGS}: {e}"))?;
    check(&args)?;
    let own = ["--story".into(), tmp.0.join(TAPE).to_string_lossy().into_owned(), "--record".into(), to.to_string_lossy().into_owned()];
    film(own.into_iter().chain(args).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pack_takes_only_film_options() {
        let a = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(check(&a("--fit 900 --size 1920x1080")).is_ok());
        for bad in ["--shot C:/x.png", "--record C:/x", "--fit", "--story x.json"] { assert!(check(&a(bad)).is_err(), "{bad}"); }
    }
}
