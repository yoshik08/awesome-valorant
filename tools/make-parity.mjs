// Writes PARITY.md's rows from SexyVal 3.0.1's own source (one-off: from here on the file is kept by hand).
//   node tools/make-parity.mjs > PARITY.rows.md
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, relative, resolve } from 'node:path'

const ref = resolve('.ref/sexyval-3.0.1')
const ts = createRequire(join(ref, 'package.json'))('typescript')
const src = join(ref, 'renderer/src')
const walk = (d) => readdirSync(d).flatMap((f) => { const p = join(d, f); return statSync(p).isDirectory() ? walk(p) : p.endsWith('.tsx') ? [p] : [] })
const rel = (f) => relative(ref, f).replace(/\\/g, '/')
const isPhone = (f) => /\/mobile\//.test(rel(f))
const files = walk(src).filter((f) => !isPhone(f) && !/\.test\.tsx$/.test(f) && !/shell\/MobileShell/.test(rel(f)))
const SAY = new Set(['label', 'title', 'hint', 'aria-label', 'placeholder', 'note', 'text', 'alt', 'empty', 'confirm', 'message', 'body', 'heading', 'tip', 'desc', 'description'])
const clean = (s) => s.replace(/\s+/g, ' ').replace(/\|/g, '/').trim()

/** The words inside a node, `…` where they are computed. */
function words(n, depth = 0) {
  if (!n || depth > 14) return ''
  if (ts.isJsxText(n)) return n.text
  if (ts.isStringLiteralLike(n)) return n.text
  if (ts.isTemplateExpression(n)) return n.head.text + n.templateSpans.map((s) => '…' + s.literal.text).join('')
  if (ts.isJsxExpression(n)) return words(n.expression, depth + 1) || (n.expression ? '…' : '')
  if (ts.isConditionalExpression(n)) return [words(n.whenTrue, depth + 1), words(n.whenFalse, depth + 1)].filter((w) => w && w !== '…').join(' / ') || '…'
  if (ts.isBinaryExpression(n)) return words(n.right, depth + 1)
  if (ts.isParenthesizedExpression(n)) return words(n.expression, depth + 1)
  if (ts.isJsxElement(n)) return n.children.map((c) => words(c, depth + 1)).join(' ')
  if (ts.isJsxFragment(n)) return n.children.map((c) => words(c, depth + 1)).join(' ')
  return ''
}

const out = []
let rows = 0
for (const f of files.sort()) {
  const sf = ts.createSourceFile(f, readFileSync(f, 'utf8'), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX)
  const name = rel(f).replace('renderer/src/', '').replace('.tsx', '')
  const seen = new Set()
  const list = []
  const add = (n, kind, text, phone) => {
    text = clean(text).slice(0, 170)
    const key = kind + text + phone
    if ((!text || text === '…') && kind !== 'control') return
    if (seen.has(key)) return
    seen.add(key)
    list.push({ line: sf.getLineAndCharacterOfPosition(n.getStart()).line + 1, kind, text: text || '(icon or computed)', phone })
  }
  const visit = (n, phone, part) => {
    if ((ts.isFunctionDeclaration(n) || ts.isVariableDeclaration(n)) && n.name && ts.isIdentifier(n.name) && /^[A-Z]/.test(n.name.text)) part = n.name.text
    if (ts.isConditionalExpression(n) && /\bonPhone\b/.test(n.condition.getText())) {
      const not = /!\s*onPhone/.test(n.condition.getText())
      visit(n.whenTrue, not ? phone : true, part); visit(n.whenFalse, not ? true : phone, part)
      return
    }
    if (ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken && /(^|[^!\w])onPhone\b/.test(n.left.getText()) && !/!\s*onPhone/.test(n.left.getText())) { visit(n.right, true, part); return }
    if (ts.isIfStatement(n) && /\bonPhone\b|windowClass !== 'expanded'/.test(n.expression.getText()) && !/!\s*onPhone/.test(n.expression.getText())) { visit(n.thenStatement, true, part); if (n.elseStatement) visit(n.elseStatement, phone, part); return }
    if (ts.isJsxElement(n) || ts.isJsxSelfClosingElement(n)) {
      const o = ts.isJsxElement(n) ? n.openingElement : n
      const tag = o.tagName.getText()
      const at = Object.fromEntries(o.attributes.properties.filter((a) => ts.isJsxAttribute(a)).map((a) => [a.name.getText(), a.initializer]))
      const said = Object.entries(at).filter(([k]) => SAY.has(k)).map(([, v]) => (v ? words(v) : '')).filter((w) => clean(w) && clean(w) !== '…')
      const inner = ts.isJsxElement(n) ? n.children.map((c) => words(c)).join(' ') : ''
      const acts = Object.keys(at).filter((k) => /^on[A-Z]/.test(k) && !/^on(Mouse|Pointer|Load|Error|Scroll|Animation|Transition|Focus|Blur|Touch|Resize)/.test(k))
      const kind = /^h[1-4]$/.test(tag) ? 'heading' : acts.length ? 'control' : /Modal|Dialog|Confirm|Popover|Menu|Sheet|Drawer/.test(tag) ? 'dialog' : /Empty|Note|Error|Warn|Alert/.test(tag) ? 'state' : /^[A-Z]/.test(tag) && said.length ? 'part' : null
      if (kind) add(n, kind, `${/^[a-z]/.test(tag) ? '' : tag + ': '}${said.join(' · ') || inner}`, phone)
    }
    ts.forEachChild(n, (c) => visit(c, phone, part))
  }
  visit(sf, false, '')
  if (!list.length) continue
  const id = name.replace(/^(screens|components|lib)\//, '').replace(/\W/g, '')
  out.push(`\n### ${name}\n\n| ID | Line | What | Text | Status | Tested |\n| --- | --- | --- | --- | --- | --- |`)
  list.forEach((r, i) => out.push(`| ${id}-${i + 1} | ${r.line} | ${r.kind} | ${r.text} | ${r.phone ? 'Android only' : 'missing'} | |`))
  rows += list.length
}
console.log(out.join('\n'))
console.error(`${rows} rows from ${files.length} files`)
