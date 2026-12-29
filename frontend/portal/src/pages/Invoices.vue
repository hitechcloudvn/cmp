<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import Badge from '@shared/Badge.vue'
import { day, money, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
const router = useRouter(), st = ref('')
</script>
<template><div class="head"><h1>{{ t('Hoá đơn') }}</h1><select v-model="st" class="in" style="width: auto" :aria-label="t('Trạng thái')"><option value="">{{ t('Tất cả') }}</option><option v-for="x in ['unpaid', 'paid', 'cancelled', 'refunded']" :key="x" :value="x">{{ word(x) }}</option></select></div><Load v-slot="{ d }" url="/api/client/invoices"><section class="panel tw"><p v-if="!d.filter((x: any) => !st || x.status === st).length" class="empty">{{ t('Không có hoá đơn nào.') }}</p><table v-else><thead><tr><th>{{ t('Số') }}</th><th>{{ t('Loại') }}</th><th>{{ t('Ngày lập') }}</th><th>{{ t('Hạn trả') }}</th><th>{{ t('Trạng thái') }}</th><th class="r">{{ t('Tổng') }}</th></tr></thead><tbody><tr v-for="x in d.filter((x: any) => !st || x.status === st)" :key="x.id" class="link" @click="router.push('/invoices/' + x.id)"><td class="nowrap"><RouterLink :to="'/invoices/' + x.id" @click.stop><b>{{ x.number || '#' + x.id }}</b></RouterLink></td><td>{{ word(x.kind) }}</td><td>{{ day(x.created_at) }}</td><td>{{ day(x.due_at) }}</td><td><Badge :v="x.status" /></td><td class="r">{{ money(x.total, x.currency) }}</td></tr></tbody></table></section></Load></template>
