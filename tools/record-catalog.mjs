// Downloads valorant-api.com's lists into scratch/raw and runs SexyVal 3.0.1's own catalog.ts on them, so the Rust one
// can be compared with it field by field:
//
//   node tools/record-catalog.mjs && cargo test -p sv-shared --test catalog -- --ignored
import { build } from '../.ref/sexyval-3.0.1/node_modules/esbuild/lib/main.js'
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
for (const d of ['scratch/ref-catalog', 'scratch/raw']) mkdirSync(d, { recursive: true })
const lists = ['weapons', 'contenttiers', 'themes', 'buddies', 'sprays', 'playercards', 'playertitles', 'agents?isPlayableCharacter=true', 'maps', 'missions', 'contracts', 'seasons', 'competitivetiers', 'version']
await Promise.all(lists.map(async (n) => writeFileSync(`scratch/raw/${n.split('?')[0]}.json`, await (await fetch(`https://valorant-api.com/v1/${n}`)).text())))
await build({ entryPoints: ['.ref/sexyval-3.0.1/core/services/catalog.ts'], bundle: true, format: 'esm', platform: 'node', outfile: 'scratch/ref-catalog/catalog.mjs' })
const { CatalogService } = await import('../scratch/ref-catalog/catalog.mjs')
const s = new CatalogService((n) => n, () => {}, {
  http: { request: async (u) => ({ status: 200, json: JSON.parse(readFileSync('scratch/raw/' + u.split('/').pop().split('?')[0] + '.json', 'utf8')) }) },
  json: { readJson: async (_, d) => d, writeJson: async (n, v) => writeFileSync('scratch/ref-catalog/' + n, JSON.stringify(v)) },
  log: { info: console.log, warn: console.warn, error: console.error }
})
await s.load()
