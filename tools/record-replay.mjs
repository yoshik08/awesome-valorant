// SexyVal 3.0.1's own replay.ts and vrf.ts on a mock match and a made-up .vrf, for crates/shared/tests/replay.rs:
//   node tools/record-replay.mjs <a data folder with catalog/>   (writes crates/shared/fixtures/replay.json.gz)
import { build } from '../.ref/sexyval-3.0.1/node_modules/esbuild/lib/main.js'
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
mkdirSync('scratch/ref-catalog', { recursive: true })
await build({ stdin: { contents: "export * as r from './shared/replay'; export * as v from './shared/vrf'", resolveDir: '.ref/sexyval-3.0.1', loader: 'ts' }, bundle: true, format: 'esm', platform: 'node', outfile: 'scratch/ref-catalog/replay.mjs' })
const { r, v } = await import('../scratch/ref-catalog/replay.mjs')
const browse = JSON.parse(readFileSync(`${process.argv[2] ?? 'scratch/c13'}/catalog/browse.json`, 'utf8'))
const kid = spawn('node', ['dist-electron/mock/standalone.js', '0'], { cwd: '.ref/sexyval-3.0.1', stdio: ['ignore', 'pipe', 'inherit'] })
const base = await new Promise((ok) => kid.stdout.on('data', (d) => { const x = /control: (http:\/\/[^/]+)/.exec(d); if (x) ok(x[1]) }))
const headers = { Authorization: 'Bearer mock-access-token', 'X-Riot-Entitlements-JWT': 'eyJhbGciOiJSUzI1NiJ9.eyJtb2NrIjp0cnVlfQ.bW9ja3NpZw', 'X-Riot-ClientVersion': 'release-13.09-shipping-11-5777412', 'X-Riot-ClientPlatform': 'x' }
const get = async (u) => (await fetch(base + '/pd' + u, { headers })).json()
const me = 'a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa'
const ids = (await get(`/match-history/v1/history/${me}?startIndex=0&endIndex=5`)).History.map((h) => h.MatchID)
const raws = [await get(`/match-details/v1/matches/${ids[0]}`), await get(`/match-details/v1/matches/${ids[1]}`)]
kid.kill()
// The second one in the other shape: kills inside the rounds, ability kills, a kill by the world.
const two = raws[1]
if (two.kills?.length) for (const x of two.roundResults) x.playerStats = [{ kills: two.kills.filter((k) => k.round === x.roundNum) }]
two.kills = []
two.roundResults[0].playerStats[0].kills.forEach((k, i) => { if (i === 0) k.killer = ''; if (i === 1) k.finishingDamage = { damageItem: 'GrenadeAbility', damageType: 'Ability' }; if (i === 2) k.finishingDamage = { damageItem: 'Ultimate' } })
const tfOf = (raw) => browse.maps.find((m) => m.id === raw.matchInfo.mapId)?.transform
const replays = raws.map((x) => r.buildReplay(x, tfOf(x)))
const frames = replays.map((d) => d.rounds.slice(0, 3).flatMap((round) => { const s = r.snapshots(round); return [0, 3000, 9000, 15000, 22222, round.kills[0]?.t ?? 0, (round.kills[0]?.t ?? 0) + 100, round.length].flatMap((t) => [true, false].map((exact) => ({ n: round.n, t, exact, frame: r.frameAt(round, s, d.players.map((p) => p.puuid), t, exact) }))) }))
const name = (p) => p?.slice(0, 6) ?? '?'
const events = replays.map((d) => [r.replayEvents(d, undefined, name), r.replayEvents(d, d.players[0].puuid, name)])
// A tiny .vrf laid out as Valorant's: header, typed chunks (0 header, 1 network data, 3 event).
const w = () => { const parts = []; const o = { parts, u32: (n) => (parts.push(n & 255, (n >>> 8) & 255, (n >>> 16) & 255, (n >>> 24) & 255), o), bytes: (b) => (parts.push(...b), o), s: (t) => (o.u32(t.length + 1), parts.push(...[...t].map((c) => c.charCodeAt(0)), 0), o), s16: (t) => (o.u32(-(t.length + 1)), parts.push(...[...t].flatMap((c) => [c.charCodeAt(0), 0]), 0, 0), o) }; return o }
const event = (group, t, meta, a, b) => { const p = w().u32(7); if (a != null) p.u32(a); if (b != null) p.u32(b); p.s(`EReplayEventGroup::${group}`).u32(0); const body = w().s(`m_${t}`).s(group).s(meta).u32(t).u32(t).u32(p.parts.length).bytes(p.parts); return w().u32(3).u32(body.parts.length).bytes(body.parts).parts }
const d = replays[0], num = new Map(d.players.map((p, i) => [p.puuid, 11 + i])), list = []
let clock = 100
for (const round of d.rounds) {
  const start = clock, buy = round.n % 12 ? 30000 : 45000
  list.push(event('roundStarted', start, String(round.n)))
  if (round.n % 3 === 0) list.push(event('characterUltimateUsed', start + 20000, '', 12))
  if (round.n % 2) list.push(event('characterUltimateUsed', start + buy + 2500, '', 11 + (round.n % 10)))
  for (const [i, k] of round.kills.entries()) if (round.n !== 4 || i) list.push(event('characterDeath', start + buy + k.t + (i % 3) + (round.n === 6 && i === 1 ? 900 : 0), '', num.get(k.killer), num.get(k.victim)))
  if (round.n % 4 === 1) list.push(event('spikeExploded', start + buy + round.length - 500, ''))
  clock += buy + round.length + 7000
}
const out = w().u32(0x43f4efdd).u32(7).u32(1).bytes(Array(20).fill(1)).u32(clock).u32(1).u32(2).s16('match-id   ').u32(0).bytes(Array(8).fill(0)).u32(1).u32(0).u32(0)
const head = w().s('++Ares-Core+release-13.11').s('/Game/Maps/Jam/Jam')
out.u32(0).u32(head.parts.length).bytes(head.parts).u32(1).u32(4).u32(0xdeadbeef)
for (const e of list) out.bytes(e)
const file = new Uint8Array(out.parts), parsed = v.parseVrf(file)
const result = { raws, tfs: raws.map(tfOf), replays, frames, events, utility: replays.map(r.utilityOf), vrf: Buffer.from(file).toString('base64'), parsed, timeline: v.alignVrf(parsed, d.rounds), cut: v.parseVrf(file.subarray(0, 900)), firstPlayer: replays.map((x) => x.players[0].puuid) }
const gz = gzipSync(JSON.stringify(result), { level: 9 })
writeFileSync('crates/shared/fixtures/replay.json.gz', gz)
if (process.argv[3]) writeFileSync(`${process.argv[3]}/${ids[0]}.vrf`, file)
console.log(`${replays.map((x) => x.rounds.length)} rounds, ${events.map((e) => e[0].length)} events, ${result.timeline.aligned.length} aligned, ${result.timeline.ults.length} ults, ${(gz.length / 1024).toFixed(0)} KB, positions ${replays.map((x) => x.hasPositions)}`)
process.exit(0)
