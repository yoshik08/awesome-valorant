// Records what SexyVal 3.0.1's own compiled code answers for the public catalog, as fixtures for the Rust tests.
//   node tools/record-reference.mjs <sexyval checkout, built> <catalog.json> <out dir>
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const require = createRequire(import.meta.url);
const [ref, catalogFile, out] = process.argv.slice(2).map((p) => path.resolve(p));
const { filterSkins, countSkins, levelVideos } = require(path.join(ref, 'dist-electron/shared/collection.js'));
const { buildPriceMap, describeQuote } = require(path.join(ref, 'dist-electron/shared/pricing.js'));
const list = JSON.parse(readFileSync(path.join(ref, 'shared/data/skin-prices.json'), 'utf8'));
const c = JSON.parse(readFileSync(catalogFile, 'utf8'));
mkdirSync(out, { recursive: true });
const save = (name, v) => writeFileSync(path.join(out, name), JSON.stringify(v));

const names = [...new Set([...c.skins, ...c.titles, ...c.buddies].map((s) => s.name).concat(Object.values(c.themes)))];
save('locale-order.json', names.sort((a, b) => a.localeCompare(b)));

// Every third skin is "owned", so the owned filters have both kinds in every weapon.
const owned = { levels: new Set(c.skins.filter((_, i) => i % 3 === 0).map((s) => s.levels[0].id)), chromas: new Set() };
const prices = buildPriceMap(c, {}, undefined, list);
const vp = (id) => (prices[id].kind === 'exact' || prices[id].kind === 'approx' ? prices[id].vp : undefined);
const filters = {
  default: { owned: 'all', sort: 'owned', excludeBp: true },
  all_tier: { owned: 'all', sort: 'tier' },
  name: { owned: 'all', sort: 'name' },
  newest: { owned: 'all', sort: 'newest' },
  price_desc: { owned: 'all', sort: 'price-desc' },
  price_asc_owned: { owned: 'owned', sort: 'price-asc', excludeBp: true },
  not_owned_search: { owned: 'not-owned', sort: 'name', search: ' prime ' },
  rewards: { owned: 'all', sort: 'name', tierIds: ['reward'] },
};
const at = new Map(c.skins.map((s, i) => [s.id, i]));
save('collection.json', {
  skins: c.skins.map((s) => ({ ...s, icon: undefined, wallpaper: undefined, levels: s.levels.map((l) => ({ id: l.id, name: '', video: l.video?.split('/').pop() })), chromas: [] })),
  weapons: c.weapons.map(({ id, name, category }) => ({ id, name, category })),
  tiers: c.tiers.map(({ id, name, rank }) => ({ id, name, rank })),
  order: Object.fromEntries(Object.entries(filters).map(([k, f]) => [k, filterSkins(c.skins, f, owned, c.tiers, vp).map((s) => at.get(s.id))])),
  counts: countSkins(c.skins, owned),
  tags: c.skins.map((s) => Object.values(describeQuote(prices[s.id])).join('|')),
  clips: c.skins.map((s) => levelVideos(s).map((v) => v.split('/').pop())),
});
console.log(`${names.length} names, ${c.skins.length} skins, ${Object.keys(filters).length} filters`);
