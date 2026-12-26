struct Uniforms { aspect: f32, time: f32, side: f32, none: f32 }
@group(0) @binding(0) var<uniform> u: Uniforms;

struct Corner { @builtin(position) at: vec4f, @location(0) normal: vec3f, @location(1) tint: vec3f }

fn turn(p: vec3f, a: f32, b: f32) -> vec3f {
  let q = vec3f(p.x * cos(a) + p.z * sin(a), p.y, p.z * cos(a) - p.x * sin(a));
  return vec3f(q.x, q.y * cos(b) - q.z * sin(b), q.y * sin(b) + q.z * cos(b));
}

@vertex fn vertex(@location(0) place: vec3f, @location(1) normal: vec3f, @builtin(instance_index) nth: u32) -> Corner {
  let side = u32(u.side);
  let cell = vec3f(vec3u(nth % side, nth / side % side, nth / (side * side))) - (u.side - 1.0) / 2.0;
  let spin = u.time + f32(nth) * 0.7;
  let world = turn(cell * 2.6 + turn(place * 0.8, spin, spin * 0.6), u.time * 0.3, 0.5);
  let z = world.z + 44.0;
  // From 1 to 100 away, a third of a circle wide.
  return Corner(
    vec4f(world.x * 1.9 / u.aspect, world.y * 1.9, (z - 1.0) * 100.0 / 99.0, z),
    turn(turn(normal, spin, spin * 0.6), u.time * 0.3, 0.5),
    0.5 + 0.5 * cos(cell * 0.6 + vec3f(0.0, 2.0, 4.0)),
  );
}

@fragment fn fragment(c: Corner) -> @location(0) vec4f {
  let light = 0.25 + 0.75 * max(dot(normalize(c.normal), vec3f(0.45, 0.67, -0.59)), 0.0);
  return vec4f(c.tint * light, 1.0);
}
