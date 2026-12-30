<script setup lang="ts">
import Assistant from '@shared/Assistant.vue'
import { t } from '@shared/i18n'
</script>
<template><h1 style="margin-bottom: 16px">{{ t('Trợ lý') }}</h1><Assistant :hints="[t('Những dịch vụ nào đang lỗi khởi tạo?'), t('Khách nào nợ quá 30 ngày?'), t('Tóm tắt các phiếu đang chờ')]" /></template>
