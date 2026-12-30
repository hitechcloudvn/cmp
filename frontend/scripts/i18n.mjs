// Kiểm tra bản dịch: mọi chuỗi tiếng Việt trong giao diện phải có trong shared/src/en.json.
// node scripts/i18n.mjs          báo lỗi nếu thiếu
// node scripts/i18n.mjs --list   in các chuỗi còn thiếu
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
const vi = /[àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ]/i
const walk = d => readdirSync(d).flatMap(f => { const p = join(d, f); return statSync(p).isDirectory() ? walk(p) : /\.(vue|ts)$/.test(f) ? [p] : [] })
const need = new Set(), plain = []
for (const f of ['shared/src', 'admin/src', 'portal/src'].flatMap(walk)) {
  const s = readFileSync(f, 'utf8').replace(/<!--[\s\S]*?-->/g, '').replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|\s)\/\/ .*$/gm, '')
  for (const m of s.matchAll(/\bt\(\s*'((?:[^'\\]|\\.)*)'/g)) need.add(m[1].replaceAll("\\'", "'").replaceAll('&quot;', '"'))
  for (const m of s.matchAll(/'((?:[^'\\\n]|\\.)*)'/g)) if (vi.test(m[1])) need.add(m[1].replaceAll("\\'", "'").replaceAll('&quot;', '"'))
  // Chữ viết thẳng trong template mà không qua t() thì không dịch được.
  const tpl = s.match(/<template>[\s\S]*<\/template>/)?.[0] || ''
  for (const m of tpl.matchAll(/>([^<>{}]+)</g)) if (vi.test(m[1]) && !/[=;()]/.test(m[1])) plain.push(f + ': ' + m[1].trim())
}
const en = JSON.parse(readFileSync('shared/src/en.json', 'utf8')), miss = [...need].filter(x => !(x in en)), dead = Object.keys(en).filter(x => !need.has(x) && !x.startsWith('~'))
const bad = Object.entries(en).filter(([k, v]) => [...k.matchAll(/\{(\w+)\}/g)].some(m => !v.includes(m[0]))).map(x => x[0])
if (process.argv.includes('--list')) { console.log(miss.join('\n')); process.exit() }
for (const [n, l] of [['thiếu bản dịch', miss], ['chữ không qua t()', plain], ['mất tham số', bad]]) if (l.length) console.error(`${l.length} ${n}:\n  ` + l.slice(0, 40).join('\n  '))
console.log(`${need.size} chuỗi, ${miss.length} thiếu, ${dead.length} thừa`)
process.exit(miss.length || plain.length || bad.length ? 1 : 0)
