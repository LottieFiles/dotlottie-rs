const FRAME = 1000 / 60;
const SIDE = 200;

const MOVE = 1, ENDLESS = 4, PARTICLES = 5, RECURSE = 6, REFUSED = 7, HOARD = 8, WILD = 10, GROW = 11;

const bytes = async (url) => new Uint8Array(await (await fetch(url)).arrayBuffer());

function check(core, { scalar, simd }, lottie) {
  const failed = [];
  const expect = (name, is) => is || failed.push(name);
  const player = (side = SIDE) => {
    const made = new core.DotLottiePlayerWasm();
    made.setup_sw_target(side, side);
    made.set_layout("none", 0, 0);
    return made;
  };
  const drawn = (of) => new Uint32Array(of.get_pixel_buffer().slice().buffer);
  const same = (a, b) => a.length === b.length && a.every((pixel, nth) => pixel === b[nth]);

  const alone = player();
  alone.load_script_data(scalar, MOVE, 100);
  expect("draws without an animation", alone.tick(FRAME) && drawn(alone).some((pixel) => pixel));
  alone.unload_script();
  alone.tick(FRAME);
  expect("clears what it drew", drawn(alone).every((pixel) => !pixel));

  const pictures = [scalar, simd].map((wasm) => {
    alone.load_script_data(wasm, PARTICLES, 200);
    for (let frame = 0; frame < 30; frame++) alone.tick(FRAME);
    return drawn(alone);
  });
  expect("scalar and SIMD draw the same", same(...pictures));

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

function checkSystem(core, wasm) {
  const failed = [];
  const player = new core.DotLottiePlayerWasm();
  player.setup_sw_target(SIDE, SIDE);
  const lines = () => {
    const all = [];
    for (let line; (line = player.poll_script_log()) !== undefined; ) all.push(line);
    return all;
  };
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

function checkHoard(core, wasm) {
  const failed = [];
  const player = new core.DotLottiePlayerWasm();
  player.setup_sw_target(SIDE, SIDE);
  player.set_layout("none", 0, 0);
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

globalThis.run = async () => {
  const core = await import("/core/dotlottie_rs.js");
  await core.default({ module_or_path: "/core/dotlottie_rs_bg.wasm" });
  const [scalar, simd] = await Promise.all([bytes("/scalar.wasm"), bytes("/simd.wasm")]);
  const lottie = await (await fetch("/lottie.json")).text();
  const failed = check(core, { scalar, simd }, lottie);
  failed.push(...checkSystem(core, await bytes("/system.wasm")));
  failed.push(...checkHoard(core, await bytes("/hoard.wasm")));

  return failed;
};

if (!globalThis.document) {
  onmessage = () =>
    run().then(postMessage, (error) => postMessage([`${error}`]));
}
