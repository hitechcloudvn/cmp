<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api } from '@shared/api'
import Field from '@shared/Field.vue'
import { num } from '@shared/fmt'
import { t } from '@shared/i18n'
import { run } from '@shared/ui'
const c = Number(useRoute().query.client) || null, router = useRouter(), f = reactive<any>({ client_id: c, due_days: 7, notes: '' }), items = ref<any[]>([{ description: '', qty: 1, unit_price: '' }])
async function save() { const r = await run(() => api.post('/api/admin/invoices', { ...f, due_days: Number(f.due_days), items: items.value.filter(i => i.description) })); if (r) router.push('/invoices/' + r.id) }
</script>
<template><h1 style="margin-bottom: 18px">{{ t('Lập hoá đơn') }}</h1><form class="stack" style="max-width: 900px" @submit.prevent="save"><section class="panel pad form"><Field v-model="f.client_id" :f="{ label: 'Khách hàng', type: 'ref', refers: 'clients', required: true }" /><Field v-model="f.due_days" :f="{ label: 'Hạn trả sau (ngày)', type: 'number' }" /></section><section class="panel tw"><table><thead><tr><th>{{ t('Nội dung') }}</th><th>{{ t('SL') }}</th><th>{{ t('Đơn giá') }}</th><th class="r">{{ t('Thành tiền') }}</th><th /></tr></thead><tbody><tr v-for="(x, i) in items" :key="i"><td><input v-model="x.description" class="in sm" style="min-width: 240px" :aria-label="t('Nội dung')" required /></td><td><input v-model="x.qty" class="in sm" style="width: 80px" inputmode="decimal" :aria-label="t('SL')" /></td><td><input v-model="x.unit_price" class="in sm" style="width: 140px" inputmode="decimal" :aria-label="t('Đơn giá')" required /></td><td class="r">{{ num(Number(x.qty) * Number(x.unit_price)) }}</td><td><button type="button" class="btn sm" @click="items.splice(i, 1)">{{ t('Bỏ') }}</button></td></tr><tr><td colspan="5"><button type="button" class="btn sm" @click="items.push({ description: '', qty: 1, unit_price: '' })">{{ t('Thêm dòng') }}</button></td></tr></tbody></table></section><Field v-model="f.notes" :f="{ label: 'Ghi chú', type: 'textarea' }" /><button class="btn pri" style="justify-self: start">{{ t('Phát hành') }}</button></form></template>
