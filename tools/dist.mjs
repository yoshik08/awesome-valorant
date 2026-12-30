// The release version and its installer, into scratch/dist. Publishes nothing.
//   node tools/dist.mjs [makensis.exe]
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const nsis = process.argv[2] ?? [join(process.env.LOCALAPPDATA ?? '', 'electron-builder/Cache/nsis/nsis-3.0.4.1/Bin/makensis.exe'), 'C:/Program Files (x86)/NSIS/makensis.exe'].find(existsSync)
if (!nsis) throw new Error('makensis.exe not found: give its path')
execFileSync('cargo', ['build', '--locked', '--release', '-p', 'awesome-valorant'], { cwd: root, stdio: 'inherit' })
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 }))
const version = meta.packages.find((p) => p.name === 'awesome-valorant').version
const out = join(root, 'scratch/dist')
mkdirSync(out, { recursive: true })
const name = `AwesomeValorant-Setup-${version}.exe`
execFileSync(nsis, ['/V2', `/DVERSION=${version}`, `/DEXE=${join(root, 'target/release/awesome-valorant.exe')}`, `/DOUT=${join(out, name)}`, 'installer.nsi'], { cwd: join(root, 'installer'), stdio: 'inherit' })
// What the updater of either app reads: the file's name, size and checksum.
const sha512 = createHash('sha512').update(readFileSync(join(out, name))).digest('base64')
const size = statSync(join(out, name)).size
writeFileSync(join(out, 'latest.yml'), `version: ${version}\nfiles:\n  - url: ${name}\n    sha512: ${sha512}\n    size: ${size}\npath: ${name}\nsha512: ${sha512}\nreleaseDate: '${new Date().toISOString()}'\n`)
console.log(`${name}: ${(size / 1048576).toFixed(1)} MB`)
