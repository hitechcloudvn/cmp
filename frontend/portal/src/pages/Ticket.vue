<script setup lang="ts">
import { ref } from 'vue'
import { useRoute } from 'vue-router'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
const id = useRoute().params.id, body = ref(''), box = ref<any>(null)
async function reply() { if (body.value.trim() && (await run(() => api.post(`/api/client/tickets/${id}/reply`, { body: body.value }), 'Đã gửi'))) { body.value = ''; box.value.reload() } }
async function close() { const v = await ask({ title: t('Đóng phiếu'), text: t('Bạn đánh giá lần hỗ trợ này thế nào?'), value: { rating: 5 }, fields: [{ key: 'rating', label: 'Điểm', type: 'select', options: [5, 4, 3, 2, 1].map(n => ({ value: n, label: '★'.repeat(n) })) }], ok: t('Đóng phiếu') }); if (v && (await run(() => api.post(`/api/client/tickets/${id}/close`, { rating: v.rating ? Number(v.rating) : undefined }), 'Đã đóng phiếu'))) box.value.reload() }
</script>
<template><Load ref="box" v-slot="{ d }" :url="'/api/client/tickets/' + id" :every="20000"><div class="head"><div><RouterLink to="/tickets" class="small">{{ t('Phiếu hỗ trợ') }}</RouterLink><h1>{{ d.subject }}</h1><p class="sub row">#{{ d.number }} · {{ d.department }} <Badge :v="d.status" /><RouterLink v-if="d.service_id" :to="'/services/' + d.service_id">{{ t('Dịch vụ liên quan') }}</RouterLink></p></div><button v-if="d.status !== 'closed'" class="btn" @click="close">{{ t('Đóng phiếu') }}</button></div><div class="stack" style="max-width: 860px"><div v-for="m in d.messages" :key="m.id" class="bubble" :class="{ me: m.author_kind === 'client' }"><div class="small mute" style="margin-bottom: 4px">{{ m.author_name }} · {{ time(m.created_at) }}</div>{{ m.body }}</div><form class="panel pad stack" @submit.prevent="reply"><label for="rb" class="lbl">{{ d.status === 'closed' ? t('Trả lời để mở lại phiếu') : t('Trả lời') }}</label><textarea id="rb" v-model="body" class="in" rows="5" required /><button class="btn pri" style="justify-self: start">{{ t('Gửi') }}</button></form></div></Load></template>
