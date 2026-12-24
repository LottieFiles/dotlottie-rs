// Plays a .lottie in the browser, with a built web player:
//   node play.mjs [file.lottie] [dist folder of @lottiefiles/dotlottie-web]
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { homedir } from 'node:os';
import { extname, join, normalize } from 'node:path';

const file = process.argv[2] ?? new URL('../../release/emberline.lottie', import.meta.url).pathname;
const dist = process.argv[3] ?? join(homedir(), 'Projects/dotlottie-web/packages/web/dist');
const page = `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Emberline</title>
<style>html,body{margin:0;height:100%;background:#1c1026;overflow:hidden}canvas{width:100vw;height:100dvh;display:block;touch-action:none;outline:0}
p{position:fixed;inset:auto 0 45%;text-align:center;font:16px system-ui;color:#ffd59c}</style>
<canvas id="game" tabindex="0"></canvas>
<script type="module">
import { DotLottie } from '/dist/webgl/index.js';
DotLottie.setWasmUrl('/dist/webgl/dotlottie-player.wasm');
const canvas = document.getElementById('game');
const player = new DotLottie({ canvas, src: '/game.lottie', autoplay: true, captureInput: true, renderConfig: { autoResize: true } });
const says = (event) => { const p = document.createElement('p'); p.textContent = event.type + ': ' + event.error; document.body.append(p); };
// What is done stays done, also after the page is closed.
const saved = localStorage.getItem('save');
if (saved) player.setScriptText('save', saved);
player.addEventListener('scriptInputChange', ({ id, value }) => id === 'save' && localStorage.setItem('save', value));
['loadError', 'scriptError', 'renderError'].forEach((name) => player.addEventListener(name, says));
canvas.focus();
</script>`;
const types = { '.js': 'text/javascript', '.wasm': 'application/wasm', '.map': 'application/json' };
const server = createServer(async (request, response) => {
  // With these it may use threads.
  const headers = { 'cross-origin-opener-policy': 'same-origin', 'cross-origin-embedder-policy': 'require-corp', 'cache-control': 'no-store' };
  const path = normalize(new URL(request.url, 'http://localhost').pathname);
  try {
    if (path === '/') return response.writeHead(200, { ...headers, 'content-type': 'text/html' }).end(page);
    const from = path === '/game.lottie' ? file : path.startsWith('/dist/') && join(dist, path.slice(6));
    const body = await readFile(from);
    response.writeHead(200, { ...headers, 'content-type': types[extname(path)] ?? 'application/octet-stream' }).end(body);
  } catch {
    response.writeHead(404, headers).end();
  }
});
server.listen(Number(process.env.PORT ?? 4173), '127.0.0.1', () => console.log(`http://127.0.0.1:${server.address().port}`));
