// The mock's matches through SexyVal 3.0.1's own mmr.ts, team.ts, warehouse.ts and insights.ts, for
// crates/shared/tests/mmr.rs:   node tools/record-mmr.mjs   (writes crates/shared/fixtures/mmr.json.gz)
import { build } from '../.ref/sexyval-3.0.1/node_modules/esbuild/lib/main.js'
import { spawn } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
mkdirSync('scratch/ref-catalog', { recursive: true })
await build({ stdin: { contents: ['last5', 'rounds', 'mmr', 'team', 'party', 'warehouse', 'insights'].map((m) => `export * as ${m} from './shared/${m}'`).join(';'), resolveDir: '.ref/sexyval-3.0.1', loader: 'ts' }, bundle: true, format: 'esm', platform: 'node', outfile: 'scratch/ref-catalog/mmr.mjs' })
const { last5, rounds, mmr, team, party, warehouse, insights } = await import('../scratch/ref-catalog/mmr.mjs')
const kid = spawn('node', ['dist-electron/mock/standalone.js', '0'], { cwd: '.ref/sexyval-3.0.1', stdio: ['ignore', 'pipe', 'inherit'] })
const base = await new Promise((ok) => kid.stdout.on('data', (d) => { const m = /control: (http:\/\/[^/]+)/.exec(d); if (m) ok(m[1]) }))
// The mock's own made-up sign-in.
const headers = { Authorization: 'Bearer mock-access-token', 'X-Riot-Entitlements-JWT': 'eyJhbGciOiJSUzI1NiJ9.eyJtb2NrIjp0cnVlfQ.bW9ja3NpZw', 'X-Riot-ClientVersion': 'release-13.09-shipping-11-5777412', 'X-Riot-ClientPlatform': 'x' }
const get = async (p) => { for (;;) { const r = await fetch(base + p, { headers }); if (r.status !== 429) return r.json(); await new Promise((k) => setTimeout(k, 1050)) } }
const me = 'a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa'
const pages = async (who, n) => { const out = []; for (let i = 0; i < n; i += 20) out.push(...((await get(`/pd/mmr/v1/players/${who}/competitiveupdates?startIndex=${i}&endIndex=${i + 20}&queue=competitive`)).Matches ?? [])); return out.map(mmr.parseUpdate).filter(Boolean) }
const updates = (await pages(me, 60)).slice(0, 60)
const details = []
for (const u of updates) { const d = last5.trimDetails(await get(`/pd/match-details/v1/matches/${u.matchId}`), u.matchId); const line = d.rounds?.length ? rounds.analyzeMatch({ rounds: d.rounds, extras: d.extras, players: d.players, teams: d.teams }).players.find((p) => p.p === me) : undefined; delete d.rounds; d.extras = {}; details.push({ d, line }) }
kid.kill()
const act = { id: updates[0].seasonId, start: updates[0].startTime - 20 * 864e5 }
const now = updates[0].startTime + 36e5
const by = new Map(details.map((x) => [x.d.matchId, x]))
const run = (list, penalty) => {
  const facts = {}, teams = {}, lines = []
  for (const u of list) { const x = by.get(u.matchId); facts[u.matchId] = mmr.factsFromDetails(x.d, me); teams[u.matchId] = team.teamFactsFromDetails(x.d, me); if (x.line?.rounds >= 8) lines.push(x.line) }
  const plain = { updates: list, facts, myTier: list[0].tierAfter, myRR: list[0].rrAfter, actId: act.id, actStart: act.start, now }
  const seen = {}
  for (const t of Object.values(teams)) for (const p of t?.premades ?? []) seen[p.puuid] = (seen[p.puuid] ?? 0) + 1
  // Two regulars known, one still loading: every branch of the report.
  const premades = Object.fromEntries(Object.keys(seen).sort((a, b) => seen[b] - seen[a]).map((p, i) => [p, i < 2 ? { status: 'ready', tier: 17 + i, estMmr: 18.4 - 3 * i, gapLabel: 'above rank', rrByMatch: Object.fromEntries(list.slice(0, 6).map((u, k) => [u.matchId, k * 3 - 5])) } : { status: i === 2 ? 'loading' : 'skipped' }]))
  const premadeMmr = Object.fromEntries(Object.entries(premades).filter(([, i]) => i.estMmr != null).map(([p, i]) => [p, i.estMmr]))
  const solo = mmr.applyPerformance(mmr.estimateMmr(plain), lines)
  const full = mmr.applyPerformance(mmr.estimateMmr({ ...plain, team: teams, premades, premadeMmr, livePartyPenalty: penalty, puuid: me }), lines)
  for (const m of full.matches) m.enemyStacks = party.enemyStacks(teams[m.matchId]?.enemies ?? [])
  return { list: list.map((u) => u.matchId), penalty, premades, lines: lines.map((l) => ({ rounds: l.rounds, swing: l.swing, trs: l.trs })), solo: shape(solo), full: shape(full), climb: mmr.climbSentence(solo) }
}
// The same facts under the Rust names, so the test compares field by field.
const stack = (s) => (typeof s === 'number' ? s : null)
const shape = (e) => {
  const t = e.team
  return {
    ...e,
    matches: e.matches.map((m) => ({ ...m, stack: stack(m.stack), premades: m.premades ?? [] })),
    team: t && {
      ...t, five: t.stackPenalty.five, stacks: t.stacks.map((s) => ({ ...s, stack: stack(s.stack) })),
      squad: t.squad.map((r) => ({ ...r, withoutGames: r.without.games, meanZLosses: r.them.meanZLosses, bottomFragLosses: r.them.bottomFragLosses }))
    }
  }
}
const rows = details.map((x) => warehouse.rowFromDetails(x.d, me))
warehouse.joinUpdates(rows, updates)
const report = insights.computeInsights(rows, { mapName: (i) => i.split('/').pop(), agentName: (i) => i.slice(0, 4) })
const out = { me, act, now, updates, details: details.map((x) => x.d), runs: [run(updates.slice(0, 25), 0.25), run(updates.slice(10, 35)), run(updates.slice(0, 4)), run(updates.slice(20, 28))], rows, maps: warehouse.groupBy(rows, (r) => r.map), insights: report.insights, notes: report.notes, csv: warehouse.toCsv(rows.slice(0, 5), { map: (i) => i.split('/').pop(), agent: (i) => i.slice(0, 4) }) }
const gz = gzipSync(JSON.stringify(out), { level: 9 })
writeFileSync('crates/shared/fixtures/mmr.json.gz', gz)
console.log(`${updates.length} matches, ${Object.keys(out.runs[0].premades).length} premades, ${out.insights.length} insights, ${(gz.length / 1024).toFixed(0)} KB`)
process.exit(0)
