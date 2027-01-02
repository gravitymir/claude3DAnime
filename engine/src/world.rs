//! Мир: плата из .glb, стол под ней и карта высот, по которой ходят.
use crate::{glb, land::{self, Land}, text::MARK};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3};
use std::collections::BTreeMap;

/// Единиц сцены в метре — как на странице: 1000 / 1,225 × 2,5 (Клод ростом 6 единиц).
pub const SCALE: f32 = 1000.0 / 1.225 * 2.5;
const CELL: f32 = 0.25;
/// Половина стороны стола
pub const TABLE: f32 = 400.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub uv: [f32; 2],
    pub col: [f32; 4],
    /// металл, шероховатость, свечение, 1 — сетка стола, −1 — надпись с мягкими краями
    pub mat: [f32; 4],
}

#[derive(Clone, Default)]
pub struct Mesh { pub v: Vec<Vertex>, pub i: Vec<u32> }

impl Mesh {
    /// Брусок: единичный куб, растянутый и поставленный матрицей.
    pub fn cube(&mut self, m: Mat4, col: [f32; 3], mat: [f32; 4]) {
        let nm = m.inverse().transpose();
        for axis in 0..3 { for s in [-1.0f32, 1.0] {
            let mut n = [0.0; 3]; n[axis] = s;
            let (mut a, mut b) = (Vec3::ZERO, Vec3::ZERO);
            a[(axis + 1) % 3] = 0.5; b[(axis + 2) % 3] = 0.5;
            let c = Vec3::from(n) * 0.5;
            let nrm = nm.transform_vector3(n.into()).normalize_or_zero().into();
            let o = self.v.len() as u32;
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                self.v.push(Vertex { pos: m.transform_point3(c + a * x + b * y).into(), nrm, uv: [0.0; 2],
                    col: [col[0], col[1], col[2], 1.0], mat });
            }
            let q = if s > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            self.i.extend(q.map(|k| o + k));
        }}
    }
}

/// Сетка с одной текстурой (или без неё): один вызов отрисовки.
pub struct Batch { pub mesh: Mesh, pub image: Option<usize>, pub blend: bool }

pub struct World {
    pub batches: Vec<Batch>,
    /// картинки с уменьшенными копиями, от большой к малой; пока копий нет — одна исходная
    pub images: Vec<Vec<image::RgbaImage>>,
    pub min: Vec3,
    pub max: Vec3,
    /// Высота стола под платой
    pub table: f32,
    /// Детали по именам («U4»): нижний и верхний угол
    pub parts: BTreeMap<String, (Vec3, Vec3)>,
    /// поляна вокруг платы; нет её — плата лежит на столе
    pub land: Option<Land>,
    grid: Vec<f32>, nx: usize, nz: usize, org: Vec2,
}

const MASK_LO: [f32; 3] = [22.0, 84.0, 46.0];      // маска над пустым текстолитом
const MASK_HI: [f32; 3] = [62.0, 146.0, 66.0];     // над медью

fn kicad_green(g: &mut glb::Glb) {
    let linear = |c: f32| ((c / 255.0 + 0.055) / 1.055).powf(2.4);
    for m in &mut g.materials {                          // торец платы
        let c = &mut m.color;
        if m.image.is_none() && c[1] > c[0] * 1.15 && c[1] > c[2] * 1.4 && c[1] < 0.35 { for k in 0..3 { c[k] = linear(MASK_LO[k]); } }
    }
    for im in &mut g.images { for p in im.pixels_mut() {
        if p.0[..3].iter().any(|&c| c > 100) { continue; }      // шелкография, площадки, золото
        let t = ((p.0[0] as f32 - 24.0) / 48.0).clamp(0.0, 1.0);
        for k in 0..3 { p.0[k] = (MASK_LO[k] + (MASK_HI[k] - MASK_LO[k]) * t) as u8; }
    }}
}

impl World {
    /// `green` — перекрасить оливковую маску kroute в зелёный KiCad, как на странице
    /// `forest` — вокруг поляна, иначе стол
    /// Та же плата без картинки: ходить по ней можно, рисовать нечего
    pub fn bare(&self) -> World {
        World { batches: vec![], images: vec![], min: self.min, max: self.max, table: self.table, parts: self.parts.clone(), land: self.land.clone(), grid: self.grid.clone(), nx: self.nx, nz: self.nz, org: self.org }
    }
    /// Посчитать уменьшенные копии картинок: это долго, поэтому не в главном потоке
    pub fn finish(mut self) -> World {
        std::thread::scope(|s| for im in &mut self.images { s.spawn(|| *im = crate::gpu::copies(&im[0])); });
        self
    }
    pub fn new(mut g: glb::Glb, green: bool, forest: bool) -> Result<World, String> {
        if green { kicad_green(&mut g); }
        let mut groups: BTreeMap<(bool, Option<usize>), Mesh> = BTreeMap::new();
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        let mut low = 0.0f32;
        let mut tris: Vec<[Vec3; 3]> = vec![];
        let mut parts: BTreeMap<String, (Vec3, Vec3)> = BTreeMap::new();
        // крышка каждой детали: по её цвету решаем, светлая надпись или тёмная
        let mut lid: BTreeMap<&str, (f32, [f32; 4])> = BTreeMap::new();
        for p in &g.parts {
            let Some(m) = g.materials.get(p.material).filter(|m| !m.name.ends_with(MARK)) else { continue };
            let y = p.pos.iter().map(|v| v.y).fold(f32::MIN, f32::max);
            let e = lid.entry(&p.node).or_insert((f32::MIN, m.color)); if y > e.0 { *e = (y, m.color); }
        }
        for p in &g.parts {
            if matches!(p.node.as_str(), "Clawd" | "Octo") { continue; }      // фигурки из файла: герои у нас живые
            let m = g.materials.get(p.material).ok_or("нет материала")?;
            if m.name.ends_with(MARK) {
                // на светлом металле — гравировка чуть темнее, на чёрном пластике — светлая краска
                let c = lid.get(p.node.as_str()).map_or([0.0; 4], |l| l.1);
                let light = c[0].max(c[1]).max(c[2]) > 0.08;
                let col = if light { [c[0] * 0.3, c[1] * 0.3, c[2] * 0.3, 1.0] } else { [0.62, 0.64, 0.66, 1.0] };
                let mesh = groups.entry((true, m.image)).or_default();
                let o = mesh.v.len() as u32;
                for k in 0..p.pos.len() {
                    mesh.v.push(Vertex { pos: (p.pos[k] * SCALE + Vec3::Y * 0.05).into(), nrm: p.nrm[k].into(), uv: p.uv[k].into(), col, mat: [0.0, 0.8, 0.0, -1.0] });
                }
                mesh.i.extend(p.idx.iter().map(|i| i + o));
                continue;
            }
            if crate::story::part_in(&p.node).next() == Some(p.node.as_str()) {
                let e = parts.entry(p.node.clone()).or_insert((Vec3::MAX, Vec3::MIN));
                for v in &p.pos { e.0 = e.0.min(*v * SCALE); e.1 = e.1.max(*v * SCALE); }
            }
            let mesh = groups.entry((m.blend, m.image)).or_default();
            let o = mesh.v.len() as u32;
            let glow = m.emissive.iter().cloned().fold(0.0, f32::max);
            // светится — цвет берём у свечения
            let c = if glow > 0.05 { [m.emissive[0] / glow, m.emissive[1] / glow, m.emissive[2] / glow, m.color[3]] } else { m.color };
            for k in 0..p.pos.len() {
                let q = p.pos[k] * SCALE;
                if p.node == "board" { min = min.min(q); max = max.max(q); }
                low = low.min(q.y);
                mesh.v.push(Vertex { pos: q.into(), nrm: p.nrm[k].into(), uv: p.uv[k].into(), col: c, mat: [m.metal, m.rough, glow.min(4.0), 0.0] });
            }
            mesh.i.extend(p.idx.iter().map(|i| i + o));
            tris.extend(p.idx.chunks_exact(3).map(|t| [0, 1, 2].map(|k| p.pos[t[k] as usize] * SCALE)));
        }
        if min.x > max.x { return Err("в файле нет платы (узла board)".into()); }
        let table = low - 0.05;
        let mut w = World { batches: vec![], images: g.images.into_iter().map(|im| vec![im]).collect(), min, max, table, parts, land: None, grid: vec![], nx: 0, nz: 0, org: Vec2::ZERO };
        w.rasterize(&tris);
        let t = groups.entry((false, None)).or_default();
        if forest {
            let mut l = Land::new(land::Site { min, max, table, height: &|x, z| w.height(x, z) });
            let m = std::mem::take(&mut l.mesh); let o = t.v.len() as u32;
            t.v.extend(m.v); t.i.extend(m.i.iter().map(|i| i + o));
            w.land = Some(l);
            w.batches = groups.into_iter().map(|((blend, image), mesh)| Batch { mesh, image, blend }).collect();
            return Ok(w);
        }
        // стол — большой коврик, рисунок сетки делает шейдер
        let o = t.v.len() as u32;
        for (x, z) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
            t.v.push(Vertex { pos: [x * TABLE, table, z * TABLE], nrm: [0.0, 1.0, 0.0], uv: [0.0; 2], col: [0.035, 0.075, 0.085, 1.0], mat: [0.0, 0.85, 0.0, 1.0] });
        }
        t.i.extend([0, 1, 2, 0, 2, 3].map(|k| k + o));
        w.batches = groups.into_iter().map(|((blend, image), mesh)| Batch { mesh, image, blend }).collect();
        Ok(w)
    }

    /// Карта высот по настоящей геометрии: в каждой клетке — самая высокая точка треугольников над ней.
    fn rasterize(&mut self, tris: &[[Vec3; 3]]) {
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for v in tris.iter().flatten() { let p = Vec2::new(v.x, v.z); lo = lo.min(p); hi = hi.max(p); }
        self.org = lo;
        self.nx = ((hi.x - lo.x) / CELL) as usize + 1; self.nz = ((hi.y - lo.y) / CELL) as usize + 1;
        self.grid = vec![self.table; self.nx * self.nz];
        for t in tris {
            let g = t.map(|v| Vec3::new((v.x - lo.x) / CELL, v.y, (v.z - lo.y) / CELL));
            for v in g {                                                   // мелочь тоньше клетки — по вершинам
                let j = v.z as usize * self.nx + v.x as usize;
                self.grid[j] = self.grid[j].max(v.y);
            }
            let d = (g[1].x - g[0].x) * (g[2].z - g[0].z) - (g[2].x - g[0].x) * (g[1].z - g[0].z);
            if d.abs() < 1e-6 { continue; }
            let a = g[0].min(g[1]).min(g[2]); let b = g[0].max(g[1]).max(g[2]);
            for k in a.z as usize..=(b.z as usize).min(self.nz - 1) { for i in a.x as usize..=(b.x as usize).min(self.nx - 1) {
                let (x, z) = (i as f32 + 0.5 - g[0].x, k as f32 + 0.5 - g[0].z);
                let u = (x * (g[2].z - g[0].z) - (g[2].x - g[0].x) * z) / d;
                let v = ((g[1].x - g[0].x) * z - x * (g[1].z - g[0].z)) / d;
                if u < 0.0 || v < 0.0 || u + v > 1.0 { continue; }
                let h = g[0].y + u * (g[1].y - g[0].y) + v * (g[2].y - g[0].y);
                let j = k * self.nx + i;
                self.grid[j] = self.grid[j].max(h);
            }}
        }
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let g = self.cell(x, z).unwrap_or(f32::MIN);
        self.land.as_ref().map_or(self.table, |l| l.height(x, z)).max(g)
    }
    /// Высота самой платы с деталями; рядом с ней — ничего
    fn cell(&self, x: f32, z: f32) -> Option<f32> {
        let (i, k) = ((x - self.org.x) / CELL, (z - self.org.y) / CELL);
        if i < 0.0 || k < 0.0 || i >= self.nx as f32 || k >= self.nz as f32 { return None; }
        Some(self.grid[k as usize * self.nx + i as usize])
    }
    /// Не дальше `d` от прямоугольника платы
    pub fn board_near(&self, p: Vec3, d: f32) -> bool { p.x > self.min.x - d && p.x < self.max.x + d && p.z > self.min.z - d && p.z < self.max.z + d }
    /// Половина стороны, по которой можно ходить
    pub fn edge(&self) -> f32 { if self.land.is_some() { land::EDGE } else { TABLE } }

    /// Самое высокое место в круге радиуса r, но не выше `cap` (что выше — стена, а не пол).
    pub fn floor(&self, x: f32, z: f32, r: f32, cap: f32) -> f32 {
        let mut h = self.land.as_ref().map_or(self.table, |l| l.floor(x, z, r, cap));
        self.disc(x, z, r, |y| if y <= cap { h = h.max(y) });
        h
    }
    /// Есть ли в круге что-то выше `cap`
    pub fn wall(&self, x: f32, z: f32, r: f32, cap: f32) -> bool {
        let mut hit = false;
        self.disc(x, z, r, |y| hit |= y > cap);
        hit || self.land.as_ref().is_some_and(|l| l.wall(x, z, r, cap))
    }
    fn disc(&self, x: f32, z: f32, r: f32, mut f: impl FnMut(f32)) {
        let far = |v: f32, a: f32, n: usize| v + r < a || v - r > a + n as f32 * CELL;
        if far(x, self.org.x, self.nx) || far(z, self.org.y, self.nz) { return; }
        let n = (r / CELL).ceil() as i32;
        for k in -n..=n { for i in -n..=n {
            let (dx, dz) = (i as f32 * CELL, k as f32 * CELL);
            if dx * dx + dz * dz <= r * r { if let Some(y) = self.cell(x + dx, z + dz) { f(y); } }
        }}
    }
    /// Где встать, чтобы дотянуться инструментом до детали: свободное место у края, поближе к `from`
    pub fn beside(&self, part: &str, from: Vec3, reach: f32) -> Option<(Vec3, Vec3)> {
        let (lo, hi) = self.parts.get(part)?;
        let c = ((*lo + *hi) * 0.5).with_y(hi.y);
        if hi.y < 0.0 { return None; }                       // стоит с изнанки
        let half = (*hi - *lo) * 0.5;
        for step in 0..14 {
            let mut best: Option<Vec3> = None;
            for k in 0..24 {
                let (s, q) = (k as f32 * std::f32::consts::TAU / 24.0).sin_cos();
                let edge = (half.x / s.abs().max(1e-3)).min(half.z / q.abs().max(1e-3));
                let r = (edge + 3.4).max(reach) + step as f32 * 0.8;
                let p = Vec3::new(c.x + s * r, 0.0, c.z + q * r);
                if self.height(p.x, p.z) < -0.5 || self.wall(p.x, p.z, 2.7, 0.9) { continue; }
                if best.is_none_or(|b| p.distance(from) < b.distance(from)) { best = Some(p); }
            }
            if let Some(b) = best { return Some((b, c)); }
        }
        None
    }

    /// Тесно: рядом стена или под ногами уже не плата
    pub fn tight(&self, p: Vec3) -> bool { self.height(p.x, p.z) < -0.5 || self.wall(p.x, p.z, 2.6, p.y.max(0.0) + 0.9) }
    /// Стоит между высокими деталями или штырьками: они торчат с двух противоположных сторон
    pub fn among(&self, p: Vec3) -> bool {
        let side = |a: f32| [3.0, 3.8].iter().any(|d| self.wall(p.x + a.cos() * d, p.z + a.sin() * d, 0.8, p.y.max(0.0) + 3.0));
        (0..8).any(|i| { let a = i as f32 * std::f32::consts::PI / 8.0; side(a) && side(a + std::f32::consts::PI) })
    }
    /// Ближайшее к `from` место на плате, где можно стоять и ходить
    pub fn free(&self, from: Vec3) -> Option<Vec3> { self.free_if(from, |_| true) }
    /// Стоящего в `p` заслоняет высокая деталь: `to_cam` — по земле к камере
    pub fn hidden(&self, p: Vec3, to_cam: Vec3) -> bool {
        let side = Vec3::new(to_cam.z, 0.0, -to_cam.x) * 2.5;
        (2..12).any(|i| { let d = i as f32 * 1.5; [-1.0, 0.0, 1.0].iter().any(|s| { let q = p + to_cam * d + side * *s; self.floor(q.x, q.z, 1.0, f32::MAX) > p.y + 2.0 + d * 0.8 }) })
    }
    /// Какую долю стоящего в `p` закрывают от глаза `eye` детали платы: 0 — весь на виду, 1 — не видно
    pub fn covered(&self, p: Vec3, eye: Vec3) -> f32 {
        let d = (eye - p).with_y(0.0).normalize_or_zero(); let side = Vec3::new(d.z, 0.0, -d.x);
        let mut hit = 0;
        for i in 0..15 {
            let from = p + side * ((i % 5) as f32 - 2.0) * 1.3 + Vec3::Y * ((i / 5) as f32 * 2.0 + 1.6);
            let ray = eye - from; let far = Vec2::new(ray.x, ray.z).length().max(0.1); let step = ray / far;
            // самое начало — сам Клод; штырёк может стоять к нему вплотную
            let mut s = 1.2;
            while s < far {
                let q = from + step * s;
                if self.cell(q.x, q.z).is_some_and(|h| h > q.y) { hit += 1; break; }
                s += 0.4;
            }
        }
        hit as f32 / 15.0
    }
    /// То же, но место на виду у камеры
    pub fn open(&self, from: Vec3, to_cam: Vec3) -> Option<Vec3> { self.free_if(from, |p| !self.hidden(p, to_cam) && !self.among(p)) }
    fn free_if(&self, from: Vec3, ok: impl Fn(Vec3) -> bool) -> Option<Vec3> {
        let mut best: Option<(f32, Vec3)> = None;
        let mut z = self.min.z + 4.0;
        while z < self.max.z - 4.0 {
            let mut x = self.min.x + 4.0;
            while x < self.max.x - 4.0 {
                let d = (x - from.x).powi(2) + (z - from.z).powi(2);
                if best.is_none_or(|b| d < b.0) && self.height(x, z) > -0.5 && !self.wall(x, z, 3.2, 0.9) && ok(Vec3::new(x, 0.0, z)) { best = Some((d, Vec3::new(x, self.floor(x, z, 1.4, 0.9), z))); }
                x += 1.0;
            }
            z += 1.0;
        }
        best.map(|b| b.1)
    }

    /// Докуда по плате можно дойти, перепрыгивая низкое, от точки `from`: клетки 1,5 единицы
    pub fn walkable(&self, from: Vec3) -> std::collections::HashSet<(i32, i32)> {
        let ok = |c: (i32, i32)| { let (x, z) = (c.0 as f32 * 1.5, c.1 as f32 * 1.5); self.board_near(Vec3::new(x, 0.0, z), 0.0) && self.height(x, z) > -0.9 && !self.wall(x, z, 2.6, 4.0) };
        let c = Self::cell_of(from); let mut seen = std::collections::HashSet::new();
        let mut todo: Vec<_> = (-3..=3).flat_map(|i| (-3..=3).map(move |k| (c.0 + i, c.1 + k))).filter(|c| ok(*c)).collect();
        while let Some(c) = todo.pop() { if seen.insert(c) { todo.extend([(1, 0), (-1, 0), (0, 1), (0, -1)].map(|d| (c.0 + d.0, c.1 + d.1)).into_iter().filter(|n| !seen.contains(n) && ok(*n))); } }
        seen
    }
    pub fn cell_of(p: Vec3) -> (i32, i32) { ((p.x / 1.5).round() as i32, (p.z / 1.5).round() as i32) }

    /// Самая высокая точка деталей
    pub fn top(&self) -> f32 { self.grid.iter().cloned().fold(0.0, f32::max) }
    pub fn center(&self) -> Vec3 { (self.min + self.max) * 0.5 }
}
