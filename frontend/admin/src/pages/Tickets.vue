<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import Badge from '@shared/Badge.vue'
import { time, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
const st = ref(''), q = ref(''), router = useRouter(), pick = (d: any[]) => d.filter(x => (x.subject + x.client + x.number + (x.tags || []).join()).toLowerCase().includes(q.value.toLowerCase()))
</script>
<template><div class="head"><h1>{{ t('Phiếu hỗ trợ') }}</h1><div class="row"><input v-model="q" type="search" class="in" style="width: 220px" :placeholder="t('Tìm')" :aria-label="t('Tìm')" /><select v-model="st" class="in" style="width: auto" :aria-label="t('Trạng thái')"><option value="">{{ t('Đang chờ xử lý') }}</option><option v-for="x in ['open', 'customer_reply', 'answered', 'on_hold', 'closed']" :key="x" :value="x">{{ word(x) }}</option><option value="all">{{ t('Tất cả') }}</option></select></div></div>
  <Load v-slot="{ d }" :url="'/api/admin/tickets?status=' + st" :every="15000"><section class="panel tw"><p v-if="!pick(d).length" class="empty">{{ t('Không có phiếu nào.') }}</p><table v-else><thead><tr><th>{{ t('Tiêu đề') }}</th><th>{{ t('Khách hàng') }}</th><th>{{ t('Bộ phận') }}</th><th>{{ t('Trạng thái') }}</th><th>{{ t('Mức độ') }}</th><th>{{ t('Người xử lý') }}</th><th>{{ t('Trả lời gần nhất') }}</th></tr></thead><tbody><tr v-for="x in pick(d)" :key="x.id" class="link" @click="router.push('/tickets/' + x.id)"><td><RouterLink :to="'/tickets/' + x.id" @click.stop><b>{{ x.subject }}</b></RouterLink><div class="small mute">#{{ x.number }} <span v-if="x.sla_breached" style="color: var(--bad)">{{ t('quá hạn phản hồi') }}</span><span v-for="g in x.tags || []" :key="g"> · {{ g }}</span></div></td><td>{{ x.client }}</td><td>{{ x.department }}</td><td><Badge :v="x.status" /></td><td><Badge :v="x.priority" /></td><td>{{ x.assignee || '—' }}</td><td class="nowrap">{{ time(x.last_reply_at) }}</td></tr></tbody></table></section></Load></template>
