<script setup lang="ts">
import { day } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
</script>
<template><h1 style="margin-bottom: 16px">{{ t('Thông báo') }}</h1><Load v-slot="{ d }" url="/api/public/announcements"><p v-if="!d.length" class="empty">{{ t('Chưa có thông báo.') }}</p><article v-for="a in d" :key="a.id" class="panel pad" style="margin-bottom: 14px; max-width: 75ch"><h2>{{ a.title }}</h2><p class="small mute">{{ day(a.published_at) }}</p><p style="white-space: pre-line; margin-top: 8px">{{ a.body }}</p></article></Load></template>
