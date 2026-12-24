// Runs in the page, and in a worker, which has less of a stack: checks what a script does, then measures what it costs.

const FRAME = 1000 / 60;
const SIDE = 200;

const MOVE = 1, TRANSFORM = 2, STILL = 3, MATH = 5, PATH = 6, RECT = 7, IDLE = 8;
const ENDLESS = 9, PARTICLES = 10, RECURSE = 11, REFUSED = 12, HOARD = 13, GROW = 14, FLOOD = 15, WILD = 16, EVERY = 47;
const EVENTS = 81, EVENT_AT = 82, VIEWPORT = 83, HELD = 84;
const INPUT_GET = 90, INPUT_OWN = 91, INPUT_SET = 92, DASHBOARD = 93, CHARTS = 94, CHARTS_OWN = 95;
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

function check(core, scripts, effects, { lottie, lottieFile, chartFile }, hashes, each) {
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
      expect("takes an event", alone.script_device_event(kind, 0, 0, 0, x, y, 0, 0, 0, 0));
      alone.tick(FRAME);
      const at = drawn(alone).findIndex((pixel) => pixel);
      const is = [at % SIDE, Math.floor(at / SIDE)];
      expect(`scene ${scene} follows the pointer to ${place}: ${is}`, same(is, place));
    }
  }
  expect("refuses what is no event", !alone.script_device_event(99, 0, 0, 0, 0, 0, 0, 0, 0, 0));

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
      // These never return but for it.
      core.limit_scripts(scene === ENDLESS || scene === FLOOD);
      over.load_script_data(scalar, scene, 1);
      core.limit_scripts(false);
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

  // `chart.rs`, whose manifest lists its inputs. What is set first is there from its start.
  file.set_autoplay_scripts(true);
  expect("does not set what the script that runs has not", !file.set_script_text("title", "né"));
  file.unload_script();
  expect("keeps what is set before there is a script", file.set_script_text("title", "né"));
  expect("loads a .lottie with inputs", file.load_dotlottie_data(chartFile));
  file.tick(FRAME);
  expect(`runs with inputs: ${file.script_error()}`, file.script_error() === undefined);
  const listed = JSON.parse(file.manifest_string()).scripts[0].inputs;
  const kinds = listed.map(({ id, type }) => `${id} ${type}`).join();
  expect(`lists its inputs: ${kinds}`, /^values numbers,.*seconds number,.*clicked trigger$/.test(kinds));
  expect("says what a control for one needs", listed[3].max === 2 && listed[5].readonly);
  expect("has what was kept", file.script_input("title") === "né");
  expect("has what the manifest says", file.script_input("color") === 0x5fa8d3ff);
  const heard = () => {
    const all = [];
    for (let one; (one = file.poll_script_input()); ) all.push(`${one.id} ${one.value}`);
    return all.join();
  };
  expect(`hears nothing yet: ${heard()}`, heard() === "");
  const values = new Float32Array(100_000).map((_, nth) => nth % 7);
  const before = drawn(file);
  for (const [what, is] of [
    ["numbers", file.set_script_numbers("values", values)],
    ["a color", file.set_script_color("color", 0xff0000ff)],
    ["a number", file.set_script_number("seconds", 0)],
    ["a number by its index", file.set_script_number_at(file.script_input_index("seconds"), 0.001)],
    ["a trigger", file.fire_script_trigger("replay")],
  ]) expect(`sets ${what}`, is);
  for (const [what, is] of [
    ["another kind", file.set_script_boolean("seconds", true) || file.set_script_choice("seconds", 1)],
    ["what is no number", file.set_script_number("seconds", NaN)],
    ["what there is not", file.set_script_number("none", 1) || file.set_script_number_at(99, 1)],
    ["what is the script's", file.set_script_number("picked", 1) || file.fire_script_trigger("clicked")],
  ]) expect(`does not set ${what}`, !is);
  for (const kind of [DOWN, UP]) file.script_device_event(kind, 0, 0, 0, SIDE / 2, SIDE / 2, 0, 0, 0, 0);
  file.tick(FRAME);
  const got = file.script_input("values");
  expect("has the numbers", got instanceof Float32Array && same(got, values));
  expect("draws them", !same(before, drawn(file)));
  const all = heard();
  expect(`hears what the script sets: ${all}`, all === "picked 50000,clicked 1");
  expect("hears it once", heard() === "");
  expect("has none of an input there is not", file.script_input("none") === undefined);

  const dashboard = core.ScriptBridge.with_inputs(simd, DASHBOARD, 200);
  expect("sets what the app does not hear of", dashboard.run_with_inputs(3, 200, 0) === 0);
  dashboard.free();
  const sets = core.ScriptBridge.with_inputs(simd, INPUT_SET, 200);
  expect("hears of all", sets.run_with_inputs(3, 0, 0) === 3 * 200);
  sets.free();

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

/** What is wrong with how a job is stopped that needs more stack than there is, on any thread. */
async function checkStacks(core, wasm) {
  const failed = [];
  for (const [kib, times, expected] of [
    [40, 3, undefined],
    [80, 20, "the script failed: a job needs more than its 64 KiB of stack"],
  ]) {
    for (let time = 0; time < times; time++) {
      const drawer = new core.DotLottiePlayerWasm();
      drawer.setup_sw_target(SIDE, SIDE);
      drawer.load_script_data(wasm, kib, 1);
      // Before the workers have started, and after.
      const early = time % 4 === 0;
      drawer.tick(early ? FRAME : 0);
      if (!early) await new Promise((done) => setTimeout(done, 50));
      for (let frame = 0; frame < 3; frame++) drawer.tick(FRAME);
      const why = drawer.script_error();
      if (why !== expected) failed.push(`a job ${kib} KiB deep: ${why}`);
      drawer.free();
    }
  }
  return failed;
}

/**
 * What is wrong with how players that come and go share the workers: each is to draw what it
 * does alone, and all have as many workers as one.
 */
async function checkSharing(core, wasm) {
  const failed = [];
  const Own = globalThis.Worker;
  let [now, most, made] = [0, 0, 0];
  globalThis.Worker = class extends Own {
    constructor(...args) {
      super(...args);
      made++;
      most = Math.max(most, ++now);
    }
    terminate() {
      super.terminate();
      now--;
    }
    postMessage(message, ...more) {
      super.postMessage(message, ...more);
      if (message.isOver) now--;
    }
  };
  const start = () => {
    const drawer = new core.DotLottiePlayerWasm();
    drawer.setup_sw_target(SIDE, SIDE);
    drawer.load_script_data(wasm, SIDE, SIDE);
    return { drawer, frames: 0 };
  };
  const hashes = new Map();
  const all = [start()];
  for (let round = 0; round < 40; round++) {
    if (round % 3 === 0 && all.length < 5) all.push(start());
    if (round % 7 === 6) all.splice(round % all.length, 1)[0].drawer.free();
    for (const player of all) {
      player.drawer.tick(FRAME);
      const why = player.drawer.script_error();
      if (why !== undefined) failed.push(`players share workers: ${why}`);
      const hash = player.drawer.get_pixel_buffer().reduce((hash, byte) => Math.imul(hash ^ byte, 0x01000193), 0x811c9dc5);
      if ((hashes.get(++player.frames) ?? hash) !== hash) failed.push(`players that share workers draw the same: frame ${player.frames}`);
      hashes.set(player.frames, hash);
    }
    await new Promise((done) => setTimeout(done, 4));
  }
  for (const { drawer } of all) drawer.free();
  globalThis.Worker = Own;
  const wanted = globalThis.crossOriginIsolated ? Math.min(navigator.hardwareConcurrency, 8) - 1 : 0;
  if (most !== wanted || made !== wanted || now !== 0) failed.push(`players share ${wanted} workers: ${made} were made, ${most} at a time, and ${now} are left`);
  return failed;
}

/** What a script is told by the system is what the page knows, and the page reads what it logs. */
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
  // Some pages of a test have a clock that is a little off.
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

/**
 * Scripts have workers: in threads, of which `hasThreads` says whether the page allows any,
 * or on the page's own.
 */
async function checkCrew(core, wasm, hasThreads) {
  const failed = [];
  const Own = globalThis.Worker;
  let [now, ready] = [0, 0];
  globalThis.Worker = class extends Own {
    constructor(...args) {
      super(...args);
      now++;
      this.addEventListener("message", ({ data }) => (ready += data.isReady ? 1 : 0));
    }
    terminate() {
      super.terminate();
      now--;
    }
    postMessage(message, ...more) {
      super.postMessage(message, ...more);
      if (message.isOver) now--;
    }
  };
  const rests = () => new Promise((done) => setTimeout(done, 1));
  const start = (does) => {
    const drawer = new core.DotLottiePlayerWasm();
    drawer.setup_sw_target(SIDE, SIDE);
    // Its worker never ends but for it.
    core.limit_scripts(does === 3);
    drawer.load_script_data(wasm, does, SIDE);
    core.limit_scripts(false);
    return drawer;
  };
  const isGreen = (drawer) => drawer.get_pixel_buffer().some((part, at) => at % 4 === 1 && part > 100);
  // What each does, and what is to come of it.
  const all = [[1], [1], [2, /in a worker/], [3, /./], [4, /a worker may not/], [5, /a worker may not/]];
  const players = all.map(([does, why]) => ({ does, why, drawer: start(does) }));
  const from = performance.now();
  while (players.length && performance.now() - from < 30000) {
    for (const player of [...players]) {
      const { does, why, drawer } = player;
      drawer.tick(FRAME);
      const error = drawer.script_error();
      if (error === undefined && !(does === 1 && isGreen(drawer))) continue;
      if (does === 1 ? error !== undefined : !why.test(error)) failed.push(`workers do ${does}: ${error}`);
      players.splice(players.indexOf(player), 1);
      drawer.free();
    }
    await rests();
  }
  for (const { does, drawer } of players) {
    failed.push(`workers do ${does}: no answer`);
    drawer.free();
  }
  // One answers more and more while the page draws nothing. Without threads it is asked less.
  if (hasThreads) {
    const flooded = start(6);
    await new Promise((done) => setTimeout(done, 1500));
    flooded.tick(FRAME);
    if (!/more answers/.test(flooded.script_error())) failed.push(`too many answers: ${flooded.script_error()}`);
    flooded.free();
  }
  // They go while their workers start, and while they work.
  for (let nth = 0; nth < 30; nth++) {
    const short = start(nth % 5 + 1);
    for (let n = 0; n < nth % 6; n++) {
      short.tick(FRAME);
      await rests();
    }
    short.free();
  }
  globalThis.Worker = Own;
  if (now !== 0) failed.push(`${now} threads of workers are left`);
  if (ready > 0 !== hasThreads) failed.push(`${ready} threads had workers`);
  return failed;
}

/** Only that, on a page that has rules for workers. */
globalThis.crew = async (hasThreads, url) => {
  const core = await import("/core/dotlottie_rs.js");
  await core.default();
  if (url) core.set_script_threads_url(url);
  return checkCrew(core, await bytes("/crew.wasm"), hasThreads);
};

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
  for (const [name, scene, count, numbers, points] of [
    ["get", INPUT_GET, 2000, 0, 0],
    ["own", INPUT_OWN, 2000, 0, 0],
    ["set", INPUT_SET, 2000, 0, 0],
    ["app-sets/200", IDLE, 1, 200, 0],
    ["dashboard", DASHBOARD, 200, 200, 0],
    ["charts/10000", CHARTS, 10000, 0, 10000],
    ["charts-own/10000", CHARTS_OWN, 10000, 0, 0],
  ]) {
    const made = core.ScriptBridge.with_inputs(simd, scene, count);
    results[`inputs/${name}`] = time((times) => made.run_with_inputs(times, numbers, points));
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
      core.limit_scripts(true);
      stuck.load_script_data(simd, scene, 1);
      core.limit_scripts(false);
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
  const chartFile = await bytes("/chart.lottie");
  const effects = {};
  for (const name of names) effects[name] = await bytes(`/${name}.wasm`);
  const failed = check(core, { scalar, simd }, effects, { lottie, lottieFile, chartFile }, hashes, each);
  const jobs = await checkJobs(core, effects.lava, isMeasured);
  if (jobs.why !== undefined) failed.push(`jobs run: ${jobs.why}`);
  failed.push(...await checkSharing(core, effects.lava));
  failed.push(...(await checkStacks(core, await bytes("/deep.wasm"))));
  failed.push(...(await checkCrew(core, await bytes("/crew.wasm"), true)));
  failed.push(...checkSystem(core, await bytes("/system.wasm")));
  const results = isMeasured && !globalThis.crossOriginIsolated ? measure(core, { scalar, simd }, effects, each) : {};
  if (isMeasured) results[globalThis.crossOriginIsolated ? "jobs/threads" : "jobs/one after another"] = jobs.took;

  return { failed, results, jobs: jobs.hash };
};

/**
 * Milliseconds the frames of a demo take, as in `benches/demos.rs`: the median and what 95 of
 * 100 take at most, for the script alone and with it drawn. Or why it stopped.
 */
globalThis.demo = async (name, starts, key, frames) => {
  const core = await import("/core/dotlottie_rs.js");
  await core.default({ module_or_path: "/core/dotlottie_rs_bg.wasm" });
  const wasm = await bytes(`/${name}.wasm`);
  const [width, height, delta] = [1280, 720, 0.0165];
  // What a worker answers, and threads that start, come in between frames.
  const between = () => new Promise((done) => setTimeout(done));
  const spread = async (press, frame) => {
    for (let nth = 0; nth < starts; nth++) {
      frame();
      await between();
    }
    press();
    const times = [];
    for (let nth = 0; nth < 2 * frames; nth++) {
      const start = performance.now();
      frame();
      if (nth >= frames) times.push(performance.now() - start);
      await between();
    }
    times.sort((a, b) => a - b);
    return [times[times.length >> 1], times[Math.floor(times.length * 0.95)]];
  };

  const bridge = new core.ScriptBridge(wasm, width, height);
  let alone;
  try {
    alone = await spread(() => bridge.press(key), () => bridge.frame(delta));
  } catch (error) {
    return { why: `${error.message ?? error}` };
  }
  bridge.free();
  const player = new core.DotLottiePlayerWasm();
  player.setup_sw_target(width, height);
  player.load_script_data(wasm, width, height);
  const press = () => player.script_device_event(7, 0, 0, key, 0, 0, 0, 0, 0, 0);
  const drawn = await spread(press, () => player.tick(delta * 1000));
  const why = player.script_error();
  player.free();

  return why ? { why } : { alone, drawn };
};

/** Listens to a canvas that is shown at half its size, and answers what a player is handed. */
globalThis.listenToCanvas = async () => {
  const { listen } = await import("/input.js");
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [SIDE, SIDE];
  canvas.style = "position: fixed; left: 50px; top: 40px; width: 100px; height: 100px";
  document.body.append(canvas);
  const told = [];
  const input = listen(canvas, { script_device_event: (...event) => told.push(event) }, { keeps: true });
  globalThis.told = () => {
    input.send();
    return told.splice(0);
  };
};

if (!globalThis.document) {
  onmessage = ({ data }) =>
    run(data).then(postMessage, (error) => postMessage({ failed: [`${error}`], results: {} }));
}
