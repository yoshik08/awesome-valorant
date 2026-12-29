// SexyVal 3.0.1's own storeArchive.ts, wishlist.ts and spending.ts on the mock's store, a made-up history and pasted
// text, for crates/shared/tests/store.rs:   node tools/record-store.mjs   (writes crates/shared/fixtures/store.json.gz)
process.env.TZ = 'UTC'
import { build } from '../.ref/sexyval-3.0.1/node_modules/esbuild/lib/main.js'
import { spawn } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
mkdirSync('scratch/ref-catalog', { recursive: true })
await build({ stdin: { contents: ['storeArchive', 'spending'].map((m) => `export * as ${m} from './shared/${m}'`).join(';') + ";export * as mock from './mock/spending'", resolveDir: '.ref/sexyval-3.0.1', loader: 'ts' }, bundle: true, format: 'esm', platform: 'node', outfile: 'scratch/ref-catalog/store.mjs' })
const { storeArchive: a, spending: s, mock } = await import('../scratch/ref-catalog/store.mjs')
const kid = spawn('node', ['dist-electron/mock/standalone.js', '0'], { cwd: '.ref/sexyval-3.0.1', stdio: ['ignore', 'pipe', 'inherit'] })
const base = await new Promise((ok) => kid.stdout.on('data', (d) => { const m = /control: (http:\/\/[^/]+)/.exec(d); if (m) ok(m[1]) }))
// The mock's own made-up sign-in.
const headers = { Authorization: 'Bearer mock-access-token', 'X-Riot-Entitlements-JWT': 'eyJhbGciOiJSUzI1NiJ9.eyJtb2NrIjp0cnVlfQ.bW9ja3NpZw', 'X-Riot-ClientVersion': 'release-13.09-shipping-11-5777412', 'X-Riot-ClientPlatform': 'x', 'content-type': 'application/json' }
const me = 'a1b2c3d4-5e6f-4a1b-8c2d-0000000000aa'
const sf = await (await fetch(`${base}/pd/store/v3/storefront/${me}`, { method: 'POST', headers, body: '{}' })).json()
kid.kill()
const now = 1_798_500_000_000
const skinOf = (l) => (parseInt(l[0], 16) % 3 ? `skin-${l.slice(0, 6)}` : undefined)
// The older shape: offers instead of items, percentages as whole numbers, nothing under Bundles.
const b0 = sf.FeaturedBundle.Bundles?.[0] ?? sf.FeaturedBundle.Bundle
const old = { FeaturedBundle: { Bundle: { ID: b0.DataAssetID, Items: [], ItemOffers: b0.Items.map((i) => ({ Offer: { Rewards: [i.Item], Cost: { x: i.BasePrice } }, DiscountedCost: { [s.VP_CURRENCY_ID]: i.DiscountedPrice } })), DiscountPercent: 33, TotalBaseCost: { x: 9000 } } }, SkinsPanelLayout: { ...sf.SkinsPanelLayout, SingleItemOffers: [] } }
const raws = [sf, old]
const bundles = raws.map((r) => a.bundlesFromStorefront(r, now))
const merged = {}
for (const [i, list] of bundles.entries()) for (const b of list) merged[b.id] = a.mergeBundle(merged[b.id], { ...b, name: i ? 'Named later' : undefined }, i ? 'Two#2' : 'One#1', now + i * 5)
const days = raws.map((r) => a.dayFromStorefront(r, me, now, skinOf))
const mergedDay = a.mergeShopDay(a.mergeShopDay(undefined, days[1], now), { ...days[0], label: 'One#1' }, now + 9)
// Two accounts, seventy days, holes, three Night Markets that overlap in different ways.
let seed = 7
const rnd = (n) => (seed = (seed * 48271) % 2147483647) % n
const item = (n, night) => ({ levelId: `level-${n}`, skinId: n % 11 ? `skin-${n}` : undefined, vp: [1275, 1775, 2175, 0][n % 4], ...(night && { baseVp: 1775, discountPercent: 20 }) })
const history = []
for (const account of ['one', 'two']) for (let d = 0; d < 70; d++) {
  if (rnd(7) === 0) continue
  const date = a.utcDate(Date.UTC(2026, 9, 3 + d))
  const market = d > 5 && d < 22 ? 100 : d > 45 && d < 60 ? 200 : d >= 60 && d < 64 ? 203 : 0
  const night = market && rnd(6) ? Array.from({ length: d % 9 === 0 ? 4 : 6 }, (_, i) => item(market + i, true)) : undefined
  history.push({ account, date, daily: Array.from({ length: 4 }, () => item(rnd(24))), night, firstSeen: d, lastSeen: d })
}
const one = history.filter((d) => d.account === 'one')
const watch = ['skin-3', 'skin-101']
const texts = [
  ['Date\tItem\tAmount', 'Nov 14, 2026\t1,000 VP\t$9.99', '2026-10-02\t5,350 VP\t₹3,999', 'Sep 1, 2026\t1,000 Radianite Points\t$9.99', 'Aug 3, 2026\t475 VP\t$4.99\tRefunded'].join('\n'),
  ['Purchase', 'November 14, 2026', '2,050 VALORANT Points', 'Paid $19.99', 'Purchase', 'October 1, 2026', '1,000 VALORANT Points', 'Paid $9.99'].join('\n'),
  '14 Nov 2026 VP 1,000 INR 799.00\n03/04/2025 1000 VP 9,99 €\n31.12.2025 2 050 VP Rs. 1,660\n3rd March 2025 - 11.000 vp for 8.300 INR reversed\n2026-02-31 475VP Rp 80.000\nMay 5, 2026 475 VP 21,90 zł\n13/02/2026 1,000 VP S$12.98',
  'Radianite only 20 on Nov 2, 2026\nnothing here\n1000000 VP 2026-01-01 $5\nJan 5 2026 1000 VP CA$12\r\n\r\nJan 6 2026 3,650 VP ₩ 42,000 45000 KRW'
]
const parsed = texts.flatMap((t) => [false, true].map((dayFirst) => s.parsePurchases(t, 'paste', dayFirst)))
const riot = s.parseRiotHistory(mock.MOCK_RIOT_HISTORY, 'me')
const list = [...riot.purchases, ...parsed[0], ...parsed[4]]
const money = [0, 9.5, 9.999, 99.99, 100.4, 1234, 140804, 12345678].map((v) => [v, ...['INR', 'USD', 'EUR', 'GBP', 'CAD', 'AUD', 'SGD', 'PHP', 'IDR', 'MYR', 'THB', 'JPY', 'KRW', 'BRL', 'TRY', 'MXN', 'HKD', 'CNY', 'PLN'].map((c) => [c, s.fmtMoney(v, c)])])
const same = s.mergePurchases(riot.purchases, [...riot.purchases, riot.purchases[0]])
const out = {
  me, now, raws, bundles, merged, days, mergedDay, history, watch,
  sightings: [...a.sightings(history).values()], dailyOnly: [...a.sightings(one, { night: false }).values()], texts2: [...a.sightings(one).values()].map(a.sightingText),
  stats: (({ mostRepeated, bestDay, ...r }) => ({ ...r, most: mostRepeated, best: [bestDay.date, a.dayTotal(bestDay)] }))(a.historyStats(one, new Set(watch))),
  fetch: [[now, [now - 5, now + 100, now + 9e6], now - 1000], [now, [], now - 1000], [now, [], now - 9e6], [now, [now - 30000], now]].map((x) => [...x, a.nextFetchAt(...x)]),
  mockHistory: mock.MOCK_RIOT_HISTORY, riot, texts, parsed, money, mergeAdded: same.added, summary: s.summarize(list, 'INR', s.FALLBACK_FX), list, value: s.accountValue(5000, 2, 'INR', 'purchases')
}
const gz = gzipSync(JSON.stringify(out), { level: 9 })
writeFileSync('crates/shared/fixtures/store.json.gz', gz)
console.log(`${history.length} days, ${parsed.map((p) => p.length)} pasted, ${(gz.length / 1024).toFixed(0)} KB`)
process.exit(0)
