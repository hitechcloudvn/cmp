<script setup lang="ts">
import Badge from '@shared/Badge.vue'
import { time } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
const live = (d: any) => d.incidents.filter((i: any) => i.status !== 'resolved')
</script>
<template>
  <h1 style="margin-bottom: 16px">{{ t('Trạng thái hệ thống') }}</h1>
  <Load v-slot="{ d }" url="/api/public/status" :every="60000"><div class="stack"><div class="note" :class="{ warn: live(d).length }"><b>{{ live(d).length ? t('Có {n} sự việc đang xử lý', { n: live(d).length }) : t('Không có sự cố nào được báo') }}</b></div>
    <section v-if="d.locations.length" class="panel"><table><tbody><tr v-for="l in d.locations" :key="l.name"><td><b>{{ l.name }}</b></td><td class="r"><span class="badge" :class="l.down ? 'bad' : 'good'">{{ l.down ? t('{a}/{b} máy chủ mất kết nối', { a: l.down, b: l.total }) : t('Bình thường') }}</span></td></tr></tbody></table></section>
    <section v-for="i in d.incidents" :key="i.id" class="panel pad stack tight"><div class="row between"><h2>{{ i.title }}</h2><div class="row"><Badge :v="i.severity" /><Badge :v="i.status" /></div></div><p style="white-space: pre-line">{{ i.body }}</p><span class="small mute">{{ time(i.starts_at) }}<template v-if="i.location"> · {{ i.location }}</template></span></section></div></Load>
</template>
