<script setup lang="ts">
// Tài liệu REST API sinh từ /api/openapi.json của chính máy chủ đang chạy, gọi thử được bằng phiên hiện tại.
import { computed, reactive, ref, watch } from 'vue'
import { apiBase, request, session } from './api'
import { t } from './i18n'
import Load from './Load.vue'
import { copy } from './ui'
const p = defineProps<{ tags: string[] }>()
const q = ref(''), pick = ref(''), lang = ref('curl'), vals = reactive<any>({}), body = ref(''), out = ref<any>(null), busy = ref(false)
const names: Record<string, string> = { public: 'Công khai', auth: 'Đăng nhập', client: 'Khách hàng', admin: 'Quản trị', ai: 'Trợ lý AI' }
const all = (d: any) => Object.entries<any>(d.paths).flatMap(([path, o]) => Object.entries<any>(o).map(([m, v]) => ({ id: m + ' ' + path, m, path, ...v }))).filter(x => p.tags.includes(x.tags[0]))
const groups = (d: any) => { const l = all(d).filter(x => (x.path + x.summary).toLowerCase().includes(q.value.toLowerCase())), o: Record<string, any[]> = {}; for (const g of p.tags) { const m = l.filter(x => x.tags[0] === g); if (m.length) o[g] = m } return o }
const cur = (d: any) => { const l = all(d); return l.find(x => x.id === pick.value) || l.find(x => x.path.endsWith('/me')) || l[0] }
const ex = (o: any) => o?.requestBody?.content['application/json'].example
const url = (o: any) => { let u = o.path; const s = new URLSearchParams(); for (const x of o.parameters) { const v = vals[x.name]; if (x.in === 'path') u = u.replace(new RegExp(`\\{\\*?${x.name.replace(/[^\w]/g, '')}\\}`), v ? encodeURIComponent(v) : `{${x.name}}`); else if (x.in === 'query' && v) s.set(x.name, v) } return u + (s.size ? '?' + s : '') }
const host = computed(() => apiBase() || location.origin)
let last = ''
function sync(o: any) { if (o && last !== o.id) { last = o.id; body.value = ex(o) ? JSON.stringify(ex(o), null, 2) : ''; out.value = null; for (const k in vals) delete vals[k] } return '' }
watch(pick, () => document.getElementById('op')?.scrollIntoView({ block: 'nearest' }))
function code(o: any) {
  const u = host.value + url(o), has = !!ex(o), j = body.value.trim() || '{}', open = !o.security, M = o.m.toUpperCase()
  if (lang.value === 'curl') return `curl -X ${M} '${u}'${open ? '' : ` \\\n  -H "Authorization: Bearer $HCMP_KEY"`}${has ? ` \\\n  -H 'Content-Type: application/json' \\\n  -d '${j.replaceAll("'", "'\\''")}'` : ''}`
  if (lang.value === 'js') return `const r = await fetch('${u}', {\n  method: '${M}',\n  headers: { ${open ? '' : 'Authorization: `Bearer ${process.env.HCMP_KEY}`'}${has ? (open ? '' : ', ') + "'Content-Type': 'application/json'" : ''} },${has ? `\n  body: JSON.stringify(${j}),` : ''}\n})\nif (!r.ok) throw new Error((await r.json()).error.message)\nconst data = await r.json()`
  if (lang.value === 'python') return `import os, json, requests\n\nr = requests.request('${M}', '${u}',${open ? '' : `\n    headers={'Authorization': 'Bearer ' + os.environ['HCMP_KEY']},`}${has ? `\n    json=json.loads('''${j}'''),` : ''}\n    timeout=30)\nr.raise_for_status()\nprint(r.json())`
  return `<?php\n$c = curl_init('${u}');\ncurl_setopt_array($c, [\n    CURLOPT_CUSTOMREQUEST => '${M}',\n    CURLOPT_RETURNTRANSFER => true,\n    CURLOPT_HTTPHEADER => [${open ? '' : "'Authorization: Bearer ' . getenv('HCMP_KEY')"}${has ? (open ? '' : ', ') + "'Content-Type: application/json'" : ''}],${has ? `\n    CURLOPT_POSTFIELDS => <<<'JSON'\n${j}\nJSON,` : ''}\n]);\nprint_r(json_decode(curl_exec($c), true));`
}
async function send(o: any) {
  busy.value = true; const t0 = performance.now()
  try {
    const u = url(o); if (u.includes('{')) throw new Error(t('Điền đủ tham số trên đường dẫn trước.'))
    const r = await request(o.m.toUpperCase(), u, ex(o) ? JSON.parse(body.value || '{}') : undefined), x = await r.text()
    let s = x; try { s = JSON.stringify(JSON.parse(x), null, 2) } catch { /* không phải JSON */ }
    out.value = { ok: true, status: r.status, ms: performance.now() - t0, text: s.length > 60000 ? s.slice(0, 60000) + '\n…' : s }
  } catch (e: any) { out.value = { ok: false, status: e.status || '', ms: performance.now() - t0, text: e.message } }
  busy.value = false
}
</script>
<template>
  <Load v-slot="{ d }" url="/api/openapi.json"><div class="head"><div><h1>REST API</h1><p class="sub">{{ t('Phiên bản {v}. Mọi chức năng trên giao diện đều gọi được qua API này.', { v: d.info.version }) }}</p></div><a class="btn" :href="host + '/api/openapi.json'" target="_blank" rel="noopener">OpenAPI 3.1</a></div>
    <section class="panel pad stack" style="margin-bottom: 16px"><div class="apiq"><div><h3>{{ t('Xác thực') }}</h3><p>{{ t('Gửi khoá API trong tiêu đề') }} <code class="mono">Authorization: Bearer cmpk_…</code>. {{ t('Khoá tạo trong trang Tài khoản, chỉ có quyền bạn chọn và có thể giới hạn theo IP.') }}</p></div><div><h3>{{ t('Lỗi') }}</h3><p>{{ t('Trả mã HTTP kèm') }} <code class="mono">{"error":{"code","message"}}</code>. {{ t('Dựa vào code khi lập trình, message chỉ để hiển thị.') }}</p></div><div><h3>{{ t('Gửi lại an toàn') }}</h3><p>{{ t('Kèm tiêu đề') }} <code class="mono">Idempotency-Key</code> {{ t('cho lệnh POST. Gửi lại cùng khoá trong 24 giờ thì nhận kết quả lần đầu, không chạy hai lần.') }}</p></div><div><h3>{{ t('Giới hạn tốc độ') }}</h3><p>{{ t('Xem các tiêu đề') }} <code class="mono">ratelimit-*</code>. {{ t('Vượt mức nhận 429; chờ số giây trong') }} <code class="mono">retry-after</code>.</p></div><div><h3>Webhook</h3><p>{{ t('Kiểm tra chữ ký:') }} <code class="mono">X-CMP-Signature = HMAC-SHA256(secret, X-CMP-Timestamp + "." + body)</code>.</p></div></div></section>
    <div class="apigrid">{{ sync(cur(d)) }}<nav class="panel apinav" :aria-label="t('Danh sách lệnh API')"><input v-model="q" type="search" class="in" :placeholder="t('Tìm lệnh')" :aria-label="t('Tìm lệnh')" /><template v-for="(l, g) in groups(d)" :key="g"><div class="grp">{{ t(names[g] || String(g)) }} · {{ l.length }}</div><button v-for="o in l" :key="o.id" :class="{ on: cur(d).id === o.id }" @click="pick = o.id"><b class="mono" :data-m="o.m">{{ o.m === 'delete' ? 'DEL' : o.m.toUpperCase() }}</b><span>{{ o.summary }}<small class="mono">{{ o.path.replace('/api/', '') }}</small></span></button></template></nav>
      <section v-if="cur(d)" id="op" class="stack" style="min-width: 0"><div class="panel"><header><div style="min-width: 0"><h2>{{ cur(d).summary }}</h2><p class="mono small" style="overflow-wrap: anywhere"><b>{{ cur(d).m.toUpperCase() }}</b> {{ url(cur(d)) }}</p></div><button class="btn pri" :disabled="busy || (!!cur(d).security && !session.token)" @click="send(cur(d))">{{ busy ? t('Đang gọi…') : t('Gọi thử') }}</button></header><div class="pad stack"><p v-if="cur(d).description">{{ cur(d).description }}</p><p v-if="cur(d).m !== 'get'" class="note warn">{{ t('Gọi thử chạy trên dữ liệu thật của tài khoản đang đăng nhập.') }}</p>
            <div v-if="cur(d).parameters.some((x: any) => x.in !== 'header')" class="form"><div v-for="x in cur(d).parameters.filter((x: any) => x.in !== 'header')" :key="x.in + x.name" class="field"><label :for="'p-' + x.name"><span class="mono">{{ x.name }}</span><span v-if="x.required"> *</span></label><select v-if="x.schema.enum" :id="'p-' + x.name" v-model="vals[x.name]" class="in"><option v-for="e in x.schema.enum" :key="e">{{ e }}</option></select><input v-else :id="'p-' + x.name" v-model="vals[x.name]" class="in" /><span v-if="x.description" class="hint">{{ x.description }}</span></div></div>
            <div v-if="ex(cur(d))" class="field"><label for="apib">{{ t('Nội dung gửi (JSON)') }}</label><textarea id="apib" v-model="body" class="in mono" :rows="Math.min(18, body.split('\n').length + 1)" spellcheck="false" /></div></div></div>
        <div v-if="out" class="panel" role="status"><header><h3><span class="badge" :class="out.ok ? 'good' : 'bad'">{{ out.status || t('Lỗi') }}</span></h3><span class="mute small num">{{ Math.round(out.ms) }} ms</span></header><pre class="pre" style="border: 0; max-height: 420px">{{ out.text }}</pre></div>
        <div class="panel"><header><div class="tabs" style="margin: 0; border: 0"><button v-for="l in [['curl', 'cURL'], ['js', 'JavaScript'], ['python', 'Python'], ['php', 'PHP']]" :key="l[0]" :class="{ on: lang === l[0] }" @click="lang = l[0]">{{ l[1] }}</button></div><button class="btn sm" @click="copy(code(cur(d)))">{{ t('Sao chép') }}</button></header><pre class="pre" style="border: 0">{{ code(cur(d)) }}</pre></div>
        <div v-if="cur(d).responses['200'].content" class="panel"><header><h3>{{ t('Ví dụ kết quả') }}</h3></header><pre class="pre" style="border: 0">{{ JSON.stringify(cur(d).responses['200'].content['application/json'].example, null, 2) }}</pre></div></section></div></Load>
</template>
<style>
.apigrid { display: grid; gap: 16px; align-items: start } @media (min-width: 980px) { .apigrid { grid-template-columns: 330px minmax(0, 1fr) } .apinav { position: sticky; top: 70px } }
.apiq { display: grid; gap: 16px 24px; grid-template-columns: repeat(auto-fit, minmax(min(280px, 100%), 1fr)) } .apiq code { font-size: 12.5px; overflow-wrap: anywhere }
.apinav { padding: 10px; max-height: 74vh; overflow: auto } .apinav .grp { padding: 14px 8px 4px; font-size: 12.5px; font-weight: 600; color: var(--ink-3, var(--ink-2)) }
.apinav button { display: flex; gap: 10px; width: 100%; border: 0; background: none; color: var(--ink); text-align: left; padding: 6px 8px; border-radius: 6px; cursor: pointer; font: inherit } .apinav button:hover { background: var(--mute-bg) } .apinav button.on { background: var(--tint) }
.apinav b { width: 38px; font-size: 11px; padding-top: 3px; color: var(--ink-2) } .apinav b[data-m='get'] { color: var(--good) } .apinav b[data-m='delete'] { color: var(--bad) } .apinav b[data-m='post'], .apinav b[data-m='put'] { color: var(--accent) }
.apinav span { min-width: 0 } .apinav small { display: block; color: var(--ink-2); font-size: 11.5px; overflow-wrap: anywhere }
</style>
