<script setup lang="ts">
// Đường (1–2 dãy cùng đơn vị) hoặc cột (1 dãy). Có chú giải, tooltip bằng chuột/bàn phím và bảng số.
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { t } from './i18n'
const p = withDefaults(defineProps<{ title: string; rows: any[]; x: string; ys: { key: string; label: string }[]; kind?: 'line' | 'bar'; fmt?: (v: any) => string; tick?: (v: any) => string; xf?: (v: any) => string; max?: number; h?: number }>(), { kind: 'line', fmt: (v: any) => String(v), h: 190 })
const el = ref<HTMLElement>(), w = ref(600), at = ref(-1), table = ref(false)
let ro: ResizeObserver
onMounted(() => { ro = new ResizeObserver(e => (w.value = Math.max(260, e[0].contentRect.width))); ro.observe(el.value!) })
onUnmounted(() => ro?.disconnect())
const L = 52, B = 24, T = 10, R = 10
const val = (r: any, k: string) => (r[k] == null ? null : Number(r[k]))
const top = computed(() => { const m = p.max ?? Math.max(0, ...p.rows.flatMap(r => p.ys.map(y => val(r, y.key) ?? 0))); if (p.max) return m; if (!m) return 1; const e = 10 ** Math.floor(Math.log10(m)); return [1, 1.5, 2, 3, 4, 5, 6, 8, 10].map(k => k * e).find(k => k >= m)! })
const band = computed(() => (w.value - L - R) / Math.max(1, p.rows.length))
const X = (i: number) => p.kind === 'bar' ? L + band.value * (i + .5) : L + (p.rows.length < 2 ? .5 : i / (p.rows.length - 1)) * (w.value - L - R)
const Y = (v: number) => T + (1 - v / top.value) * (p.h - T - B)
const path = (k: string) => { let d = '', pen = false; p.rows.forEach((r, i) => { const v = val(r, k); if (v == null) { pen = false; return } d += `${pen ? 'L' : 'M'}${X(i).toFixed(1)} ${Y(v).toFixed(1)}`; pen = true }); return d }
const bar = (v: number, i: number) => { const bw = Math.min(28, Math.max(2, band.value - 2)), x = X(i) - bw / 2, y = Y(v), y0 = Y(0), r = Math.min(4, bw / 2, y0 - y); return v > 0 ? `M${x} ${y0}V${y + r}q0-${r} ${r}-${r}h${bw - 2 * r}q${r} 0 ${r} ${r}V${y0}z` : '' }
const ticks = computed(() => [0, .5, 1].map(k => k * top.value))
const xt = computed(() => { const c = Math.min(p.rows.length, Math.max(2, Math.floor(w.value / 110))); return p.rows.length < 2 ? [0].slice(0, p.rows.length) : [...new Set(Array.from({ length: c }, (_, i) => Math.round((i / (c - 1)) * (p.rows.length - 1))))] })
function move(e: PointerEvent) { const r = el.value!.getBoundingClientRect(), x = e.clientX - r.left; at.value = Math.max(0, Math.min(p.rows.length - 1, p.kind === 'bar' ? Math.floor((x - L) / band.value) : Math.round(((x - L) / (w.value - L - R)) * (p.rows.length - 1)))) }
function keys(e: KeyboardEvent) { const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (d) { e.preventDefault(); at.value = Math.max(0, Math.min(p.rows.length - 1, at.value + d)) } }
const xf = (v: any) => (p.xf ? p.xf(v) : String(v))
</script>
<template>
  <figure style="margin: 0; min-width: 0">
    <figcaption class="row between" style="margin-bottom: 6px"><h3>{{ title }}</h3><div class="row"><span v-for="(y, i) in ys.length > 1 ? ys : []" :key="y.key" class="row small mute" style="gap: 6px"><i :style="{ width: '12px', height: '2px', background: `var(--series-${i + 1})` }" />{{ y.label }}</span><button v-if="rows.length" type="button" class="btn sm ghost noprint" :aria-pressed="table" @click="table = !table">{{ table ? t('Biểu đồ') : t('Bảng số') }}</button></div></figcaption>
    <div v-show="!table" ref="el" style="position: relative">
      <p v-if="!rows.length" class="empty">{{ t('Chưa có số liệu') }}</p>
      <svg v-else :width="w" :height="h" role="img" tabindex="0" :aria-label="title" style="display: block; touch-action: pan-y" @pointermove="move" @pointerleave="at = -1" @blur="at = -1" @keydown="keys">
        <g v-for="v in ticks" :key="v"><line :x1="L" :x2="w - R" :y1="Y(v)" :y2="Y(v)" stroke="var(--line)" /><text :x="L - 8" :y="Y(v) + 4" text-anchor="end" font-size="11.5" fill="var(--ink-2)">{{ (tick || fmt)(v) }}</text></g>
        <text v-for="i in xt" :key="i" :x="X(i)" :y="h - 6" :text-anchor="kind === 'bar' ? 'middle' : i === 0 ? 'start' : i === rows.length - 1 ? 'end' : 'middle'" font-size="11.5" fill="var(--ink-2)">{{ xf(rows[i][x]) }}</text>
        <template v-if="kind === 'bar'"><path v-for="(r, i) in rows" :key="i" :d="bar(val(r, ys[0].key) || 0, i)" fill="var(--series-1)" :opacity="at < 0 || at === i ? 1 : .45" /></template>
        <template v-else><path v-for="(y, i) in ys" :key="y.key" :d="path(y.key)" fill="none" :stroke="`var(--series-${i + 1})`" stroke-width="2" stroke-linejoin="round" /></template>
        <template v-if="at >= 0 && kind === 'line'"><line :x1="X(at)" :x2="X(at)" :y1="T" :y2="h - B" stroke="var(--line-2)" /><template v-for="(y, i) in ys" :key="y.key"><circle v-if="val(rows[at], y.key) != null" :cx="X(at)" :cy="Y(val(rows[at], y.key)!)" r="4.500" :fill="`var(--series-${i + 1})`" stroke="var(--surface)" stroke-width="2" /></template></template>
      </svg>
      <div v-if="at >= 0 && rows[at]" class="panel small" :style="{ position: 'absolute', top: '4px', padding: '7px 10px', pointerEvents: 'none', left: X(at) < w / 2 ? X(at) + 12 + 'px' : 'auto', right: X(at) < w / 2 ? 'auto' : w - X(at) + 12 + 'px', boxShadow: '0 4px 14px rgb(0 0 0 / .14)' }"><b v-for="y in ys" :key="y.key" class="num" style="display: block">{{ rows[at][y.key] == null ? '—' : fmt(rows[at][y.key]) }} <span v-if="ys.length > 1" class="mute" style="font-weight: 400">{{ y.label }}</span></b><span class="mute">{{ xf(rows[at][x]) }}</span></div>
    </div>
    <div v-if="table" class="tw" :style="{ maxHeight: '280px', overflow: 'auto' }"><table><thead><tr><th>{{ t('Thời điểm') }}</th><th v-for="y in ys" :key="y.key" class="r">{{ y.label }}</th></tr></thead><tbody><tr v-for="(r, i) in rows" :key="i"><td>{{ xf(r[x]) }}</td><td v-for="y in ys" :key="y.key" class="r">{{ r[y.key] == null ? '—' : fmt(r[y.key]) }}</td></tr></tbody></table></div>
  </figure>
</template>
