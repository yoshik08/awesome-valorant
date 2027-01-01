// SexyVal 4 is this app under SexyVal's name: the same code, another name, logo, data folder and list of updates.
//   node tools/edition.mjs [folder]     default: scratch/sexyval
// Copies what git tracks into that folder and changes the names there. Nothing in this folder changes.
import { execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const VERSION = '4.1.0'
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const to = resolve(root, process.argv[2] ?? 'scratch/sexyval')
if (existsSync(to) && !existsSync(join(to, '.edition'))) throw new Error(`${to} is something else`)
rmSync(to, { recursive: true, force: true })
const files = execFileSync('git', ['ls-files', '-z', 'crates', 'vendor', 'assets', 'installer', 'tools', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'rustfmt.toml', 'clippy.toml', '.cargo', 'THIRD_PARTY.md'], { cwd: root, encoding: 'utf8' }).split('\0').filter(Boolean)
for (const f of files) { mkdirSync(dirname(join(to, f)), { recursive: true }); cpSync(join(root, f), join(to, f)) }
writeFileSync(join(to, '.edition'), VERSION)

const edit = (f, ...pairs) => {
  let s = readFileSync(join(to, f), 'utf8')
  for (const [a, b] of pairs) { if (!s.includes(a)) throw new Error(`${f} has no “${a}”`); s = s.replaceAll(a, b) }
  writeFileSync(join(to, f), s)
}
// First what must not simply be called "SexyVal": the old app's folder, task and windows have that name.
edit('crates/app/src/backend.rs', ['join("Awesome Valorant")', 'join("SexyVal 4")'])
edit('crates/core/src/pc/admin.rs', ['r"Awesome Valorant\\Helper"', 'r"SexyVal 4\\Helper"'])
// Its line in Windows' list of programs to start goes on under its own name.
edit('crates/core/src/pc/startup.rs', ['w!("Awesome Valorant")', 'w!("com.sexyval.app")'])
edit('crates/app/src/main.rs', ['com.awesomevalorant.app', 'com.sexyval.app'])
edit('crates/core/src/moving.rs', ['pub const REPLACES: bool = false;', 'pub const REPLACES: bool = true;'])
edit('crates/app/src/general.rs', ['github.com/yoshik08/awesome-valorant/', 'github.com/yoshik08/sexyval/'])
edit('crates/app/src/recovery.rs', ['AwesomeValorant-{day}', 'SexyVal-{day}'])
edit('Cargo.toml', [/^version = "(.*)"$/m.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8'))[0], `version = "${VERSION}"`])
// Our own crates carry the version in the lock file too.
const lock = readFileSync(join(to, 'Cargo.lock'), 'utf8').replace(/(\nname = "(?:awesome-valorant|fake-val|sv-[a-z]+)"\r?\nversion = ")[^"]+/g, `$1${VERSION}`)
writeFileSync(join(to, 'Cargo.lock'), lock)
cpSync(join(root, 'editions/sexyval/CHANGELOG.md'), join(to, 'CHANGELOG.md'))
// SexyVal's mark: two bars and a slash through them, in the same 24 units.
const svg = ['stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 18 12 6l7 12M8.6 14h6.8"/>', 'stroke-width="4.6" stroke-linecap="round" stroke-linejoin="round"><path d="M2.8 2.7 21.2 21.2M11.2 5.2h9.3M3.6 18.7h9.1"/>']
edit('crates/app/src/shell.rs', svg)
edit('crates/app/src/general.rs', svg)
edit('crates/app/src/tray.rs', ['[[5.0, 18.0, 12.0, 6.0], [12.0, 6.0, 19.0, 18.0], [8.6, 14.0, 15.4, 14.0]]', '[[2.8, 2.7, 21.2, 21.2], [11.2, 5.2, 20.5, 5.2], [3.6, 18.7, 12.7, 18.7]]'], ['at(16, 11).0 < 60', 'at(16, 16).0 < 60'], ['- 1.6\n', '- 2.3\n'])
edit('tools/make-exe-icon.py', ['[(5, 18, 12, 6), (12, 6, 19, 18), (8.6, 14, 15.4, 14)]', '[(2.8, 2.7, 21.2, 21.2), (11.2, 5.2, 20.5, 5.2), (3.6, 18.7, 12.7, 18.7)]'], ['- 1.6\n', '- 2.3\n'])
execFileSync('python', ['tools/make-exe-icon.py', 'crates/app/windows/app.ico'], { cwd: to, stdio: 'inherit' })
// Then the name wherever the app says it.
for (const f of files.filter((f) => /\.(rs)$/.test(f))) {
  const s = readFileSync(join(to, f), 'utf8')
  const n = s.replaceAll('Awesome Valorant', 'SexyVal').replace(/AwesomeValorant(?=[A-Z-])/g, 'SexyVal4').replace(/"AwesomeValorant"/g, '"SexyVal"')
  if (n !== s) writeFileSync(join(to, f), n)
}
const left = files.filter((f) => /\.rs$/.test(f) && /Awesome ?Valorant/.test(readFileSync(join(to, f), 'utf8')))
if (left.length) throw new Error(`the old name is still in ${left}`)
console.log(`SexyVal ${VERSION}: ${to}`)
