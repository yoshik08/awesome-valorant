// Frame times of SexyVal 3.0.1 (Electron) in the half second after every screen change, and while its lists scroll:
// what `timed` and `scroll` in crates/app/src/shots.rs record for this app. Its window has one pixel in the screen's
// corner and never takes focus, as in measure.mjs.
//
//   node tools/measure-turns.mjs [profile to copy]
import { spawn } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const ref = join(root, '.ref/sexyval-3.0.1')
const seed = resolve(root, process.argv[2] ?? 'scratch/shot-a/profile')
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const tmp = mkdtempSync(join(tmpdir(), 'awesome-valorant-turns-'))
const profile = join(tmp, 'profile')
mkdirSync(profile)
for (const f of ['catalog', 'assets', 'prices.json', 'bundles.json', 'shop-history.json', 'connection-cache.json', 'last-version.txt', 'matches']) if (existsSync(join(seed, f))) cpSync(join(seed, f), join(profile, f), { recursive: true })
const s = existsSync(join(seed, 'settings.json')) ? JSON.parse(readFileSync(join(seed, 'settings.json'), 'utf8')) : {}
writeFileSync(join(profile, 'settings.json'), JSON.stringify({ ...s, closeToTray: true, perfMode: 'normal', window: { x: 1919, y: 1079, width: 1280, height: 800, maximized: false } }))
const port = 9300 + Math.floor(Math.random() * 500)
const env = { ...process.env, MOCK: '1', MOCK_PHASE: 'idle', SEXYVAL_USER_DATA: profile, SEXYVAL_SHOW_INACTIVE: '1', SEXYVAL_DRY_RUN: '1', TEMP: tmp, TMP: tmp }
delete env.ELECTRON_RUN_AS_NODE
const app = spawn(createRequire(join(ref, 'package.json'))('electron'), ['.', `--remote-debugging-port=${port}`, '--mute-audio'], { cwd: ref, env, stdio: 'ignore' })
try {
  let page
  for (const t = Date.now(); !page && Date.now() - t < 20000; await sleep(100)) {
    try { page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.url.startsWith('app://sexyval/index.html')) } catch { /* not up yet */ }
  }
  const ws = new WebSocket(page.webSocketDebuggerUrl)
  await new Promise((r) => { ws.onopen = r })
  let id = 0
  const open = new Map()
  ws.onmessage = (m) => { const d = JSON.parse(m.data); open.get(d.id)?.(d.result ?? {}); open.delete(d.id) }
  const send = (method, params = {}) => new Promise((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })) })
  const run = async (js) => (await send('Runtime.evaluate', { expression: `(async()=>{${js}})()`, awaitPromise: true, returnByValue: true, userGesture: true })).result?.value
  await sleep(6000)
  const watch = (ms, js) => `const d=[];let l=performance.now();const t0=l;let done=false;while(performance.now()-t0<${ms}){await new Promise(r=>requestAnimationFrame(r));const n=performance.now();d.push(n-l);l=n;if(!done&&n-t0>60){done=true;${js}}}d.shift();d.sort((a,b)=>a-b);return {n:d.length,median:d[d.length>>1],p95:d[Math.floor(d.length*.95)],worst:d.at(-1),over:d.filter(x=>x>16.7).length}`
  const say = (what, f) => console.log(`${what}: ${f.n}f median ${f.median.toFixed(1)} ms, 95 % ${f.p95.toFixed(1)} ms, worst ${f.worst.toFixed(1)} ms, over 16.7 ms: ${f.over}`)
  const navs = await run(`return [...document.querySelectorAll('[data-nav]')].map(e=>e.dataset.nav)`)
  for (let round = 0; round < 2; round++) for (const n of navs) {
    say(`go ${n}`, await run(watch(560, `document.querySelector('[data-nav="${n}"]').click()`)))
    await sleep(900)
  }
  const wheel = async (n) => { for (let i = 0; i < 25; i++) { void send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 760, y: 500, deltaX: 0, deltaY: i < 16 ? 100 : -100 }); await sleep(60) } }
  for (const n of navs) {
    await run(`document.querySelector('[data-nav="${n}"]').click()`)
    await sleep(1500)
    const f = run(watch(1550, ''))
    await wheel(n)
    say(`scroll ${n}`, await f)
  }
  ws.close()
} finally { app.kill(); await sleep(1000); try { rmSync(tmp, { recursive: true, force: true }) } catch { /* still held */ } }
