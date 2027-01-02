//! Движок: плата, стол и Клод, которым можно ходить. `engine [плата.glb]`, `engine --shot кадр.png …` — см. README.
mod act; mod brain; mod camera; mod cast; mod film; mod fx; mod glb; mod gpu; mod guest; mod hero; mod hud; mod jump; mod land; mod models; mod pace; mod parcel; mod player; mod quest; mod scope; mod story; mod text; mod wild; mod world;

use camera::{Camera, Mode};
use cast::Cast;
use models::Tool;
use guest::Who;
use hero::Intent;
use std::{collections::HashSet, path::{Path, PathBuf}, sync::Arc, time::Instant};
use winit::{application::ApplicationHandler, dpi::PhysicalSize, event::*, event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey}, window::{Fullscreen, Window, WindowId}};
use story::{Lang, Story};
use world::World;

const DT: f32 = 1.0 / 120.0;
/// Клавиша, имя в --keys, инструмент
const TOOLS: [(KeyCode, &str, Tool); 8] = [(KeyCode::Digit1, "weld", Tool::Weld), (KeyCode::Digit2, "grind", Tool::Grind), (KeyCode::Digit3, "solder", Tool::Solder),
    (KeyCode::Digit4, "jack", Tool::Jack), (KeyCode::Digit5, "meter", Tool::Meter), (KeyCode::Digit6, "ext", Tool::Ext), (KeyCode::Digit7, "wipe", Tool::Wipe), (KeyCode::Digit8, "scope", Tool::Scope)];

/// Плашка внизу и строка вверху
type Hud = Option<(Option<hud::Caption>, Option<hud::Top>)>;

struct Sim { world: World, cast: Cast, wild: wild::Wild, quest: Option<quest::Quest>, time: f32, cam: Camera, keys: HashSet<KeyCode>, jump: bool, acc: f32,
    story: Option<Story>, board: String, loader: Loader, hands: f32, fresh: bool, signs: bool, guest: Who }

/// Следующую плату читает заранее в отдельном потоке
#[derive(Default)]
struct Loader(Option<(String, std::thread::JoinHandle<Result<World, String>>)>, /** на поляне */ bool, /** без картинки */ bool);
impl Loader {
    fn want(&mut self, name: &str, path: &Path) {
        if self.0.as_ref().is_some_and(|l| l.0 == name) { return; }
        let (path, forest, bare) = (path.to_path_buf(), self.1, self.2);
        self.0 = Some((name.into(), std::thread::spawn(move || open_world(&path, forest).map(|w| if bare { w.bare() } else { w.finish() }))));
    }
    fn take(&mut self, name: &str, path: &Path) -> Result<World, String> {
        self.want(name, path);
        self.0.take().unwrap().1.join().map_err(|_| format!("{}: сбой чтения", path.display()))?
    }
    /// То же, но не ждёт: плата, если уже прочитана. Читает по одной, сколько бы их ни просили подряд
    fn poll(&mut self, name: &str, path: &Path) -> Option<Result<World, String>> {
        match &self.0 {
            Some((_, h)) if !h.is_finished() => None,
            Some((n, _)) if n == name => Some(self.take(name, path)),
            _ => { self.want(name, path); None }
        }
    }
}

impl Sim {
    /// Такая же сцена для отдельного потока: плата без картинки
    fn twin(&self) -> Sim {
        Sim { world: self.world.bare(), cast: self.cast.clone(), wild: self.wild.clone(), quest: None, time: self.time, cam: self.cam.clone(), keys: HashSet::new(), jump: false, acc: 0.0,
            story: self.story.clone(), board: self.board.clone(), loader: Loader(None, self.loader.1, true), hands: self.hands, fresh: false, signs: true, guest: self.guest }
    }
    /// Перед переходом по ленте: нужная плата на месте? Нет — читает её и просит зайти позже
    fn board_ready(&mut self, name: &str) -> bool {
        if name == self.board { return true; }
        let Some(path) = self.story.as_ref().and_then(|s| s.board(name)).cloned() else { return true };
        match self.loader.poll(name, &path) {
            None => return false,
            Some(Ok(w)) => { self.world = w; self.fresh = true; }
            Some(Err(e)) => eprintln!("плата не сменилась: {e}"),
        }
        self.board = name.into();
        true
    }
    #[cfg(test)]
    fn tape(world: World, story: Story) -> Sim {
        let cast = Cast::new(&world); let mut cam = Camera::new(Mode::Behind, &cast.me().hero); cam.watch();
        Sim { wild: wild::Wild::new(&world), world, cast, quest: None, time: 0.0, cam, keys: HashSet::new(), jump: false, acc: 0.0,
            story: Some(story), board: "aaa".into(), loader: Loader::default(), hands: 0.0, fresh: false, signs: true, guest: Who::Jlc }
    }
    /// Лента: новое событие — новая плата, если она сменилась, и сценка героев
    fn tell(&mut self) {
        let Some(s) = &mut self.story else { return };
        let Some(e) = s.step(DT, self.cast.busy(), &self.board) else { return };
        if let Some((name, path)) = e.board.as_deref().filter(|b| *b != self.board).and_then(|b| Some((b, s.board(b)?.clone()))) {
            match self.loader.take(name, &path) {
                Ok(w) => { self.world = w; self.cast.moved(&self.world); self.wild = wild::Wild::new(&self.world); self.fresh = true; }
                Err(e) => eprintln!("плата не сменилась: {e}"),
            }
            self.board = name.into();
        }
        if let Some((n, p)) = s.next_board(&self.board).and_then(|n| Some((n, s.board(n)?))) { self.loader.want(n, p); }
        self.cast.play(&self.world, &e, s.lang);
    }
    /// Надписи для кадра такого размера
    fn hud(&self) -> Hud {
        if !self.signs { return None; }
        if let Some(s) = &self.story { return Some((s.caption(), Some(s.top()))); }
        self.quest.as_ref().map(|q| (q.caption(self.cast.all[0].hero.pos), None))
    }
    fn on(&self, k: &[KeyCode]) -> bool { k.iter().any(|k| self.keys.contains(k)) }
    /// Продвинуть мир на dt секунд шагами одинаковой длины
    fn advance(&mut self, dt: f32) {
        use KeyCode::*;
        self.acc += dt;
        while self.acc >= DT {
            self.acc -= DT;
            let ax = |a: bool, b: bool| a as i32 as f32 - b as i32 as f32;
            let (f, r) = (ax(self.on(&[KeyW, ArrowUp]), self.on(&[KeyS, ArrowDown])), ax(self.on(&[KeyD, ArrowRight]), self.on(&[KeyA, ArrowLeft])));
            let turn = ax(self.on(&[KeyE]), self.on(&[KeyQ]));
            if turn != 0.0 { self.cam.turn(turn * 2.2 * DT, 0.0); }
            let shift = self.on(&[ShiftLeft, ShiftRight]);
            let want = Intent { dir: self.cam.dir(f, r), run: shift, jump: std::mem::take(&mut self.jump), high: shift, crouch: self.on(&[KeyC, ControlLeft]), up: self.on(&[Space]),
                tool: TOOLS.iter().find(|t| self.on(&[t.0])).map(|t| t.2) };
            // у ленты герои играют сами, но управление можно взять в любой момент; через 4 с они снова сами
            let me = want.dir.length() > 0.1 || want.jump || want.crouch || want.up || want.tool.is_some();
            self.hands = if me { 4.0 } else { self.hands - DT };
            self.cast.auto = self.story.is_some() && self.hands <= 0.0;
            if self.cast.auto { self.cam.sway(self.time, DT); let a = &self.cast.all[0]; self.cam.dodge(&self.world, a.hero.pos, self.cast.heading(), DT); }
            self.cast.guests.yaw = self.cam.yaw; let b = self.cam.back(); self.cast.guests.eye = glam::Vec2::new(b.with_y(0.0).length(), b.y);
            self.cast.guests.lang = self.story.as_ref().map(|s| s.lang).or(self.quest.as_ref().map(|q| q.lang)).unwrap_or(Lang::En);
            self.tell();
            self.cast.step(&self.world, want, DT);
            let seen: Vec<_> = self.cast.all.iter().map(|a| wild::Seen { pos: a.hero.pos, foot: a.seat != cast::Seat::Riding, clawd: a.hero.kind == models::Kind::Clawd }).collect();
            self.wild.step(&self.world, &seen, self.cast.work, DT);
            if let Some(s) = self.quest.as_mut().and_then(|q| q.step(&mut self.world, &mut self.cast, DT)) { self.cam.show = Some((s, 0.0)); }
            if me && want.tool.is_none() { self.cam.skip(); }
            self.time += DT;
            self.cam.shake = self.cast.shake();
            // в ролике камера вполоборота следит и за осмотром, а в игре не мешает
            let near = self.cast.guests.here().filter(|g| self.story.is_some() && g.distance(self.cast.all[0].hero.pos) < 60.0);
            self.cam.glance = self.cast.guests.speaking().map(|g| (g, 1.0)).or(near.map(|g| (g, 0.75)));
        }
    }
    fn call(&mut self, who: Who) -> bool { let p = self.cast.all[0].hero.pos; self.cast.guests.call(&self.world, who, p) }
    /// Ровно один шаг
    fn tick(&mut self) { self.acc = 0.0; self.advance(DT * 1.001); }
    fn switch(&mut self) { self.cast.next(); self.cam.follow(&self.cast.me().hero); }
    fn live(&self, view: &gpu::View) -> gpu::Live {
        let mut m = world::Mesh::default(); self.wild.draw(&mut m);
        let mut l = self.cast.live(&self.world, (self.cam.mode == Mode::Eyes).then_some(self.cast.active), view.cam, m);
        if let Some(g) = &self.world.land {
            let swim: Vec<_> = self.cast.all.iter().map(|a| a.hero.pos).filter(|p| p.y < g.water && g.wet(p.x, p.z)).collect();
            g.waves(&mut l.solid, self.time, &swim, self.quest.as_ref().map_or(1.0, |q| q.flow()));
            if let Some(q) = &self.quest { l.mood = q.mood(g); q.draw(&self.world, self.cast.all[0].hero.pos, &mut l.solid, &mut l.glow, view.cam); }
            else { g.sails(&mut l.solid, self.time * 0.9); }
        }
        l
    }
}

/// Перерисовать надписи, только если они изменились
#[derive(Default)]
struct Signs { was: Hud, size: (u32, u32), pics: [Option<image::RgbaImage>; 2], bar: Option<hud::Bar> }
impl Signs {
    fn update(&mut self, now: Hud, bar: Option<hud::Bar>, (w, h): (u32, u32), g: &mut gpu::Gpu) {
        if now == self.was && bar == self.bar && self.size == (w, h) { return; }
        let same = self.size == (w, h) && now.as_ref().map(|n| &n.0) == self.was.as_ref().map(|n| &n.0);
        if !same { self.pics[1] = now.as_ref().and_then(|n| n.0.as_ref()).map(|c| hud::caption(w, h, c)); }
        self.pics[0] = now.as_ref().and_then(|n| n.1.as_ref()).map(|t| hud::top(w, h, t));
        let low = if bar.is_some() { h.saturating_sub(hud::Bar::height(h) as u32) } else { h };            // пульт снизу, подпись над ним
        let mut list: Vec<_> = self.pics.iter().enumerate().filter_map(|(i, p)| p.clone().map(|p| { let y = if i == 0 { 0 } else { low.saturating_sub(p.height()) }; (p, y) })).collect();
        if let Some(b) = &bar { let p = b.draw(w, h); let y = h.saturating_sub(p.height()); list.push((p, y)); }
        g.signs(&list);
        (self.was, self.size, self.bar) = (now, (w, h), bar);
    }
}

struct Screen { window: Arc<Window>, surface: wgpu::Surface<'static>, conf: wgpu::SurfaceConfiguration, gpu: gpu::Gpu, pace: pace::Pace, signs: Signs }

struct App { sim: Sim, player: Option<player::Player>, fixed: Option<f32>,  backends: wgpu::Backends, screen: Option<Screen>, last: Instant, fps: (u32, Instant), drag: bool, mouse: Option<(f64, f64)>, err: Option<String> }

impl App {
    fn open(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let attr = Window::default_attributes().with_title("Clawd on the board").with_inner_size(PhysicalSize::new(1280, 720));
        let window = Arc::new(el.create_window(attr).map_err(|e| e.to_string())?);
        let inst = gpu::instance(self.backends);
        let surface = inst.create_surface(window.clone()).map_err(|e| e.to_string())?;
        let ad = gpu::adapter(&inst, Some(&surface))?;
        let s = window.inner_size();
        let mut conf = surface.get_default_config(&ad, s.width.max(1), s.height.max(1)).ok_or("окно не поддерживается видеокартой")?;
        let caps = surface.get_capabilities(&ad);
        conf.format = caps.formats.iter().copied().find(|f| f.remove_srgb_suffix() != *f).unwrap_or(conf.format);
        conf.present_mode = wgpu::PresentMode::AutoVsync;
        let gpu = gpu::Gpu::new(&ad, conf.format, (conf.width, conf.height), &self.sim.world)?;
        surface.configure(&gpu.device, &conf);
        let hz = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map_or(60.0, |h| h as f32 / 1000.0);
        let mut pace = pace::Pace::new(hz, ad.get_info().device_type == wgpu::DeviceType::IntegratedGpu);
        pace.window((conf.width, conf.height));
        if let Some(k) = self.fixed { pace.scale = k; }
        let mut gpu = gpu; gpu.resize((conf.width, conf.height), pace.scale);
        let i = ad.get_info();
        println!("{} через {}, монитор {hz:.0} Гц", i.name, i.backend);
        self.screen = Some(Screen { window, surface, conf, gpu, pace, signs: Signs::default() });
        self.last = Instant::now();
        Ok(())
    }
    fn frame(&mut self) {
        let Some(s) = &mut self.screen else { return };
        let dt = self.last.elapsed().as_secs_f32(); self.last = Instant::now();
        let size = (s.conf.width, s.conf.height);
        let mut step = dt.min(0.1);
        if let Some(p) = &mut self.player {
            p.update(&mut self.sim, dt);
            step = p.step(step);
            // на паузе сцена замерла, а камеру клавишами крутить можно
            if step == 0.0 { let k = |k| self.sim.keys.contains(&k) as i32 as f32; self.sim.cam.turn((k(KeyCode::KeyE) - k(KeyCode::KeyQ)) * 2.2 * dt.min(0.1), 0.0); }
        }
        self.sim.advance(step);
        if std::mem::take(&mut self.sim.fresh) { s.gpu.board(&self.sim.world); }
        let bar = self.player.as_ref().and_then(|p| p.bar(&self.sim, size, self.mouse.map(|m| (m.0 as i32, m.1 as i32))));
        s.signs.update(self.sim.hud(), bar, size, &mut s.gpu);
        if let Some(ms) = s.gpu.gpu_ms() {
            if self.fixed.is_none() && s.pace.measure(ms, dt) { s.gpu.resize((s.conf.width, s.conf.height), s.pace.scale); }
        }
        self.fps.0 += 1;
        if self.fps.1.elapsed().as_secs_f32() > 1.0 {
            let v = self.fps.0 as f32 / self.fps.1.elapsed().as_secs_f32();
            let tape = self.sim.story.as_ref().map_or(String::new(), |s| { let p = s.progress(); format!("{}/{} · ", p.0, p.1) });
            let l = self.sim.cast.guests.lang; let (who, sharp) = (self.sim.cast.me().hero.kind.name(l), s.pace.scale * 100.0);
            s.window.set_title(&if l == Lang::Ru { format!("{tape}{who} · {v:.0} к/с · чёткость {sharp:.0}% · Tab герой, F слезть/сесть, 1–8 инструменты, V камера") }
                else { format!("{tape}{who} · {v:.0} fps · sharpness {sharp:.0}% · Tab hero, F get off/on, 1–8 tools, V camera") });
            self.fps = (0, Instant::now());
        }
        use wgpu::CurrentSurfaceTexture as T;
        let t = match s.surface.get_current_texture() {
            T::Success(t) => t,
            T::Suboptimal(t) => { drop(t); s.surface.configure(&s.gpu.device, &s.conf); return; }
            T::Outdated | T::Lost => { s.surface.configure(&s.gpu.device, &s.conf); return; }
            _ => { std::thread::sleep(std::time::Duration::from_millis(15)); return; }      // окно свёрнуто
        };
        let view = self.sim.cam.view(&self.sim.world, self.sim.cast.me(), s.conf.width as f32 / s.conf.height as f32, step.max(dt).min(0.1));
        s.gpu.render(&t.texture.create_view(&Default::default()), &view, &self.sim.live(&view));
        s.gpu.queue.present(t);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.screen.is_none() { if let Err(e) = self.open(el) { self.err = Some(e); el.exit(); } }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(z) => if let Some(s) = &mut self.screen { if z.width > 0 && z.height > 0 {
                (s.conf.width, s.conf.height) = (z.width, z.height);
                s.surface.configure(&s.gpu.device, &s.conf); if self.fixed.is_none() { s.pace.window((z.width, z.height)); }
                s.gpu.resize((z.width, z.height), s.pace.scale);
            }},
            WindowEvent::Focused(false) => { self.sim.keys.clear(); self.drag = false; if let Some(p) = &mut self.player { p.release(); } }
            WindowEvent::KeyboardInput { event: KeyEvent { physical_key: PhysicalKey::Code(k), state, repeat, .. }, .. } => {
                if state == ElementState::Released { self.sim.keys.remove(&k); return; }
                if let Some(p) = &mut self.player {
                    // пробел — пауза, пока героя не взяли в руки: тогда это прыжок
                    match k {
                        KeyCode::ArrowLeft => { p.skip(&self.sim, -10.0); return; }
                        KeyCode::ArrowRight => { p.skip(&self.sim, 10.0); return; }
                        KeyCode::ArrowUp | KeyCode::ArrowDown => return,
                        KeyCode::KeyP if !repeat => { p.toggle(&self.sim); return; }
                        KeyCode::Space if p.paused || self.sim.hands <= 0.0 => { if !repeat { p.toggle(&self.sim); } return; }
                        KeyCode::BracketLeft if !repeat => { p.faster(-1); return; }
                        KeyCode::BracketRight if !repeat => { p.faster(1); return; }
                        KeyCode::Home => { p.jump(0.0); return; }
                        _ => {}
                    }
                }
                self.sim.keys.insert(k);
                if repeat { return; }
                match k {
                    KeyCode::Space => self.sim.jump = true,
                    KeyCode::KeyV => self.sim.cam.next(&self.sim.cast.me().hero),
                    KeyCode::Tab => self.sim.switch(),
                    KeyCode::KeyL => {
                        if let Some(s) = &mut self.sim.story { s.lang = s.lang.other(); }
                        if let Some(q) = &mut self.sim.quest { q.lang = q.lang.other(); }
                    }
                    KeyCode::KeyH => self.sim.signs = !self.sim.signs,
                    KeyCode::KeyF => self.sim.cast.hop(),
                    KeyCode::KeyG => if self.sim.call(self.sim.guest) { self.sim.guest = self.sim.guest.next(); },
                    KeyCode::F11 => if let Some(s) = &self.screen {
                        s.window.set_fullscreen(if s.window.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) });
                    },
                    KeyCode::Escape => el.exit(),
                    _ => {}
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.drag = state == ElementState::Pressed;
                if let (Some(p), Some(s)) = (&mut self.player, &self.screen) {
                    if !self.drag { p.release(); }
                    else if let (MouseButton::Left, Some((x, y))) = (button, self.mouse) { if p.press(&self.sim, (s.conf.width, s.conf.height), (x as i32, y as i32)) { self.drag = false; } }
                }
            }
            WindowEvent::CursorLeft { .. } => self.mouse = None,
            WindowEvent::CursorMoved { position: p, .. } => {
                if let (Some(b), Some(s)) = (&mut self.player, &self.screen) { b.moved(&self.sim, (s.conf.width, s.conf.height), p.x as i32); }
                if let (true, Some((x, y))) = (self.drag, self.mouse) { self.sim.cam.turn((p.x - x) as f32 * 0.005, (p.y - y) as f32 * 0.005); }
                self.mouse = Some((p.x, p.y));
            }
            WindowEvent::MouseWheel { delta, .. } => self.sim.cam.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y, MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0 }),
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }
    fn about_to_wait(&mut self, _: &ActiveEventLoop) { if let Some(s) = &self.screen { s.window.request_redraw(); } }
}

/// Плата по умолчанию — последняя версия из ленты, в стиле KiCad; нет ленты — board/board-galv.glb.
fn default_board(root: &Path) -> PathBuf {
    let last = || -> Option<PathBuf> {
        let j: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("timeline/out/drain_watcher.json")).ok()?).ok()?;
        j["commits"].as_array()?.iter().rev().filter_map(|c| c["glb"].as_str()).map(|p| root.join("timeline").join(p.replace("/boards/", "/boards-kicad/")))
            .chain(j["commits"].as_array()?.iter().rev().filter_map(|c| c["glb"].as_str()).map(|p| root.join("timeline").join(p)))
            .find(|p| p.is_file())
    };
    last().unwrap_or(root.join("board/board-galv.glb"))
}

/// Плата с маркировкой микросхем. Чего нет рядом с файлом — без того и обходимся.
fn load(board: &Path) -> Result<glb::Glb, String> {
    let mut g = glb::load(board)?;
    let path = board.to_string_lossy();
    if path.contains("boards-kicad") {
        if let Ok(twin) = glb::load(Path::new(&path.replace("boards-kicad", "boards"))) { text::borrow_marks(&mut g, twin); }
    }
    let vals = std::fs::read(board.with_extension("parts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    text::print_names(&mut g, &vals);
    Ok(g)
}

fn open_world(board: &Path, forest: bool) -> Result<World, String> { World::new(load(board)?, board.to_string_lossy().contains("boards-kicad"), forest) }

#[derive(Clone, Copy)]
enum Press { Hold(KeyCode), Jump, Next, Hop, Guest(Who) }

/// Записанное управление: «w2 shift+w1 space d0.5» — какие клавиши держать и сколько секунд (без числа — нажать и подождать 0,1 с)
struct Script { list: Vec<(Vec<Press>, u32)>, i: usize, left: u32 }
impl Script {
    fn parse(s: &str) -> Result<Script, String> {
        let list = s.split_whitespace().map(|tok| {
            let cut = tok.find(|c: char| c.is_ascii_digit()).unwrap_or(tok.len());
            let sec: f32 = if cut < tok.len() { tok[cut..].parse().map_err(|_| format!("не понял «{tok}»"))? } else { 0.1 };
            let keys = tok[..cut].split('+').filter(|k| !k.is_empty() && *k != "wait").map(|k| Ok(match k {
                "w" => Press::Hold(KeyCode::KeyW), "a" => Press::Hold(KeyCode::KeyA), "s" => Press::Hold(KeyCode::KeyS), "d" => Press::Hold(KeyCode::KeyD),
                "q" => Press::Hold(KeyCode::KeyQ), "e" => Press::Hold(KeyCode::KeyE), "c" => Press::Hold(KeyCode::KeyC), "shift" => Press::Hold(KeyCode::ShiftLeft),
                "space" => Press::Jump, "tab" => Press::Next, "f" => Press::Hop, "jlc" => Press::Guest(Who::Jlc), "g" => Press::Guest(Who::G), "gpt" => Press::Guest(Who::Gpt),
                k => Press::Hold(TOOLS.iter().find(|t| t.1 == k).ok_or(format!("нет клавиши «{k}»"))?.0) })).collect::<Result<_, String>>()?;
            Ok((keys, (sec / DT).round() as u32))
        }).collect::<Result<_, String>>()?;
        Ok(Script { list, i: 0, left: 0 })
    }
    /// Один шаг мира; ложь — клавиши кончились
    fn step(&mut self, sim: &mut Sim) -> bool {
        while self.left == 0 {
            sim.keys.clear();
            let Some((keys, n)) = self.list.get(self.i) else { return false };
            for k in keys { match k {
                Press::Hold(k) => { sim.keys.insert(*k); }
                Press::Jump => { sim.jump = true; sim.keys.insert(KeyCode::Space); }
                Press::Next => sim.switch(), Press::Hop => sim.cast.hop(), Press::Guest(who) => { sim.call(*who); } } }
            (self.i, self.left) = (self.i + 1, *n);
        }
        self.left -= 1;
        sim.tick();
        true
    }
}

/// Куда и как снимать ролик
struct Shoot { to: Option<PathBuf>, frames: film::Range, fps: u32, seconds: Option<f32>, size: (u32, u32), scale: f32, backends: wgpu::Backends }

/// Сколько времени Клода что-то закрывает и где дольше всего
fn veiled(v: &[bool], fps: u32) -> String {
    let (mut runs, mut i) = (vec![], 0);
    for g in v.chunk_by(|a, b| a == b) { if g[0] { runs.push((g.len(), i)); } i += g.len(); }
    runs.sort_by_key(|r| std::cmp::Reverse(r.0));
    let all: usize = runs.iter().map(|r| r.0).sum(); let sec = |n: usize| n as f32 / fps as f32;
    let top: Vec<_> = runs.iter().take(5).map(|r| format!("{:.0} с на {}:{:02}", sec(r.0), r.1 / fps as usize / 60, r.1 / fps as usize % 60)).collect();
    format!("{:.1} с ({:.1}%); дольше всего: {}", sec(all), all as f32 * 100.0 / v.len().max(1) as f32, if top.is_empty() { "—".into() } else { top.join(", ") })
}

/// Ролик без окна. Мир всегда проживается с начала, поэтому части, снятые порознь, стыкуются кадр в кадр.
/// `to` нет — только посчитать кадры.
fn record(sim: &mut Sim, mut script: Script, o: &Shoot) -> Result<(), String> {
    const TAIL: f32 = 1.5;                                          // сколько держать последний кадр ленты
    if sim.story.is_none() && script.list.is_empty() && o.seconds.is_none() && o.frames.to == u32::MAX { return Err("не знаю, когда закончить: нужны --keys, --seconds, --frames или --story".into()); }
    let one = o.to.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")));
    if let Some(p) = o.to.as_ref().filter(|p| one && p.exists()) { return Err(format!("{} уже есть", p.display())); }
    let last = o.seconds.map_or(u32::MAX, |s| (s * o.fps as f32).round() as u32).min(o.frames.to);
    let mut set: Option<(gpu::Gpu, gpu::Reel, film::Film, Signs)> = None;
    let start = |world: &World, to: &Path| -> Result<_, String> {
        let ad = gpu::adapter(&gpu::instance(o.backends), None)?;
        println!("{} через {}", ad.get_info().name, ad.get_info().backend);
        let mut g = gpu::Gpu::new(&ad, wgpu::TextureFormat::Rgba8UnormSrgb, o.size, world)?;
        g.resize(o.size, o.scale);
        let r = g.reel(3);
        let f = film::Film::new(&if one { to.into() } else { to.join(film::part_name(o.frames)) }, o.size, o.fps)?;
        Ok((g, r, f, Signs::default()))
    };
    sim.cam.settle(&sim.world, sim.cast.me());
    let mut guest: Vec<bool> = vec![];                             // и ревизором
    let mut shade: Vec<bool> = vec![];                             // то же, но закрыт облаком или креслом
    let mut veil: Vec<bool> = vec![];                              // по кадрам: закрыт ли Клод деталями хотя бы на шестую часть
    let (mut n, mut over, mut said, mut t) = (0u32, 0.0f32, Instant::now(), Instant::now());
    while n < last {
        for _ in 0..120 / o.fps {
            let more = script.step(sim);
            if !more { sim.tick(); }
            if match &sim.story { Some(s) => s.done(), None => !more && !script.list.is_empty() && o.seconds.is_none() && o.frames.to == u32::MAX } { over += DT; }
        }
        if over > if sim.story.is_some() { TAIL } else { 0.0 } { break; }
        let view = sim.cam.view(&sim.world, sim.cast.me(), o.size.0 as f32 / o.size.1 as f32, 1.0 / o.fps as f32);
        n += 1;
        if o.to.is_none() { veil.push(sim.world.covered(sim.cast.all[0].hero.pos, view.cam) > 0.15); shade.push(sim.cast.shaded(view.cam) > 0.15); guest.push(sim.cast.shaded_by_guest(view.cam) > 0.15); }
        if n <= o.frames.from || o.to.is_none() { continue; }
        if set.is_none() {
            if o.frames.from > 0 { println!("до кадра {} мир прожит за {:.1} с", o.frames.from, t.elapsed().as_secs_f32()); }
            set = Some(start(&sim.world, o.to.as_deref().unwrap())?); sim.fresh = false; t = Instant::now(); said = t;
        }
        let Some((g, reel, film, signs)) = &mut set else { continue };
        if std::mem::take(&mut sim.fresh) { g.board(&sim.world); }
        signs.update(sim.hud(), None, o.size, g);
        if let Some(px) = g.roll(reel, &view, &sim.live(&view))? { film.add(px)?; }
        if said.elapsed().as_secs() >= 10 {
            said = Instant::now();
            let made = n - o.frames.from;
            println!("кадр {n}{}, {:.1} к/с", if last < u32::MAX { format!(" из {last}") } else { String::new() }, made as f32 / t.elapsed().as_secs_f32());
        }
    }
    let Some(to) = &o.to else { println!("Клод закрыт деталями: {}\nоблаком или креслом: {}\nгостем: {}", veiled(&veil, o.fps), veiled(&shade, o.fps), veiled(&guest, o.fps)); println!("кадров: {n}, это {:.1} с; мир прожит за {:.1} с", n as f32 / o.fps as f32, t.elapsed().as_secs_f32()); return Ok(()) };
    let Some((g, mut reel, mut film, _)) = set else { return Err(format!("ролик кончается на кадре {n}, а начать просили с {}", o.frames.from)) };
    while let Some(px) = g.develop(&mut reel)? { film.add(px)?; }
    let file = if one { to.clone() } else { to.join(film::part_name(film::Range { from: o.frames.from, to: n })) };
    film.finish(&file)?;
    let (made, sec) = (n - o.frames.from, t.elapsed().as_secs_f32());
    println!("ролик: {}, кадров {made}, {:.1} с видео за {sec:.0} с, {:.1} к/с", file.display(), made as f32 / o.fps as f32, made as f32 / sec);
    Ok(())
}

fn start() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("pack") => parcel::pack(&root(), Path::new(args.get(1).ok_or("pack <пакет.tar> [параметры ролика]")?), &args[2..]),
        Some("film-pack") if args.len() == 3 => parcel::film(Path::new(&args[1]), Path::new(&args[2]), run),
        Some("film-pack") => Err("film-pack <пакет.tar> <папка>".into()),
        _ => run(args),
    }
}
fn root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf() }

fn run(args: Vec<String>) -> Result<(), String> {
    let root = root();
    let (mut board, mut shot, mut script, mut size, mut mode, mut bench) = (None, None, String::new(), (1280, 720), Mode::Behind, 0u32);
    let (mut fixed, mut place, mut start, mut done) = (None, None, None, None);
    let (mut backends, mut begin) = (wgpu::Backends::VULKAN, None);
    let (mut tape, mut opts, mut lang, mut missing) = (None, story::Opts::default(), Lang::En, None);
    let (mut film, mut frames, mut fps, mut seconds, mut length, mut join) = (None, film::Range::default(), 60u32, None, false, None);
    let mut args = args.into_iter().peekable();
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("{a}: нет значения"));
        match a.as_str() {
            "--story" => tape = Some(args.next_if(|a| a.ends_with(".json")).map_or_else(|| root.join("timeline/out/drain_watcher.json"), PathBuf::from)),
            "--lang" => lang = match val()?.as_str() { "ru" => Lang::Ru, "en" => Lang::En, x => return Err(format!("нет языка «{x}»: ru или en")) },
            "--place" => place = Some(match val()?.as_str() { "forest" => true, "table" => false, x => return Err(format!("нет места «{x}»: forest или table")) }),
            "--at" => { let v = val()?; start = Some(v.split_once(',').and_then(|(x, z)| Some((x.parse::<f32>().ok()?, z.parse::<f32>().ok()?))).ok_or("--at X,Z")?); }
            "--repaired" => { let v = val()?; let (n, s) = v.split_once(':').unwrap_or((&v, "100")); done = Some((n.parse::<usize>().map_err(|_| "--repaired 0…3")?, s.parse::<f32>().map_err(|_| "--repaired N:секунд")?)); }
            "--from" => opts.from = val()?,
            "--to" => opts.to = val()?,
            "--kinds" => opts.kinds = val()?.split(',').map(Into::into).collect(),
            "--speed" => opts.speed = val()?.parse().ok().filter(|v| *v > 0.0).ok_or("--speed больше нуля")?,
            "--fit" => opts.fit = val()?.parse().map_err(|_| "--fit секунды")?,
            "--missing" => missing = Some(val()?),
            "--begin" => begin = Some(val()?.split(':').try_fold(0.0, |s, x| x.parse::<f32>().ok().map(|x| s * 60.0 + x)).ok_or("--begin 9:30")?),
            "--shot" => shot = Some(val()?),
            "--record" => film = Some(PathBuf::from(val()?)),
            "--length" => length = true,
            "--frames" => frames = film::Range::parse(&val()?).ok_or("--frames С..ДО")?,
            "--fps" => fps = val()?.parse().ok().filter(|f| *f > 0 && 120 % f == 0).ok_or("--fps 24, 30, 40, 60 или 120")?,
            "--seconds" => seconds = Some(val()?.parse::<f32>().ok().filter(|s| *s > 0.0).ok_or("--seconds больше нуля")?),
            "--join" => join = Some((PathBuf::from(val()?), PathBuf::from(val()?))),
            "--keys" => script = val()?,
            "--cam" => mode = match val()?.as_str() { "behind" => Mode::Behind, "eyes" => Mode::Eyes, "board" => Mode::Board, x => return Err(format!("нет камеры «{x}»")) },
            "--size" => { let v = val()?; let (w, h) = v.split_once('x').ok_or("--size ШxВ")?;
                size = (w.parse().map_err(|_| "--size ШxВ")?, h.parse().map_err(|_| "--size ШxВ")?); }
            "--bench" => bench = val()?.parse().map_err(|_| "--bench число кадров")?,
            "--scale" => fixed = Some(val()?.parse::<f32>().ok().filter(|k| (0.2..=1.0).contains(k)).ok_or("--scale от 0.2 до 1")?),
            "--backend" => backends = match val()?.as_str() { "vulkan" => wgpu::Backends::VULKAN, "dx12" => wgpu::Backends::DX12, "gl" => wgpu::Backends::GL, x => return Err(format!("нет «{x}»")) },
            x if x.starts_with('-') => return Err(format!("не знаю {x}")),
            _ => board = Some(PathBuf::from(&a)),
        }
    }
    if let Some((dir, file)) = join {
        if file.exists() { return Err(format!("{} уже есть", file.display())); }
        let n = film::join(&dir, &file)?;
        println!("ролик: {}, кадров {n}", file.display());
        return Ok(());
    }
    if film.is_some() && (size.0 % 2 == 1 || size.1 % 2 == 1) { return Err("для ролика ширина и высота --size должны быть чётными".into()); }
    let mut script = Script::parse(&script)?;
    let story = tape.map(|p| Story::load(&p, &opts, lang)).transpose()?;
    if let (Some(p), Some(s)) = (&missing, &story) {
        let list: std::collections::BTreeMap<_, _> = s.missing().into_iter().map(|t| (t, "")).collect();
        std::fs::write(p, serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        println!("без перевода: {} → {p}", list.len());
        return Ok(());
    }
    let first = story.as_ref().and_then(|s| { let b = s.first_board()?; Some((b.to_string(), s.board(b)?.clone())) });
    let name = if board.is_none() { first.as_ref().map(|f| f.0.clone()) } else { None }.unwrap_or_default();
    let board = board.or(first.map(|f| f.1)).unwrap_or_else(|| default_board(&root));
    let t = Instant::now();
    let forest = place.unwrap_or(story.is_none());                 // ролики по ленте — на столе, игра — на поляне
    let world = open_world(&board, forest)?.finish();
    println!("{}: {:.0}×{:.0}, загрузка {:.1} с", board.display(), world.max.x - world.min.x, world.max.z - world.min.z, t.elapsed().as_secs_f32());
    let mut cast = Cast::new(&world);
    if let Some((x, z)) = start { cast.all[0].hero.pos = glam::Vec3::new(x, world.floor(x, z, 1.4, f32::MAX), z); }
    let mut cam = Camera::new(Mode::Behind, &cast.me().hero);
    while cam.mode != mode { cam.next(&cast.me().hero); }
    let wild = wild::Wild::new(&world);
    let mut quest = if story.is_none() { quest::Quest::new(&world, lang) } else { None };
    if let Some(q) = &quest { println!("задания: {}", q.list()); } else if forest && story.is_none() { println!("заданий нет: на этой плате не нашлось трёх деталей, до которых можно дойти"); }
    if let (Some(q), Some((n, sec))) = (&mut quest, done) {
        q.skip(n, sec);
        cam.show = n.checked_sub(1).and_then(|i| q.show(&world, i)).filter(|s| sec < s.sec).map(|s| (s, sec));
    }
    let mut sim = Sim { world, cast, wild, quest, time: 0.0, cam, keys: HashSet::new(), jump: false, acc: 0.0,
        story, board: name, loader: Loader(None, forest, false), hands: 0.0, fresh: false, signs: true, guest: Who::Jlc };
    if sim.story.is_some() {
        sim.cam.watch();
        // начинаем с лица Клода, надписи на плате — к зрителю
        if sim.cam.mode == Mode::Behind { sim.cam.yaw = std::f32::consts::PI; sim.cast.all[0].hero.face = 0.3; }
    }
    if film.is_some() || length {
        return record(&mut sim, script, &Shoot { to: film.filter(|_| !length), frames, fps, seconds, size, scale: fixed.unwrap_or(1.0), backends });
    }
    while script.step(&mut sim) {}

    if shot.is_some() || bench > 0 {
        let ad = gpu::adapter(&gpu::instance(backends), None)?;
        let i = ad.get_info();
        println!("{} через {}; {} в {:.1}", i.name, i.backend, sim.cast.me().hero.kind.name(lang), sim.cast.me().hero.pos);
        if let Some(s) = &sim.story { let p = s.progress(); println!("событие {} из {}, {:.0} с{}", p.0, p.1, s.time(), if s.done() { ", лента кончилась" } else { "" }); }
        let mut g = gpu::Gpu::new(&ad, wgpu::TextureFormat::Rgba8UnormSrgb, size, &sim.world)?;
        g.resize(size, fixed.unwrap_or(1.0));
        sim.cam.settle(&sim.world, sim.cast.me());
        let view = sim.cam.view(&sim.world, sim.cast.me(), size.0 as f32 / size.1 as f32, 0.0);
        let live = sim.live(&view);
        Signs::default().update(sim.hud(), None, size, &mut g);
        let im = g.shot(&view, &live)?;
        if let Some(p) = shot { im.save(&p).map_err(|e| e.to_string())?; println!("снимок: {p}"); }
        if bench > 0 {
            let t = Instant::now();
            for _ in 0..bench { g.shot(&view, &live)?; }
            let all = t.elapsed().as_secs_f32() * 1000.0 / bench as f32;
            println!("{}×{}: {:.1} мс на кадр, с чтением в память {all:.1} мс", size.0, size.1, g.bench(bench, &view, &live)?);
        }
        return Ok(());
    }
    if lang == Lang::Ru {
        if sim.story.is_some() { println!("лента: пробел или P — пауза, ←/→ — на 10 с назад и вперёд, [ и ] — скорость, Home — с начала, шкала внизу — мышью; L — русский или английский, H — убрать надписи; начните управлять — герой ваш (и пробел снова прыжок), через 4 с без клавиш он снова сам"); }
        println!("Tab — следующий герой, F — слезть с облака или позвать его и сесть, G — позвать гостя,\nна облаке пробел — выше, C — ниже;\nКлодом: держать 1 — сварка, 2 — болгарка, 3 — паяльник, 4 — отбойный молоток, 5 — мультиметр, 6 — огнетушитель, 7 — тряпочка, 8 — осциллограф;\nWASD/стрелки — ходить, Shift — бегом, пробел — прыжок (с Shift — высокий), C — пригнуться,\nQ/E или мышь с нажатой кнопкой — повернуть камеру, колесо — ближе/дальше, V — сменить камеру, F11 — на весь экран, Esc — выход");
    } else {
        if sim.story.is_some() { println!("story: Space or P — pause, left/right — 10 s back and forward, [ and ] — speed, Home — from the start, drag the bar below; L — Russian or English, H — hide captions; start steering and the hero is yours (Space jumps again), 4 s without keys and he is on his own again"); }
        println!("Tab — next hero, F — get off the cloud or call it back, G — call a guest,\non a cloud Space — up, C — down;\nClawd: hold 1 — welder, 2 — grinder, 3 — soldering iron, 4 — jackhammer, 5 — multimeter, 6 — extinguisher, 7 — rag, 8 — oscilloscope;\nWASD/arrows — walk, Shift — run, Space — jump (with Shift — high), C — crouch,\nQ/E or mouse drag — turn the camera, wheel — closer/farther, V — switch camera, F11 — full screen, Esc — quit");
    }
    let el = EventLoop::new().map_err(|e| e.to_string())?;
    let player = sim.story.is_some().then(|| {
        sim.cam.settle(&sim.world, sim.cast.me());
        let mut p = player::Player::new(sim.twin());
        if let Some(t) = begin { p.jump(t); }
        p
    });
    let mut app = App { sim, player, fixed, backends, screen: None, last: Instant::now(), fps: (0, Instant::now()), drag: false, mouse: None, err: None };
    el.run_app(&mut app).map_err(|e| e.to_string())?;
    if app.err.is_none() { let h = &app.sim.cast.me().hero; println!("{} остановился в {:.1}", h.kind.name(lang), h.pos); }
    app.err.map_or(Ok(()), Err)
}

fn main() { if let Err(e) = start() { eprintln!("ошибка: {e}"); std::process::exit(1); } }
