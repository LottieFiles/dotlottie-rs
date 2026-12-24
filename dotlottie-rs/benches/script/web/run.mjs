// Checks and measures scripts in headless browsers.
//
//   make wasm-script-bench script-examples
//   node dotlottie-rs/benches/script/web/run.mjs [--check] [chromium firefox webkit]
//   node dotlottie-rs/benches/script/web/run.mjs --demos[=ink,glide] [chromium firefox webkit]
//
// Needs Playwright: installed here, or PLAYWRIGHT=<folder that has it>.

import { execFileSync } from "node:child_process";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const here = import.meta.dirname;
const crate = resolve(here, "../../..");
const core = resolve(crate, "../release/wasm-script-bench");
const { default: playwright } = await import(
  createRequire(join(process.env.PLAYWRIGHT ?? here, "/")).resolve("playwright")
);

const isMeasured = !process.argv.includes("--check");
const named = process.argv.slice(2).filter((name) => !name.startsWith("--"));
const browsers = named.length ? named : ["chromium", "firefox", "webkit"];

const guest = (name, flags, built = "script_guest", more = []) => {
  const target = join(crate, "target/script-guest", name);
  const manifest = join(crate, "benches/script/guest/Cargo.toml");
  execFileSync(
    "cargo",
    ["build", "--release", "--target", "wasm32-unknown-unknown", "--manifest-path", manifest, "--target-dir", target, ...more],
    { env: { ...process.env, RUSTFLAGS: flags }, stdio: ["ignore", "ignore", "pipe"] },
  );
  return readFile(join(target, "wasm32-unknown-unknown/release", `${built}.wasm`));
};
const asked = process.argv.find((name) => name.startsWith("--demos"));
const isDemos = asked !== undefined;
const askedDemos = asked?.split("=")[1]?.split(",");
/** Each, the frames until there is something to press a key for, and what each key computes. */
const demos = [
  ["marbles", 0, ["640 x 360", "960 x 540", "1280 x 720"]],
  ["ink", 0, ["480 x 270", "960 x 540", "1280 x 720"]],
  ["particles", 0, ["262,144", "1,048,576", "2,097,152"]],
  ["glide", 186, ["640 x 360", "960 x 540", "1280 x 720"]],
];
/** The keys 1, 2 and 3. */
const keys = [30, 31, 32];
const effects = ["fire", "explosion", "light", "snow", "lava"];
const wiring = resolve(crate, "../dotlottie-script/web/input.js");
const examples = resolve(crate, "../release/script-examples");
/** The example that has inputs, with the manifest it asks for. */
const chart = async () => {
  const folder = await mkdtemp(join(tmpdir(), "chart-"));
  const source = await readFile(resolve(crate, "../dotlottie-script/rust/examples/chart.rs"), "utf8");
  const inputs = /"inputs": (\[[^]*?\n\/\/! \])/.exec(source)[1].replaceAll("//!", "");
  const script = { id: "chart", width: 200, height: 200, inputs: JSON.parse(inputs) };
  const manifest = { version: "2", animations: [], scripts: [script], initial: { script: "chart" } };
  await writeFile(join(folder, "manifest.json"), JSON.stringify(manifest));
  await mkdir(join(folder, "w"));
  await cp(join(examples, "chart.wasm"), join(folder, "w/chart.wasm"));
  execFileSync("zip", ["-q", "-X", "-D", "-r", "chart.lottie", "manifest.json", "w"], { cwd: folder });
  const file = await readFile(join(folder, "chart.lottie"));
  await rm(folder, { recursive: true });
  return file;
};
const files = {
  "/": Buffer.from('<!doctype html><script type="module" src="/page.js"></script>'),
  "/page.js": await readFile(join(here, "page.js")),
  "/input.js": await readFile(wiring),
  "/core/dotlottie_rs.js": await readFile(join(core, "dotlottie_rs.js")),
  "/core/dotlottie_rs_bg.wasm": await readFile(join(core, "dotlottie_rs_bg.wasm")),
  "/lottie.json": await readFile(join(crate, "assets/animations/lottie/test.json")),
  "/script.lottie": await readFile(join(crate, "assets/animations/dotlottie/v2/script.lottie")),
  "/chart.lottie": await chart(),
  "/scalar.wasm": await guest("scalar", ""),
  "/simd.wasm": await guest("simd", "-Ctarget-feature=+simd128"),
  "/deep.wasm": await guest("scalar", "", "examples/deep", ["--example", "deep"]),
  "/crew.wasm": await guest("scalar", "", "examples/crew", ["--example", "crew"]),
  "/system.wasm": await guest("scalar", "", "examples/system", ["--example", "system"]),
  "/fractal.wasm": await readFile(join(examples, "fractal.wasm")),
  "/threads.js": await readFile(join(crate, "src/script/runtime/threads.js")),
};
for (const name of [...effects, ...demos.map(([name]) => name)]) files[`/${name}.wasm`] = await readFile(join(examples, `${name}.wasm`));
const types = { js: "text/javascript", wasm: "application/wasm", json: "application/json" };
const serve = async (headers) => {
  const server = createServer((request, response) => {
    const file = files[request.url];
    const type = types[request.url.split(".").pop()] ?? "text/html";
    response.writeHead(file ? 200 : 404, { "content-type": type, ...headers }).end(file);
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return server;
};
// As most pages are, and as one that may share memory with its workers.
const servers = [
  await serve({}),
  await serve({
    "cross-origin-opener-policy": "same-origin",
    "cross-origin-embedder-policy": "require-corp",
  }),
  // And two that say what may be a worker: only what is of their own address, or nothing.
  await serve({ "content-security-policy": "worker-src 'self'" }),
  await serve({ "content-security-policy": "worker-src 'none'" }),
];

const source = await readFile(join(here, "../guest.rs"), "utf8");
const hashes = ["PARTICLES", "EVERY"].map((name) => {
  const [, hash] = new RegExp(`${name}_HASH: u32 = ([\\d_]+)`).exec(source);
  return Number(hash.replaceAll("_", ""));
});

const each = [...source.matchAll(/\("([\w-]+)", (\d+)\.0\)/g)].map(([, name, scene]) => [name, Number(scene)]);

/** What is wrong with what a page hands on of a mouse, a keyboard and a finger. */
const checkInput = async (page) => {
  const failed = [];
  const { mouse, keyboard, touchscreen } = page;
  const does = async (what, act, expected) => {
    await act();
    // A browser may take until the next frame to tell of it.
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => setTimeout(done, 50))));
    const told = await page.evaluate(() => globalThis.told());
    const ages = told.map((event) => event.pop());
    // Each browser has numbers of its own for fingers.
    const got = JSON.stringify(told.map(([kind, modifiers, pointer, ...more]) => [kind, modifiers, Math.min(pointer, 1), ...more.slice(0, 5)]));
    if (got !== JSON.stringify(expected)) failed.push(`${what}: ${got}`);
    if (!ages.every((age) => age >= 0 && age < 5)) failed.push(`${what} was ${ages} seconds ago`);
  };
  await page.evaluate(() => globalThis.listenToCanvas());

  // Kind, modifiers, pointer, code, x, y, dx and dy.
  await does("the mouse moves", () => mouse.move(60, 50), [[1, 0, 0, 0, 20, 20, 0, 0]]);
  await does("it moves on", () => mouse.move(75, 55), [[1, 0, 0, 0, 50, 30, 30, 10]]);
  await does("two buttons are pressed", async () => {
    await mouse.down();
    await mouse.down({ button: "right" });
    await mouse.up();
    await mouse.up({ button: "right" });
  }, [[2, 0, 0, 0, 50, 30, 0, 0], [2, 0, 0, 2, 50, 30, 0, 0], [3, 0, 0, 0, 50, 30, 0, 0], [3, 0, 0, 2, 50, 30, 0, 0]]);
  await does("keys are pressed", async () => {
    await keyboard.press("ArrowRight");
    await keyboard.press("Shift+KeyA");
  }, [
    [7, 0, 0, 79, 0, 0, 0, 0], [8, 0, 0, 79, 0, 0, 0, 0],
    [7, 1, 0, 225, 0, 0, 0, 0], [7, 1, 0, 4, 0, 0, 0, 0], [9, 1, 0, 65, 0, 0, 0, 0], [8, 1, 0, 4, 0, 0, 0, 0],
    [8, 0, 0, 225, 0, 0, 0, 0],
  ]);
  await does("the wheel turns", () => mouse.wheel(0, 30), [[6, 0, 0, 0, 50, 30, 0, 60]]);
  await does("the mouse leaves", () => mouse.move(5, 5), [[4, 0, 0, 0, -90, -70, -140, -100]]);
  // The first press was elsewhere, so it only takes the focus. The second is one.
  await does("the mouse is dragged in, and pressed again", async () => {
    await mouse.down();
    await mouse.move(60, 50);
    await mouse.up();
    await mouse.down();
    await mouse.up();
  }, [[10, 0, 0, 0, 0, 0, 0, 0], [1, 0, 0, 0, 20, 20, 0, 0], [3, 0, 0, 0, 20, 20, 0, 0], [2, 0, 0, 0, 20, 20, 0, 0], [3, 0, 0, 0, 20, 20, 0, 0]]);
  await does("a finger taps", () => touchscreen.tap(100, 90), [[2, 0, 1, 0, 100, 100, 0, 0], [3, 0, 1, 0, 100, 100, 0, 0]]);

  return failed;
};

/** What frames of the demos take, each in a page of its own, with threads and without. */
const measureDemos = async (browser) => {
  const cell = (value) => (typeof value === "number" ? value.toFixed(2) : value).padStart(9);
  const heads = ["alone", "95%", "drawn", "95%", "1 thread", "95%", "drawn", "95%"];
  console.log(`${"milliseconds a frame".padEnd(24)}${heads.map(cell).join("")}`);
  for (const [name, starts, sizes] of demos) {
    if (askedDemos && !askedDemos.includes(name)) continue;
    for (const [nth, size] of sizes.entries()) {
      const row = [];
      for (const server of [servers[1], servers[0]]) {
        const page = await browser.newPage();
        await page.goto(`http://127.0.0.1:${server.address().port}/`);
        await page.waitForFunction(() => globalThis.demo);
        const took = await page.evaluate((how) => demo(...how), [name, starts, keys[nth], 60]);
        row.push(...(took.why ? [took.why] : [...took.alone, ...took.drawn]));
        await page.close();
      }
      console.log(`${name.padEnd(12)}${size.padEnd(12)}${row.map(cell).join("")}`);
    }
  }
};

const measured = {};
let hasFailed = false;
for (const name of browsers) {
  let browser;
  try {
    browser = await playwright[name].launch();
    if (isDemos) {
      console.log(`\n${name} ${browser.version()}`);
      await measureDemos(browser);
      continue;
    }
    const open = async (server) => {
      const page = await browser.newPage({ hasTouch: true });
      page.on("pageerror", (error) => console.error(`${name}: ${error}`));
      await page.goto(`http://127.0.0.1:${server.address().port}/`);
      await page.waitForFunction(() => globalThis.run);
      return page;
    };
    const page = await open(servers[0]);
    const how = { hashes, each, effects, isMeasured };
    const { failed, results, jobs } = await page.evaluate((how) => run(how), how);
    const inWorker = await page.evaluate((how) => new Promise((done, fail) => {
      const worker = new Worker("/page.js", { type: "module" });
      worker.onmessage = ({ data }) => done(data);
      worker.onerror = (error) => fail(new Error(error.message));
      worker.postMessage(how);
    }), { ...how, isMeasured: false });
    failed.push(...inWorker.failed.map((what) => `in a worker, ${what}`));
    failed.push(...(await checkInput(page)));
    const isolated = await open(servers[1]);
    if (!(await isolated.evaluate(() => crossOriginIsolated))) failed.push("a page shares memory");
    const shared = await isolated.evaluate((how) => run(how), how);
    failed.push(...shared.failed.map((what) => `with shared memory, ${what}`));
    for (const [server, hasThreads, url] of [[2, false], [2, true, "/threads.js"], [3, false]]) {
      const page = await open(servers[server]);
      const failures = await page.evaluate(([hasThreads, url]) => crew(hasThreads, url), [hasThreads, url]);
      failed.push(...failures.map((what) => `with rules ${server - 1}, ${what}`));
      await page.close();
    }
    if (new Set([jobs, inWorker.jobs, shared.jobs]).size > 1) failed.push("threads draw the same");
    Object.assign(results, shared.results);
    console.log(`${name} ${browser.version()}: ${failed.length ? "FAILED" : "ok"}`);
    for (const what of failed) console.log(`  ${what}`);
    hasFailed ||= failed.length > 0;
    measured[name] = results;
  } catch (error) {
    console.log(`${name}: FAILED\n  ${error.message}`);
    hasFailed = true;
  } finally {
    await browser?.close();
  }
}
for (const server of servers) server.close();

if (isMeasured && !isDemos) {
  const names = Object.keys(measured);
  console.log(`\n${"µs a frame".padEnd(22)}${names.map((name) => name.padStart(12)).join("")}`);
  for (const bench of Object.keys(measured[names[0]] ?? {})) {
    const row = names.map((name) => (measured[name][bench]?.toFixed(2) ?? "-").padStart(12));
    console.log(`${bench.padEnd(22)}${row.join("")}`);
  }
}
process.exitCode = hasFailed ? 1 : 0;
