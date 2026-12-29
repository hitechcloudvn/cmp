<script setup lang="ts">
import { computed } from 'vue'
import qr from 'qrcode-generator'
const p = defineProps<{ v: string; s?: number }>()
const g = computed(() => { const q = qr(0, 'M'); q.addData(p.v); q.make(); const n = q.getModuleCount(); let d = ''; for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) if (q.isDark(y, x)) d += `M${x + 4} ${y + 4}h1v1h-1z`; return { n: n + 8, d } })
</script>
<template><svg :width="s || 200" :height="s || 200" :viewBox="`0 0 ${g.n} ${g.n}`" role="img" aria-label="QR" shape-rendering="crispEdges" style="background: #fff; border-radius: 6px"><path :d="g.d" fill="#000" /></svg></template>
