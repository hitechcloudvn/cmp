<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import { api, session } from '@shared/api'
import { day, time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import Pair from '@shared/Pair.vue'
import Security from '@shared/Security.vue'
import { ask, copy, run } from '@shared/ui'
import { loadMe, meta } from '../state'
const route = useRoute(), tab = computed(() => String(route.params.tab || 'security')), box = ref<any>(null), fresh = ref('')
async function add() { const ps = [...new Set(meta.res.flatMap(r => [r.perm + '.read', r.perm + '.write']))].sort(); const v = await ask({ title: t('Tạo khoá API'), wide: true, fields: [{ key: 'name', label: 'Tên', required: true }, { key: 'days', label: 'Hết hạn sau (ngày)', type: 'number', help: 'Trống là không hết hạn.' }, { key: 'ip_allow', label: 'Chỉ nhận từ IP', type: 'tags' }, ...ps.map(p => ({ key: 's_' + p, label: p, type: 'bool' }))] }); if (!v) return; const r = await run(() => api.post('/api/admin/api-keys', { name: v.name, days: Number(v.days) || 0, ip_allow: v.ip_allow || [], scopes: ps.filter(p => v['s_' + p]) })); if (r) { fresh.value = r.key; box.value.reload() } }
async function drop(k: any) { if ((await ask({ title: t('Xoá “{x}”?', { x: k.name }), danger: true, ok: t('Xoá') })) && (await run(() => api.del('/api/admin/api-keys/' + k.id), 'Đã xoá'))) box.value.reload() }
</script>
<template><h1 style="margin-bottom: 16px">{{ session.me.name }}</h1><div class="tabs"><RouterLink to="/account/security" :class="{ on: tab === 'security' }">{{ t('Bảo mật') }}</RouterLink><RouterLink to="/account/api" :class="{ on: tab === 'api' }">{{ t('Khoá API') }}</RouterLink></div><div v-if="tab === 'security'" class="stack"><Security :me="session.me" @changed="loadMe()" /><Pair role="admin" /></div>
  <Load v-else ref="box" v-slot="{ d }" url="/api/admin/api-keys"><div v-if="fresh" class="panel pad stack tight" style="border-color: var(--accent); margin-bottom: 14px"><b>{{ t('Sao chép khoá ngay. Khoá chỉ hiện một lần.') }}</b><div class="row"><input class="in mono grow" style="width: auto" readonly :value="fresh" aria-label="API key" /><button class="btn pri" @click="copy(fresh)">{{ t('Sao chép') }}</button></div></div><section class="panel tw"><header><h2>{{ t('Khoá API') }}</h2><button class="btn sm pri" @click="add">{{ t('Tạo khoá') }}</button></header><p v-if="!d.length" class="empty">{{ t('Dùng khoá API cho REST, công cụ dòng lệnh hcmp hoặc MCP.') }}</p><table v-else><tbody><tr v-for="k in d" :key="k.id"><td><b>{{ k.name }}</b><div class="mono small mute">{{ k.prefix }}…</div></td><td class="mono small">{{ (k.scopes || []).join(', ') }}</td><td class="small mute">{{ time(k.last_used_at) }}<br />{{ k.expires_at ? t('Hết hạn') + ' ' + day(k.expires_at) : t('Không hết hạn') }}</td><td class="r"><button class="btn sm danger" @click="drop(k)">{{ t('Xoá') }}</button></td></tr></tbody></table></section></Load></template>
