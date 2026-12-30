// Runs the app against SexyVal 3.0.1's mock Riot server and the fake /val server, all on this PC.
//
//   node tools/run.mjs [--show] [--hidden] [--data <folder>] [--no-client] [--fault <query,…>] [--exe <file>] [--size 1280x800] [--shots <folder>] [step ...]
// --fault breaks the mock before the app starts, e.g. match=authorize&status=500&times=99.
//
// Steps (see crates/app/src/shots.rs) need a build with `--features shots`. Without --show the window opens far
// off-screen and never takes focus. --no-client hides the mock's Riot Client, so only a saved sign-in works.
import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const args = process.argv.slice(2)
const flag = (n) => { const i = args.indexOf(n); return i < 0 ? false : (args.splice(i, 1), true) }
const opt = (n, d) => { const i = args.indexOf(n); return i < 0 ? d : args.splice(i, 2)[1] }
const show = flag('--show')
const noClient = flag('--no-client')
const data = resolve(root, opt('--data', 'scratch/run'))
const exe = resolve(root, opt('--exe', 'target/release/awesome-valorant.exe'))
const size = opt('--size')
const hidden = flag('--hidden')
const fault = opt('--fault')
const shots = resolve(root, opt('--shots', 'scratch/shots'))
mkdirSync(data, { recursive: true })
mkdirSync(shots, { recursive: true })

const tmp = mkdtempSync(join(tmpdir(), 'awesome-valorant-run-'))
const kids = []
const start = (cmd, a, o, ready) => new Promise((ok, no) => {
  const kid = spawn(cmd, a, { stdio: ['ignore', 'pipe', 'inherit'], ...o })
  kids.push(kid)
  kid.on('error', no)
  createInterface({ input: kid.stdout }).on('line', (l) => { const m = ready?.exec(l); if (m) ok(m[1]); else if (cmd.includes('fake-val')) console.log(`[val] ${l}`) })
})
const stop = () => { for (const k of kids) k.kill(); try { rmSync(tmp, { recursive: true, force: true }) } catch {} }
process.on('SIGINT', () => { stop(); process.exit(1) })

const env = { ...process.env, TEMP: tmp, TMP: tmp }
const [mock, val] = await Promise.all([
  start('node', [join(root, '.ref/sexyval-3.0.1/dist-electron/mock/standalone.js'), '0'], { cwd: join(root, '.ref/sexyval-3.0.1'), env }, /control: (http:\/\/[^/]+)\/__mock/),
  start(join(root, 'target/fast/fake-val.exe'), [], {}, /fake-val: (\S+)/)
])
if (fault) for (const f of fault.split(',')) await fetch(`${mock}/__mock/fault?${f}`)
const app = spawn(exe, hidden ? ['--hidden'] : [], {
  stdio: 'inherit',
  env: {
    ...env,
    ...(noClient ? { TEMP: join(tmp, 'none'), TMP: join(tmp, 'none') } : {}),
    AWESOME_VALORANT_DATA: data, AV_MOCK: mock, SEXYVAL_VAL_BASE: val, AV_SHOTS: shots,
    ...(show ? {} : { AV_OFFSCREEN: '1', AV_MUTE: '1' }),
    ...(size ? { AV_SIZE: size } : {}),
    ...(args.length ? { AV_SCRIPT: args.join('\n') } : {})
  }
})
app.on('exit', (code) => { stop(); process.exit(code ?? 1) })
