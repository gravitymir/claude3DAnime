//! Ролик в файл: кадры идут в ffmpeg, минуя диск. Длинный ролик можно снять частями и склеить.
use std::{io::Write, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::mpsc::{sync_channel, SyncSender}, thread::JoinHandle};

/// Кадры ролика: с какого и до какого (не включая его)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range { pub from: u32, pub to: u32 }
impl Default for Range { fn default() -> Range { Range { from: 0, to: u32::MAX } } }
impl Range {
    /// «600..1200», «600..», «..1200»
    pub fn parse(s: &str) -> Option<Range> {
        let (a, b) = s.split_once("..")?;
        let n = |s: &str, d| if s.is_empty() { Some(d) } else { s.parse().ok() };
        let r = Range { from: n(a, 0)?, to: n(b, u32::MAX)? };
        (r.from < r.to).then_some(r)
    }
}

fn ffmpeg() -> Command {
    let own = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("ffmpeg/bin/ffmpeg.exe");
    let mut c = Command::new(if own.is_file() { own } else { "ffmpeg".into() });
    c.args(["-y", "-loglevel", "error"]);
    c
}

/// Пока ролик не готов, он лежит рядом под именем с `.tmp`: оборванный не спутать с целым
pub struct Film { child: Child, send: Option<SyncSender<Vec<u8>>>, pipe: Option<JoinHandle<std::io::Result<()>>>, tmp: PathBuf }
impl Film {
    pub fn new(file: &Path, (w, h): (u32, u32), fps: u32) -> Result<Film, String> {
        if let Some(d) = file.parent() { std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?; }
        let tmp = file.with_extension("tmp");
        let mut child = ffmpeg().args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-framerate", &fps.to_string(), "-i", "-"])
            .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            .args(["-c:v", "libx264", "-crf", "18", "-movflags", "+faststart", "-f", "mp4"]).arg(&tmp)
            .stdin(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg не запустился: {e}"))?;
        let mut to = child.stdin.take().ok_or("ffmpeg без входа")?;
        let (send, recv) = sync_channel::<Vec<u8>>(3);
        let pipe = std::thread::spawn(move || { for f in recv { to.write_all(&f)?; } Ok(()) });
        Ok(Film { child, send: Some(send), pipe: Some(pipe), tmp })
    }
    pub fn add(&mut self, frame: Vec<u8>) -> Result<(), String> {
        self.send.as_ref().unwrap().send(frame).map_err(|_| "ffmpeg остановился посреди ролика".into())
    }
    pub fn finish(mut self, file: &Path) -> Result<(), String> {
        self.send = None;
        let sent = self.pipe.take().unwrap().join().map_err(|_| "сбой передачи кадров")?;
        let st = self.child.wait().map_err(|e| e.to_string())?;
        if !st.success() { return Err(format!("ffmpeg: {st}")); }
        sent.map_err(|e| format!("ffmpeg: {e}"))?;
        std::fs::rename(&self.tmp, file).map_err(|e| format!("{}: {e}", file.display()))
    }
}

pub fn part_name(r: Range) -> String { format!("{:06}-{:06}.mp4", r.from, r.to) }
fn part_range(name: &str) -> Option<Range> {
    let (a, b) = name.strip_suffix(".mp4")?.split_once('-')?;
    Range::parse(&format!("{a}..{b}"))
}
/// Части по порядку; дырка или нахлёст — ошибка
fn chain(names: impl Iterator<Item = String>) -> Result<Vec<Range>, String> {
    let mut v: Vec<Range> = names.filter_map(|n| part_range(&n)).collect();
    v.sort_by_key(|r| (r.from, r.to));
    let mut at = 0;
    for r in &v {
        if r.from > at { return Err(format!("нет кадров {at}..{}", r.from)); }
        if r.from < at { return Err(format!("кадры {}..{at} есть в двух частях", r.from)); }
        at = r.to;
    }
    if v.is_empty() { Err("в папке нет частей ролика".into()) } else { Ok(v) }
}
/// Склеить части из папки без пережатия. Возвращает число кадров.
pub fn join(dir: &Path, file: &Path) -> Result<u32, String> {
    let list = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let parts = chain(list.flatten().map(|e| e.file_name().to_string_lossy().into_owned()))?;
    let txt = dir.join("parts.txt");
    let tmp = file.with_extension("tmp");
    // пути в списке — относительно самого списка
    std::fs::write(&txt, parts.iter().map(|r| format!("file '{}'\n", part_name(*r))).collect::<String>()).map_err(|e| e.to_string())?;
    let st = ffmpeg().args(["-f", "concat", "-i"]).arg(&txt).args(["-c", "copy", "-movflags", "+faststart", "-f", "mp4"]).arg(&tmp).status().map_err(|e| format!("ffmpeg не запустился: {e}"))?;
    let _ = std::fs::remove_file(&txt);
    if !st.success() { return Err(format!("ffmpeg: {st}")); }
    std::fs::rename(&tmp, file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(parts.last().unwrap().to)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges() {
        assert_eq!(Range::parse("600..1200"), Some(Range { from: 600, to: 1200 }));
        assert_eq!(Range::parse("600.."), Some(Range { from: 600, to: u32::MAX }));
        assert_eq!(Range::parse("..5"), Some(Range { from: 0, to: 5 }));
        for bad in ["5", "9..3", "4..4", "a..b"] { assert_eq!(Range::parse(bad), None, "{bad}"); }
    }
    #[test]
    fn parts_must_follow_each_other() {
        let c = |v: &[(u32, u32)]| chain(v.iter().map(|&(from, to)| part_name(Range { from, to })).chain(["итог.mp4".into()]));
        assert_eq!(c(&[(100, 250), (0, 100)]).unwrap().len(), 2);
        assert!(c(&[(0, 100), (150, 200)]).unwrap_err().contains("100..150"));
        assert!(c(&[(0, 100), (50, 200)]).is_err());
        assert!(c(&[]).is_err());
    }
}
