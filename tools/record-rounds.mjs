// Real mock matches through SexyVal 3.0.1's own last5.ts and rounds.ts, for crates/shared/tests/rounds.rs:
//   node tools/record-rounds.mjs   (writes crates/shared/fixtures/rounds.json.gz)
import { build } from '../.ref/sexyval-3.0.1/node_modules/esbuild/lib/main.js'
import { spawn } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
mkdirSync('scratch/ref-catalog', { recursive: true })
await build({ stdin: { contents: "export * from './shared/last5'; export * from './shared/rounds'", resolveDir: '.ref/sexyval-3.0.1', loader: 'ts' }, bundle: true, format: 'esm', platform: 'node', outfile: 'scratch/ref-catalog/rounds.mjs' })
const { trimDetails, analyzeMatch, matchSamples, fitWinModel, summarizeForm, pickHistoryIds } = await import('../scratch/ref-catalog/rounds.mjs')
const kid = spawn('node', ['dist-electron/mock/standalone.js', '0'], { cwd: '.ref/sexyval-3.0.1', stdio: ['ignore', 'pipe', 'inherit'] })
const base = await new Promise((ok) => kid.stdout.on('data', (d) => { const m = /control: (http:\/\/[^/]+)/.exec(d); if (m) ok(m[1]) }))
// The mock's own made-up sign-in.
const headers = { Authorization: 'Bearer mock-access-token', 'X-Riot-Entitlements-JWT': 'eyJhbGciOiJSUzI1NiJ9.eyJtb2NrIjp0cnVlfQ.bW9ja3NpZw', 'X-Riot-ClientVersion': 'release-13.09-shipping-11-5777412', 'X-Riot-ClientPlatform': 'x' }
const get = async (p) => { for (;;) { const r = await fetch(base + p, { headers }); if (r.status !== 429) return r.json(); await new Promise((k) => setTimeout(k, 1100)) } }
const me = 'a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa'
const ids = pickHistoryIds(await get(`/pd/match-history/v1/history/${me}?startIndex=0&endIndex=8`), 8)
const raw = []
for (const id of ids) raw.push(await get(`/pd/match-details/v1/matches/${id}`))
kid.kill()
const trimmed = raw.map((r, i) => trimDetails(r, ids[i]))
// Players by their place in the match, as the Rust side has them.
const flat = (d, a) => {
  const at = new Map(d.players.map((p, i) => [p.subject, i]))
  const i = (p) => (p == null ? null : at.get(p) ?? null)
  return {
    players: a.players.map((p) => ({ ...p, p: i(p.p) })),
    story: a.story,
    rounds: a.rounds.map((r) => ({ ...r, winner: r.winner ?? null, mvp: i(r.mvp), players: r.players.map((p) => ({ ...p, p: i(p.p) })), events: r.events.map((e) => ({ ...e, actor: i(e.actor), victim: i(e.victim) })) }))
  }
}
const played = trimmed.filter((d) => d.rounds?.length >= 3)
const analyses = played.map((d) => analyzeMatch(d))
const model = fitWinModel(played.flatMap((d) => matchSamples(d)))
const form = summarizeForm(analyses.flatMap((a) => a.players.filter((p) => p.p === me)))
const out = { raw, trimmed, analyses: played.map((d, i) => flat(d, analyses[i])), model: [model.c0, model.a, model.b, model.c, model.e], form: { ...form, clutches: [form.clutches.won, form.clutches.lost] }, me }
const gz = gzipSync(JSON.stringify(out), { level: 9 })
writeFileSync('crates/shared/fixtures/rounds.json.gz', gz)
console.log(`${raw.length} matches, ${played.length} with rounds, ${(gz.length / 1024).toFixed(0)} KB`)
process.exit(0)
