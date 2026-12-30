<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api } from '@shared/api'
import Field from '@shared/Field.vue'
import { CYCLES, money, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { run } from '@shared/ui'
const router = useRouter(), f = reactive<any>({ client_id: Number(useRoute().query.client) || null, product: null, cycle: '', domain: '', hostname: '', promo: '', options: {} }), q = ref<any>(null), err = ref('')
const all = (d: any) => d.groups.flatMap((g: any) => g.products.filter((p: any) => Object.keys(p.pricing || {}).length).map((p: any) => ({ value: p, label: `${g.name} · ${p.name}` })))
const cycles = computed(() => CYCLES.filter(c => f.product?.pricing?.VND?.[c]))
watch(() => f.product, p => { f.cycle = cycles.value[0] || ''; f.options = {}; for (const o of p?.options || []) f.options[o.key] = o.type === 'qty' ? o.min ?? 0 : o.type === 'bool' ? false : o.choices?.[0]?.value })
const item = computed(() => ({ product_id: f.product?.id, cycle: f.cycle, domain: f.domain || undefined, hostname: f.hostname || undefined, options: f.options }))
let tm: any
watch([item, () => f.promo], () => { clearTimeout(tm); if (f.product && f.cycle) tm = setTimeout(async () => { try { q.value = await api.post('/api/public/quote', { items: [{ ...item.value, domain: f.domain || (f.product.requires_domain ? 'example.com' : undefined) }], promo: f.promo || undefined, currency: 'VND' }); err.value = '' } catch (e: any) { q.value = null; err.value = e.message } }, 250) }, { deep: true })
async function go() { const r = await run(() => api.post(`/api/admin/clients/${f.client_id}/orders`, { items: [item.value], promo: f.promo || undefined }), 'Đã tạo đơn'); if (r) router.push(r.invoice_id ? '/invoices/' + r.invoice_id : '/clients/' + f.client_id) }
</script>
<template><h1 style="margin-bottom: 18px">{{ t('Đặt hàng hộ khách') }}</h1><Load v-slot="{ d }" url="/api/public/catalog"><form class="cols side" @submit.prevent="go"><section class="panel pad form"><Field v-model="f.client_id" :f="{ label: 'Khách hàng', type: 'ref', refers: 'clients', required: true, wide: true }" /><div class="field wide"><label for="pr">{{ t('Sản phẩm') }}</label><select id="pr" v-model="f.product" class="in" required><option v-for="p in all(d)" :key="p.value.id" :value="p.value">{{ p.label }}</option></select></div><div class="field"><label for="cy">{{ t('Chu kỳ') }}</label><select id="cy" v-model="f.cycle" class="in"><option v-for="c in cycles" :key="c" :value="c">{{ word(c) }}</option></select></div><Field v-model="f.domain" :f="{ label: 'Tên miền', required: f.product?.requires_domain }" /><Field v-model="f.hostname" :f="{ label: 'Tên máy' }" /><Field v-for="o in f.product?.options || []" :key="f.product.id + o.key" v-model="f.options[o.key]" :f="{ label: o.label, type: ({ qty: 'number', bool: 'bool', text: 'text' } as any)[o.type] || 'select', options: o.choices, required: ['os', 'select'].includes(o.type) }" /><Field v-model="f.promo" :f="{ label: 'Mã giảm giá' }" /></section><aside class="panel pad stack"><p v-if="err" class="note bad">{{ err }}</p><dl v-if="q" class="kv" style="margin: 0; grid-template-columns: 1fr auto"><dt>{{ t('Tạm tính') }}</dt><dd class="num right">{{ money(q.subtotal) }}</dd><dt>{{ q.tax_name || t('Thuế') }}</dt><dd class="num right">{{ money(q.tax) }}</dd><dt><b>{{ t('Tổng cộng') }}</b></dt><dd class="num right"><b>{{ money(q.total) }}</b></dd></dl><p class="small mute">{{ t('Giá thật tính theo nhóm và tiền tệ của khách.') }}</p><button class="btn pri" :disabled="!f.client_id || !f.product">{{ t('Tạo đơn') }}</button></aside></form></Load></template>
