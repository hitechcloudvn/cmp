<script setup lang="ts">
import { computed, ref } from 'vue'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { num, time } from '@shared/fmt'
import { t } from '@shared/i18n'
import { ask, run } from '@shared/ui'
import { meta } from './state'
const p = defineProps<{ id: string; s: any }>()
const out = ref<any>(null), name = ref(''), busy = ref(''), msg = ref<any>(null)
const mod = computed(() => meta.mods.modules.find((m: any) => m.id === p.s.module))
const ops: Record<string, string> = { inventory: 'Máy và tài khoản đang có', nodes: 'Các node', templates: 'Mẫu hệ điều hành', plans: 'Gói trên máy chủ', zones: 'Vùng DNS', host_metrics: 'Tải của máy' }
async function test() { busy.value = 'test'; try { const r = await api.post(`/api/admin/servers/${p.id}/test`); msg.value = { ok: true, t: r.text || r.view?.text || t('Kết nối được') } } catch (e: any) { msg.value = { ok: false, t: e.message } } busy.value = '' }
async function call(o: string) { busy.value = o; const r = await run(() => api.post(`/api/admin/servers/${p.id}/call/${o}`)); busy.value = ''; if (r) { out.value = r; name.value = o } }
const rows = computed(() => (Array.isArray(out.value) ? out.value : Object.values(out.value || {}).find(Array.isArray)) as any[] | undefined)
const cols = computed(() => [...new Set((rows.value || []).flatMap((x: any) => (typeof x === 'object' ? Object.keys(x) : ['value'])))].slice(0, 9))
async function take(x: any) {
  const v = await ask({ title: t('Đưa {x} vào quản lý', { x: x.name || x.remote_id }), wide: true, text: t('Không tạo hay đổi gì trên máy chủ, chỉ ghi nhận để tính phí và quản lý.'), value: { name: x.name, cycle: 'monthly', username: x.username }, fields: [{ key: 'client_id', label: 'Khách hàng', type: 'ref', refers: 'clients', required: true }, { key: 'product_id', label: 'Sản phẩm', type: 'ref', refers: 'products', required: true }, { key: 'name', label: 'Tên dịch vụ' }, { key: 'cycle', label: 'Chu kỳ', type: 'select', required: true, options: ['monthly', 'quarterly', 'semiannually', 'annually'] }, { key: 'amount', label: 'Giá mỗi kỳ (trống: theo bảng giá)', type: 'money' }, { key: 'username', label: 'Tên đăng nhập' }] })
  if (v && (await run(() => api.post(`/api/admin/servers/${p.id}/import`, { ...v, remote_id: x.remote_id, ips: x.ips || (x.ip ? [x.ip] : []) }), 'Đã nhập'))) call('inventory')
}
</script>
<template><section class="panel" style="margin-bottom: 16px"><header><div class="row"><Badge :v="s.status || 'unknown'" /><span class="mute small">{{ t('Kiểm tra lúc') }} {{ time(s.last_check_at) }}</span><span v-for="k in ['cpu', 'ram', 'disk'].filter(k => s.metrics?.[k] != null)" :key="k" class="small num">{{ k.toUpperCase() }} {{ num(s.metrics[k], 0) }}%</span></div><div class="row"><button class="btn sm pri" :disabled="!!busy" @click="test">{{ t('Kiểm tra kết nối') }}</button><button v-for="o in Object.keys(ops).filter(o => mod?.ops.includes(o))" :key="o" class="btn sm" :disabled="!!busy" @click="call(o)">{{ t(ops[o]) }}</button></div></header>
  <p v-if="s.status_detail" class="pad small">{{ s.status_detail }}</p><div v-if="msg" class="note" :class="{ bad: !msg.ok }" style="margin: 12px">{{ msg.t }}</div>
  <div v-if="out" class="tw" style="max-height: 460px; overflow: auto"><table v-if="rows"><thead><tr><th v-for="c in cols" :key="c">{{ c }}</th><th v-if="name === 'inventory'" /></tr></thead><tbody><tr v-for="(x, i) in rows" :key="i"><td v-for="c in cols" :key="c">{{ typeof x === 'object' ? (typeof x[c] === 'object' ? JSON.stringify(x[c]) : x[c]) : x }}</td><td v-if="name === 'inventory'" class="r"><span v-if="x.managed" class="mute">{{ t('Đã quản lý') }}</span><button v-else class="btn sm" @click="take(x)">{{ t('Nhập vào CMP') }}</button></td></tr></tbody></table><pre v-else class="pre" style="border: 0">{{ JSON.stringify(out, null, 2) }}</pre></div></section></template>
