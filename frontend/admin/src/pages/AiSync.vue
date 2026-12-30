<script setup lang="ts">
import { ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api } from '@shared/api'
import { compact, num } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { run, toast } from '@shared/ui'
const id = useRoute().params.id, pick = ref<string[]>([]), mk = ref('30'), q = ref(''), router = useRouter()
async function go() { const r = await run(() => api.post(`/api/admin/ai/providers/${id}/models`, { models: pick.value, markup_percent: mk.value })); if (r) { toast(t('Đã thêm {n} mô hình, đang tắt. Kiểm tra giá rồi bật.', { n: r.added })); router.push('/r/ai_models?f.enabled=false') } }
</script>
<template><Load v-slot="{ d }" :url="`/api/admin/ai/providers/${id}/models`"><div class="head"><div><RouterLink :to="'/r/ai_providers/' + id" class="small">{{ t('Nhà cung cấp AI') }}</RouterLink><h1>{{ t('Chọn mô hình để bán') }}</h1><p class="sub">{{ t('Nhà cung cấp có công bố giá thì giá vốn và giá bán được điền sẵn.') }}</p></div><div class="row"><input v-model="q" type="search" class="in" style="width: 200px" :placeholder="t('Tìm')" :aria-label="t('Tìm')" /><label class="row">{{ t('Cộng lãi') }} <input v-model="mk" class="in" style="width: 70px" inputmode="decimal" />%</label><button class="btn pri" :disabled="!pick.length" @click="go">{{ t('Thêm {n} mô hình', { n: pick.length }) }}</button></div></div><section class="panel tw"><table><thead><tr><th /><th>{{ t('Mô hình') }}</th><th class="r">{{ t('Ngữ cảnh') }}</th><th class="r">{{ t('USD / 1M vào') }}</th><th class="r">{{ t('USD / 1M ra') }}</th></tr></thead><tbody><tr v-for="m in d.filter((m: any) => (m.upstream + m.label).toLowerCase().includes(q.toLowerCase()))" :key="m.upstream"><td><input v-model="pick" type="checkbox" :value="m.upstream" :disabled="m.have" :aria-label="m.upstream" /></td><td><b>{{ m.label }}</b> <span v-if="m.have" class="mute small">{{ t('đã có') }}</span><div class="mono small mute">{{ m.upstream }}</div></td><td class="r">{{ m.context_tokens ? compact(m.context_tokens) : '—' }}</td><td class="r">{{ m.usd_in ? num(m.usd_in, 3) : '—' }}</td><td class="r">{{ m.usd_out ? num(m.usd_out, 3) : '—' }}</td></tr></tbody></table></section></Load></template>
