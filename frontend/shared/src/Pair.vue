<script setup lang="ts">
import { siteUrl } from './api'
import { t } from './i18n'
import { inApp } from './native'
import Qr from './Qr.vue'
defineProps<{ role: 'admin' | 'client' }>()
</script>
<template><section v-if="!inApp" class="panel"><header><h2>{{ t('Ứng dụng trên điện thoại và máy tính') }}</h2></header><div class="pad row"><Qr :v="siteUrl() + '/?hcmp=' + role" :s="132" /><p style="flex: 1; min-width: 200px">{{ t('Mở ứng dụng HiTechCloud, chọn Quét mã rồi quét mã này để nối tới hệ thống. Mã chỉ chứa địa chỉ, bạn vẫn đăng nhập như thường.') }}</p></div></section></template>
