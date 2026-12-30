struct U {
  vp: mat4x4f,
  inv: mat4x4f,
  light: mat4x4f,  // вся плата: рисуется один раз
  near: mat4x4f,   // вокруг активного героя: каждый кадр
  wide: mat4x4f,   // вся поляна: рисуется один раз
  cam: vec4f,      // w — во сколько раз дальше дымка
  sun: vec4f,      // xyz — откуда светит, w — размер текселя тени на плате
  lamp: vec4f,     // вспышка инструмента: место
  tint: vec4f,     // и цвет
  life: vec4f,     // озеро, докуда зелено, ночь
  lamps: array<vec4f, 8>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;
@group(2) @binding(0) var sh: texture_depth_2d;
@group(2) @binding(1) var shs: sampler_comparison;
@group(2) @binding(2) var sh_near: texture_depth_2d;
@group(2) @binding(3) var sh_wide: texture_depth_2d;

struct V {
  @location(0) pos: vec3f, @location(1) nrm: vec3f, @location(2) uv: vec2f,
  @location(3) col: vec4f, @location(4) mat: vec4f,
};
struct F {
  @builtin(position) clip: vec4f,
  @location(0) wpos: vec3f, @location(1) nrm: vec3f, @location(2) uv: vec2f,
  @location(3) col: vec4f, @location(4) mat: vec4f,
};

@vertex fn vs(v: V) -> F {
  return F(u.vp * vec4f(v.pos, 1.0), v.pos, v.nrm, v.uv, v.col, v.mat);
}
@vertex fn vs_shadow(@location(0) pos: vec3f) -> @builtin(position) vec4f {
  return u.light * vec4f(pos, 1.0);
}
@vertex fn vs_wide(@location(0) pos: vec3f) -> @builtin(position) vec4f {
  return u.wide * vec4f(pos, 1.0);
}
@vertex fn vs_near(@location(0) pos: vec3f) -> @builtin(position) vec4f {
  return u.near * vec4f(pos, 1.0);
}

const SUN = vec3f(2.75, 2.5, 2.1);

// небо; оно же — отражения на металле
fn sky(d: vec3f) -> vec3f {
  let up = clamp(d.y, -1.0, 1.0);
  var c = mix(vec3f(0.42, 0.55, 0.72), vec3f(0.07, 0.17, 0.40), pow(max(up, 0.0), 0.55));
  c = mix(c, vec3f(0.05, 0.08, 0.09), smoothstep(0.0, -0.25, up));
  let s = max(dot(d, u.sun.xyz), 0.0);
  if (u.life.w > 0.0) {
    let dark = mix(vec3f(0.035, 0.055, 0.12), vec3f(0.006, 0.011, 0.035), pow(max(up, 0.0), 0.5)) + vec3f(0.75, 0.85, 1.0) * (pow(s, 40.0) * 0.05 + smoothstep(0.9985, 0.9988, s) * 0.9);
    let day = c + vec3f(1.0, 0.85, 0.6) * (pow(s, 24.0) * 0.18 + pow(s, 900.0) * 6.0) + vec3f(0.5, 0.16, 0.02) * (1.0 - abs(up)) * u.life.w;
    return mix(day, dark, u.life.w);
  }
  return c + vec3f(1.0, 0.85, 0.6) * (pow(s, 24.0) * 0.18 + pow(s, 900.0) * 6.0);
}

fn lit_by(sh: texture_depth_2d, m: mat4x4f, p: vec3f) -> f32 {
  let q = m * vec4f(p, 1.0);
  let uv = vec2f(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5);
  if (any(uv <= vec2f(0.0)) || any(uv >= vec2f(1.0)) || q.z >= 1.0) { return 1.0; }
  let t = 1.0 / f32(textureDimensions(sh).x);
  var s = 0.0;
  for (var i = 0; i < 4; i++) {
    let o = vec2f(f32(i & 1), f32(i >> 1u)) * 1.6 - 0.8;
    s += textureSampleCompareLevel(sh, shs, uv + o * t, q.z - 0.0004);
  }
  return s * 0.25;
}
fn shadow(p: vec3f, n: vec3f) -> f32 {
  let q = p + n * u.sun.w * 2.0;
  let e = abs((u.light * vec4f(q, 1.0)).xy);
  var s = 1.0;
  if (max(e.x, e.y) < 0.99) { s = lit_by(sh, u.light, q); }
  else if (u.cam.w > 1.0) { s = lit_by(sh_wide, u.wide, p + n * 0.5); }
  return min(s, lit_by(sh_near, u.near, q));
}

fn tone(x: vec3f) -> vec3f {
  return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

@fragment fn fs(f: F, @builtin(front_facing) front: bool) -> @location(0) vec4f {
  let t = textureSample(tex, smp, f.uv);
  let fw = fwidth(f.wpos.xz);
  var c = f.col * t;
  if (t.a < select(0.5, 0.02, f.mat.w < -0.5)) { discard; }
  let v = normalize(u.cam.xyz - f.wpos);
  var n = normalize(f.nrm);
  if (dot(n, v) < 0.0 && !front) { n = -n; }
  if (f.mat.w > 1.5) {                                  // без воды зелень жёлтая; зеленеет от озера
    let edge = u.life.z + sin(f.wpos.x * 0.11) * 6.0 + cos(f.wpos.z * 0.13) * 6.0;
    let dry = smoothstep(edge - 22.0, edge, distance(f.wpos.xz, u.life.xy)) * smoothstep(0.0, 0.05, c.g - max(c.r, c.b));
    c = vec4f(mix(c.rgb, vec3f(1.45, 0.98, 0.36) * dot(c.rgb, vec3f(0.3, 0.6, 0.1)), dry * 0.88), c.a);
  } else if (f.mat.w > 0.5) {                                  // коврик: клетка 10 и 50 единиц
    let g1 = abs(fract(f.wpos.xz / 10.0 - 0.5) - 0.5) * 10.0;
    let g2 = abs(fract(f.wpos.xz / 50.0 - 0.5) - 0.5) * 50.0;
    let a = 1.0 - smoothstep(vec2f(0.05), vec2f(0.05) + fw * 1.5, g1);
    let b = 1.0 - smoothstep(vec2f(0.16), vec2f(0.16) + fw * 1.5, g2);
    c = vec4f(c.rgb + vec3f(0.05, 0.12, 0.12) * (max(a.x, a.y) * 0.5 / (1.0 + fw.x * 6.0) + max(b.x, b.y)), 1.0);
  }
  let metal = f.mat.x; let rough = clamp(f.mat.y, 0.12, 1.0);
  let l = u.sun.xyz; let h = normalize(l + v);
  let nl = max(dot(n, l), 0.0); let nv = max(dot(n, v), 0.02);
  let nh = max(dot(n, h), 0.0); let vh = max(dot(v, h), 0.0);
  let f0 = mix(vec3f(0.04), c.rgb, metal);
  let a = rough * rough; let a2 = a * a;
  let dd = nh * nh * (a2 - 1.0) + 1.0;
  let D = a2 / (3.14159 * dd * dd);
  let k = (rough + 1.0) * (rough + 1.0) / 8.0;
  let G = 1.0 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k) * 4.0);
  let fr = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
  var lit = 0.0;
  if (nl > 0.0) { lit = shadow(f.wpos, n); }
  let diff = c.rgb * (1.0 - metal);
  var o = (diff / 3.14159 * 1.6 + min(fr * D * G, vec3f(6.0))) * SUN * mix(vec3f(1.0), vec3f(0.07, 0.11, 0.20), u.life.w) * nl * lit;
  let dim = mix(vec3f(1.0), vec3f(0.20, 0.26, 0.42), u.life.w);
  // рассеянный свет: сверху голубоватый, снизу отсвет стола
  o += diff * dim * mix(vec3f(0.17, 0.18, 0.18), vec3f(0.32, 0.36, 0.42), n.y * 0.5 + 0.5);
  let r = reflect(-v, n);
  let env = mix(sky(r), dim * mix(vec3f(0.12, 0.14, 0.15), vec3f(0.36, 0.43, 0.55), r.y * 0.5 + 0.5), min(rough * 1.6, 1.0));
  let fe = f0 + (max(vec3f(1.0 - rough), f0) - f0) * pow(1.0 - nv, 5.0);
  o += env * fe * mix(1.0, 0.55 + 0.45 * lit, metal);
  o += c.rgb * f.mat.z;
  if (u.lamp.w > 0.0) {                                  // сварка засвечивает всю сцену, вдали слабее
    let w = u.lamp.w * (0.45 + 0.55 / (1.0 + distance(u.lamp.xyz, f.wpos) * 0.02));
    o = o * (1.0 + 0.5 * w) + (c.rgb * 0.5 + 0.06) * vec3f(0.62, 0.80, 1.15) * w;
  }
  let q = u.lamp.xyz - f.wpos; let d2 = dot(q, q);
  if (d2 < 3600.0 && u.tint.w > 0.0) {                  // дуга освещает всё вокруг
    let e = normalize(q); let near = 26.0 / (d2 + 9.0) * (1.0 - d2 / 3600.0);
    let s = pow(max(dot(n, normalize(e + v)), 0.0), mix(60.0, 6.0, rough)) * (0.3 + metal);
    o += u.tint.rgb * near * (c.rgb * (1.0 - 0.6 * metal) * max(dot(n, e), 0.0) * 3.0 + s * mix(vec3f(0.5), c.rgb, metal));
  }
  for (var i = 0; i < 8; i++) {                         // фонари
    let e = u.lamps[i].xyz - f.wpos; let r2 = dot(e, e);
    if (u.lamps[i].w > 0.0 && r2 < 3000.0) {
      let k = u.lamps[i].w * 95.0 / (r2 + 60.0) * (1.0 - r2 / 3000.0);
      o += diff * vec3f(1.0, 0.62, 0.26) * k * (max(dot(n, normalize(e)), 0.0) * 0.85 + 0.15);
    }
  }
  // дымка вдали прячет край стола
  let away = -v;
  o = mix(o, sky(normalize(vec3f(away.x, max(away.y, 0.0), away.z))), smoothstep(230.0, 390.0, length(f.wpos.xz) / u.cam.w));
  return vec4f(tone(o), c.a);
}

struct S { @builtin(position) clip: vec4f, @location(0) p: vec2f };
@vertex fn vs_sky(@builtin(vertex_index) i: u32) -> S {
  let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
  return S(vec4f(p, 1.0, 1.0), p);
}
@fragment fn fs_sky(s: S) -> @location(0) vec4f {
  let q = u.inv * vec4f(s.p, 1.0, 1.0);
  let d = normalize(q.xyz / q.w - u.cam.xyz);
  var c = sky(vec3f(d.x, max(d.y, 0.0), d.z));
  if (u.life.w > 0.3 && d.y > 0.02) {                   // звёзды
    let g = d * 90.0; let id = floor(g);
    let h = fract(sin(dot(id, vec3f(12.99, 78.23, 37.72))) * 43758.5);
    c += vec3f(0.9, 0.95, 1.0) * step(0.985, h) * smoothstep(0.28, 0.08, length(fract(g) - 0.5)) * (u.life.w - 0.3) * d.y * 2.0;
  }
  return vec4f(tone(c), 1.0);
}

// сцена, нарисованная мельче экрана: растянуть и вернуть немного резкости
@group(0) @binding(0) var small: texture_2d<f32>;
@group(0) @binding(1) var small_s: sampler;
@fragment fn fs_up(s: S) -> @location(0) vec4f {
  let uv = vec2f(s.p.x * 0.5 + 0.5, 0.5 - s.p.y * 0.5);
  let t = 1.0 / vec2f(textureDimensions(small));
  let c = textureSampleLevel(small, small_s, uv, 0.0).rgb;
  let a = textureSampleLevel(small, small_s, uv + vec2f(t.x, 0.0), 0.0).rgb;
  let b = textureSampleLevel(small, small_s, uv - vec2f(t.x, 0.0), 0.0).rgb;
  let d = textureSampleLevel(small, small_s, uv + vec2f(0.0, t.y), 0.0).rgb;
  let e = textureSampleLevel(small, small_s, uv - vec2f(0.0, t.y), 0.0).rgb;
  let lo = min(c, min(min(a, b), min(d, e))); let hi = max(c, max(max(a, b), max(d, e)));
  return vec4f(clamp(c + (c * 4.0 - a - b - d - e) * 0.18, lo, hi), 1.0);   // за соседей не выходим — без ореолов
}

// свечение искр и дуги: круглое пятно, uv = 0 — ровный цвет (стекло щитка)
@fragment fn fs_glow(f: F) -> @location(0) vec4f {
  let k = max(1.0 - dot(f.uv, f.uv), 0.0);
  return vec4f(f.col.rgb * k * k, 0.0);
}

// надпись поверх кадра
@fragment fn fs_sign(s: S) -> @location(0) vec4f {
  return textureSampleLevel(small, small_s, vec2f(s.p.x * 0.5 + 0.5, 0.5 - s.p.y * 0.5), 0.0);
}
