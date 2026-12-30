<script setup lang="ts">
import { t } from '@shared/i18n'
</script>
<template><div class="empty"><h1>{{ t('Không có trang này') }}</h1><p>{{ t('Liên kết có thể đã cũ hoặc gõ sai.') }}</p><RouterLink to="/" class="btn pri">{{ t('Về trang chủ') }}</RouterLink></div></template>
