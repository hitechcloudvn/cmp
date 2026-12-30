<script setup lang="ts">
import { ref } from 'vue'
import { api, siteUrl } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { day, money, num } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { copy, run } from '@shared/ui'
const box = ref<any>(null), link = (c: string) => `${siteUrl()}/store?ref=${c}`
async function join() { if (await run(() => api.post('/api/client/affiliate'), 'Đã tham gia')) box.value.reload() }
</script>
<template><h1 style="margin-bottom: 18px">{{ t('Cộng tác viên') }}</h1><Load ref="box" v-slot="{ d }" url="/api/client/affiliate"><div v-if="!d" class="panel empty"><p>{{ t('Giới thiệu khách mới và nhận hoa hồng vào ví.') }}</p><button class="btn pri" @click="join">{{ t('Tham gia') }}</button></div><div v-else class="stack"><section class="panel pad stack tight"><b>{{ t('Liên kết của bạn') }}</b><div class="row"><input class="in mono grow" style="width: auto" readonly :value="link(d.code)" :aria-label="t('Liên kết của bạn')" /><button class="btn pri" @click="copy(link(d.code))">{{ t('Sao chép') }}</button></div></section><div class="stats"><div><span>{{ t('Hoa hồng') }}</span><b>{{ num(d.percent) }}%</b></div><div><span>{{ t('Lượt bấm') }}</span><b>{{ num(d.clicks) }}</b></div><div><span>{{ t('Khách đăng ký') }}</span><b>{{ num(d.signups) }}</b></div></div><section class="panel"><header><h2>{{ t('Hoa hồng') }}</h2></header><p v-if="!d.commissions.length" class="empty">{{ t('Chưa có hoa hồng nào.') }}</p><table v-else><tbody><tr v-for="c in d.commissions" :key="c.id"><td>{{ day(c.created_at) }}</td><td><Badge :v="c.status" /></td><td class="r">{{ money(c.amount, c.currency) }}</td></tr></tbody></table></section></div></Load></template>
