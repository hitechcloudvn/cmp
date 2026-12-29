<script setup lang="ts">
import { ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api } from '@shared/api'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
const id = useRoute().params.id, router = useRouter(), rec = ref<any[] | null>(null), box = ref<any>(null)
const types = ['A', 'AAAA', 'CNAME', 'MX', 'TXT', 'NS', 'SRV', 'CAA']
const open = (d: any) => (rec.value ??= JSON.parse(JSON.stringify(d.records || []))) && ''
async function save() { if (await run(() => api.put('/api/client/dns/' + id, { records: rec.value!.map(r => ({ ...r, ttl: Number(r.ttl) || 3600, prio: r.prio === '' || r.prio == null ? undefined : Number(r.prio) })) }), 'Đã lưu, đang cập nhật máy chủ DNS')) { rec.value = null; box.value.reload() } }
async function drop(d: any) { if ((await ask({ title: t('Xoá vùng {x}?', { x: d.name }), text: t('Mọi bản ghi sẽ mất, tên miền có thể ngừng hoạt động.'), danger: true, type: d.name, ok: t('Xoá') })) && (await run(() => api.del('/api/client/dns/' + id), 'Đã xoá'))) router.push('/dns') }
</script>
<template><Load ref="box" v-slot="{ d }" :url="'/api/client/dns/' + id"><div class="head"><div><RouterLink to="/dns" class="small">DNS</RouterLink><h1>{{ d.name }}</h1><p v-if="d.nameservers?.length" class="sub">{{ t('Trỏ nameserver về:') }} <span class="mono">{{ d.nameservers.join(', ') }}</span></p></div><div class="row"><button class="btn danger" @click="drop(d)">{{ t('Xoá vùng') }}</button><button class="btn pri" @click="save">{{ t('Lưu bản ghi') }}</button></div></div>{{ open(d) }}
  <section class="panel tw"><table><thead><tr><th>{{ t('Tên') }}</th><th>{{ t('Loại') }}</th><th>{{ t('Giá trị') }}</th><th>TTL</th><th>{{ t('Ưu tiên') }}</th><th /></tr></thead><tbody><tr v-for="(r, i) in rec || []" :key="i"><td><input v-model="r.name" class="in sm mono" style="min-width: 110px" placeholder="@" :aria-label="t('Tên')" /></td><td><select v-model="r.type" class="in sm" style="min-width: 86px" :aria-label="t('Loại')"><option v-for="x in types" :key="x">{{ x }}</option></select></td><td><input v-model="r.content" class="in sm mono" style="min-width: 220px" :aria-label="t('Giá trị')" /></td><td><input v-model="r.ttl" class="in sm" style="width: 80px" inputmode="numeric" aria-label="TTL" /></td><td><input v-if="['MX', 'SRV'].includes(r.type)" v-model="r.prio" class="in sm" style="width: 70px" inputmode="numeric" :aria-label="t('Ưu tiên')" /></td><td class="r"><button class="btn sm danger" @click="rec!.splice(i, 1)">{{ t('Bỏ') }}</button></td></tr><tr><td colspan="6"><button class="btn sm" @click="rec!.push({ name: '@', type: 'A', content: '', ttl: 3600 })">{{ t('Thêm bản ghi') }}</button></td></tr></tbody></table></section></Load></template>
