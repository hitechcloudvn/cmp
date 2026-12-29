<script setup lang="ts">
import { icons } from './icons'
defineProps<{ i: string; s?: number }>()
</script>
<template><svg :width="s || 18" :height="s || 18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" style="flex: none"><path :d="icons[i] || icons.box" /></svg></template>
