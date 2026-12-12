//! clawd city — история кода для сцены «город у реки» (notes/city-scene.md):
//! какие файлы и какого размера были на каждом коммите, какие трогали.
//!
//!   clawd city --repo <путь> [--out timeline/out/city/<имя>.json]
//!
//! JSON: {project, title (имя репозитория на GitHub), commits: [{hash, t, subject, set: {путь: байт}, del: [путь], touched: [путь]}]}
//! set — новые и изменившиеся по размеру файлы, del — удалённые, touched — все тронутые коммитом (для света в окнах).
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::process::Command;

fn git(repo: &str, args: &[&str]) -> Result<String, String> {
    let o = Command::new("git").arg("-C").arg(repo).args(args).output().map_err(|e| format!("git: {e}"))?;
    if !o.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

pub fn main(args: &[String]) -> i32 {
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let Some(repo) = arg("--repo") else {
        eprintln!("clawd city --repo <путь> [--out файл.json]");
        return 2;
    };
    let name = std::path::Path::new(repo.trim_end_matches(['/', '\\'])).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or("project".into());
    let out = arg("--out").map(std::path::PathBuf::from)
        .unwrap_or_else(|| super::serve::root().join("timeline").join("out").join("city").join(format!("{name}.json")));
    match build(&repo, &name) {
        Ok(doc) => {
            if let Some(d) = out.parent() { let _ = std::fs::create_dir_all(d); }
            if let Err(e) = std::fs::write(&out, serde_json::to_string(&doc).unwrap_or_default()) {
                eprintln!("{}: {e}", out.display());
                return 1;
            }
            let n = doc["commits"].as_array().map_or(0, |a| a.len());
            println!("коммитов {n} -> {}", out.display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn build(repo: &str, name: &str) -> Result<Value, String> {
    // коммиты по порядку, с тронутыми файлами
    let log = git(repo, &["log", "--reverse", "--format=%x1e%H%x1f%aI%x1f%s", "--name-only"])?;
    let mut commits = vec![];
    let mut prev: BTreeMap<String, u64> = BTreeMap::new();
    for rec in log.split('\x1e').skip(1) {
        let (head, files) = rec.split_once('\n').unwrap_or((rec, ""));
        let p: Vec<&str> = head.split('\x1f').collect();
        if p.len() < 3 { continue; }
        let touched: Vec<&str> = files.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        // размеры всех файлов на этом коммите
        let tree = git(repo, &["ls-tree", "-r", "-l", p[0]])?;
        let mut now: BTreeMap<String, u64> = BTreeMap::new();
        for l in tree.lines() {
            // «<mode> blob <hash>    <size>\t<путь>»
            let Some((meta, path)) = l.split_once('\t') else { continue };
            let mut m = meta.split_whitespace();
            if m.nth(1) != Some("blob") { continue; }
            let size = m.nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            now.insert(path.to_string(), size);
        }
        let mut set = Map::new();
        for (k, v) in &now {
            if prev.get(k) != Some(v) { set.insert(k.clone(), json!(v)); }
        }
        let del: Vec<&String> = prev.keys().filter(|k| !now.contains_key(*k)).collect();
        commits.push(json!({"hash": &p[0][..7.min(p[0].len())], "t": p[1], "subject": p[2], "set": set, "del": del, "touched": touched}));
        prev = now;
    }
    // название для надписи в городе — как у репозитория на GitHub (там регистр живой: ZeroCAD), иначе — имя папки
    let title = git(repo, &["remote", "get-url", "origin"]).ok()
        .and_then(|u| u.trim().trim_end_matches('/').rsplit(['/', ':']).next().map(|s| s.trim_end_matches(".git").to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name.to_string());
    Ok(json!({"project": name, "title": title, "commits": commits}))
}
