// Fills a test data folder with the made-up store history of SexyVal's mock:   node tools/seed-store.mjs scratch/c11
import { build } from '../.ref/sexyval-3.0.1/node_modules/esbuild/lib/main.js'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
const dir = process.argv[2]
if (!dir?.includes('scratch')) throw new Error('only a folder in scratch/')
mkdirSync(dir, { recursive: true })
mkdirSync('scratch/ref-catalog', { recursive: true })
await build({ entryPoints: ['.ref/sexyval-3.0.1/mock/shopSeed.ts'], bundle: true, format: 'esm', platform: 'node', outfile: 'scratch/ref-catalog/seed.mjs' })
const days = await (await import('../scratch/ref-catalog/seed.mjs')).mockShopHistory()
if (existsSync(`${dir}/shop-history.json`)) throw new Error('already has one')
writeFileSync(`${dir}/shop-history.json`, JSON.stringify({ v: 1, days: Object.fromEntries(days.map((d) => [`${d.account}|${d.date}`, d])) }))
console.log(`${days.length} days`)
