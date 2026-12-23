// Runs in the page, and in a worker, which has less of a stack: checks what a script does, then measures what it costs.

const FRAME = 1000 / 60;
const SIDE = 200;

const MOVE = 1, TRANSFORM = 2, STILL = 3, MATH = 5, PATH = 6, RECT = 7, IDLE = 8;
const ENDLESS = 9, PARTICLES = 10, RECURSE = 11, REFUSED = 12, HOARD = 13, GROW = 14, FLOOD = 15, WILD = 16, EVERY = 47;
const EVENTS = 81, EVENT_AT = 82, VIEWPORT = 83, HELD = 84;
const SOUND_PLAY = 85, SOUND_VOLUME = 86, SOUND_POSITION = 87, SOUNDING = 88;

const bytes = async (url) => new Uint8Array(await (await fetch(url)).arrayBuffer());

function median(numbers) {
  const sorted = [...numbers].sort((a, b) => a - b);
  return sorted[sorted.length >> 1];
}

/** Microseconds a frame takes: the median of runs long enough for the clock. */
function time(run) {
  const once = (times) => {
    const start = performance.now();
    run(times);
    return performance.now() - start;
  };
  let times = 1;
  while (once(times) < 40) times *= 2;
  return (median(Array.from({ length: 7 }, () => once(times))) / times) * 1000;
}

function check(core, scripts, effects, { lottie, lottieFile }, hashes, each) {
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
  const { scalar, simd } = scripts;

  const alone = player();
  for (const [name, wasm] of Object.entries(scripts)) {
    for (const [nth, scene] of [PARTICLES, EVERY].entries()) {
      const bridge = new core.ScriptBridge(wasm, scene, 200);
      const got = bridge.hash(30, 0.016);
      expect(`${name} of scene ${scene} asks what it does on native: ${got}`, got === hashes[nth]);
      bridge.free();
    }
  }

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

  for (const [name, scene] of [...each, ["every", EVERY]]) {
    const pictures = [scalar, simd].map((wasm) => {
      alone.load_script_data(wasm, scene, 100);
      for (let frame = 0; frame < 3; frame++) alone.tick(FRAME);
      expect(`${name} runs: ${alone.script_error()}`, alone.script_error() === undefined);
      return drawn(alone);
    });
    expect(`scalar and SIMD draw the same ${name}`, same(...pictures));
  }

  for (const [name, wasm] of Object.entries(effects)) {
    alone.load_script_data(wasm, SIDE, SIDE);
    let before = [];
    for (let frame = 0; frame < 90; frame++) alone.tick(32);
    before = drawn(alone);
    alone.tick(32);
    expect(`${name} runs: ${alone.script_error()}`, alone.script_error() === undefined);
    expect(`${name} moves`, !same(before, drawn(alone)));
  }

  const [MOVED, DOWN, UP] = [1, 2, 3];
  for (const [scene, isHeld] of [[EVENTS, false], [HELD, true]]) {
    alone.load_script_data(simd, scene, 1);
    for (const [kind, x, y, place = [x, y]] of [
      [MOVED, 30, 40, isHeld ? [0, 0] : undefined],
      [DOWN, 50, 60],
      [MOVED, 70, 20],
      [UP, 90, 10, isHeld ? [70, 20] : undefined],
    ]) {
      expect("takes an event", alone.script_input(kind, 0, 0, 0, x, y, 0, 0, 0, 0));
      alone.tick(FRAME);
      const at = drawn(alone).findIndex((pixel) => pixel);
      const is = [at % SIDE, Math.floor(at / SIDE)];
      expect(`scene ${scene} follows the pointer to ${place}: ${is}`, same(is, place));
    }
  }
  expect("refuses what is no event", !alone.script_input(99, 0, 0, 0, 0, 0, 0, 0, 0, 0));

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
    [ENDLESS, /too long/],
    [FLOOD, /too long/],
    [REFUSED, /not finite/],
    [HOARD, /more nodes/],
    [RECURSE, /failed/],
    [WILD, /failed/],
  ]) {
    // More than once: what one leaves behind must not add up.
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

  let thrown;
  try {
    over.load_script_data(new Uint8Array([1, 2, 3]), 1, 1);
  } catch (error) {
    thrown = error.message;
  }
  expect(`says why it does not load: ${thrown}`, /not a WebAssembly module/.test(thrown));

  const file = player();
  expect("loads a .lottie of a script alone", file.load_dotlottie_data(lottieFile));
  file.tick(FRAME);
  expect(`starts its script: ${file.script_error()}`, drawn(file).some((pixel) => pixel));
  expect("says that it runs", file.is_script_running());
  file.set_autoplay_scripts(false);
  expect("loads it without starting it", file.load_dotlottie_data(lottieFile));
  file.tick(FRAME);
  expect("clears what the one before it drew", !drawn(file).some((pixel) => pixel));
  expect("says that none runs", !file.is_script_running());
  try {
    thrown = undefined;
    file.load_script("none");
  } catch (error) {
    thrown = error.message;
  }
  expect(`says that there is none: ${thrown}`, /no script `none`/.test(thrown));
  file.load_script("light");
  file.tick(FRAME);
  expect("starts it by its id", drawn(file).some((pixel) => pixel));

  file.free();
  over.free();
  alone.free();
  return failed;
}

/**
 * Draws a script that has jobs, on workers where the page may share memory: what it came
 * to, and what a frame without the drawing takes.
 */
async function checkJobs(core, wasm, isMeasured) {
  // The workers start once the page is let go.
  const started = () => new Promise((done) => setTimeout(done, 200));
  const drawer = new core.DotLottiePlayerWasm();
  drawer.setup_sw_target(SIDE, SIDE);
  drawer.load_script_data(wasm, SIDE, SIDE);
  for (let frame = 0; frame < 5; frame++) drawer.tick(FRAME);
  await started();
  for (let frame = 0; frame < 55; frame++) drawer.tick(FRAME);
  const why = drawer.script_error();
  const hash = drawer.get_pixel_buffer().reduce((hash, byte) => Math.imul(hash ^ byte, 0x01000193), 0x811c9dc5);
  drawer.free();
  let took;
  if (isMeasured) {
    const bridge = new core.ScriptBridge(wasm, SIDE, SIDE);
    bridge.run(1);
    await started();
    took = time((times) => bridge.run(times));
    bridge.free();
  }

  return { why, hash, took };
}

function measure(core, { scalar, simd }, effects, each) {
  // ThorVG is initialized while there is a player.
  const player = new core.DotLottiePlayerWasm();
  const results = {};
  const bridge = (name, wasm, scene, count) => {
    const start = performance.now();
    const made = new core.ScriptBridge(wasm, scene, count);
    results["load"] ??= (performance.now() - start) * 1000;
    results[name] = time((times) => made.run(times));
    made.free();
  };
  bridge("idle", simd, IDLE, 1);
  for (const count of [100, 2000, 10000]) {
    bridge(`move/${count}`, simd, MOVE, count);
    bridge(`transform/${count}`, simd, TRANSFORM, count);
    bridge(`still/${count}`, simd, STILL, count);
    bridge(`rect/${count}`, simd, RECT, count);
    bridge(`path/${count}`, simd, PATH, count);
    const native = new core.NativeScene(count, 800);
    results[`native-move/${count}`] = time((times) => native.run(times, false));
    native.free();
  }
  for (const [name, scene] of each) bridge(`call/${name}`, simd, scene, 2000);
  for (const [name, scene] of [["events", EVENTS], ["held", HELD]]) {
    const made = new core.ScriptBridge(simd, scene, 1);
    for (const events of [0, 1, 8, 64]) {
      results[`input/${name}/${events}`] = time((times) => made.run_with(times, events));
    }
    made.free();
  }
  for (const [name, scene] of [["event-at", EVENT_AT], ["viewport", VIEWPORT]]) {
    const made = new core.ScriptBridge(simd, scene, 2000);
    results[`input/${name}`] = time((times) => made.run_with(times, 1));
    made.free();
  }
  // Nothing is heard: this is what the player does, and not the page.
  bridge("sound/sounding", simd, SOUNDING, 32);
  bridge("sound/play", simd, SOUND_PLAY, 2000);
  bridge("sound/volume", simd, SOUND_VOLUME, 2000);
  bridge("sound/position", simd, SOUND_POSITION, 2000);
  bridge("math/scalar", scalar, MATH, 10000);
  bridge("math/simd", simd, MATH, 10000);
  for (const count of [2000, 10000]) {
    const drawer = new core.DotLottiePlayerWasm();
    drawer.setup_sw_target(800, 800);
    drawer.set_layout("none", 0, 0);
    drawer.load_script_data(simd, MOVE, count);
    results[`frame/script/${count}`] = time((times) => {
      for (let nth = 0; nth < times; nth++) drawer.tick(10);
    });
    drawer.free();
    const native = new core.NativeScene(count, 800);
    results[`frame/native/${count}`] = time((times) => native.run(times, true));
    native.free();
  }
  for (const [name, wasm] of Object.entries(effects)) {
    const drawer = new core.DotLottiePlayerWasm();
    drawer.setup_sw_target(800, 800);
    drawer.load_script_data(wasm, 800, 800);
    // All that it does before it starts over.
    const frames = 256;
    results[`effect/${name}`] = time((times) => {
      for (let nth = 0; nth < times * frames; nth++) drawer.tick(16.5);
    }) / frames;
    drawer.free();
    const bridge = new core.ScriptBridge(wasm, 800, 800);
    results[`effect/${name}/undrawn`] = time((times) => bridge.run(times * 420)) / 420;
    bridge.free();
  }
  // One each: the counter stops it, not the clock, so it takes the same time.
  const stop = (scene) => median(
    Array.from({ length: 5 }, () => {
      const stuck = new core.DotLottiePlayerWasm();
      stuck.setup_sw_target(8, 8);
      stuck.load_script_data(simd, scene, 1);
      const start = performance.now();
      stuck.tick(10);
      const took = (performance.now() - start) * 1000;
      stuck.free();
      return took;
    }),
  );
  results["runaway"] = stop(ENDLESS);
  results["runaway/flood"] = stop(FLOOD);
  player.free();
  return results;
}

globalThis.run = async ({ hashes, each, effects: names, isMeasured }) => {
  const core = await import("/core/dotlottie_rs.js");
  await core.default({ module_or_path: "/core/dotlottie_rs_bg.wasm" });
  const [scalar, simd] = await Promise.all([bytes("/scalar.wasm"), bytes("/simd.wasm")]);
  const lottie = await (await fetch("/lottie.json")).text();
  const lottieFile = await bytes("/script.lottie");
  const effects = {};
  for (const name of names) effects[name] = await bytes(`/${name}.wasm`);
  const failed = check(core, { scalar, simd }, effects, { lottie, lottieFile }, hashes, each);
  const jobs = await checkJobs(core, effects.lava, isMeasured);
  if (jobs.why !== undefined) failed.push(`jobs run: ${jobs.why}`);
  const results = isMeasured && !globalThis.crossOriginIsolated ? measure(core, { scalar, simd }, effects, each) : {};
  if (isMeasured) results[globalThis.crossOriginIsolated ? "jobs/threads" : "jobs/one after another"] = jobs.took;

  return { failed, results, jobs: jobs.hash };
};

/** Listens to a canvas that is shown at half its size, and answers what a player is handed. */
globalThis.listenToCanvas = async () => {
  const { listen } = await import("/input.js");
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [SIDE, SIDE];
  canvas.style = "position: fixed; left: 50px; top: 40px; width: 100px; height: 100px";
  document.body.append(canvas);
  const told = [];
  const input = listen(canvas, { script_input: (...event) => told.push(event) }, { keeps: true });
  globalThis.told = () => {
    input.send();
    return told.splice(0);
  };
};

if (!globalThis.document) {
  onmessage = ({ data }) =>
    run(data).then(postMessage, (error) => postMessage({ failed: [`${error}`], results: {} }));
}
