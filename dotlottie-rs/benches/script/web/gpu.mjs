// What a shader of a script costs in a browser. See ../GPU.md.
//
//   make wasm-script-gpu
//   node dotlottie-rs/benches/script/web/gpu.mjs [folder for the last pictures]
//
// Needs Playwright: installed here, or PLAYWRIGHT=<folder that has it>.

import { execFileSync } from "node:child_process";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const here = import.meta.dirname;
const root = resolve(here, "../../../..");
const { default: playwright } = await import(
  createRequire(join(process.env.PLAYWRIGHT ?? here, "/")).resolve("playwright")
);
const folder = process.argv[2];
const shaders = ["lava", "marbles", "boxes"];
const sizes = [[512, 512], [1280, 720], [1920, 1080]];

// The script, which is another by what there is in `x/`.
const target = join(root, "dotlottie-rs/target/script-guest/simd");
execFileSync(
  "cargo",
  ["build", "--release", "--target", "wasm32-unknown-unknown", "--manifest-path", join(here, "../guest/Cargo.toml"), "--target-dir", target, "--example", "shade"],
  { env: { ...process.env, RUSTFLAGS: "-Ctarget-feature=+simd128" }, stdio: ["ignore", "ignore", "inherit"] },
);
const shade = join(target, "wasm32-unknown-unknown/release/examples/shade.wasm");

/** The .lottie an author would make: the script in `w/`, its shader in `x/`. */
const lottie = async (shader, width, height) => {
  const made = await mkdtemp(join(tmpdir(), "shade-"));
  const manifest = { version: "2", animations: [], scripts: [{ id: "shade", width, height }], initial: { script: "shade" } };
  await writeFile(join(made, "manifest.json"), JSON.stringify(manifest));
  await mkdir(join(made, "w"));
  await mkdir(join(made, "x"));
  await cp(shade, join(made, "w/shade.wasm"));
  await cp(join(here, `../shaders/${shader}.wgsl`), join(made, `x/${shader}.wgsl`));
  execFileSync("zip", ["-q", "-X", "-D", "-r", "shade.lottie", "manifest.json", "w", "x"], { cwd: made });
  const file = await readFile(join(made, "shade.lottie"));
  await rm(made, { recursive: true });
  return file;
};

const files = { "/": Buffer.from("<!doctype html><title>gpu</title>") };
for (const file of ["dotlottie_rs.js", "dotlottie_rs_bg.wasm"]) files[`/${file}`] = await readFile(join(root, "release/wasm-script-gpu", file));
for (const shader of shaders) for (const [w, h] of sizes) files[`/${shader}-${w}.lottie`] = await lottie(shader, w, h);
const types = { js: "text/javascript", wasm: "application/wasm" };
const server = createServer((request, response) => {
  const file = files[request.url];
  response.writeHead(file ? 200 : 404, { "content-type": types[request.url.split(".").pop()] ?? "text/html" }).end(file);
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));

/** Runs in the page. */
const measure = async ({ file, width, height, frames }) => {
  const core = await import("/dotlottie_rs.js");
  await core.default({ module_or_path: "/dotlottie_rs_bg.wasm" });
  const bytes = async (url) => new Uint8Array(await (await fetch(url)).arrayBuffer());
  const device = await (await navigator.gpu.requestAdapter()).requestDevice();
  const errors = [];
  device.onuncapturederror = ({ error }) => errors.push(error.message);
  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  document.body.append(canvas);
  const player = new core.DotLottiePlayerWasm();
  const context = canvas.getContext("webgpu");
  context.configure({ device, format: navigator.gpu.getPreferredCanvasFormat(), alphaMode: "premultiplied" });
  player.set_webgpu_device(device);
  player.set_webgpu_surface(context);
  player.setup_wg_target(width, height);
  player.load_dotlottie_data(await bytes(file));
  const ticks = [], wholes = [], gaps = [];
  let nth = 0, last, first;
  while (nth < 30 + frames) {
    const now = await new Promise(requestAnimationFrame);
    const start = performance.now();
    player.tick(1000 / 60);
    const ticked = performance.now();
    if (nth === 0) {
      await device.queue.onSubmittedWorkDone();
      first = performance.now() - start;
    }
    if (nth >= 30) {
      ticks.push(ticked - start);
      gaps.push(now - last);
    }
    last = now;
    nth++;
    if (nth % 4 === 0) {
      await device.queue.onSubmittedWorkDone();
      wholes.push(performance.now() - start);
    }
  }
  const median = (of) => of.length && [...of].sort((a, b) => a - b)[of.length >> 1];
  const mean = (of) => of.length && of.reduce((sum, one) => sum + one, 0) / of.length;
  const log = [];
  for (let line; (line = player.poll_script_log()) !== undefined; ) log.push(line);
  await new Promise(requestAnimationFrame);
  player.tick(1);
  // At once, as a canvas of WebGPU has its picture only until the frame ends.
  const picture = canvas.toDataURL("image/png");
  return {
    tick: median(ticks), whole: median(wholes), gap: mean(gaps), first, errors: errors.slice(0, 2), log, failed: player.script_error(), picture,
  };
};

const browser = await playwright.chromium.launch({ channel: "chromium", args: ["--enable-unsafe-webgpu", "--use-angle=metal"] });
console.log(`Chromium ${browser.version()}, milliseconds a frame, the median of 60 at the display's pace`);
console.log(`${"".padEnd(24)}${["size", "tick", "until GPU", "a second", "first"].map((head) => head.padStart(11)).join("")}`);
const line = async (name, asked) => {
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  try {
    const got = await page.evaluate(measure, { frames: 60, ...asked });
    const { tick, whole, gap, first } = got;
    const cells = [`${asked.width}x${asked.height}`, tick.toFixed(2), whole.toFixed(2), (1000 / gap).toFixed(0), first.toFixed(1)];
    console.log(name.padEnd(24) + cells.map((cell) => cell.padStart(11)).join(""));
    for (const said of [...got.errors, ...got.log, ...(got.failed ? [got.failed] : [])]) console.log(`  ${said}`);
    if (folder && asked.width === 1280) await writeFile(join(folder, `web-${name.replace(/\W+/g, "-")}.png`), Buffer.from(got.picture.split(",")[1], "base64"));
  } catch (error) {
    console.log(`${name.padEnd(24)}FAILED ${String(error).slice(0, 300)}`);
  }
  await page.close();
};
for (const shader of shaders) {
  for (const [width, height] of sizes) {
    const file = `/${shader}-${width}.lottie`;
    await line(shader, { file, width, height });
  }
}
await browser.close();
server.close();
