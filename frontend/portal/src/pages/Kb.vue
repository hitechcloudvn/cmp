<script setup lang="ts">
import { ref } from 'vue'
import { useRoute } from 'vue-router'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
const slug = useRoute().params.slug, q = ref('')
const groups = (d: any[]) => { const o: Record<string, any[]> = {}; for (const a of d) if (!q.value || (a.title + a.excerpt).toLowerCase().includes(q.value.toLowerCase())) (o[a.category || t('Khác')] ||= []).push(a); return o }
</script>
<template>
  <Load v-if="slug" v-slot="{ d }" :url="'/api/public/kb/' + slug"><article style="max-width: 70ch"><RouterLink to="/kb">{{ t('Hướng dẫn') }}</RouterLink><h1 style="margin: 6px 0 16px">{{ d.title }}</h1><div style="white-space: pre-line; font-size: 15.5px; line-height: 1.65; overflow-wrap: anywhere">{{ d.body }}</div><p class="mute" style="margin-top: 26px">{{ t('Chưa giải quyết được?') }} <RouterLink to="/tickets">{{ t('Mở phiếu hỗ trợ') }}</RouterLink></p></article></Load>
  <Load v-else v-slot="{ d }" url="/api/public/kb"><div class="head"><h1>{{ t('Hướng dẫn') }}</h1><input v-model="q" type="search" class="in" style="width: min(320px, 100%)" :placeholder="t('Tìm trong hướng dẫn')" :aria-label="t('Tìm trong hướng dẫn')" /></div><p v-if="!Object.keys(groups(d)).length" class="empty">{{ t('Không có bài nào khớp.') }}</p><div class="cols two"><section v-for="(l, g) in groups(d)" :key="g" class="panel"><header><h2>{{ g }}</h2></header><div class="pad stack"><div v-for="a in l" :key="a.slug"><RouterLink :to="'/kb/' + a.slug"><b>{{ a.title }}</b></RouterLink><p class="small mute">{{ a.excerpt }}</p></div></div></section></div></Load>
</template>
