// Phosphor icons (MIT) as SVG files, only the ones SexyVal 3.0.1 uses (renderer/src/lib/icons.ts), in the weights its
// screens ask for. GPUI draws an SVG as a mask in the text colour, so duotone keeps its 20 % layer as alpha.
//   node tools/make-icons.mjs <sexyval checkout> <out dir>
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const [ref, out] = process.argv.slice(2);
const list = readFileSync(path.join(ref, 'renderer/src/lib/icons.ts'), 'utf8');
const names = [...list.matchAll(/(\w+)Icon as \w+/g)].map((m) => m[1]);
const defs = path.join(ref, 'node_modules/@phosphor-icons/react/dist/defs');
mkdirSync(out, { recursive: true });
for (const f of readdirSync(out)) if (f.endsWith('.svg')) rmSync(path.join(out, f));
const kebab = (s) => s.replace(/([a-z0-9])([A-Z])/g, '$1-$2').replace(/([A-Z])([A-Z][a-z])/g, '$1-$2').toLowerCase();
let n = 0;
for (const name of names) {
  const src = readFileSync(path.join(defs, `${name}.es.js`), 'utf8');
  for (const weight of ['regular', 'bold', 'fill', 'duotone']) {
    const at = src.indexOf(`"${weight}",`);
    if (at < 0) throw new Error(`${name}: no ${weight}`);
    const next = ['"bold",', '"duotone",', '"fill",', '"light",', '"regular",', '"thin",'].map((w) => src.indexOf(w, at + weight.length + 3)).filter((i) => i > 0);
    const part = src.slice(at, next.length ? Math.min(...next) : undefined);
    const shapes = [...part.matchAll(/"path",\s*\{([^}]*)\}/g)].map((m) => {
      const d = /d: "([^"]+)"/.exec(m[1])[1];
      const o = /opacity: "([^"]+)"/.exec(m[1])?.[1];
      return `<path d="${d}"${o ? ` opacity="${o}"` : ''}/>`;
    });
    if (!shapes.length) throw new Error(`${name}/${weight}: no path`);
    writeFileSync(path.join(out, `${kebab(name)}-${weight}.svg`), `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" fill="#000">${shapes.join('')}</svg>\n`);
    n++;
  }
}
console.log(`${names.length} icons, ${n} files`);
