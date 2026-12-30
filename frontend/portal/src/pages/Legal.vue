<script setup lang="ts">
import { useRoute } from 'vue-router'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { LEGAL } from '../state'
const slug = String(useRoute().params.slug)
</script>
<template><Load v-slot="{ d }" :url="'/api/public/pages/' + slug"><article style="max-width: 72ch"><h1 style="margin-bottom: 16px">{{ t(LEGAL[slug] || slug) }}</h1><div style="white-space: pre-line; line-height: 1.65; font-size: 15.5px; overflow-wrap: anywhere">{{ d.body }}</div></article></Load></template>
