<script setup lang="ts">
import { session } from '@shared/api'
import Chart from '@shared/Chart.vue'
import { compact, day, money, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { can } from '../state'
</script>
<template>
  <Load v-slot="{ d }" url="/api/client/dashboard">
    <h1 style="margin-bottom: 18px">{{ t('Chào {x}', { x: session.me?.first_name || '' }) }}</h1>
    <div v-for="i in d.incidents" :key="i.id" class="note warn" style="margin-bottom: 12px"><span><b>{{ i.title }}</b> {{ i.body }}</span></div>
    <div class="stack">
      <div class="stats"><RouterLink to="/services"><span>{{ t('Dịch vụ đang chạy') }}</span><b>{{ d.counts.services }}</b></RouterLink><RouterLink to="/domains"><span>{{ t('Tên miền') }}</span><b>{{ d.counts.domains }}</b></RouterLink><RouterLink to="/invoices"><span>{{ t('Hoá đơn chưa trả') }}</span><b>{{ d.counts.unpaid }}</b><span v-if="Number(d.counts.due)">{{ money(d.counts.due, session.me?.currency) }}</span></RouterLink><RouterLink to="/tickets"><span>{{ t('Phiếu đang mở') }}</span><b>{{ d.counts.tickets }}</b></RouterLink></div>
      <div v-if="!d.counts.services && !d.counts.domains" class="panel empty"><p>{{ t('Bạn chưa có dịch vụ nào.') }}</p><RouterLink to="/store" class="btn pri">{{ t('Chọn dịch vụ đầu tiên') }}</RouterLink></div>
      <div class="cols two"><section class="panel"><header><h2>{{ t('Sắp tới hạn') }}</h2></header><p v-if="!d.expiring.length" class="empty">{{ t('Không có gì tới hạn trong 30 ngày tới.') }}</p><table v-else><tbody><tr v-for="x in d.expiring" :key="x.kind + x.id"><td><RouterLink :to="(x.kind === 'domain' ? '/domains/' : '/services/') + x.id">{{ x.name }}</RouterLink></td><td class="r">{{ day(x.at) }}</td></tr></tbody></table></section>
        <section v-if="can('billing')" class="panel pad"><Chart :title="t('Đã chi theo tháng')" kind="bar" :rows="d.spend" x="month" :ys="[{ key: 'amount', label: t('Số tiền') }]" :fmt="v => money(v, session.me?.currency)" :tick="compact" /></section></div>
      <section v-if="d.announcements.length" class="panel"><header><h2>{{ t('Thông báo') }}</h2><RouterLink to="/news">{{ t('Xem tất cả') }}</RouterLink></header><table><tbody><tr v-for="a in d.announcements" :key="a.id"><td>{{ a.title }}</td><td class="r mute">{{ day(a.published_at) }}</td></tr></tbody></table></section>
    </div>
  </Load>
</template>
