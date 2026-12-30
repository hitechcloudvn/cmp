<script setup lang="ts">
import { ref } from 'vue'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
const box = ref<any>(null), reload = () => box.value.reload()
const vms = async () => (await api.get('/api/client/services')).filter((s: any) => s.type === 'vm' && s.status === 'active').map((s: any) => ({ value: s.id, label: s.name }))
async function add() { const o = await vms(); const v = await ask({ title: t('Tạo mạng riêng'), text: t('Các máy trong cùng mạng riêng nói chuyện với nhau không qua Internet.'), value: { cidr: '10.10.0.0/24' }, fields: [{ key: 'name', label: 'Tên', required: true }, { key: 'cidr', label: 'Dải địa chỉ', required: true }, { key: 'service_id', label: 'Máy đầu tiên', type: 'select', required: true, options: o }], ok: t('Tạo') }); if (v && (await run(() => api.post('/api/client/vpcs', v), 'Đang tạo'))) reload() }
async function attach(x: any) { const o = await vms(); const v = await ask({ title: t('Gắn máy vào {x}', { x: x.name }), fields: [{ key: 'id', label: 'Máy chủ', type: 'select', required: true, options: o }] }); if (v && (await run(() => api.post(`/api/client/vpcs/${x.id}/attach/${v.id}`), 'Đang gắn'))) reload() }
async function detach(x: any, m: any) { if ((await ask({ title: t('Tháo máy này khỏi mạng?'), danger: true, ok: t('Tháo') })) && (await run(() => api.post(`/api/client/vpcs/${x.id}/detach/${m}`), 'Đang tháo'))) reload() }
async function drop(x: any) { if ((await ask({ title: t('Xoá mạng {x}?', { x: x.name }), danger: true, ok: t('Xoá') })) && (await run(() => api.del('/api/client/vpcs/' + x.id), 'Đã xoá'))) reload() }
const mem = (x: any) => (Array.isArray(x.members) ? x.members.map((m: any) => (typeof m === 'object' ? { id: m.service_id ?? m.id, ip: m.ip } : { id: m })) : Object.entries(x.members || {}).map(([id, v]: any) => ({ id, ip: typeof v === 'string' ? v : v?.ip })))
</script>
<template><div class="head"><div><h1>{{ t('Mạng riêng') }}</h1></div><button class="btn pri" @click="add">{{ t('Tạo mạng') }}</button></div><Load ref="box" v-slot="{ d }" url="/api/client/vpcs" :every="20000"><p v-if="!d.length" class="panel empty">{{ t('Chưa có mạng riêng nào.') }}</p><div class="stack"><section v-for="x in d" :key="x.id" class="panel"><header><h2>{{ x.name }} <span class="mono mute small">{{ x.cidr }}</span></h2><div class="row"><Badge :v="x.status" /><button class="btn sm" @click="attach(x)">{{ t('Gắn máy') }}</button><button class="btn sm danger" @click="drop(x)">{{ t('Xoá') }}</button></div></header><p v-if="!mem(x).length" class="pad mute">{{ t('Chưa có máy nào.') }}</p><table v-else><tbody><tr v-for="m in mem(x)" :key="m.id"><td><RouterLink :to="'/services/' + m.id">{{ t('Dịch vụ') }} #{{ m.id }}</RouterLink></td><td class="mono">{{ m.ip || '' }}</td><td class="r"><button class="btn sm" @click="detach(x, m.id)">{{ t('Tháo') }}</button></td></tr></tbody></table></section></div></Load></template>
