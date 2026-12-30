// The same walk through SexyVal 3.0.1 (Electron) and Awesome Valorant, each measured from outside: every process it
// started, private memory, processor time. One run at a time, each with its own copy of the same warm data.
//
//   node tools/measure.mjs <electron|rust> [runs=5] [--exe <file>]
//
// Electron: the production build of the reference checkout with its built-in mock server (MOCK=1). It has no off-screen
// mode without its capture mode, so its window sits with one pixel in the screen's corner and never takes focus.
// Rust: a `fast` build with `--features shots`, off-screen, against the same mock server in a process of its own, not counted.
import { spawn } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const ref = join(root, '.ref/sexyval-3.0.1')
const kind = process.argv[2]
const runs = Number(process.argv[3]) || 5
const exe = process.argv.includes('--exe') ? process.argv[process.argv.indexOf('--exe') + 1] : join(root, 'target/fast/awesome-valorant.exe')
const seed = join(root, 'scratch/shot-a/profile')
let step = 'start'
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

const ps = spawn('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(root, 'tools/sample.ps1')], { stdio: ['pipe', 'pipe', 'inherit'] })
const waiting = []
createInterface({ input: ps.stdout }).on('line', (l) => waiting.shift()?.(JSON.parse(l)))
const sample = (pid) => new Promise((r) => { waiting.push(r); ps.stdin.write(`${pid}\n`) })
/** Memory now, and processor use over the next seconds in % of one core. */
async function over(pid, seconds) {
  const a = await sample(pid)
  await sleep(seconds * 1000)
  const b = await sample(pid)
  return { processes: b.n, mb: Math.max(a.mb, b.mb), cpu: Math.round(((b.cpu - a.cpu) / ((b.at - a.at) / 1000)) * 1000) / 10 }
}

let killRun = () => {}
async function electron(tmp) {
  const profile = join(tmp, 'profile')
  mkdirSync(profile)
  for (const f of ['catalog', 'assets', 'prices.json', 'settings.json', 'bundles.json', 'shop-history.json', 'connection-cache.json', 'last-version.txt']) if (existsSync(join(seed, f))) cpSync(join(seed, f), join(profile, f), { recursive: true })
  const s = JSON.parse(readFileSync(join(profile, 'settings.json'), 'utf8'))
  writeFileSync(join(profile, 'settings.json'), JSON.stringify({ ...s, closeToTray: true, window: { x: 1919, y: 1079, width: 1280, height: 800, maximized: false } }))
  const port = 9300 + Math.floor(Math.random() * 500)
  const env = { ...process.env, MOCK: '1', MOCK_PHASE: 'noval', SEXYVAL_USER_DATA: profile, SEXYVAL_SHOW_INACTIVE: '1', SEXYVAL_DRY_RUN: '1', TEMP: tmp, TMP: tmp }
  delete env.ELECTRON_RUN_AS_NODE
  const t0 = Date.now()
  // A page that is replaced while a request is open never answers: end the run, don't wait forever.
  const app = spawn(createRequire(join(ref, 'package.json'))('electron'), ['.', `--remote-debugging-port=${port}`, `--inspect=127.0.0.1:${port + 1}`, '--mute-audio'], { cwd: ref, env, stdio: 'ignore' })
  killRun = () => app.kill()
  const out = {}
  try {
    let page
    while (!page) {
      try { page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.url.startsWith('app://sexyval/index.html')) } catch { /* not up yet */ }
      if (!page) await sleep(10)
      if (Date.now() - t0 > 20000) throw new Error('no window')
    }
    const ws = new WebSocket(page.webSocketDebuggerUrl)
    await new Promise((r) => { ws.onopen = r })
    let id = 0
    const open = new Map()
    ws.onmessage = (m) => { const d = JSON.parse(m.data); open.get(d.id)?.(d.result ?? { error: d.error }); open.delete(d.id) }
    const send = (method, params = {}) => new Promise((r) => { open.set(++id, r); ws.send(JSON.stringify({ id, method, params })) })
    const run = async (js) => {
      for (;;) {
        const r = await send('Runtime.evaluate', { expression: `(async()=>{${js}})()`, awaitPromise: true, returnByValue: true, userGesture: true })
        if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text)
        if (!r.error) return r.result?.value
        // The page was still being set up.
        if (Date.now() - t0 > 60000) throw new Error(r.error.message)
        await sleep(20)
      }
    }
    const until = (js) => run(`const t=performance.now();while(performance.now()-t<20000){try{if(${js})return true}catch{}await new Promise(r=>setTimeout(r,4))}return false`)
    const art = (sel, n) => `(()=>{const v=[...document.querySelectorAll(${JSON.stringify(sel)})].filter(i=>{const r=i.getBoundingClientRect();return r.width>40&&r.bottom>0&&r.top<innerHeight});return v.length>=${n}&&v.every(i=>i.complete&&i.naturalWidth>0)})()`
    step = 'store'
    await until(`document.querySelector('[data-nav="shop"]')`)
    await run(`document.querySelector('[data-nav="shop"]').click()`)
    step = 'store pictures'
    if (!(await until(art('main img', 4)))) throw new Error('the store never settled')
    out.storeMs = Date.now() - t0
    await sleep(3000)
    out.store = await over(app.pid, 4)
    step = 'collection'
    const c0 = Date.now()
    await run(`document.querySelector('[data-nav="collection"]').click()`)
    await until(art('[data-skin-card] img', 4))
    out.collectionMs = Date.now() - c0
    await sleep(1500)
    // 25 notches, one every 60 ms, as the Rust run does.
    const frames = run(`const d=[];let l=performance.now();const t0=l;while(performance.now()-t0<1550){await new Promise(r=>requestAnimationFrame(r));const n=performance.now();d.push(n-l);l=n}d.shift();d.sort((a,b)=>a-b);return {n:d.length,median:d[d.length>>1],p95:d[Math.floor(d.length*.95)],worst:d.at(-1)}`)
    for (let i = 0; i < 25; i++) { void send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 760, y: 600, deltaX: 0, deltaY: 100 }); await sleep(60) }
    out.scroll = await frames
    await sleep(1500)
    out.collection = await over(app.pid, 1)
    await run(`const s=[...document.querySelectorAll('main input')].find(i=>/search/i.test(i.placeholder));Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(s,'Reaver Vandal');s.dispatchEvent(new Event('input',{bubbles:true}))`)
    await until(`(()=>{const c=[...document.querySelectorAll('[data-skin-card]')];return c.length>0&&c.length<4})()`)
    step = 'video'
    const v0 = Date.now()
    await run(`document.querySelector('[data-skin-card]').click()`)
    await until(`[...document.querySelectorAll('[role=dialog] video')].some(v=>v.readyState>=2&&v.currentTime>0)`)
    out.videoMs = Date.now() - v0
    await sleep(2500)
    out.video = await over(app.pid, 4)
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 })
    await sleep(500)
    step = 'tray'
    // What the X does. A page's own `window.close()` skips the app's close-to-tray.
    const main = new WebSocket((await (await fetch(`http://127.0.0.1:${port + 1}/json`)).json())[0].webSocketDebuggerUrl)
    await new Promise((r) => { main.onopen = r })
    await new Promise((r) => { main.onmessage = r; main.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { includeCommandLineAPI: true, expression: "require('electron').BrowserWindow.getAllWindows()[0].close()" } })) })
    main.close()
    await sleep(6000)
    out.tray = await over(app.pid, 6)
  } finally { app.kill(); await sleep(800) }
  return out
}

async function rust(tmp) {
  const data = join(tmp, 'data')
  mkdirSync(data)
  for (const f of ['catalog', 'assets']) cpSync(join(seed, f), join(data, f), { recursive: true })
  // The app opens on Live, as SexyVal does: one step to the store in both.
  const steps = ['go store', 'settled store', 'wait 3000', 'mark store', 'wait 6500', 'go collection', 'settled collection', 'wait 1500', 'scroll 25', 'hover 2 60', 'wait 1500', 'mark collection', 'wait 3500', 'search Reaver Vandal', 'wait 300', 'skin Reaver Vandal', 'first-frame', 'wait 2500', 'mark video', 'wait 6500', 'close', 'wait 500', 'tray 14']
  const kid = spawn('node', [join(root, 'tools/run.mjs'), '--data', data, '--exe', exe, '--shots', tmp, ...steps], { stdio: ['ignore', 'pipe', 'pipe'] })
  killRun = () => kid.kill()
  const out = {}
  let pid
  const jobs = []
  const last = []
  await new Promise((done) => {
    createInterface({ input: kid.stderr }).on('line', (l) => {
      let m
      last.push(l)
      if ((m = /\[shots\] pid (\d+)/.exec(l))) pid = Number(m[1])
      else if ((m = /settled store: (\d+) ms/.exec(l))) out.storeMs = Number(m[1])
      else if ((m = /settled collection: \d+ ms after the process began, (\d+) ms/.exec(l))) out.collectionMs = Number(m[1])
      else if ((m = /first frame after (\d+) ms/.exec(l))) out.videoMs = Number(m[1])
      else if ((m = /scroll: (\d+) frames .* median ([\d.]+) ms, 95 % ([\d.]+) ms, worst ([\d.]+)/.exec(l))) out.scroll = { n: +m[1], median: +m[2], p95: +m[3], worst: +m[4] }
      else if ((m = /\[shots\] mark (\w+)/.exec(l))) { const k = m[1]; jobs.push(over(pid, k === 'collection' ? 1 : 4).then((v) => { out[k] = v })) }
      else if (/in the tray: \d+ MB/.test(l)) jobs.push(over(pid, 6).then((v) => { out.tray = v }))
    })
    // Every step ends with the tray: a run without it stopped early, and says how.
    kid.on('exit', (code, signal) => { if (!last.some((l) => /in the tray/.test(l))) out.ended = { code, signal, last: last.slice(-12) }; done() })
  })
  await Promise.all(jobs)
  return out
}

for (let i = 0; i < runs; i++) {
  const tmp = mkdtempSync(join(tmpdir(), 'av-measure-'))
  // Taken back after the run: left alone, it ended a later one that had just begun.
  let timer
  const late = new Promise((_, no) => { timer = setTimeout(() => { killRun(); no(new Error(`stuck at ${step}`)) }, 90000) })
  try { console.log(JSON.stringify(await Promise.race([(kind === 'rust' ? rust : electron)(tmp), late]))) } catch (e) { console.log(JSON.stringify({ failed: String(e) })) } finally { clearTimeout(timer) }
  try { rmSync(tmp, { recursive: true, force: true }) } catch { /* still closing */ }
}
ps.stdin.end()
ps.kill()
