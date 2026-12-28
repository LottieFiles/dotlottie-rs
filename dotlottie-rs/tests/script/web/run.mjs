import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const here = import.meta.dirname;
const crate = resolve(here, "../../..");
const core = resolve(crate, "../release/wasm-scripting");
const { default: playwright } = await import(
  createRequire(join(process.env.PLAYWRIGHT ?? here, "/")).resolve("playwright")
);

const named = process.argv.slice(2);
const browsers = named.length ? named : ["chromium"];

const guest = (name, flags, built = "script_guest", more = []) => {
  const target = join(crate, "target/script-guest", name);
  const manifest = join(crate, "tests/script/guest/Cargo.toml");
  execFileSync(
    "cargo",
    ["build", "--release", "--target", "wasm32-unknown-unknown", "--manifest-path", manifest, "--target-dir", target, ...more],
    { env: { ...process.env, RUSTFLAGS: flags }, stdio: ["ignore", "ignore", "pipe"] },
  );
  return readFile(join(target, "wasm32-unknown-unknown/release", `${built}.wasm`));
};
const simd = "-Ctarget-feature=+simd128";
const example = (name, flags = "") =>
  guest(flags ? "simd" : "scalar", flags, `examples/${name}`, ["--example", name]);
const scalar = await guest("scalar", "");
const files = {
  "/favicon.ico": Buffer.alloc(0),
  "/": Buffer.from('<!doctype html><script type="module" src="/page.js"></script>'),
  "/page.js": await readFile(join(here, "page.js")),
  "/core/dotlottie_rs.js": await readFile(join(core, "dotlottie_rs.js")),
  "/core/dotlottie_rs_bg.wasm": await readFile(join(core, "dotlottie_rs_bg.wasm")),
  "/lottie.json": await readFile(join(crate, "assets/animations/lottie/test.json")),
  "/scalar.wasm": scalar,
  "/simd.wasm": await guest("simd", simd),
  "/system.wasm": await example("system"),
  "/hoard.wasm": await example("hoard"),
  "/crew.wasm": await example("crew", simd),
  "/shade.wasm": await example("shade", simd),
};
const types = { js: "text/javascript", wasm: "application/wasm", json: "application/json" };
const isolation = {
  "cross-origin-opener-policy": "same-origin",
  "cross-origin-embedder-policy": "require-corp",
};
const serve = async (headers) => {
  const server = createServer((request, response) => {
    const file = files[request.url];
    const type = types[request.url.split(".").pop()] ?? "text/html";
    response.writeHead(file ? 200 : 404, { "content-type": type, ...headers }).end(file);
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return server;
};
const servers = { plain: await serve({}), isolated: await serve(isolation) };
const launch = {
  chromium: { channel: "chromium", args: ["--enable-unsafe-webgpu", "--use-angle=metal"] },
};

let hasFailed = false;
for (const name of browsers) {
  const browser = await playwright[name].launch(launch[name]);
  for (const [kind, server] of Object.entries(servers)) {
    const failed = [];
    try {
      const page = await browser.newPage();
      page.on("pageerror", (error) => failed.push(`${error}`));
      page.on("console", (line) => console.log(`  ${line.text()}`));
      await page.goto(`http://127.0.0.1:${server.address().port}/`);
      await page.waitForFunction(() => globalThis.run);
      failed.push(...(await page.evaluate(() => run())));
      const inWorker = await page.evaluate(() => new Promise((done, fail) => {
        const worker = new Worker("/page.js", { type: "module" });
        worker.onmessage = ({ data }) => done(data);
        worker.onerror = (error) => fail(new Error(error.message));
        worker.postMessage(null);
      }));
      failed.push(...inWorker.map((what) => `in a worker, ${what}`));
    } catch (error) {
      failed.push(error.message);
    }
    console.log(`${name} ${browser.version()}, ${kind}: ${failed.length ? "FAILED" : "ok"}`);
    for (const what of failed) console.log(`  ${what}`);
    hasFailed ||= failed.length > 0;
  }
  await browser.close();
}
for (const server of Object.values(servers)) server.close();

process.exitCode = hasFailed ? 1 : 0;
