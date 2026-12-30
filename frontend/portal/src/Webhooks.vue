<script setup lang="ts">
import { ref } from 'vue'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, copy, run } from '@shared/ui'
const box = ref<any>(null), log = ref<any>(null), secret = ref(''), sel = ref<any>(null)
const fields = (ev: string[], edit: boolean) => [{ key: 'name', label: 'Tên' }, { key: 'url', label: 'Địa chỉ nhận (https)', required: true, wide: true, placeholder: 'https://example.com/hook' }, ...(edit ? [{ key: 'enabled', label: 'Bật', type: 'bool' }] : []), ...ev.map(e => ({ key: 'e_' + e, label: e, type: 'bool' }))]
const pick = (v: any, ev: string[]) => ({ name: v.name || '', url: v.url, ...(v.enabled === undefined ? {} : { enabled: v.enabled }), events: ev.filter(e => v['e_' + e]) })
async function edit(d: any, w?: any) {
  const v = await ask({ title: t(w ? 'Sửa webhook' : 'Thêm webhook'), wide: true, text: t('Không chọn sự kiện nào nghĩa là nhận tất cả.'), value: w ? { ...w, ...Object.fromEntries(w.events.map((e: string) => ['e_' + e, true])) } : {}, fields: fields(d.events, !!w) })
  if (!v) return
  const r = await run(() => (w ? api.put('/api/client/webhooks/' + w.id, pick(v, d.events)) : api.post('/api/client/webhooks', pick(v, d.events))), 'Đã lưu'); if (r) { if (r.secret) secret.value = r.secret; box.value.reload() }
}
async function test(w: any) { if (await run(() => api.post(`/api/client/webhooks/${w.id}/test`), 'Đã xếp hàng gửi thử')) { sel.value = w; setTimeout(() => log.value?.reload(), 8000) } }
async function drop(w: any) { if ((await ask({ title: t('Xoá “{x}”?', { x: w.name || w.url }), danger: true, ok: t('Xoá') })) && (await run(() => api.del('/api/client/webhooks/' + w.id), 'Đã xoá'))) { sel.value = null; box.value.reload() } }
async function again(x: any) { if (await run(() => api.post(`/api/client/webhook-deliveries/${x.id}/retry`), 'Đã xếp hàng gửi lại')) log.value.reload() }
</script>
<template><Load ref="box" v-slot="{ d }" url="/api/client/webhooks"><div class="stack"><div v-if="secret" class="panel pad stack tight" style="border-color: var(--accent)"><b>{{ t('Sao chép khoá ký ngay. Khoá chỉ hiện một lần.') }}</b><div class="row"><input class="in mono grow" style="width: auto" readonly :value="secret" :aria-label="t('Khoá ký')" /><button class="btn pri" @click="copy(secret)">{{ t('Sao chép') }}</button></div></div>
  <section class="panel tw"><header><h2>Webhook</h2><div class="row"><RouterLink to="/developers" class="btn sm">{{ t('Cách kiểm tra chữ ký') }}</RouterLink><button class="btn sm pri" @click="edit(d)">{{ t('Thêm') }}</button></div></header><p v-if="!d.items.length" class="empty">{{ t('Webhook gửi sự kiện như hoá đơn đã trả, dịch vụ đã sẵn sàng tới hệ thống của bạn.') }}</p><table v-else><tbody><tr v-for="w in d.items" :key="w.id"><td><b>{{ w.name || t('Webhook') }}</b><div class="mono small mute" style="overflow-wrap: anywhere">{{ w.url }}</div><div class="small">{{ w.events.join(', ') || t('Mọi sự kiện') }}</div></td><td><Badge v-if="!w.enabled" v="paused" /><Badge v-else-if="w.last_status" :v="w.last_status" /></td><td class="r"><button class="btn sm" @click="sel = w">{{ t('Lượt gửi') }}</button> <button class="btn sm" @click="test(w)">{{ t('Gửi thử') }}</button> <button class="btn sm" @click="edit(d, w)">{{ t('Sửa') }}</button> <button class="btn sm danger" @click="drop(w)">{{ t('Xoá') }}</button></td></tr></tbody></table></section>
  <Load v-if="sel" ref="log" :key="sel.id" v-slot="{ d: l }" :url="`/api/client/webhooks/${sel.id}/deliveries`"><section class="panel tw"><header><h2>{{ t('Lượt gửi') }}: {{ sel.name || sel.url }}</h2></header><p v-if="!l.length" class="empty">{{ t('Chưa gửi lần nào.') }}</p><table v-else><tbody><tr v-for="x in l" :key="x.id"><td class="nowrap mute">{{ time(x.created_at) }}</td><td><details><summary class="mono" style="cursor: pointer">{{ x.event }}</summary><pre class="pre">{{ JSON.stringify(x.payload, null, 2) }}</pre></details></td><td><Badge :v="x.status" /></td><td class="small">{{ x.response }}</td><td class="r"><button v-if="x.status !== 'queued'" class="btn sm" @click="again(x)">{{ t('Gửi lại') }}</button></td></tr></tbody></table></section></Load></div></Load></template>
