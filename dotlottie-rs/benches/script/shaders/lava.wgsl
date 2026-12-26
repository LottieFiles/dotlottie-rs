struct Uniforms { size: vec2f, blobs: array<vec4f, 14> }
@group(0) @binding(0) var<uniform> u: Uniforms;

@fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
  let p = at.xy / u.size;
  var heat = 0.0;
  var slope = 0.0;
  for (var i = 0; i < 14; i++) {
    let d = p - u.blobs[i].xy;
    let near = u.blobs[i].z / (dot(d, d) + 0.0004);
    heat += near;
    slope += near * near * (d.x + d.y) / u.blobs[i].z;
  }
  slope = slope / (heat * heat) * -0.05;
  let glow = min(heat * 0.55, 1.0);
  let back = vec3f(0.16 + 0.5 * glow * glow, 0.04 + 0.1 * glow, 0.2 + 0.06 * p.y);
  let inside = clamp((heat - 1.0) * 9.0, 0.0, 1.0);
  let deep = clamp((heat - 1.0) * 0.7, 0.0, 1.0);
  let light = 0.86 + 0.34 * slope / (1.0 + abs(slope));
  let lava = vec3f(1.0, 0.3 + 0.45 * deep, 0.1 + 0.12 * deep);
  return vec4f(mix(back, lava * light, inside), 1.0);
}
