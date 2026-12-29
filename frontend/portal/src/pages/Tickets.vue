<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
const router = useRouter()
async function add() {
  const [dep, sv] = await Promise.all([api.get('/api/client/departments'), api.get('/api/client/services').catch(() => [])])
  const v = await ask({ title: t('Mở phiếu hỗ trợ'), wide: true, ok: t('Gửi'), value: { department_id: dep[0]?.id, priority: 'normal' }, fields: [{ key: 'subject', label: 'Tiêu đề', required: true, wide: true }, { key: 'department_id', label: 'Bộ phận', type: 'select', required: true, options: dep.map((x: any) => ({ value: x.id, label: x.name })) }, { key: 'service_id', label: 'Dịch vụ liên quan', type: 'select', options: sv.map((x: any) => ({ value: x.id, label: x.name })) }, { key: 'priority', label: 'Mức độ', type: 'select', required: true, options: ['low', 'normal', 'high', 'urgent'] }, { key: 'body', label: 'Mô tả', type: 'textarea', rows: 7, required: true, help: 'Ghi rõ bạn đã làm gì, thấy gì và lỗi hiện ra thế nào.' }] })
  if (!v) return; const r = await run(() => api.post('/api/client/tickets', v)); if (r) router.push('/tickets/' + r.id)
}
</script>
<template><div class="head"><h1>{{ t('Phiếu hỗ trợ') }}</h1><button class="btn pri" @click="add">{{ t('Mở phiếu mới') }}</button></div><Load v-slot="{ d }" url="/api/client/tickets" :every="30000"><section class="panel tw"><p v-if="!d.length" class="empty">{{ t('Chưa có phiếu nào.') }}</p><table v-else><thead><tr><th>{{ t('Tiêu đề') }}</th><th>{{ t('Bộ phận') }}</th><th>{{ t('Trạng thái') }}</th><th>{{ t('Trả lời gần nhất') }}</th></tr></thead><tbody><tr v-for="x in d" :key="x.id" class="link" @click="router.push('/tickets/' + x.id)"><td><RouterLink :to="'/tickets/' + x.id" @click.stop><b>{{ x.subject }}</b></RouterLink> <span class="mute small">#{{ x.number }}</span></td><td>{{ x.department }}</td><td><Badge :v="x.status" /></td><td class="nowrap">{{ time(x.last_reply_at) }}</td></tr></tbody></table></section></Load></template>
