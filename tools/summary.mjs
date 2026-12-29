// node tools/summary.mjs <file.jsonl> ... : median (lowest to highest) of every number measure.mjs wrote.
import { readFileSync } from 'node:fs'
for (const f of process.argv.slice(2)) {
  const all = readFileSync(f, 'utf8').trim().split('\n').map((l) => JSON.parse(l))
  const rows = all.filter((r) => !r.failed)
  console.log(`${f}: ${rows.length} runs${all.length - rows.length ? `, failed: ${all.filter((r) => r.failed).map((r) => r.failed).join('; ')}` : ''}`)
  const flat = (o, p = '') => Object.entries(o).flatMap(([k, v]) => (v && typeof v === 'object' ? flat(v, `${p}${k}.`) : [[p + k, v]]))
  const by = {}
  for (const r of rows) for (const [k, v] of flat(r)) (by[k] ??= []).push(v)
  for (const [k, v] of Object.entries(by)) { v.sort((a, b) => a - b); const m = v.length % 2 ? v[v.length >> 1] : (v[v.length / 2 - 1] + v[v.length / 2]) / 2; console.log(`  ${k.padEnd(22)} ${m.toFixed(1).padStart(8)}   (${v[0].toFixed(1)} to ${v.at(-1).toFixed(1)}, n=${v.length})`) }
}
