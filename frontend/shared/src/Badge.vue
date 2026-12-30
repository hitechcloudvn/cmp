<script setup lang="ts">
import { tone, word } from './fmt'
defineProps<{ v: any }>()
</script>
<template><span class="badge" :class="tone(v)">{{ word(v) }}</span></template>
