struct Uniforms { size: vec2f, wide: f32, rays: f32, eye: vec4f, ahead: vec4f, right: vec4f, up: vec4f, around: vec4f, ball: array<vec4f, 16>, tint: array<vec4f, 16>, pole: array<vec4f, 16> }
@group(0) @binding(0) var<uniform> u: Uniforms;
const SUN = vec3f(0.426, 0.82, -0.383);
const FAR = 1e9;
fn sm(a: f32, b: f32, x: f32) -> f32 { let t = clamp((x - a) / (b - a), 0.0, 1.0); return t * t * (3.0 - 2.0 * t); }
fn walls(w: vec3f) -> vec3f { let l = 1.0 - clamp(w.y, 0.0, 1.0); return mix(vec3f(0.012, 0.014, 0.035), vec3f(0.085, 0.05, 0.15), l * l * l); }
fn room(w: vec3f) -> vec3f {
  var l = walls(w);
  if (w.y > 0.04) { let a = w.x / w.y; let b = w.z / w.y; l += vec3f(5.2, 4.9, 4.5) * sm(0.92, 0.78, abs(a - 0.5)) * sm(0.5, 0.4, abs(b + 0.45)); }
  let tall = sm(0.72, 0.6, w.y) * sm(0.03, 0.1, w.y);
  let cold = sm(0.955, 0.975, w.x * -0.94 + w.z * 0.34); let warm = sm(0.955, 0.975, w.x * 0.8 + w.z * 0.6);
  return l + vec3f(0.5, 1.5, 3.4) * (cold * tall) + vec3f(3.4, 1.1, 0.5) * (warm * tall);
}
fn mir(l: f32, f: f32) -> f32 { let s = clamp(1.0 - f, 0.0, 1.0); let t = s * s; return l + (1.0 - l) * t * t * s; }
struct Hit { ball: i32, far: f32 }
fn hit(f: vec3f, w: vec3f) -> Hit {
  var h = Hit(-1, FAR); let to = u.around.xyz - f; let al = dot(to, w); let sq = dot(to, to); let r = u.around.w * u.around.w;
  if (sq - al * al > r || (al < 0.0 && sq > r)) { return h; }
  for (var i = 0; i < 16; i++) { let b = u.ball[i]; let d = b.xyz - f; let a = dot(d, w); let ins = a * a - dot(d, d) + b.w * b.w;
    if (ins > 0.0) { let t = a - sqrt(ins); if (t >= 1e-3 && t < h.far) { h = Hit(i, t); } } }
  return h;
}
fn lit(at: vec3f, n: vec3f) -> vec2f {
  let to = u.around.xyz - at; let al = dot(to, SUN); let side = sqrt(max(dot(to, to) - al * al, 0.0));
  if (side > u.around.w + max(al, 0.0) * 0.17 && dot(to, to) > u.around.w * u.around.w * 4.0) { return vec2f(1.0); }
  var sun = 1.0; var dark = 0.0;
  for (var i = 0; i < 16; i++) { let r = u.ball[i].w; let d = u.ball[i].xyz - at; let sq = dot(d, d); let a = dot(d, SUN); let solid = select(1.0, 0.45, u.tint[i].w == 2.0);
    var op = clamp((sqrt(max(sq - a * a, 0.0)) - r) / (a * 0.17 + 0.02) * 0.5 + 0.5, 0.0, 1.0); op = op * op * (3.0 - 2.0 * op);
    if (a > 0.0) { sun *= 1.0 - (1.0 - op) * solid; }
    dark += max(dot(d, n), 0.0) * r * r / (sq * sqrt(sq) + 1e-4) * solid; }
  return vec2f(sun, max(1.0 - dark, 0.06));
}
fn ground(a: vec3f) -> vec3f { let f = length(a.xz); let ring = abs(f * 0.9 - floor(f * 0.9) - 0.5); return mix(vec3f(0.02, 0.018, 0.045), vec3f(0.3, 0.2, 0.62), sm(0.035, 0.012, ring) * sm(13.0, 5.0, f) * 0.6); }
fn bend(w: vec3f, n: vec3f, by: f32) -> vec3f { let f = -dot(w, n); return normalize(w * by + n * (by * f - sqrt(max(1.0 - by * by * (1.0 - f * f), 0.0)))); }
fn look(start: vec3f, toward: vec3f) -> vec3f {
  var f = start; var w = toward; var l = vec3f(0.0); var t = vec3f(1.0); var plain = true;
  for (var b = 0; b < 6; b++) {
    var h = hit(f, w); let g = select(FAR, -f.y / w.y, w.y < -1e-4); if (h.far >= g) { h = Hit(-1, g); }
    if (h.far >= 90.0) { if (plain) { return l + t * walls(w); } return l + t * room(w); }
    let at = f + w * h.far;
    if (h.ball < 0) {
      let hz = sm(9.0, 34.0, length(at.xz)); l += t * walls(vec3f(0.0)) * hz; t *= 1.0 - hz; let n = vec3f(0.0, 1.0, 0.0); let sh = mir(0.05, -w.y); let s = lit(at, n);
      let li = vec3f(3.1, 2.9, 2.7) * (s.x * SUN.y) + vec3f(0.62, 0.6, 0.95) * s.y; l += t * ground(at) * li * (1.0 - sh); t *= sh * (0.4 + 0.6 * s.y);
      if (t.x + t.y + t.z < 0.05) { return l; }
      f = vec3f(at.x, 1e-3, at.z); w = reflect(w, n); continue;
    }
    plain = false; let ball = u.ball[h.ball]; let kind = u.tint[h.ball].w; let col = u.tint[h.ball].rgb; let n = (at - ball.xyz) / ball.w; let fc = -dot(w, n);
    if (kind == 0.0) {
      let sh = mir(0.06, fc); let s = lit(at, n); let bd = sm(0.4, 0.375, abs(dot(n, u.pole[h.ball].xyz))); let c = mix(col, vec3f(0.9, 0.88, 0.84), bd);
      let li = vec3f(2.7, 2.5, 2.3) * (s.x * max(dot(n, SUN), 0.0)) + vec3f(0.75, 0.74, 0.95) * (0.5 + n.y * 0.5) * s.y + vec3f(0.16, 0.12, 0.24) * (0.5 - n.y * 0.5);
      l += t * c * li * (1.0 - sh); t *= sh; f = at + n * 1e-3; w = reflect(w, n);
    } else if (kind == 1.0) { t *= mix(col, vec3f(1.0), mir(0.0, fc)); f = at + n * 1e-3; w = reflect(w, n); }
    else { let sh = mir(0.04, fc); l += t * room(reflect(w, n)) * sh; let be = bend(w, n, 1.0 / 1.45); let ac = -2.0 * dot(be, n) * ball.w; let leave = at + be * ac; let fa = (leave - ball.xyz) / ball.w;
      t *= mix(vec3f(1.0), col, ac / (2.0 * ball.w) * 0.85) * (1.0 - sh); w = bend(be, -fa, 1.45); f = leave + fa * 1e-3; }
    if (t.x + t.y + t.z < 0.05) { return l; }
  }
  return l;
}
fn shown(c: vec3f) -> vec3f { let l = c * 0.92; let h = l * (2.51 * l + 0.03) / (l * (2.43 * l + 0.59) + 0.14); return sqrt(clamp(h, vec3f(0.0), vec3f(1.0))); }
@fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
  var off = array<vec2f, 4>(vec2f(0.5), vec2f(0.125, 0.375), vec2f(0.875, 0.25), vec2f(0.625, 0.875)); var s = vec3f(0.0); let rays = i32(u.rays);
  for (var k = 0; k < rays; k++) { let q = (floor(at.xy) + off[k] - u.size / 2.0) / (u.size.x / 2.0); s += shown(look(u.eye.xyz, normalize(u.ahead.xyz + u.right.xyz * (q.x * u.wide) - u.up.xyz * (q.y * u.wide)))); }
  return vec4f(s / u.rays, 1.0);
}
