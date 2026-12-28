const FRAME = 1000 / 60;
const SIDE = 200;

const MOVE = 1, ENDLESS = 4, PARTICLES = 5, RECURSE = 6, REFUSED = 7, HOARD = 8, WILD = 10, GROW = 11;

const bytes = async (url) => new Uint8Array(await (await fetch(url)).arrayBuffer());

function playerOf(core, device, width = SIDE, height = SIDE) {
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("webgpu");
  const format = navigator.gpu.getPreferredCanvasFormat();
  context.configure({ device, format, alphaMode: "premultiplied" });
  const player = new core.DotLottiePlayerWasm();
  player.set_webgpu_device(device);
  player.set_webgpu_surface(context);
  player.setup_wg_target(width, height);
  player.set_layout("none", 0, 0);
  const pixels = () => {
    const read = new OffscreenCanvas(width, height).getContext("2d");
    read.drawImage(canvas, 0, 0);
    return read.getImageData(0, 0, width, height);
  };
  return { player, pixels };
}

function check(core, device, { scalar, simd }, lottie) {
  const failed = [];
  const expect = (name, is) => is || failed.push(name);
  const pictures = new Map();
  const player = () => {
    const made = playerOf(core, device);
    pictures.set(made.player, made.pixels);
    return made.player;
  };
  const drawn = (of) => new Uint32Array(pictures.get(of)().data.buffer);
  const same = (a, b) => a.length === b.length && a.every((pixel, nth) => pixel === b[nth]);

  const alone = player();
  alone.load_script_data(scalar, MOVE, 100);
  expect("draws without an animation", alone.tick(FRAME) && drawn(alone).some((pixel) => pixel));
  alone.unload_script();
  alone.tick(FRAME);
  expect("clears what it drew", drawn(alone).every((pixel) => !pixel));

  const both = [scalar, simd].map((wasm) => {
    alone.load_script_data(wasm, PARTICLES, 200);
    for (let frame = 0; frame < 30; frame++) alone.tick(FRAME);
    return drawn(alone);
  });
  expect("scalar and SIMD draw the same", same(...both));

  alone.load_script_data(scalar, GROW, 1);
  for (let frame = 1; frame <= 8; frame++) {
    alone.tick(FRAME);
    const count = drawn(alone).filter((pixel) => pixel).length;
    expect(`draws from memory that grew: ${count}`, count === 100 * frame * frame);
  }

  const over = player();
  over.set_autoplay(true);
  expect("loads an animation", over.load_animation(lottie));
  for (const [scene, why] of [
    [REFUSED, /not finite/],
    [HOARD, /more nodes/],
    [RECURSE, /failed/],
    [WILD, /failed/],
  ]) {
    for (let time = 0; time < 5; time++) {
      over.load_script_data(scalar, scene, 1);
      const before = over.current_frame();
      over.tick(FRAME);
      over.tick(FRAME);
      expect(`${why} is why: ${over.script_error()}`, why.test(over.script_error() ?? ""));
      expect(`plays on after ${why}`, over.current_frame() !== before);
    }
    over.load_script_data(scalar, MOVE, 100);
    expect(`runs another after ${why}`, over.tick(FRAME) && over.script_error() === undefined);
  }

  for (const units of [over.script_limit(), 1 << 16]) {
    over.set_script_limit(units);
    over.load_script_data(scalar, ENDLESS, 1);
    const before = over.current_frame();
    over.tick(FRAME);
    over.tick(FRAME);
    const why = [over.script_error_code(), over.script_limit(), over.is_script_running()];
    expect(`stops what does not return: ${why}`, same(why, ["ScriptTimeout", units, false]));
    expect("plays on after it", over.current_frame() !== before);
  }
  over.set_script_limit(1 << 28);
  over.load_script_data(scalar, MOVE, 100);
  expect("has no code of what runs", over.tick(FRAME) && over.script_error_code() === undefined);

  let thrown;
  try {
    over.load_script_data(new Uint8Array([1, 2, 3]), 1, 1);
  } catch (error) {
    thrown = error.message;
  }
  expect(`says why it does not load: ${thrown}`, /not a WebAssembly module/.test(thrown));

  over.free();
  alone.free();
  return failed;
}

function checkSystem(core, device, wasm) {
  const failed = [];
  const { player } = playerOf(core, device);
  const lines = () => logOf(player);
  player.set_script_seed(4_000_000_000);
  player.load_script_data(wasm, SIDE, SIDE);
  const [seed, now, ...rest] = lines();
  if (seed !== "seed 4000000000") failed.push(`a script has the seed that is set: ${seed}`);
  const [, seconds, offset] = now?.split(" ").map(Number) ?? [];
  if (!(Math.abs(seconds - Date.now() / 1000) < 5)) failed.push(`a script knows the time: ${now}`);
  if (offset !== new Date().getTimezoneOffset() * -60) failed.push(`a script knows the time here: ${now}`);
  const expected = ["a space is measured: true", "nothing is found: true"];
  if (String(rest) !== String(expected)) failed.push(`a script logs what it finds: ${rest}`);
  player.tick(FRAME);
  if (player.script_error() === undefined) failed.push("a script that panics is stopped");
  const [last] = lines();
  if (last !== "é") failed.push(`what a script logs is there after it failed: ${last}`);
  player.free();
  return failed;
}

function startOfPng(width, height) {
  const start = new Uint8Array(33);
  start.set([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  new DataView(start.buffer).setUint32(16, width);
  new DataView(start.buffer).setUint32(20, height);
  return start;
}

function checkHoard(core, device, wasm) {
  const failed = [];
  const { player } = playerOf(core, device);
  const NONE = [2 ** 32 - 1, 2 ** 32 - 1];
  for (const [width, height] of [[8193, 8192], [32768, 32768], [65536, 65536], NONE]) {
    player.set_asset_resolver(() => startOfPng(width, height));
    let thrown;
    try {
      player.load_script_data(wasm, SIDE, SIDE);
    } catch (error) {
      thrown = error.message;
    }
    const why = thrown ?? player.poll_script_log();
    const expected = width === NONE[0] ? /is there: false/ : /256 MiB/;
    if (!expected.test(why)) failed.push(`${width} by ${height} is too large: ${why}`);
  }
  player.free();
  return failed;
}

const frame = () => new Promise((done) => setTimeout(done, 4));

const logOf = (player) => {
  const lines = [];
  for (let line; (line = player.poll_script_log()) !== undefined; ) lines.push(line);
  return lines;
};

async function checkCrew(core, device, wasm) {
  const failed = [];
  const sum = (count, each) => Array.from({ length: count }, (_, nth) => each(nth)).reduce((a, b) => a + b, 0);
  const jobs = `jobs ${sum(4096, (nth) => 64 * nth + 2016)}`;
  const expected = [jobs, "worker 1 300000", "worker 2 600000"].join();
  for (const threads of [1, 2, 8]) {
    core.set_script_threads(threads);
    for (let time = 0; time < 5; time++) {
      const { player } = playerOf(core, device);
      player.load_script_data(wasm, 1, 1);
      const lines = logOf(player);
      for (let left = 500; lines.length < 3 && left > 0 && !player.script_error(); left--) {
        await frame();
        player.tick(FRAME);
        lines.push(...logOf(player));
      }
      if (lines.join() !== expected) {
        failed.push(`${threads} threads do the work: ${lines}, ${player.script_error()}`);
      }
      player.free();
    }
  }
  return failed;
}

const SHADERS = {
  red: "@fragment fn fragment() -> @location(0) vec4f { return vec4f(1.0, 0.0, 0.0, 1.0); }",
  half: "@fragment fn fragment() -> @location(0) vec4f { return vec4f(0.5, 0.0, 0.0, 0.5); }",
  bright: "@fragment fn fragment() -> @location(0) vec4f { return vec4f(4.0, 0.0, 0.0, 4.0); }",
  quarter: `@group(0) @binding(1) var t: texture_2d<f32>;
    @group(0) @binding(2) var s: sampler;
    @fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
      return textureSampleLevel(t, s, at.xy / 16.0, 0.0) / 4.0; }`,
  swap: `@group(0) @binding(1) var t: texture_2d<f32>;
    @fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
      return vec4f(textureLoad(t, vec2i(at.xy), 0).brg, 1.0); }`,
  more: `@group(0) @binding(0) var<uniform> u: vec4f;
    @group(0) @binding(1) var t: texture_2d<f32>;
    @fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
      return textureLoad(t, vec2i(at.xy), 0) + u; }`,
  sides: `struct Out { @builtin(position) at: vec4f, @location(0) blue: f32 }
    @group(0) @binding(0) var<uniform> far: vec4f;
    @vertex fn vertex(@location(0) at: vec2f, @builtin(instance_index) nth: u32) -> Out {
      return Out(vec4f(at, max(far.x - 0.1 * f32(nth), 0.0), 1.0), f32(nth)); }
    @fragment fn fragment(in: Out, @builtin(front_facing) is_front: bool) -> @location(0) vec4f {
      return vec4f(f32(!is_front), f32(is_front), in.blue, 1.0); }`,
  no: "what?",
  entry: "@fragment fn other() {}",
  group: `@group(1) @binding(0) var<uniform> u: vec4f;
    @fragment fn fragment() -> @location(0) vec4f { return u; }`,
  wide: `@group(0) @binding(0) var<uniform> u: array<vec4f, 1025>;
    @fragment fn fragment() -> @location(0) vec4f { return u[1024]; }`,
  enable: `requires readonly_and_readwrite_storage_textures;
    @fragment fn fragment() -> @location(0) vec4f { return vec4f(1.0); }`,
};

const RED = [255, 0, 0], GREEN = [0, 255, 0], BLUE = [0, 0, 255];
const [FILL, MISTAKES, MESHES, LARGE, NOT_A_NUMBER, SWAPS, NODES, STAGED] = [1, 2, 3, 4, 5, 6, 7, 8];
const COLUMN = 16, WIDTH = 9 * COLUMN;

async function checkShaders(core, device, wasm) {
  const failed = [];
  const expect = (name, is) => is || failed.push(name);
  const encoder = new TextEncoder();
  const start = (scene) => {
    const { player, pixels } = playerOf(core, device, WIDTH, COLUMN);
    player.set_asset_resolver((name) => {
      const code = SHADERS[/^x\/(.*)\.wgsl$/.exec(name)?.[1]];
      return code && encoder.encode(code);
    });
    player.load_script_data(wasm, WIDTH, scene);
    const columns = () => {
      player.tick(FRAME);
      const { data } = pixels();
      const at = (x, y) => [...data.subarray(4 * (y * WIDTH + x)).subarray(0, 3)];
      const all = Array.from({ length: WIDTH / COLUMN }, (_, nth) => at(nth * COLUMN + 8, 2));
      return Object.assign(all, { at });
    };
    return { player, columns };
  };
  const near = (a, b) => a.every((part, nth) => Math.abs(part - b[nth]) <= 2);
  const shows = (what, got, expected) =>
    expected.forEach((color, nth) => expect(`${what}, column ${nth}: ${got[nth]}`, near(got[nth], color)));

  const screen = [0x80, 0x40, 0x20].map((under, nth) => {
    const over = [0x40, 0x80, 0xc0][nth];
    return under + over - (under * over) / 255;
  });
  const filled = [RED, BLUE, [100, 0, 0], [128, 0, 127], [128, 0, 255], RED, RED, [128, 0, 127], screen];
  const fill = start(FILL);
  for (let time = 0; time < 3; time++) {
    const got = fill.columns();
    shows("fills", got, filled);
    expect("pixels go from the top", near(got.at(6 * COLUMN + 8, 13), GREEN));
  }
  expect(`fills without a word: ${logOf(fill.player)}`, fill.player.script_error() === undefined);

  const wrong = start(MISTAKES);
  for (let time = 0; time < 3; time++) {
    shows("goes on after a mistake", wrong.columns(), [GREEN, RED]);
    await device.queue.onSubmittedWorkDone();
  }
  const said = logOf(wrong.player);
  expect(`${said[0]}`, said.includes("none true"));
  for (const name of ["no", "entry", "group", "wide", "enable"]) {
    const count = said.filter((line) => line.includes(`${name}.wgsl`)).length;
    expect(`tells of ${name}.wgsl once: ${count}, ${said.join("\n")}`, count === 1);
  }

  const meshes = start(MESHES);
  const FRONTS = [GREEN, [255, 0, 255], GREEN, RED];
  shows("draws meshes", meshes.columns(), [...FRONTS, GREEN]);
  shows("forgets the depth after a frame", meshes.columns(), [...FRONTS, [0, 255, 255]]);

  const swaps = start(SWAPS);
  for (let time = 1; time < 60; time++) {
    const now = time % 2 ? GREEN : BLUE;
    shows("shows another surface each frame", swaps.columns(), [now, now]);
    if (time % 10 === 0) await frame();
  }
  const ended = swaps.player.script_error();
  expect(`shows as many as it likes: ${ended}`, ended === undefined);

  const nodes = start(NODES);
  for (let time = 1; time < 20; time++) {
    const got = nodes.columns();
    const sides = [got.at(3, 8), got.at(12, 8)];
    const [clear, half] = [[0, 0, 0], [0, 0, 128]];
    shows("draws nodes on a surface", sides, time % 2 ? [clear, GREEN] : [GREEN, half]);
    if (time % 5 === 0) await frame();
  }
  expect("draws nodes without a word", nodes.player.script_error() === undefined);

  const refused = (scene) => {
    try {
      start(scene);
    } catch (error) {
      return error.message;
    }
  };
  const large = refused(LARGE);
  expect(`is told of too much: ${large}`, /256 MiB for the GPU/.test(large));
  const staged = refused(STAGED);
  expect(`refuses a node of the stage: ${staged}`, /node of the stage/.test(staged));
  const wild = refused(NOT_A_NUMBER);
  expect(`refuses what is no number: ${wild}`, /not finite/.test(wild));

  for (const { player } of [fill, wrong, meshes, swaps, nodes]) player.free();
  await device.queue.onSubmittedWorkDone();
  await frame();
  return failed;
}

globalThis.run = async () => {
  const core = await import("/core/dotlottie_rs.js");
  await core.default({ module_or_path: "/core/dotlottie_rs_bg.wasm" });
  const [scalar, simd] = await Promise.all([bytes("/scalar.wasm"), bytes("/simd.wasm")]);
  const lottie = await (await fetch("/lottie.json")).text();
  const adapter = await navigator.gpu.requestAdapter();
  const device = await adapter.requestDevice();
  const errors = [];
  device.onuncapturederror = ({ error }) => errors.push(`the GPU has an error: ${error.message}`);
  const failed = check(core, device, { scalar, simd }, lottie);
  failed.push(...checkSystem(core, device, await bytes("/system.wasm")));
  failed.push(...checkHoard(core, device, await bytes("/hoard.wasm")));
  failed.push(...(await checkCrew(core, device, await bytes("/crew.wasm"))));
  failed.push(...(await checkShaders(core, device, await bytes("/shade.wasm"))));
  failed.push(...errors);

  return failed;
};

if (!globalThis.document) {
  onmessage = () =>
    run().then(postMessage, (error) => postMessage([`${error}`]));
}
