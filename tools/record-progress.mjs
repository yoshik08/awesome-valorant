// SexyVal 3.0.1's own mastery.ts and progression.ts on the mock's answers, for crates/shared/tests/progress.rs:
//   node tools/record-progress.mjs <a data folder with catalog/>   (writes crates/shared/fixtures/progress.json.gz)
process.env.TZ = 'UTC'
import { build } from '../.ref/sexyval-3.0.1/node_modules/esbuild/lib/main.js'
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
mkdirSync('scratch/ref-catalog', { recursive: true })
await build({ stdin: { contents: "export * as m from './shared/mastery'; export * as p from './core/services/progression'", resolveDir: '.ref/sexyval-3.0.1', loader: 'ts' }, bundle: true, format: 'esm', platform: 'node', outfile: 'scratch/ref-catalog/progress.mjs' })
const { m, p } = await import('../scratch/ref-catalog/progress.mjs')
const dir = process.argv[2] ?? 'scratch/c13'
const full = JSON.parse(readFileSync(`${dir}/catalog/browse.json`, 'utf8'))
const kid = spawn('node', ['dist-electron/mock/standalone.js', '0'], { cwd: '.ref/sexyval-3.0.1', stdio: ['ignore', 'pipe', 'inherit'] })
const base = await new Promise((ok) => kid.stdout.on('data', (d) => { const x = /control: (http:\/\/[^/]+)/.exec(d); if (x) ok(x[1]) }))
const headers = { Authorization: 'Bearer mock-access-token', 'X-Riot-Entitlements-JWT': 'eyJhbGciOiJSUzI1NiJ9.eyJtb2NrIjp0cnVlfQ.bW9ja3NpZw', 'X-Riot-ClientVersion': 'release-13.09-shipping-11-5777412', 'X-Riot-ClientPlatform': 'x' }
const get = async (u) => { const r = await fetch(base + u, { headers }); return { status: r.status, json: await r.json().catch(() => null) } }
const me = 'a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa'
const now = Date.now()
Date.now = () => now
const [player, queues, contracts, xp, ticket] = await Promise.all(['/bloomline/v0/players/' + me, '/bloomline/v0/config/valid-queues', '/contracts/v1/contracts/' + me, '/account-xp/v1/players/' + me, '/daily-ticket/v1/' + me].map((u) => get('/pd' + u)))
const one = player.json.Bonsais[0].BonsaiID
const bonsai = await get(`/pd/bloomline/v0/players/${me}/bonsai/${one}`)
kid.kill()
// Only what the answers point at, so the fixture stays small.
const used = new Set((contracts.json.Contracts ?? []).map((c) => c.ContractDefinitionID.toLowerCase()))
const browse = { agents: full.agents.map(({ abilities, description, ...a }) => a), contracts: full.contracts.filter((c) => used.has(c.id)), seasons: full.seasons, missions: full.missions.filter((x) => (contracts.json.Missions ?? []).some((q) => q.ID.toLowerCase() === x.id) || (x.type === 'Weekly' && Date.parse(x.activation) > now - 40 * 864e5)) }
const agentOf = (id) => browse.agents.find((a) => a.id === id)
const service = new p.ProgressionService({ contracts: async () => contracts, accountXp: async () => xp, dailyTicket: async () => ticket }, { load: async () => {}, browse, rewardName: (type, id) => ({ name: `${type} ${id}` }) }, { agent: agentOf })
const progress = await service.refresh()
const agents = browse.agents.map((a) => ({ id: a.id, name: a.name, role: a.role, roleIcon: a.roleIcon, icon: a.icon, portrait: a.portrait, background: a.background, colors: a.colors }))
const parsed = m.parseBloomlinePlayer(player.json, me)
const acts = [{ id: 'act-1', label: 'Act 1', start: 0, end: now + 1 }, { id: 'act-2', label: 'Act 2', start: 0, end: now + 1 }]
let file = m.recordSnapshot(m.emptyMasteryFile(me), { at: now - 9, act: { id: 'act-0', label: 'Act 0' }, agents: parsed.value.map((a) => ({ ...a, actLevel: Math.min(a.lifetimeLevel, 3) })) })
file = m.recordSnapshot(file, { at: now, act: { id: 'act-1', label: 'Act 1' }, agents: parsed.value })
const views = acts.map((act) => m.buildMasteryView({ puuid: me, file, agents, act, live: true, status: 'ready' }))
const gear = [['spray', 's1'], ['card', 'c1'], ['title', 't1'], ['spray', 's2'], ['buddy', 'b1'], ['card', 'c2'], ['title', 't2'], ['skin', 'k1'], ['spray', 's3']].map(([type, id]) => ({ type, id, name: id.toUpperCase() }))
const owned = { sprays: new Set(['s1']), cards: new Set(['c2', 'cc']), titles: new Set(), buddies: new Set(['b1']), skins: new Set() }
const card = { type: 'card', id: 'cc', name: 'Mastery card' }
const rewards = [[23, gear, true], [null, gear.slice(0, 5), true], [31, [...gear, { type: 'title', id: 't3', name: 'T3' }], true], [12, gear, false]].map(([l, g, o]) => ({ lifetime: l, gear: g, owned: o ? [...owned.sprays, ...owned.cards, ...owned.buddies] : null, rows: m.rewardRows(l, card, o ? owned : null, new Set(), g) }))
const rows = Array.from({ length: 40 }, (_, i) => ({ matchId: `m${i}`, t: m.MASTERY_LAUNCH + (i - 5) * 1e8, queue: ['competitive', 'deathmatch', 'unrated'][i % 3], agent: i % 2 ? 'A' : 'B', result: 'WLD-'[i % 4], rw: 0, rl: 0, k: i, d: i % 7, a: 3, acs: 0, hs: i % 5 ? i : null, fk: i % 6 ? 1 : null, fd: null, lengthMs: 1.8e6, adr: i % 4 ? 100.5 : null, rounds: i % 9 ? 20 : 0 }))
const levels = Array.from({ length: 33 }, (_, l) => [l, (m.ACT_LEVEL_TOTAL[l] ?? 0) + 10, m.actProgress(l, (m.ACT_LEVEL_TOTAL[l] ?? 0) + 10), m.actProgress(l, 5)])
const strip = ({ status, activeSpecialContract, weeklyCheckpoint, ...v }) => v
const out = {
  me, now, browse, agents, player: player.json, queues: queues.json, contracts: contracts.json, xp: xp.json, ticket: ticket.json, one, bonsai: bonsai.json, progress: strip(progress), future: p.weekliesActiveAt(browse.missions, now + 7 * 864e5),
  parsed, processed: m.parseValidQueues(queues.json).processed, file, views, sorted: ['act', 'lifetime', 'name'].map((k) => m.sortAgents(views[0].agents, k).map((a) => a.id)), stats: m.parseBloomlineBonsai(bonsai.json, me, one).value.stats, rewards, rows, own: ['A', 'B', 'C'].map((a) => m.agentAnalytics(rows, a, m.MASTERY_LAUNCH, m.MASTERY_LAUNCH + 30e8)), levels
}
const gz = gzipSync(JSON.stringify(out), { level: 9 })
writeFileSync('crates/shared/fixtures/progress.json.gz', gz)
console.log(`${parsed.value.length} agents, ${progress.weeklies.length} weeklies, ${progress.queuedWeeklies.length} queued, ${progress.agentContracts.length} contracts, ${(gz.length / 1024).toFixed(0)} KB`)
process.exit(0)
