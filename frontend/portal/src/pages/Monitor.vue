<script setup lang="ts">
import { ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import Chart from '@shared/Chart.vue'
import { day, num, time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
import { askMonitor } from '../monitor'
const id = useRoute().params.id, u = '/api/client/monitors/' + id, box = ref<any>(null), router = useRouter()
const hm = (v: any) => new Date(v).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
async function edit(d: any) { const v = await askMonitor({ name: d.name, kind: d.kind, target: d.target, keyword: d.keyword, interval_min: d.interval_min, enabled: d.enabled }); if (v && (await run(() => api.put(u, v), 'Đã lưu'))) box.value.reload() }
async function del(d: any) { if ((await ask({ title: t('Xoá “{x}”?', { x: d.name }), danger: true, ok: t('Xoá') })) && (await run(() => api.del(u), 'Đã xoá'))) router.push('/monitors') }
</script>
<template><Load ref="box" v-slot="{ d }" :url="u" :every="30000"><div class="head"><div><RouterLink to="/monitors" class="small">{{ t('Giám sát') }}</RouterLink><h1 class="row">{{ d.name }}<Badge :v="d.enabled ? d.status : 'paused'" /></h1><p class="sub mono" style="overflow-wrap: anywhere">{{ d.target }}</p></div><div class="row"><button class="btn" @click="edit(d)">{{ t('Sửa') }}</button><button class="btn danger" @click="del(d)">{{ t('Xoá') }}</button></div></div>
  <div class="stack"><div class="stats"><div><span>{{ t('Kết quả gần nhất') }}</span><b>{{ d.note || '—' }}</b></div><div><span>{{ t('Phản hồi') }}</span><b class="num">{{ d.latency_ms == null ? '—' : num(d.latency_ms) + ' ms' }}</b></div><div><span>{{ t('Trạng thái này từ') }}</span><b>{{ time(d.changed_at) }}</b></div><div><span>{{ t('Kiểm tra lúc') }}</span><b>{{ time(d.last_check_at) }}</b></div></div>
    <p v-if="!d.day.length" class="panel empty">{{ t('Chưa có số liệu. Lần kiểm tra đầu diễn ra trong khoảng một phút.') }}</p><section v-else class="panel pad"><Chart :title="t('Thời gian phản hồi 24 giờ')" :rows="d.day" x="t" :ys="[{ key: 'ms', label: t('Phản hồi') }]" :fmt="v => num(v) + ' ms'" :xf="hm" /></section>
    <section v-if="d.days.length > 1" class="panel pad"><Chart :title="t('Tỷ lệ hoạt động mỗi ngày')" kind="bar" :rows="d.days" x="day" :ys="[{ key: 'uptime', label: t('Hoạt động') }]" :fmt="v => num(v, 2) + '%'" :max="100" :xf="v => day(v).slice(0, 5)" /></section></div></Load></template>
