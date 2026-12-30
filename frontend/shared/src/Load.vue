<script setup lang="ts">
// Tải dữ liệu rồi mới vẽ; có đủ trạng thái đang tải, lỗi và thử lại.
import { onMounted, onUnmounted, ref, watch } from 'vue'
import { api } from './api'
import { t } from './i18n'
const p = defineProps<{ url: string; every?: number }>()
const data = ref<any>(null), err = ref(''), ready = ref(false)
let timer: any, seq = 0
async function reload() { const s = ++seq; try { const d = await api.get(p.url); if (s === seq) { data.value = d; err.value = ''; ready.value = true } } catch (e: any) { if (s === seq && !ready.value) err.value = e.message } }
onMounted(() => { reload(); if (p.every) timer = setInterval(() => { if (!document.hidden) reload() }, p.every) })
onUnmounted(() => clearInterval(timer))
watch(() => p.url, () => { ready.value = false; err.value = ''; reload() })
defineExpose({ reload })
</script>
<template>
  <slot v-if="ready" :d="data" :reload="reload" />
  <div v-else-if="err" class="panel empty"><p>{{ err }}</p><button class="btn" @click="reload">{{ t('Thử lại') }}</button></div>
  <div v-else class="skel" role="status" :aria-label="t('Đang tải')" />
</template>
