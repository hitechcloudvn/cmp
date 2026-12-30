<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { api, session } from '@shared/api'
import { money, n, time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
import { loadMe } from '../state'
const router = useRouter(), amt = ref(''), box = ref<any>(null)
async function top() { const r = await run(() => api.post('/api/client/wallet/topup', { amount: amt.value.replace(/[^\d.]/g, '') })); if (r) router.push('/invoices/' + r.invoice_id) }
async function voucher() { const v = await ask({ title: t('Dùng phiếu nạp'), fields: [{ key: 'code', label: 'Mã phiếu', required: true }], ok: t('Nạp') }); if (v && (await run(() => api.post('/api/client/wallet/voucher', v), 'Đã cộng tiền vào ví'))) { box.value.reload(); loadMe() } }
async function auto() { const a = session.me?.auto_topup || {}; const v = await ask({ title: t('Tự nạp khi sắp hết'), text: t('Khi ví xuống dưới ngưỡng, hệ thống tạo hoá đơn nạp và báo cho bạn.'), value: { enabled: true, ...a }, fields: [{ key: 'enabled', label: 'Bật', type: 'bool' }, { key: 'threshold', label: 'Ngưỡng', type: 'money' }, { key: 'amount', label: 'Nạp thêm', type: 'money' }] }); if (v && (await run(() => api.put('/api/client/wallet/auto-topup', v), 'Đã lưu'))) loadMe() }
const quick = (d: any) => { const m = n(d.min_topup) || 1; return [m, m * 2, m * 10, m * 20] }
const left = (d: any) => { const h = n(d.balance) / n(d.hourly_burn); return h > 48 ? t('khoảng {n} ngày', { n: Math.floor(h / 24) }) : t('khoảng {n} giờ', { n: Math.floor(h) }) }
</script>
<template><Load ref="box" v-slot="{ d }" url="/api/client/wallet"><h1 style="margin-bottom: 18px">{{ t('Ví') }}</h1><div class="cols side"><section class="panel tw"><header><h2>{{ t('Lịch sử') }}</h2></header><p v-if="!d.entries.length" class="empty">{{ t('Chưa có giao dịch.') }}</p><table v-else><tbody><tr v-for="x in d.entries" :key="x.id"><td>{{ x.description }}<div class="small mute">{{ time(x.created_at) }}</div></td><td class="r"><b :style="{ color: n(x.amount) > 0 ? 'var(--good)' : '' }">{{ n(x.amount) > 0 ? '+' : '' }}{{ money(x.amount, x.currency) }}</b><div class="small mute">{{ t('còn') }} {{ money(x.balance, x.currency) }}</div></td></tr></tbody></table></section>
  <aside class="stack"><section class="panel pad"><span class="mute">{{ t('Số dư') }}</span><b class="num" style="display: block; font-size: 27px">{{ money(d.balance, d.currency) }}</b><p v-if="n(d.hourly_burn)" class="small mute">{{ t('Đang dùng {x} mỗi giờ, đủ', { x: money(d.hourly_burn, d.currency) }) }} {{ left(d) }}</p></section><form class="panel pad stack" @submit.prevent="top"><h2>{{ t('Nạp ví') }}</h2><div class="row"><button v-for="q in quick(d)" :key="q" type="button" class="btn sm num" @click="amt = String(q)">{{ money(q, d.currency) }}</button></div><div class="field"><label for="amt">{{ t('Số tiền') }} ({{ d.currency }})</label><input id="amt" v-model="amt" class="in num" inputmode="decimal" required /><span class="hint">{{ t('Ít nhất {x}', { x: money(d.min_topup, d.currency) }) }}</span></div><button class="btn pri">{{ t('Tiếp tục') }}</button></form><button class="btn" @click="voucher">{{ t('Dùng phiếu nạp') }}</button><button class="btn" @click="auto">{{ session.me?.auto_topup?.enabled ? t('Tự nạp: đang bật') : t('Tự nạp khi sắp hết') }}</button></aside></div></Load></template>
