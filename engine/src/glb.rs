//! Чтение .glb от kroute: ровно то подмножество glTF, которое он пишет (треугольники, нормали, PNG внутри файла).
use glam::{Mat4, Quat, Vec2, Vec3};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub color: [f32; 4],
    pub metal: f32,
    pub rough: f32,
    pub emissive: [f32; 3],
    pub image: Option<usize>,
    pub blend: bool,
}

/// Кусок сетки одного материала, уже в координатах файла (метры, верх платы — y = 0).
pub struct Part {
    pub node: String,
    pub material: usize,
    pub pos: Vec<Vec3>,
    pub nrm: Vec<Vec3>,
    pub uv: Vec<Vec2>,
    pub idx: Vec<u32>,
}

pub struct Glb {
    pub materials: Vec<Material>,
    pub images: Vec<image::RgbaImage>,
    pub parts: Vec<Part>,
}

type Res<T> = Result<T, String>;

fn us(v: &Value) -> Option<usize> { v.as_u64().map(|x| x as usize) }
fn f(v: &Value, d: f32) -> f32 { v.as_f64().map_or(d, |x| x as f32) }
fn floats<const N: usize>(v: &Value, d: [f32; N]) -> [f32; N] {
    let mut r = d;
    if let Some(a) = v.as_array() { for (x, y) in r.iter_mut().zip(a) { *x = f(y, *x); } }
    r
}

struct File { j: Value, bin: Vec<u8> }

impl File {
    fn view(&self, i: usize) -> Res<(&[u8], usize)> {
        let v = &self.j["bufferViews"][i];
        let (o, n) = (us(&v["byteOffset"]).unwrap_or(0), us(&v["byteLength"]).ok_or("bufferView без длины")?);
        let s = o.checked_add(n).and_then(|end| self.bin.get(o..end)).ok_or("bufferView за краем файла")?;
        Ok((s, us(&v["byteStride"]).unwrap_or(0)))
    }
    /// Элементы accessor-а байтами: (данные, шаг, количество, тип компоненты)
    fn accessor(&self, i: usize, comps: usize) -> Res<(&[u8], usize, usize, u64)> {
        let a = &self.j["accessors"][i];
        let ct = a["componentType"].as_u64().ok_or("accessor без типа")?;
        let size = match ct { 5121 => 1, 5123 => 2, 5125 | 5126 => 4, _ => return Err(format!("тип {ct} не поддержан")) } * comps;
        let (s, stride) = self.view(us(&a["bufferView"]).ok_or("accessor без bufferView")?)?;
        let stride = if stride == 0 { size } else { stride };
        let count = us(&a["count"]).unwrap_or(0);
        let s = s.get(us(&a["byteOffset"]).unwrap_or(0)..).ok_or("accessor за краем")?;
        if count > 0 && (count - 1) * stride + size > s.len() { return Err("accessor длиннее данных".into()); }
        Ok((s, stride, count, ct))
    }
    fn vecs<const N: usize>(&self, i: usize) -> Res<Vec<[f32; N]>> {
        let (s, stride, n, ct) = self.accessor(i, N)?;
        if ct != 5126 { return Err("ожидались числа float".into()); }
        Ok((0..n).map(|k| std::array::from_fn(|c| {
            let o = k * stride + c * 4; f32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]])
        })).collect())
    }
    fn indices(&self, i: usize) -> Res<Vec<u32>> {
        let (s, stride, n, ct) = self.accessor(i, 1)?;
        Ok((0..n).map(|k| { let o = k * stride; match ct {
            5121 => s[o] as u32,
            5123 => u16::from_le_bytes([s[o], s[o + 1]]) as u32,
            _ => u32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]),
        }}).collect())
    }
    fn node(&self, i: usize, parent: Mat4, name: &str, depth: u32, out: &mut Vec<Part>) -> Res<()> {
        if depth > 32 { return Err("слишком глубокое дерево узлов".into()); }
        let n = &self.j["nodes"][i];
        let local = if n["matrix"].is_array() { Mat4::from_cols_array(&floats(&n["matrix"], Mat4::IDENTITY.to_cols_array())) }
            else { Mat4::from_scale_rotation_translation(floats(&n["scale"], [1.0; 3]).into(),
                Quat::from_array(floats(&n["rotation"], [0.0, 0.0, 0.0, 1.0])), floats(&n["translation"], [0.0; 3]).into()) };
        let m = parent * local;
        // имя детали — у верхнего узла (R22, U1…)
        let name = if name.is_empty() { n["name"].as_str().unwrap_or("") } else { name };
        if let Some(mesh) = us(&n["mesh"]) {
            let nm = m.inverse().transpose();
            for p in self.j["meshes"][mesh]["primitives"].as_array().into_iter().flatten() {
                if p["mode"].as_u64().unwrap_or(4) != 4 { continue; }
                let a = &p["attributes"];
                let pos: Vec<Vec3> = self.vecs::<3>(us(&a["POSITION"]).ok_or("сетка без POSITION")?)?
                    .into_iter().map(|v| m.transform_point3(v.into())).collect();
                let nrm = match us(&a["NORMAL"]) {
                    Some(i) => self.vecs::<3>(i)?.into_iter().map(|v| nm.transform_vector3(v.into()).normalize_or_zero()).collect(),
                    None => vec![Vec3::Y; pos.len()],
                };
                let uv = match us(&a["TEXCOORD_0"]) {
                    Some(i) => self.vecs::<2>(i)?.into_iter().map(Vec2::from).collect(),
                    None => vec![Vec2::ZERO; pos.len()],
                };
                let idx = match us(&p["indices"]) { Some(i) => self.indices(i)?, None => (0..pos.len() as u32).collect() };
                if nrm.len() != pos.len() || uv.len() != pos.len() || idx.iter().any(|&i| i as usize >= pos.len()) {
                    return Err(format!("{name}: сетка повреждена"));
                }
                out.push(Part { node: name.into(), material: us(&p["material"]).unwrap_or(0), pos, nrm, uv, idx });
            }
        }
        for c in n["children"].as_array().into_iter().flatten() {
            self.node(us(c).ok_or("плохой номер узла")?, m, name, depth + 1, out)?;
        }
        Ok(())
    }
}

pub fn load(path: &std::path::Path) -> Res<Glb> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let u = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize).ok_or("файл обрезан");
    if b.get(..4) != Some(b"glTF") { return Err("это не .glb".into()); }
    let n = u(12)?;
    let j: Value = serde_json::from_slice(b.get(20..20 + n).ok_or("файл обрезан")?).map_err(|e| e.to_string())?;
    let bn = u(20 + n)?;
    let file = File { j, bin: b.get(28 + n..28 + n + bn).ok_or("файл обрезан")?.to_vec() };
    let j = &file.j;

    let materials = j["materials"].as_array().into_iter().flatten().map(|m| {
        let p = &m["pbrMetallicRoughness"];
        let ext = &m["extensions"];
        let k = f(&ext["KHR_materials_emissive_strength"]["emissiveStrength"], 1.0);
        let glass = f(&ext["KHR_materials_transmission"]["transmissionFactor"], 0.0);
        let mut color = floats(&p["baseColorFactor"], [1.0; 4]);
        if glass > 0.0 { color[3] *= 1.0 - 0.65 * glass; }
        Material {
            name: m["name"].as_str().unwrap_or("").into(), color, metal: f(&p["metallicFactor"], 1.0), rough: f(&p["roughnessFactor"], 1.0),
            emissive: floats(&m["emissiveFactor"], [0.0; 3]).map(|e| e * k),
            image: us(&p["baseColorTexture"]["index"]).and_then(|t| us(&j["textures"][t]["source"])),
            blend: m["alphaMode"] == "BLEND" || glass > 0.0,
        }
    }).collect();
    let mut images = vec![];
    for im in j["images"].as_array().into_iter().flatten() {
        let (s, _) = file.view(us(&im["bufferView"]).ok_or("картинка не внутри файла")?)?;
        images.push(image::load_from_memory(s).map_err(|e| e.to_string())?.to_rgba8());
    }
    let mut parts = vec![];
    for n in j["scenes"][us(&j["scene"]).unwrap_or(0)]["nodes"].as_array().into_iter().flatten() {
        file.node(us(n).ok_or("плохой номер узла")?, Mat4::IDENTITY, "", 0, &mut parts)?;
    }
    Ok(Glb { materials, images, parts })
}
