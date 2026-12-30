<script setup lang="ts">
// Biểu mẫu sinh từ khai báo tài nguyên; module được chọn quyết định các trường cấu hình riêng.
import { computed, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import { api, session, siteUrl } from '@shared/api'
import Badge from '@shared/Badge.vue'
import Field from '@shared/Field.vue'
import { time, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import { ask, copy, run, toast } from '@shared/ui'
import { can, link, meta, res } from '../state'
import ServerTools from '../ServerTools.vue'
const route = useRoute(), router = useRouter(), name = String(route.params.name), id = String(route.params.id), isNew = id === 'new', r = computed(() => res(name))
const v = reactive<any>({}), ready = ref(isNew), err = ref(''), busy = ref(false), sub = reactive<any>({}), raw = ref<any>(null)
let base = ''
const snap = () => JSON.stringify([v, sub])
const kinds = computed<any[]>(() => (name === 'gateways' ? meta.mods.gateways : name === 'registrars' ? meta.mods.registrars : meta.mods.modules))
const mod = computed(() => kinds.value.find(m => m.id === v.module))
/** Cột chứa cấu hình riêng của module. */
const cfgKey = computed(() => (name === 'products' ? 'module_config' : ['servers', 'gateways', 'registrars'].includes(name) ? 'config' : ''))
const subFields = computed(() => (mod.value ? (name === 'products' ? mod.value.product_fields : mod.value.server_fields) || [] : []))
const defaults: Record<string, any> = { enabled: true, active: true, verify_tls: true, published: true, taxable: true, reseller_visible: true, pay_as_you_go: true }
async function load() {
  try { if (!isNew) { const x = await api.get(`/api/admin/r/${name}/${encodeURIComponent(id)}`); raw.value = x; Object.assign(v, x) } else { for (const c of r.value.cols) { if (c.type === 'bool') v[c.key] = defaults[c.key] ?? false; else if (route.query[c.key]) v[c.key] = c.type === 'ref' ? Number(route.query[c.key]) : route.query[c.key] } if (name === 'products') { v.type = 'service'; v.auto_setup = 'payment'; v.pricing = {} } if (name === 'ai_providers') { v.formats = ['chat']; v.auth = 'bearer' } if (['ai_models', 'gateways', 'promotions', 'vouchers'].includes(name) && r.value.cols.some((c: any) => c.key === 'currency')) v.currency = 'VND' } } catch (e: any) { err.value = e.message; return }
  fill(); ready.value = true; base = snap()
}
function fill() { for (const k in sub) delete sub[k]; const c = v[cfgKey.value] || {}; for (const f of subFields.value) { let x = c[f.key] ?? f.default; if (f.type === 'bool') x = x === true || x === 'true' || x === 1; sub[f.key] = x === '••••' ? '' : x } }
if (r.value) load()
watch(() => v.module, (n, o) => { if (!ready.value || n === o) return; fill(); if (isNew && name === 'gateways' && n) { v.name ||= mod.value?.name; v.code ||= n; v.currencies ||= mod.value?.currencies } })
const readonly = computed(() => !(isNew ? r.value.create : r.value.update) || !can(r.value.perm + '.write'))
const cols = computed(() => r.value.cols.filter((c: any) => c.key !== (subFields.value.length ? cfgKey.value : '') && c.type !== 'readonly' && !(isNew && c.type === 'readonly')))
const shape = (c: any) => ({ ...c, set: c.type === 'secret' && raw.value?.[c.key + '_set'], required: c.required && !(c.type === 'secret' && raw.value?.[c.key + '_set']), options: c.type === 'module' ? kinds.value.map(m => ({ value: m.id, label: m.name })) : c.options, type: c.type === 'json' && ['features'].includes(c.key) ? 'lines' : c.type })
const lines = (k: string) => (v[k] || []).join('\n')
async function save() {
  busy.value = true; const b: any = {}
  for (const c of cols.value) { if (c.type === 'secret') { if (v[c.key]) b[c.key] = v[c.key]; continue } if (isNew ? v[c.key] !== undefined && v[c.key] !== null : JSON.stringify(v[c.key] ?? null) !== JSON.stringify(raw.value[c.key] ?? null)) b[c.key] = v[c.key] ?? null }
  if (subFields.value.length) { const old = raw.value?.[cfgKey.value] || {}, o: any = { ...old }; for (const f of subFields.value) { const x = sub[f.key]; if (old[f.key] === '••••' && (x === '' || x == null)) o[f.key] = '••••'; else if (x === '' || x == null) delete o[f.key]; else o[f.key] = typeof x === 'number' ? String(x) : x } if (isNew || JSON.stringify(o) !== JSON.stringify(old)) b[cfgKey.value] = o }
  if (!Object.keys(b).length) { busy.value = false; return toast('Chưa có gì thay đổi') }
  const x = await run(() => (isNew ? api.post(`/api/admin/r/${name}`, b) : api.put(`/api/admin/r/${name}/${encodeURIComponent(id)}`, b)), 'Đã lưu'); busy.value = false
  if (!x) return
  base = snap(); if (isNew) router.replace(link(name, x.id ?? x.code)); else { for (const k in v) delete v[k]; await load() }
}
async function drop() { if (!(await ask({ title: t('Xoá bản ghi này?'), text: String(v.name || v.title || v.code || '#' + id), danger: true, ok: t('Xoá') }))) return; if (await run(() => api.del(`/api/admin/r/${name}/${encodeURIComponent(id)}`), 'Đã xoá')) { base = snap(); router.push('/r/' + name) } }
onBeforeRouteLeave(async () => { if (!ready.value || readonly.value || snap() === base) return true; return !!(await ask({ title: t('Bỏ các thay đổi chưa lưu?'), ok: t('Bỏ thay đổi'), danger: true })) })
const webhook = computed(() => `${session.me?.api_url || siteUrl()}/api/webhooks/pay/${v.code}`)
const info = computed(() => (raw.value ? r.value.cols.filter((c: any) => c.type === 'readonly' && raw.value[c.key] != null) : []))
const show = (c: any) => { const x = raw.value[c.key]; return /_at$/.test(c.key) || /T\d\d:/.test(String(x)) ? time(x) : typeof x === 'object' ? JSON.stringify(x) : String(x) }
async function pw() { const x = await ask({ title: t('Đặt mật khẩu mới'), fields: [{ key: 'password', label: 'Mật khẩu mới', type: 'password', required: true, help: 'Ít nhất 10 ký tự.' }, { key: 'reset_totp', label: 'Tắt luôn xác thực hai lớp', type: 'bool' }] }); if (x) run(() => api.post(`/api/admin/staff/${id}/password`, x), 'Đã đặt mật khẩu') }
async function domOp(o: string) { let b: any = {}; if (o === 'nameservers') { b = await ask({ title: 'Nameserver', value: { nameservers: raw.value.nameservers }, fields: [{ key: 'nameservers', label: 'Nameserver', type: 'tags', wide: true }] }); if (!b) return } const x = await run(() => api.post(`/api/admin/domains/${id}/op/${o}`, b), 'Đã gửi lệnh'); if (x?.invoice_id) router.push('/invoices/' + x.invoice_id) }
const act = async (u: string, ok: string) => { if (await run(() => api.post(u), ok)) load() }
</script>
<template>
  <p v-if="!r" class="empty">{{ t('Không có mục này hoặc bạn không có quyền xem.') }}</p><p v-else-if="err" class="panel empty">{{ err }}</p><div v-else-if="!ready" class="skel" />
  <template v-else><div class="head"><div><RouterLink :to="'/r/' + name" class="small">{{ t(r.label) }}</RouterLink><h1>{{ isNew ? t('Thêm mới') : v.name || v.title || v.number || v.code || v.email || v.address || '#' + id }}</h1></div><div class="row">
      <button v-if="name === 'staff' && !isNew" class="btn" @click="pw">{{ t('Đặt mật khẩu') }}</button><button v-if="name === 'quotes' && !isNew && v.status === 'draft'" class="btn pri" @click="act(`/api/admin/quotes/${id}/send`, 'Đã gửi báo giá')">{{ t('Gửi cho khách') }}</button><button v-if="name === 'incidents' && !isNew" class="btn" @click="act(`/api/admin/incidents/${id}/notify`, 'Đã báo khách bị ảnh hưởng')">{{ t('Báo khách bị ảnh hưởng') }}</button><RouterLink v-if="name === 'ai_providers' && !isNew" :to="'/ai-sync/' + id" class="btn">{{ t('Lấy danh sách mô hình') }}</RouterLink>
      <template v-if="name === 'domains' && !isNew"><button v-for="o in ['register', 'renew', 'sync', 'lock', 'unlock', 'nameservers']" :key="o" class="btn sm" @click="domOp(o)">{{ ({ register: t('Đặt với nhà đăng ký'), renew: t('Gia hạn'), sync: t('Đồng bộ'), lock: t('Khoá'), unlock: t('Mở khoá'), nameservers: 'Nameserver' } as any)[o] }}</button></template>
      <button v-if="r.delete && !isNew && can(r.perm + '.write')" class="btn danger" @click="drop">{{ t('Xoá') }}</button><button v-if="!readonly" class="btn pri" :disabled="busy" @click="save">{{ t('Lưu') }}</button></div></div>
    <ServerTools v-if="name === 'servers' && !isNew" :id="id" :s="raw" />
    <form class="stack" @submit.prevent="save"><fieldset :disabled="readonly" class="panel pad form" style="margin: 0; border: 1px solid var(--line)"><template v-for="c in cols" :key="c.key"><div v-if="shape(c).type === 'lines'" class="field wide"><label :for="'l-' + c.key">{{ t('Điểm nổi bật, mỗi dòng một ý') }}</label><textarea :id="'l-' + c.key" class="in" rows="5" :value="lines(c.key)" @change="v[c.key] = ($event.target as any).value.split('\n').map((x: string) => x.trim()).filter(Boolean)" /></div><Field v-else v-model="v[c.key]" :f="shape(c)" /></template></fieldset>
      <fieldset v-if="mod" :disabled="readonly" class="panel" style="margin: 0; padding: 0"><header><h2>{{ mod.name }}</h2><span class="badge" :class="mod.stage === 'stable' ? 'good' : 'warn'">{{ mod.stage === 'stable' ? t('Ổn định') : t('Chưa kiểm chứng với hệ thống thật') }}</span></header><div class="pad stack"><p v-if="mod.description" class="mute">{{ mod.description }}</p><p v-if="mod.docs" class="small"><a :href="mod.docs" target="_blank" rel="noopener noreferrer">{{ t('Tài liệu của nhà cung cấp') }}</a></p><div v-if="subFields.length" class="form"><Field v-for="f in subFields" :key="v.module + f.key" v-model="sub[f.key]" :f="{ ...f, set: raw?.[cfgKey]?.[f.key] === '••••', required: f.required && raw?.[cfgKey]?.[f.key] !== '••••' }" /></div><p v-else class="mute">{{ t('Module này không cần cấu hình thêm.') }}</p>
        <p v-if="name === 'gateways' && !isNew" class="small">{{ t('Địa chỉ webhook khai báo ở phía cổng:') }} <a href="#" class="mono" @click.prevent="copy(webhook)">{{ webhook }}</a></p></div></fieldset>
      <dl v-if="info.length" class="panel pad kv" style="margin: 0"><template v-for="c in info" :key="c.key"><dt>{{ t(c.label) }}</dt><dd><Badge v-if="c.key === 'status'" :v="raw[c.key]" /><template v-else>{{ show(c) }}</template></dd></template></dl></form></template>
</template>
