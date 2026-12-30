<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { useRoute } from 'vue-router'
import { api, session } from '@shared/api'
import Field from '@shared/Field.vue'
import { day, time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import Pair from '@shared/Pair.vue'
import Security from '@shared/Security.vue'
import { ask, copy, run } from '@shared/ui'
import Alerts from '../Alerts.vue'
import { cfg, loadMe } from '../state'
import Webhooks from '../Webhooks.vue'
const route = useRoute(), tab = computed(() => String(route.params.tab || 'profile')), box = ref<any>(null), fresh = ref('')
const own = computed(() => !session.me?.contact_id)
const tabs = computed(() => [['profile', 'Hồ sơ'], ['security', 'Bảo mật'], ['ssh', 'Khoá SSH'], ...(own.value ? [['contacts', 'Liên hệ phụ'], ['api', 'Khoá API'], ['webhooks', 'Webhook'], ['alerts', 'Nhận tin']] : []), ['activity', 'Nhật ký']])
const f = reactive<any>({ ...session.me })
const fields = [['last_name', 'Họ và tên đệm'], ['first_name', 'Tên', 1], ['company', 'Công ty'], ['tax_id', 'Mã số thuế'], ['phone', 'Điện thoại'], ['id_number', 'Số định danh'], ['address', 'Địa chỉ', 0, 1], ['city', 'Tỉnh/thành'], ['state', 'Bang/vùng'], ['postcode', 'Mã bưu chính'], ['country', 'Mã quốc gia']].map(x => ({ key: x[0] as string, label: x[1], required: !!x[2], wide: !!x[3] }))
const scopes = [['services', 'Dịch vụ'], ['domains', 'Tên miền'], ['orders', 'Đặt hàng'], ['billing', 'Hoá đơn và ví'], ['tickets', 'Hỗ trợ'], ['account', 'Tài khoản'], ['ai', 'AI Gateway']]
async function save() { if (await run(() => api.put('/api/client/me', f), 'Đã lưu')) loadMe() }
const scopeF = scopes.map(s => ({ key: 's_' + s[0], label: s[1], type: 'bool' })), picked = (v: any) => scopes.map(s => s[0]).filter(k => v['s_' + k])
async function addSsh() { const v = await ask({ title: t('Thêm khoá SSH'), fields: [{ key: 'name', label: 'Tên', required: true }, { key: 'public_key', label: 'Khoá công khai', type: 'textarea', required: true, placeholder: 'ssh-ed25519 AAAA…' }] }); if (v && (await run(() => api.post('/api/client/ssh-keys', v), 'Đã thêm'))) box.value.reload() }
async function addContact() { const v = await ask({ title: t('Thêm liên hệ phụ'), text: t('Người này đăng nhập bằng email và mật khẩu riêng, chỉ thấy phần bạn cho phép.'), wide: true, fields: [{ key: 'name', label: 'Tên', required: true }, { key: 'email', label: 'Email', type: 'email', required: true }, { key: 'phone', label: 'Điện thoại' }, { key: 'password', label: 'Mật khẩu', type: 'password', required: true, help: 'Ít nhất 10 ký tự.' }, ...scopeF] }); if (v && (await run(() => api.post('/api/client/contacts', { ...v, permissions: picked(v) }), 'Đã thêm'))) box.value.reload() }
async function addApi() { const v = await ask({ title: t('Tạo khoá API'), wide: true, fields: [{ key: 'name', label: 'Tên', required: true }, { key: 'days', label: 'Hết hạn sau (ngày)', type: 'number', help: 'Trống là không hết hạn.' }, { key: 'ip_allow', label: 'Chỉ nhận từ IP', type: 'tags' }, ...scopeF] }); if (!v) return; const r = await run(() => api.post('/api/client/api-keys', { name: v.name, days: Number(v.days) || 0, ip_allow: v.ip_allow || [], scopes: picked(v) })); if (r) { fresh.value = r.key; box.value.reload() } }
async function drop(u: string, name: string) { if ((await ask({ title: t('Xoá “{x}”?', { x: name }), danger: true, ok: t('Xoá') })) && (await run(() => api.del(u), 'Đã xoá'))) box.value.reload() }
const sc = (l: string[]) => (l || []).map(k => t(scopes.find(s => s[0] === k)?.[1] || k)).join(', ')
</script>
<template><h1 style="margin-bottom: 16px">{{ t('Tài khoản') }}</h1><div class="tabs"><RouterLink v-for="x in tabs" :key="x[0]" :to="'/account/' + x[0]" :class="{ on: tab === x[0] }">{{ t(x[1]) }}</RouterLink></div>
  <form v-if="tab === 'profile'" class="panel pad stack" style="max-width: 760px" @submit.prevent="save"><p class="mute">{{ session.me?.email }}</p><div class="form"><Field v-for="x in fields" :key="x.key" v-model="f[x.key]" :f="x" /></div><button class="btn pri" style="justify-self: start">{{ t('Lưu') }}</button></form>
  <div v-else-if="tab === 'security' && session.me" class="stack"><Security :me="session.me" :passkeys="own" @changed="loadMe()" /><Pair role="client" /></div>
  <Load v-else-if="tab === 'ssh'" ref="box" v-slot="{ d }" url="/api/client/ssh-keys"><section class="panel"><header><h2>{{ t('Khoá SSH') }}</h2><button class="btn sm pri" @click="addSsh">{{ t('Thêm khoá') }}</button></header><p v-if="!d.length" class="empty">{{ t('Chưa có khoá nào. Khoá đã thêm có thể chọn khi tạo máy chủ.') }}</p><table v-else><tbody><tr v-for="k in d" :key="k.id"><td><b>{{ k.name }}</b><div class="mono small mute" style="overflow-wrap: anywhere">{{ k.fingerprint || (k.public_key || '').slice(0, 60) + '…' }}</div></td><td class="r"><button class="btn sm danger" @click="drop('/api/client/ssh-keys/' + k.id, k.name)">{{ t('Xoá') }}</button></td></tr></tbody></table></section></Load>
  <Load v-else-if="tab === 'contacts'" ref="box" v-slot="{ d }" url="/api/client/contacts"><section class="panel tw"><header><h2>{{ t('Liên hệ phụ') }}</h2><button class="btn sm pri" @click="addContact">{{ t('Thêm') }}</button></header><p v-if="!d.length" class="empty">{{ t('Chưa có liên hệ phụ.') }}</p><table v-else><tbody><tr v-for="k in d" :key="k.id"><td><b>{{ k.name }}</b><div class="small mute">{{ k.email }}</div></td><td>{{ sc(k.permissions) }}</td><td class="r"><button class="btn sm danger" @click="drop('/api/client/contacts/' + k.id, k.name)">{{ t('Xoá') }}</button></td></tr></tbody></table></section></Load>
  <Load v-else-if="tab === 'api'" ref="box" v-slot="{ d }" url="/api/client/api-keys"><div v-if="fresh" class="panel pad stack tight" style="border-color: var(--accent); margin-bottom: 14px"><b>{{ t('Sao chép khoá ngay. Khoá chỉ hiện một lần.') }}</b><div class="row"><input class="in mono grow" style="width: auto" readonly :value="fresh" aria-label="API key" /><button class="btn pri" @click="copy(fresh)">{{ t('Sao chép') }}</button></div></div><section class="panel tw"><header><h2>{{ t('Khoá API') }}</h2><div class="row"><RouterLink to="/developers" class="btn sm">{{ t('Tài liệu REST API') }}</RouterLink><button class="btn sm pri" @click="addApi">{{ t('Tạo khoá') }}</button></div></header><p v-if="!d.length" class="empty">{{ t('Dùng khoá API để tự động hoá qua REST hoặc công cụ dòng lệnh hcmp.') }}</p><table v-else><tbody><tr v-for="k in d" :key="k.id"><td><b>{{ k.name }}</b><div class="mono small mute">{{ k.prefix }}…</div></td><td>{{ sc(k.scopes) }}</td><td class="small mute">{{ t('Dùng gần nhất') }} {{ time(k.last_used_at) }}<br />{{ k.expires_at ? t('Hết hạn') + ' ' + day(k.expires_at) : t('Không hết hạn') }}</td><td class="r"><button class="btn sm danger" @click="drop('/api/client/api-keys/' + k.id, k.name)">{{ t('Xoá') }}</button></td></tr></tbody></table></section></Load>
  <Webhooks v-else-if="tab === 'webhooks'" />
  <Alerts v-else-if="tab === 'alerts'" />
  <Load v-else v-slot="{ d }" url="/api/client/activity"><section class="panel tw"><table><tbody><tr v-for="(a, i) in d" :key="i"><td class="nowrap mute">{{ time(a.created_at) }}</td><td class="mono">{{ a.action }}</td><td>{{ a.target }}</td><td class="mono r">{{ a.ip }}</td></tr></tbody></table></section></Load></template>
