// The release version and its installer, into scratch/dist. Publishes nothing.
//   node tools/dist.mjs [sexyval]     sexyval: SexyVal 4 instead (tools/edition.mjs)
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const home = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const sexyval = process.argv[2] === 'sexyval'
const root = sexyval ? join(home, 'scratch/sexyval') : home
// KEEP_EDITION: it was just made, and something else is reading it.
if (sexyval && !process.env.KEEP_EDITION) execFileSync(process.execPath, [join(home, 'tools/edition.mjs')], { stdio: 'inherit' })
const nsis = [process.env.MAKENSIS, join(process.env.LOCALAPPDATA ?? '', 'electron-builder/Cache/nsis/nsis-3.0.4.1/Bin/makensis.exe'), 'C:/Program Files (x86)/NSIS/makensis.exe'].find((f) => f && existsSync(f))
if (!nsis) throw new Error('makensis.exe not found: give its path in MAKENSIS')
const target = join(home, 'target')
execFileSync('cargo', ['build', '--locked', '--release', '-p', 'awesome-valorant', '--target-dir', target], { cwd: root, stdio: 'inherit' })
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 }))
const version = meta.packages.find((p) => p.name === 'awesome-valorant').version
const out = join(home, 'scratch/dist', sexyval ? 'sexyval' : 'awesome')
mkdirSync(out, { recursive: true })
const name = `${sexyval ? 'SexyVal' : 'AwesomeValorant'}-Setup-${version}.exe`
execFileSync(nsis, ['/V2', ...(sexyval ? ['/DSEXYVAL'] : []), `/DVERSION=${version}`, `/DEXE=${join(target, 'release/awesome-valorant.exe')}`, `/DOUT=${join(out, name)}`, 'installer.nsi'], { cwd: join(root, 'installer'), stdio: 'inherit' })
// A copy for people who install nothing. It can't update itself.
if (sexyval) copyFileSync(join(target, 'release/awesome-valorant.exe'), join(out, `SexyVal-Portable-${version}.exe`))
// What the updater of either app reads: the file's name, size and checksum.
const sha512 = createHash('sha512').update(readFileSync(join(out, name))).digest('base64')
const size = statSync(join(out, name)).size
writeFileSync(join(out, 'latest.yml'), `version: ${version}\nfiles:\n  - url: ${name}\n    sha512: ${sha512}\n    size: ${size}\npath: ${name}\nsha512: ${sha512}\nreleaseDate: '${new Date().toISOString()}'\n`)
console.log(`${name}: ${(size / 1048576).toFixed(1)} MB`)
