<script setup lang="ts">
import { computed, ref } from 'vue'
import { word } from '@shared/fmt'
import { t } from '@shared/i18n'
import { meta } from '../state'
const q = ref(''), tab = ref('modules'), tabs = [['modules', 'Cấp phát dịch vụ'], ['gateways', 'Cổng thanh toán'], ['registrars', 'Nhà đăng ký']]
const l = computed(() => meta.mods[tab.value].filter((m: any) => (m.name + m.id + (m.description || '')).toLowerCase().includes(q.value.toLowerCase())))
const to = (m: any) => ({ path: tab.value === 'modules' ? '/r/servers/new' : `/r/${tab.value}/new`, query: { module: m.id } })
</script>
<template><div class="head"><div><h1>{{ t('Danh mục module') }}</h1><p class="sub">{{ t('Thêm module mới bằng tệp JSON trong thư mục connectors, không cần dựng lại máy chủ.') }}</p></div><input v-model="q" type="search" class="in" style="width: 260px" :placeholder="t('Tìm')" :aria-label="t('Tìm')" /></div><div v-if="meta.mods.errors.length" class="note bad" style="margin-bottom: 14px"><div><b>{{ t('Tệp module lỗi') }}</b><div v-for="e in meta.mods.errors" :key="String(e)" class="mono small">{{ e }}</div></div></div>
  <div class="tabs"><button v-for="x in tabs" :key="x[0]" :class="{ on: tab === x[0] }" @click="tab = x[0]">{{ t(x[1]) }} <span class="mute">{{ meta.mods[x[0]].length }}</span></button></div>
  <div class="plans" style="grid-template-columns: repeat(auto-fill, minmax(min(300px, 100%), 1fr))"><article v-for="m in l" :key="m.id" class="panel plan"><div class="row between"><h3>{{ m.name }}</h3><span class="badge" :class="m.stage === 'stable' ? 'good' : 'warn'">{{ m.stage === 'stable' ? t('Ổn định') : 'Beta' }}</span></div><p v-if="m.description" class="small mute">{{ m.description }}</p><p class="small">{{ word(m.category) }}<template v-if="m.ops?.length && tab === 'modules'"> · {{ t('{n} thao tác', { n: m.ops.length }) }}</template><template v-if="m.currencies?.length"> · {{ m.currencies.slice(0, 8).join(', ') }}</template></p><RouterLink :to="to(m)" class="btn sm" style="margin-top: auto; align-self: flex-start">{{ tab === 'modules' ? t('Thêm máy chủ dùng module này') : t('Thêm') }}</RouterLink></article></div></template>
