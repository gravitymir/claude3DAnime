//! Отрисовка через wgpu: тень от солнца, сцена со сглаживанием, небо. Рисует и в окно, и в картинку.
use crate::world::{Mesh, Vertex, World};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use wgpu::util::DeviceExt;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const SHADOW: u32 = 4096;
const NEAR: u32 = 2048;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms { vp: Mat4, inv: Mat4, light: Mat4, near: Mat4, wide: Mat4, cam: [f32; 4], sun: [f32; 4], lamp: [f32; 4], tint: [f32; 4], life: [f32; 4], lamps: [[f32; 4]; 8] }

/// Состояние поляны: до какого расстояния от озера зелено, ночь (0…1), фонари (место и сила)
pub struct Mood { pub lake: glam::Vec2, pub green: f32, pub night: f32, pub lamps: [[f32; 4]; 8] }
impl Default for Mood { fn default() -> Mood { Mood { lake: glam::Vec2::ZERO, green: 1e6, night: 0.0, lamps: [[0.0; 4]; 8] } } }

/// Всё, что движется: пересобирается каждый кадр
#[derive(Default)]
pub struct Live {
    pub solid: Mesh,
    /// сколько индексов `solid` отбрасывает тень (искры — нет)
    pub shade: u32,
    pub glow: Mesh,
    pub lamp: (Vec3, Vec3),
    /// насколько сварка засветила всю сцену
    pub wash: f32,
    pub mood: Mood,
}

/// `focus`, `reach` — вокруг чего и как далеко нужны живые тени (герои)
pub struct View { pub vp: Mat4, pub cam: Vec3, pub focus: Vec3, pub reach: f32 }

struct Draw { vb: wgpu::Buffer, ib: wgpu::Buffer, n: u32, tex: usize, blend: bool }

/// Часы видеокарты: сколько на самом деле рисуется кадр (без ожидания монитора)
struct Clock { set: wgpu::QuerySet, raw: wgpu::Buffer, read: wgpu::Buffer, ready: Arc<AtomicBool>, busy: bool, period: f32 }

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    /// окно и сцена (сцена бывает мельче окна)
    out: (u32, u32),
    size: (u32, u32),
    small: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    l_up: wgpu::BindGroupLayout, smp: wgpu::Sampler, p_up: wgpu::RenderPipeline,
    clock: Option<Clock>,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    shadow: wgpu::TextureView,
    near: wgpu::TextureView,
    /// тени деревьев на всей поляне
    wide: wgpu::TextureView, forest: bool, p_wide: wgpu::RenderPipeline, far: Mat4,
    /// тень платы уже нарисована: плата стоит на месте, второй раз не нужно
    baked: bool,
    ubuf: wgpu::Buffer,
    bg_u: wgpu::BindGroup,
    bg_sh: wgpu::BindGroup,
    texs: Vec<wgpu::BindGroup>,
    draws: Vec<Draw>,
    signs: Vec<(wgpu::BindGroup, [u32; 4])>, p_sign: wgpu::RenderPipeline,
    dyn_v: wgpu::Buffer, dyn_i: wgpu::Buffer, glow_v: wgpu::Buffer, glow_i: wgpu::Buffer,
    p_main: wgpu::RenderPipeline, p_blend: wgpu::RenderPipeline, p_glow: wgpu::RenderPipeline, p_shadow: wgpu::RenderPipeline, p_near: wgpu::RenderPipeline, p_sky: wgpu::RenderPipeline,
    light: Mat4, sun: [f32; 4],
}

pub fn instance(backends: wgpu::Backends) -> wgpu::Instance {
    let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
    d.backends = backends;
    wgpu::Instance::new(d)
}

pub fn adapter(inst: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Result<wgpu::Adapter, String> {
    pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: surface, ..Default::default()
    })).map_err(|e| format!("видеокарта не найдена: {e}"))
}

fn target(device: &wgpu::Device, (w, h): (u32, u32), format: wgpu::TextureFormat, samples: u32, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: samples, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[], texture_binding_view_dimension: None })
}

impl Gpu {
    pub fn new(ad: &wgpu::Adapter, format: wgpu::TextureFormat, size: (u32, u32), world: &World) -> Result<Gpu, String> {
        let (device, queue) = pollster::block_on(ad.request_device(&wgpu::DeviceDescriptor {
            required_features: ad.features() & wgpu::Features::TIMESTAMP_QUERY,
            required_limits: wgpu::Limits::default().using_resolution(ad.limits()), ..Default::default()
        })).map_err(|e| e.to_string())?;
        let ra = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let shadow = target(&device, (SHADOW, SHADOW), DEPTH, 1, ra | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());

        let wide = target(&device, (SHADOW, SHADOW), DEPTH, 1, ra | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());
        let near = target(&device, (NEAR, NEAR), DEPTH, 1, ra | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());

        // раскладки: 0 — общие числа, 1 — текстура, 2 — карта тени
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries });
        let tex_ty = |sample_type| wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
        let fr = wgpu::ShaderStages::FRAGMENT;
        let l_u = layout(&[entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None })]);
        let l_t = layout(&[entry(0, fr, tex_ty(wgpu::TextureSampleType::Float { filterable: true })),
            entry(1, fr, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering))]);
        let l_s = layout(&[entry(0, fr, tex_ty(wgpu::TextureSampleType::Depth)),
            entry(1, fr, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
            entry(2, fr, tex_ty(wgpu::TextureSampleType::Depth)), entry(3, fr, tex_ty(wgpu::TextureSampleType::Depth))]);

        let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = |layout: &wgpu::BindGroupLayout, r: &[wgpu::BindingResource]| {
            let entries: Vec<_> = r.iter().enumerate().map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() }).collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
        };
        let bg_u = bind(&l_u, &[ubuf.as_entire_binding()]);
        let cmp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual), ..Default::default() });
        let bg_sh = bind(&l_s, &[wgpu::BindingResource::TextureView(&shadow), wgpu::BindingResource::Sampler(&cmp), wgpu::BindingResource::TextureView(&near), wgpu::BindingResource::TextureView(&wide)]);

        let smp = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear, anisotropy_clamp: 8, ..Default::default() });
        let dynb = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 1 << 16, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let (dyn_v, dyn_i) = (dynb(wgpu::BufferUsages::VERTEX), dynb(wgpu::BufferUsages::INDEX));
        let (glow_v, glow_i) = (dynb(wgpu::BufferUsages::VERTEX), dynb(wgpu::BufferUsages::INDEX));

        let sm = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()) });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Float32x4];
        let vb = |a| wgpu::VertexBufferLayout { array_stride: size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: a };
        let pipe = |groups: &[Option<&wgpu::BindGroupLayout>], vs: &str, fs: Option<&str>, buffers: &[Option<wgpu::VertexBufferLayout>],
                    blend: Option<wgpu::BlendState>, write: bool, cmp, samples| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, immediate_size: 0 });
            let targets = [Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor { label: Some(vs), layout: Some(&layout),
                vertex: wgpu::VertexState { module: &sm, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(write), depth_compare: Some(cmp),
                    stencil: Default::default(), bias: wgpu::DepthBiasState { constant: 0, slope_scale: if fs.is_none() { 1.5 } else { 0.0 }, clamp: 0.0 } }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: fs.map(|f| wgpu::FragmentState { module: &sm, entry_point: Some(f), compilation_options: Default::default(), targets: &targets }),
                multiview_mask: None, cache: None })
        };
        use wgpu::CompareFunction::{Less, LessEqual};
        let all = [Some(&l_u), Some(&l_t), Some(&l_s)];
        let p_main = pipe(&all, "vs", Some("fs"), &[Some(vb(&attrs))], None, true, Less, SAMPLES);
        let p_blend = pipe(&all, "vs", Some("fs"), &[Some(vb(&attrs))], Some(wgpu::BlendState::ALPHA_BLENDING), false, Less, SAMPLES);
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let p_glow = pipe(&all[..1], "vs", Some("fs_glow"), &[Some(vb(&attrs))], Some(wgpu::BlendState { color: add, alpha: add }), false, Less, SAMPLES);
        let p_shadow = pipe(&all[..1], "vs_shadow", None, &[Some(vb(&attrs[..1]))], None, true, Less, 1);
        let p_wide = pipe(&all[..1], "vs_wide", None, &[Some(vb(&attrs[..1]))], None, true, Less, 1);
        let p_near = pipe(&all[..1], "vs_near", None, &[Some(vb(&attrs[..1]))], None, true, Less, 1);
        let p_sky = pipe(&all[..1], "vs_sky", Some("fs_sky"), &[], None, false, LessEqual, SAMPLES);

        let flat = |fs: &str, blend| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&l_t)], immediate_size: 0 });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor { label: Some("растянуть"), layout: Some(&layout),
                vertex: wgpu::VertexState { module: &sm, entry_point: Some("vs_sky"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &sm, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None, cache: None })
        };
        let p_up = flat("fs_up", None);
        let p_sign = flat("fs_sign", Some(wgpu::BlendState::ALPHA_BLENDING));
        let clock = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| {
            let b = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 16, usage, mapped_at_creation: false });
            Clock { set: device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count: 2 }),
                raw: b(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC), read: b(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
                ready: Arc::new(AtomicBool::new(false)), busy: false, period: queue.get_timestamp_period() }
        });

        let (msaa, depth) = Self::targets(&device, format, size);
        let mut g = Gpu { device, queue, format, out: size, size, small: None, l_up: l_t, smp, p_up, clock, msaa, depth, shadow, near, wide, forest: false, p_wide, far: Mat4::IDENTITY, baked: false, ubuf, bg_u, bg_sh, texs: vec![], draws: vec![], signs: vec![], p_sign, dyn_v, dyn_i, glow_v, glow_i, p_main, p_blend, p_glow, p_shadow, p_near, p_sky,
            light: Mat4::IDENTITY, sun: [0.0; 4] };
        g.board(world);
        Ok(g)
    }

    /// Поставить другую плату: сетки, картинки, солнце; тень нарисуется заново
    pub fn board(&mut self, world: &World) {
        // текстура 0 — белая точка для сеток без картинки
        let white = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        self.texs = std::iter::once(&vec![white]).chain(&world.images).map(|im| { let v = upload(&self.device, &self.queue, im); self.picture(&v) }).collect();
        let buf = |data: &[u8], usage| self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: data, usage });
        self.draws = world.batches.iter().map(|b| Draw {
            vb: buf(bytemuck::cast_slice(&b.mesh.v), wgpu::BufferUsages::VERTEX), ib: buf(bytemuck::cast_slice(&b.mesh.i), wgpu::BufferUsages::INDEX),
            n: b.mesh.i.len() as u32, tex: b.image.map_or(0, |i| i + 1), blend: b.blend }).collect();
        self.draws.sort_by_key(|d| d.blend);
        // солнце накрывает тенью всю плату с запасом
        let sun = Vec3::new(0.55, 0.95, 0.42).normalize();
        let c = world.center();
        let r = (world.max - world.min).length() * 0.5 + 14.0;
        self.light = Mat4::orthographic_rh(-r, r, -r, r, 1.0, r * 4.0) * Mat4::look_at_rh(c + sun * r * 2.0, c, Vec3::Y);
        self.sun = [sun.x, sun.y, sun.z, 2.0 * r / SHADOW as f32];
        self.forest = world.land.is_some();
        let r = crate::land::EDGE + 90.0;
        self.far = Mat4::orthographic_rh(-r, r, -r, r, 1.0, r * 4.0) * Mat4::look_at_rh(c + sun * r * 2.0, c, Vec3::Y);
        self.baked = false;
    }
    fn picture(&self, v: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.l_up, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smp) }] })
    }
    /// Надписи поверх кадра, точка в точку: картинка и отступ сверху
    pub fn signs(&mut self, list: &[(image::RgbaImage, u32)]) {
        self.signs = list.iter().map(|(im, y)| {
            let (w, h) = im.dimensions();
            let t = self.device.create_texture_with_data(&self.queue, &wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[], texture_binding_view_dimension: None }, wgpu::util::TextureDataOrder::LayerMajor, im);
            (self.picture(&t.create_view(&Default::default())), [0, *y, w, h])
        }).collect();
    }

    fn targets(d: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32)) -> (wgpu::TextureView, wgpu::TextureView) {
        let ra = wgpu::TextureUsages::RENDER_ATTACHMENT;
        (target(d, size, format, SAMPLES, ra).create_view(&Default::default()), target(d, size, DEPTH, SAMPLES, ra).create_view(&Default::default()))
    }

    /// Размер окна и доля от него, в которой рисуется сцена
    pub fn resize(&mut self, out: (u32, u32), scale: f32) {
        let size = if scale >= 1.0 { out } else { let f = |v: u32| ((v as f32 * scale) as u32).max(1); (f(out.0), f(out.1)) };
        self.out = out;
        if size != self.size { self.size = size; (self.msaa, self.depth) = Self::targets(&self.device, self.format, size); }
        self.small = (size != out).then(|| {
            let v = target(&self.device, size, self.format, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());
            let g = self.picture(&v);
            (v, g)
        });
    }

    /// Последний готовый замер видеокарты, мс
    pub fn gpu_ms(&mut self) -> Option<f32> {
        let c = self.clock.as_mut()?;
        if !c.busy || !c.ready.swap(false, Ordering::Acquire) { return None; }
        c.busy = false;
        let t: [u64; 2] = { let d = c.read.get_mapped_range(..).ok()?; bytemuck::pod_read_unaligned(&d) };
        c.read.unmap();
        let ms = t[1].checked_sub(t[0])? as f32 * c.period / 1e6;
        (ms > 0.0 && ms < 2000.0).then_some(ms)
    }

    pub fn render(&mut self, to: &wgpu::TextureView, view: &View, live: &Live) {
        let sun = Vec3::new(self.sun[0], self.sun[1], self.sun[2]);
        let r = view.reach;
        let near = Mat4::orthographic_rh(-r, r, -r, r, 1.0, 420.0) * Mat4::look_at_rh(view.focus + sun * 200.0, view.focus, Vec3::Y);
        self.queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&Uniforms { vp: view.vp, inv: view.vp.inverse(), light: self.light, near, wide: self.far,
            cam: [view.cam.x, view.cam.y, view.cam.z, if self.forest { 1.5 } else { 1.0 }], sun: self.sun,
            lamp: live.lamp.0.extend(live.wash).into(), tint: live.lamp.1.extend(if live.lamp.1.length() > 0.01 { 1.0 } else { 0.0 }).into(),
            life: [live.mood.lake.x, live.mood.lake.y, live.mood.green, live.mood.night], lamps: live.mood.lamps }));
        for (buf, data, usage) in [(&mut self.dyn_v, bytemuck::cast_slice::<_, u8>(&live.solid.v), wgpu::BufferUsages::VERTEX),
                                   (&mut self.dyn_i, bytemuck::cast_slice::<_, u8>(&live.solid.i), wgpu::BufferUsages::INDEX),
                                   (&mut self.glow_v, bytemuck::cast_slice::<_, u8>(&live.glow.v), wgpu::BufferUsages::VERTEX),
                                   (&mut self.glow_i, bytemuck::cast_slice::<_, u8>(&live.glow.i), wgpu::BufferUsages::INDEX)] {
            if data.len() as u64 > buf.size() {
                *buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (data.len() as u64).next_power_of_two(),
                    usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            }
            self.queue.write_buffer(buf, 0, data);
        }
        let mut enc = self.device.create_command_encoder(&Default::default());
        let clock = self.clock.as_mut().filter(|c| !c.busy);
        let stamp = |a: Option<u32>, b: Option<u32>| clock.as_ref().map(|c| wgpu::RenderPassTimestampWrites { query_set: &c.set, beginning_of_pass_write_index: a, end_of_pass_write_index: b });
        let depth = |view, store| Some(wgpu::RenderPassDepthStencilAttachment { view,
            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store }), stencil_ops: None });
        if !self.baked {
            self.baked = true;
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("тень платы"),
                depth_stencil_attachment: depth(&self.shadow, wgpu::StoreOp::Store), ..Default::default() });
            p.set_pipeline(&self.p_shadow); p.set_bind_group(0, &self.bg_u, &[]);
            for d in self.draws.iter().filter(|d| !d.blend) { draw(&mut p, &d.vb, &d.ib, d.n); }
            drop(p);
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("тени леса"),
                depth_stencil_attachment: depth(&self.wide, wgpu::StoreOp::Store), ..Default::default() });
            p.set_pipeline(&self.p_wide); p.set_bind_group(0, &self.bg_u, &[]);
            if self.forest { for d in self.draws.iter().filter(|d| !d.blend) { draw(&mut p, &d.vb, &d.ib, d.n); } }
        }
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("тени героев"),
                depth_stencil_attachment: depth(&self.near, wgpu::StoreOp::Store), timestamp_writes: stamp(Some(0), None), ..Default::default() });
            p.set_pipeline(&self.p_near); p.set_bind_group(0, &self.bg_u, &[]);
            draw(&mut p, &self.dyn_v, &self.dyn_i, live.shade);
        }
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("сцена"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.msaa, depth_slice: None, resolve_target: Some(self.small.as_ref().map_or(to, |s| &s.0)),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard } })],
                depth_stencil_attachment: depth(&self.depth, wgpu::StoreOp::Discard), timestamp_writes: if self.small.is_none() { stamp(None, Some(1)) } else { None }, ..Default::default() });
            p.set_bind_group(0, &self.bg_u, &[]); p.set_bind_group(2, &self.bg_sh, &[]);
            p.set_pipeline(&self.p_main);
            for d in self.draws.iter().filter(|d| !d.blend) { p.set_bind_group(1, &self.texs[d.tex], &[]); draw(&mut p, &d.vb, &d.ib, d.n); }
            p.set_bind_group(1, &self.texs[0], &[]);
            draw(&mut p, &self.dyn_v, &self.dyn_i, live.solid.i.len() as u32);
            p.set_pipeline(&self.p_sky); p.draw(0..3, 0..1);
            p.set_pipeline(&self.p_blend); p.set_bind_group(2, &self.bg_sh, &[]);
            for d in self.draws.iter().filter(|d| d.blend) { p.set_bind_group(1, &self.texs[d.tex], &[]); draw(&mut p, &d.vb, &d.ib, d.n); }
            p.set_pipeline(&self.p_glow);
            draw(&mut p, &self.glow_v, &self.glow_i, live.glow.i.len() as u32);
        }
        if let Some((_, g)) = &self.small {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("растянуть"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], timestamp_writes: stamp(None, Some(1)), ..Default::default() });
            p.set_pipeline(&self.p_up); p.set_bind_group(0, g, &[]); p.draw(0..3, 0..1);
        }
        if !self.signs.is_empty() {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("надписи"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })], ..Default::default() });
            p.set_pipeline(&self.p_sign);
            for (g, [x, y, w, h]) in &self.signs {
                if x + w > self.out.0 || y + h > self.out.1 { continue; }       // окно уже другого размера
                p.set_viewport(*x as f32, *y as f32, *w as f32, *h as f32, 0.0, 1.0); p.set_scissor_rect(*x, *y, *w, *h);
                p.set_bind_group(0, g, &[]); p.draw(0..3, 0..1);
            }
        }
        if let Some(c) = &clock { enc.resolve_query_set(&c.set, 0..2, &c.raw, 0); enc.copy_buffer_to_buffer(&c.raw, 0, &c.read, 0, 16); }
        self.queue.submit([enc.finish()]);
        if let Some(c) = clock {
            c.busy = true;
            let r = c.ready.clone();
            c.read.map_async(wgpu::MapMode::Read, .., move |e| if e.is_ok() { r.store(true, Ordering::Release) });
        }
    }

    /// Среднее время кадра на видеокарте без чтения в память, мс
    pub fn bench(&mut self, n: u32, view: &View, live: &Live) -> Result<f32, String> {
        let t = target(&self.device, self.out, self.format, 1, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            self.render(&t, view, live);
            self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).map_err(|e| e.to_string())?;
        }
        Ok(t0.elapsed().as_secs_f32() * 1000.0 / n as f32)
    }

    /// Кадр в память — для снимков
    pub fn shot(&mut self, view: &View, live: &Live) -> Result<image::RgbaImage, String> {
        let mut r = self.reel(1);
        self.roll(&mut r, view, live)?;
        let px = self.develop(&mut r)?.ok_or("нет кадра")?;
        image::RgbaImage::from_raw(self.out.0, self.out.1, px).ok_or("кадр не того размера".into())
    }

    /// Плёнка на n кадров: пока один читается в память, видеокарта уже рисует следующий
    pub fn reel(&self, n: usize) -> Reel {
        let (w, h) = self.out;
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        Reel { row, busy: Default::default(), free: (0..n).map(|_| (
            target(&self.device, self.out, self.format, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC),
            self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: row as u64 * h as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false }))).collect() }
    }
    /// Снять кадр. Если плёнка кончилась, сначала отдаёт самый старый.
    pub fn roll(&mut self, r: &mut Reel, view: &View, live: &Live) -> Result<Option<Vec<u8>>, String> {
        let old = if r.free.is_empty() { self.develop(r)? } else { None };
        let (t, buf) = r.free.pop().ok_or("плёнка без кадров")?;
        self.render(&t.create_view(&Default::default()), view, live);
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(t.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(r.row), rows_per_image: None } }, t.size());
        let at = self.queue.submit([enc.finish()]);
        buf.map_async(wgpu::MapMode::Read, .., |_| {});
        r.busy.push_back((at, t, buf));
        Ok(old)
    }
    /// Самый старый из снятых кадров, строки RGBA подряд
    pub fn develop(&self, r: &mut Reel) -> Result<Option<Vec<u8>>, String> {
        let Some((at, t, buf)) = r.busy.pop_front() else { return Ok(None) };
        self.device.poll(wgpu::PollType::Wait { submission_index: at, timeout: None }).map_err(|e| e.to_string())?;
        let len = t.width() as usize * 4;
        let mut px = Vec::with_capacity(len * t.height() as usize);
        { let d = buf.get_mapped_range(..).map_err(|e| e.to_string())?; for l in d.chunks(r.row as usize) { px.extend_from_slice(&l[..len]); } }
        buf.unmap();
        r.free.push((t, buf));
        Ok(Some(px))
    }
}

pub struct Reel { row: u32, free: Vec<(wgpu::Texture, wgpu::Buffer)>, busy: std::collections::VecDeque<(Option<wgpu::SubmissionIndex>, wgpu::Texture, wgpu::Buffer)> }

fn draw(p: &mut wgpu::RenderPass, vb: &wgpu::Buffer, ib: &wgpu::Buffer, n: u32) {
    if n == 0 { return; }
    p.set_vertex_buffer(0, vb.slice(..)); p.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
    p.draw_indexed(0..n, 0, 0..1);
}

/// Текстура со всеми уменьшенными копиями, чтобы шелкография вдали не рябила.
fn upload(device: &wgpu::Device, queue: &wgpu::Queue, list: &[image::RgbaImage]) -> wgpu::TextureView {
    let max = device.limits().max_texture_dimension_2d;
    let made; let list = if list.len() == 1 { made = copies(&list[0]); &made } else { list };
    let list = &list[list.iter().position(|i| i.width() <= max && i.height() <= max).unwrap_or(0)..];
    let (w, h) = list[0].dimensions();
    let levels = list.len() as u32;
    let t = device.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: levels, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[], texture_binding_view_dimension: None });
    for (l, im) in list.iter().enumerate() {
        let (w, h) = im.dimensions();
        queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &t, mip_level: l as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            im, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
    }
    t.create_view(&Default::default())
}

/// Картинка и все её уменьшенные копии до одной точки
pub fn copies(im: &image::RgbaImage) -> Vec<image::RgbaImage> {
    let mut list = vec![even(im)];
    while let Some(i) = list.last().filter(|i| i.width() > 1 || i.height() > 1) { let n = half(i); list.push(n); }
    list
}

/// Вдвое меньше: среднее по 2×2, прозрачные точки цвет не портят.
fn half(im: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = im.dimensions();
    let (src, w0, h0) = (im.as_raw(), w as usize, h as usize);
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh as usize { for x in 0..nw as usize {
        let (mut s, mut a, mut plain) = ([0u32; 3], 0u32, [0u32; 3]);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let o = ((y * 2 + dy).min(h0 - 1) * w0 + (x * 2 + dx).min(w0 - 1)) * 4;
            let p = &src[o..o + 4];
            a += p[3] as u32;
            for c in 0..3 { s[c] += p[c] as u32 * p[3] as u32; plain[c] += p[c] as u32; }
        }
        for c in 0..3 { out.push(if a > 0 { s[c] / a } else { plain[c] / 4 } as u8); }
        out.push((a / 4) as u8);
    }}
    image::RgbaImage::from_raw(nw, nh, out).unwrap()
}

/// Стороны — степени двойки: у остальных Vulkan на Intel UHD 630 путает уменьшенные копии, и вдали картинка съезжает.
fn even(im: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (im.width().next_power_of_two(), im.height().next_power_of_two());
    if (w, h) == im.dimensions() { im.clone() } else { image::imageops::resize(im, w, h, image::imageops::FilterType::Triangle) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn textures_become_powers_of_two_and_keep_the_picture() {
        let im = image::RgbaImage::from_fn(167, 195, |x, _| image::Rgba([255, 255, 255, if x > 120 && x < 150 { 255 } else { 0 }]));
        let mut e = super::even(&im); assert_eq!(e.dimensions(), (256, 256));
        for _ in 0..3 {
            let w = e.width(); let l = (0..w).find(|&x| e.get_pixel(x, 9).0[3] > 127).unwrap() as f32 / w as f32;
            assert!((l - 121.0 / 167.0).abs() < 0.03, "{l}"); e = super::half(&e);
        }
        assert_eq!(super::even(&e), e);
        let all = super::copies(&im); assert_eq!((all.len(), all[3] == e, all[8].dimensions()), (9, true, (1, 1)));
    }
}
