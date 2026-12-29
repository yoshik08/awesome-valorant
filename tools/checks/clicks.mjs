// Every control of the phase 1 screens that hadn't been pressed in a run yet.
import { spawnSync } from 'node:child_process'
const groups = {
  collection: ['go store', 'settled store', 'go collection', 'wait 600', 'click 665 211', 'wait 300', 'shot c-filters', 'key escape', 'wait 200', 'shot c-filters-closed', 'click 778 211', 'wait 300', 'shot c-weapon', 'key escape', 'click 912 211', 'wait 300', 'shot c-theme', 'key escape', 'click 1047 211', 'wait 300', 'shot c-sort', 'key escape', 'click 358 211', 'wait 500', 'shot c-owned', 'click 380 163', 'wait 1500', 'shot c-buddies', 'click 524 163', 'wait 1500', 'shot c-cards', 'click 588 163', 'wait 700', 'shot c-titles', 'click 312 163', 'wait 400', 'click 760 163', 'key z', 'key q', 'key x', 'wait 500', 'shot c-nothing'],
  sheet: ['go store', 'settled store', 'click 500 316', 'wait 1500', 'shot s-from-store', 'click 1000 358', 'wait 1500', 'shot s-level1', 'click 982 590', 'wait 1200', 'shot s-variant', 'click 1194 317', 'wait 2500', 'shot s-playall', 'key space', 'wait 500', 'shot s-space', 'key escape', 'wait 400', 'shot s-closed', 'key ctrl-1', 'wait 300', 'shot s-ctrl1', 'key ctrl-3', 'wait 500', 'shot s-ctrl3'],
  settings: ['go store', 'settled store', 'go settings:accounts', 'wait 500', 'shot a-accounts', 'click 1030 584', 'wait 400', 'shot a-remove', 'click 700 446', 'wait 400', 'shot a-cancelled', 'go settings:network', 'consent', 'turn-on', 'wait 1500', 'click 330 400', 'key 7', 'key 3', 'key backspace', 'key 1', 'wait 200', 'shot a-pin-typed', 'key 0', 'key 9', 'wait 1000', 'shot a-pin-started', 'turn-off', 'confirm', 'wait 800', 'account'],
}
const extra = { settings: ['--data', 'scratch/signin', '--no-client'], collection: ['--data', 'scratch/sheet'], sheet: ['--data', 'scratch/run'] }
for (const g of process.argv.slice(2)) {
  const r = spawnSync('node', ['tools/run.mjs', '--exe', 'target/fast/awesome-valorant.exe', ...extra[g], ...groups[g]], { encoding: 'utf8' })
  console.log(g, r.status, (r.stderr + r.stdout).split('\n').filter((l) => /shots|panick|\[val\]/.test(l)).join('\n'))
}
