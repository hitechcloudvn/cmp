<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { day, money } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { run } from '@shared/ui'
const box = ref<any>(null), router = useRouter()
const sum = (q: any) => (q.items || []).reduce((a: number, x: any) => a + Number(x.amount ?? Number(x.qty || 1) * Number(x.unit_price || 0)), 0)
async function answer(q: any, a: string) { const r = await run(() => api.post(`/api/client/quotes/${q.id}/${a}`), a === 'accept' ? 'Đã nhận báo giá' : 'Đã từ chối'); if (r?.invoice_id) router.push('/invoices/' + r.invoice_id); else box.value.reload() }
</script>
<template><h1 style="margin-bottom: 18px">{{ t('Báo giá') }}</h1><Load ref="box" v-slot="{ d }" url="/api/client/quotes"><p v-if="!d.length" class="panel empty">{{ t('Chưa có báo giá nào.') }} <RouterLink to="/contact">{{ t('Yêu cầu báo giá') }}</RouterLink></p><div class="stack"><section v-for="q in d" :key="q.id" class="panel"><header><h2>{{ q.subject }} <span class="mute small">{{ q.number }}</span></h2><Badge :v="q.status" /></header><table><tbody><tr v-for="(x, i) in q.items" :key="i"><td>{{ x.description }}</td><td class="r">{{ money(x.amount ?? Number(x.qty || 1) * Number(x.unit_price || 0), q.currency) }}</td></tr><tr><td><b>{{ t('Tổng cộng') }}</b> <span class="small mute">{{ t('Hiệu lực tới') }} {{ day(q.valid_until) }}</span></td><td class="r"><b>{{ money(sum(q), q.currency) }}</b></td></tr></tbody></table><div v-if="q.status === 'sent'" class="pad row"><button class="btn pri" @click="answer(q, 'accept')">{{ t('Chấp nhận') }}</button><button class="btn" @click="answer(q, 'decline')">{{ t('Từ chối') }}</button></div><div v-else-if="q.invoice_id" class="pad"><RouterLink :to="'/invoices/' + q.invoice_id">{{ t('Xem hoá đơn') }}</RouterLink></div></section></div></Load></template>
