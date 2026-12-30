<script setup lang="ts">
import { useRouter } from 'vue-router'
import Badge from '@shared/Badge.vue'
import { day, money } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
const router = useRouter()
</script>
<template><div class="head"><h1>{{ t('Tên miền') }}</h1><RouterLink to="/domain-search" class="btn pri">{{ t('Đăng ký tên miền') }}</RouterLink></div>
  <Load v-slot="{ d }" url="/api/client/domains"><section class="panel tw"><p v-if="!d.length" class="empty">{{ t('Bạn chưa có tên miền nào.') }}</p><table v-else><thead><tr><th>{{ t('Tên miền') }}</th><th>{{ t('Trạng thái') }}</th><th>{{ t('Hết hạn') }}</th><th>{{ t('Tự gia hạn') }}</th><th class="r">{{ t('Gia hạn') }}</th></tr></thead><tbody><tr v-for="x in d" :key="x.id" class="link" @click="router.push('/domains/' + x.id)"><td><RouterLink :to="'/domains/' + x.id" @click.stop><b>{{ x.name }}</b></RouterLink></td><td><Badge :v="x.status" /></td><td>{{ day(x.expires_at) }}</td><td>{{ x.auto_renew ? t('Bật') : t('Tắt') }}</td><td class="r">{{ money(x.recurring_amount, x.currency) }}</td></tr></tbody></table></section></Load></template>
