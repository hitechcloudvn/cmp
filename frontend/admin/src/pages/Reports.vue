<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import Chart from '@shared/Chart.vue'
import { compact, money, num } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { save } from '@shared/ui'
const tab = String(useRoute().params.name || 'revenue'), months = ref(12)
const tabs = [['revenue', 'Doanh thu'], ['products', 'Sản phẩm'], ['clients', 'Khách chi nhiều'], ['aging', 'Công nợ'], ['gateways', 'Cổng thanh toán'], ['support', 'Hỗ trợ'], ['wallets', 'Số dư ví'], ['ips', 'Địa chỉ IP'], ['resellers', 'Đại lý'], ['ledger', 'Sổ cái']]
const names: Record<string, string> = { month: 'Tháng', revenue: 'Doanh thu', tax: 'Thuế', cash_in: 'Tiền vào', currency: 'Tiền tệ', product: 'Sản phẩm', product_group: 'Nhóm', sold: 'Đã bán', active: 'Đang chạy', churned: 'Đã huỷ', client: 'Khách hàng', gateway: 'Cổng', payments: 'Số lần', amount: 'Số tiền', fee: 'Phí', department: 'Bộ phận', tickets: 'Phiếu', avg_first_response_min: 'Phản hồi đầu (phút)', sla_percent: 'Đúng hạn (%)', rating: 'Điểm', clients: 'Khách', liability: 'Đang giữ hộ', pool: 'Dải', cidr: 'CIDR', total: 'Tổng', used: 'Đang dùng', reserved: 'Giữ chỗ', account: 'Tài khoản', balance: 'Số dư', entries: 'Bút toán', bucket: 'Quá hạn', invoices: 'Hoá đơn', due: 'Còn nợ', margin: 'Chênh lệch', reseller: 'Đại lý', services: 'Dịch vụ', name: 'Tên' }
const cash = /^(revenue|tax|cash_in|amount|fee|liability|balance|due|margin|mrr|wholesale)$/
const cols = (d: any[]) => Object.keys(d[0] || {}).filter(k => k !== 'id')
const val = (r: any, k: string) => (r[k] === null ? '—' : cash.test(k) ? money(r[k], r.currency) : typeof r[k] === 'number' ? num(r[k], 1) : String(r[k]))
const vnd = (d: any[]) => d.filter(r => r.currency === d[0].currency).sort((a, b) => (a.month < b.month ? -1 : 1))
const csv = (d: any[]) => save(tab + '.csv', '\ufeff' + [cols(d).map(k => t(names[k] || k)), ...d.map(r => cols(d).map(k => '"' + String(r[k] ?? '').replaceAll('"', '""').replace(/^([=+@])/, "'$1") + '"'))].map(x => x.join(',')).join('\n'), 'text/csv')
</script>
<template><div class="head"><h1>{{ t('Báo cáo') }}</h1><select v-model="months" class="in" style="width: auto" :aria-label="t('Khoảng thời gian')"><option v-for="m in [1, 3, 6, 12, 24]" :key="m" :value="m">{{ t('{n} tháng gần đây', { n: m }) }}</option></select></div><div class="tabs"><RouterLink v-for="x in tabs" :key="x[0]" :to="'/reports/' + x[0]" :class="{ on: tab === x[0] }">{{ t(x[1]) }}</RouterLink></div>
  <Load v-slot="{ d }" :url="`/api/admin/reports/${tab}?months=${months}`"><p v-if="!d.length" class="panel empty">{{ t('Chưa có số liệu trong khoảng này.') }}</p><div v-else class="stack"><section v-if="tab === 'revenue'" class="panel pad"><Chart :title="t('Doanh thu') + ' (' + d[0].currency + ')'" kind="bar" :rows="vnd(d)" x="month" :ys="[{ key: 'revenue', label: t('Doanh thu') }]" :fmt="v => money(v, d[0].currency)" :tick="compact" /></section><section class="panel tw"><header><span class="mute">{{ t('{n} dòng', { n: d.length }) }}</span><button class="btn sm" @click="csv(d)">CSV</button></header><table><thead><tr><th v-for="k in cols(d)" :key="k" :class="{ r: typeof d[0][k] === 'number' }">{{ t(names[k] || k) }}</th></tr></thead><tbody><tr v-for="(r, i) in d" :key="i"><td v-for="k in cols(d)" :key="k" :class="{ r: typeof d[0][k] === 'number' }"><RouterLink v-if="k === 'client' && r.id" :to="'/clients/' + r.id">{{ r[k] }}</RouterLink><template v-else>{{ val(r, k) }}</template></td></tr></tbody></table></section></div></Load></template>
