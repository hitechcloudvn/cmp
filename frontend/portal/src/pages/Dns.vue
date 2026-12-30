<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
const router = useRouter()
async function add() { const v = await ask({ title: t('Thêm vùng DNS'), fields: [{ key: 'name', label: 'Tên miền', required: true, placeholder: 'tencongty.vn' }], ok: t('Tạo') }); if (!v) return; const r = await run(() => api.post('/api/client/dns', v)); if (r) router.push('/dns/' + r.id) }
</script>
<template><div class="head"><h1>DNS</h1><button class="btn pri" @click="add">{{ t('Thêm vùng') }}</button></div><Load v-slot="{ d }" url="/api/client/dns"><section class="panel tw"><p v-if="!d.length" class="empty">{{ t('Chưa có vùng nào. Thêm tên miền để quản lý bản ghi tại đây.') }}</p><table v-else><tbody><tr v-for="z in d" :key="z.id" class="link" @click="router.push('/dns/' + z.id)"><td><RouterLink :to="'/dns/' + z.id" @click.stop><b>{{ z.name }}</b></RouterLink></td><td class="r mute">{{ z.records != null ? t('{n} bản ghi', { n: Array.isArray(z.records) ? z.records.length : z.records }) : '' }}</td><td class="r"><Badge v-if="z.status" :v="z.status" /></td></tr></tbody></table></section></Load></template>
