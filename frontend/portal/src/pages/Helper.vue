<script setup lang="ts">
import { useRouter } from 'vue-router'
import Assistant from '@shared/Assistant.vue'
import { t } from '@shared/i18n'
const router = useRouter()
</script>
<template><h1 style="margin-bottom: 16px">{{ t('Trợ lý') }}</h1><Assistant human :hints="[t('Dịch vụ nào sắp hết hạn?'), t('Khởi động lại máy chủ của tôi'), t('Tháng này tôi đã chi bao nhiêu?')]" @ticket="id => router.push('/tickets/' + id)" /></template>
