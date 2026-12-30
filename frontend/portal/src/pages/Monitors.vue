<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { num, time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import Load from '@shared/Load.vue'
import { run } from '@shared/ui'
import { askMonitor } from '../monitor'
const box = ref<any>(null), router = useRouter()
async function add() { const v = await askMonitor(); if (v && (await run(() => api.post('/api/client/monitors', v), 'Đã thêm'))) box.value.reload() }
</script>
<template><div class="head"><div><h1>{{ t('Giám sát') }}</h1><p class="sub">{{ t('Kiểm tra website và cổng dịch vụ từ bên ngoài, báo tin khi hỏng hai lần liền.') }}</p></div><button class="btn pri" @click="add"><Icon i="plus" />{{ t('Thêm giám sát') }}</button></div>
  <Load ref="box" v-slot="{ d }" url="/api/client/monitors" :every="30000"><section class="panel tw"><p v-if="!d.length" class="empty">{{ t('Chưa giám sát địa chỉ nào.') }}</p><table v-else><thead><tr><th>{{ t('Tên') }}</th><th>{{ t('Tình trạng') }}</th><th class="r">{{ t('Hoạt động 30 ngày') }}</th><th class="r">{{ t('Phản hồi') }}</th><th>{{ t('Kiểm tra lúc') }}</th></tr></thead><tbody><tr v-for="m in d" :key="m.id" class="link" @click="router.push('/monitors/' + m.id)"><td><RouterLink :to="'/monitors/' + m.id" @click.stop><b>{{ m.name }}</b></RouterLink><div class="small mute mono" style="overflow-wrap: anywhere">{{ m.target }}</div></td><td><Badge :v="m.enabled ? m.status : 'paused'" /><div v-if="m.status === 'down'" class="small">{{ m.note }}</div></td><td class="r">{{ m.uptime == null ? '—' : num(m.uptime, 2) + '%' }}</td><td class="r">{{ m.latency_ms == null ? '—' : num(m.latency_ms) + ' ms' }}</td><td class="nowrap">{{ time(m.last_check_at) }}</td></tr></tbody></table></section></Load></template>
