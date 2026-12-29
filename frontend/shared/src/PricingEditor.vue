<script setup lang="ts">
import { computed, ref } from 'vue'
import { currencies, CYCLES, word } from './fmt'
import { t } from './i18n'
// { VND: { monthly: { price, setup } } }; ô trống = không bán chu kỳ đó.
const m = defineModel<any>()
defineProps<{ only?: string[] }>()
const codes = computed(() => [...new Set([...Object.keys(currencies), ...Object.keys(m.value || {})])])
const cur = ref(Object.keys(m.value || {})[0] || Object.keys(currencies)[0] || 'VND')
function set(cy: string, k: string, v: string) {
  const o = JSON.parse(JSON.stringify(m.value || {})); const c = (o[cur.value] ||= {}); v = v.trim().replace(',', '.')
  if (!v) { if (k === 'price') delete c[cy]; else if (c[cy]) delete c[cy][k] } else c[cy] = { ...(c[cy] || {}), [k]: v }
  if (!Object.keys(c).length) delete o[cur.value]
  m.value = o
}
</script>
<template>
  <div class="panel tw">
    <div v-if="codes.length > 1" class="tabs" style="margin: 0"><button v-for="c in codes" :key="c" type="button" :class="{ on: c === cur }" @click="cur = c">{{ c }}</button></div>
    <table><thead><tr><th>{{ t('Chu kỳ') }}</th><th>{{ t('Giá') }} ({{ cur }})</th><th>{{ t('Phí khởi tạo') }}</th></tr></thead><tbody><tr v-for="cy in only || CYCLES" :key="cy"><td class="nowrap">{{ word(cy) }}</td><td v-for="k in ['price', 'setup']" :key="k" style="padding-block: 5px"><input class="in sm" inputmode="decimal" :aria-label="`${word(cy)} ${k === 'price' ? t('Giá') : t('Phí khởi tạo')}`" :value="m?.[cur]?.[cy]?.[k] ?? ''" @change="set(cy, k, ($event.target as any).value)" /></td></tr></tbody></table>
  </div>
</template>
