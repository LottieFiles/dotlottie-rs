// Checks and measures scripts in headless browsers.
//
//   make wasm-script-bench script-examples
//   node dotlottie-rs/benches/script/web/run.mjs [--check] [chromium firefox webkit]
//
// Needs Playwright: installed here, or PLAYWRIGHT=<folder that has it>.

import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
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

const guest = (name, flags) => {
  const target = join(crate, "target/script-guest", name);
  const manifest = join(crate, "benches/script/guest/Cargo.toml");
  execFileSync(
    "cargo",
    ["build", "--release", "--target", "wasm32-unknown-unknown", "--manifest-path", manifest, "--target-dir", target],
    { env: { ...process.env, RUSTFLAGS: flags }, stdio: ["ignore", "ignore", "pipe"] },
  );
  return readFile(join(target, "wasm32-unknown-unknown/release/script_guest.wasm"));
};
const effects = ["fire", "explosion", "light", "snow", "lava"];
const examples = resolve(crate, "../release/script-examples");
const files = {
  "/": Buffer.from('<!doctype html><script type="module" src="/page.js"></script>'),
  "/page.js": await readFile(join(here, "page.js")),
  "/core/dotlottie_rs.js": await readFile(join(core, "dotlottie_rs.js")),
  "/core/dotlottie_rs_bg.wasm": await readFile(join(core, "dotlottie_rs_bg.wasm")),
  "/lottie.json": await readFile(join(crate, "assets/animations/lottie/test.json")),
  "/scalar.wasm": await guest("scalar", ""),
  "/simd.wasm": await guest("simd", "-Ctarget-feature=+simd128"),
};
for (const name of effects) files[`/${name}.wasm`] = await readFile(join(examples, `${name}.wasm`));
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
];

const source = await readFile(join(here, "../guest.rs"), "utf8");
const hashes = ["PARTICLES", "EVERY"].map((name) => {
  const [, hash] = new RegExp(`${name}_HASH: u32 = ([\\d_]+)`).exec(source);
  return Number(hash.replaceAll("_", ""));
});

const each = [...source.matchAll(/\("([\w-]+)", (\d+)\.0\)/g)].map(([, name, scene]) => [name, Number(scene)]);

const measured = {};
let hasFailed = false;
for (const name of browsers) {
  let browser;
  try {
    browser = await playwright[name].launch();
    const open = async (server) => {
      const page = await browser.newPage();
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
    const isolated = await open(servers[1]);
    if (!(await isolated.evaluate(() => crossOriginIsolated))) failed.push("a page shares memory");
    const shared = await isolated.evaluate((how) => run(how), how);
    failed.push(...shared.failed.map((what) => `with shared memory, ${what}`));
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

if (isMeasured) {
  const names = Object.keys(measured);
  console.log(`\n${"µs a frame".padEnd(22)}${names.map((name) => name.padStart(12)).join("")}`);
  for (const bench of Object.keys(measured[names[0]] ?? {})) {
    const row = names.map((name) => (measured[name][bench]?.toFixed(2) ?? "-").padStart(12));
    console.log(`${bench.padEnd(22)}${row.join("")}`);
  }
}
process.exitCode = hasFailed ? 1 : 0;
