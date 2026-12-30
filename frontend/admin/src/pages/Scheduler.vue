<script setup lang="ts">
import { ref } from 'vue'
import { api } from '@shared/api'
import { t } from '@shared/i18n'
import { run } from '@shared/ui'
import { meta } from '../state'
const busy = ref(''), L: Record<string, string> = { reap: 'Trả lại tác vụ bị treo vào hàng đợi', payments: 'Hỏi lại cổng về khoản đang chờ', hourly: 'Trừ ví dịch vụ theo giờ', wallets: 'Cảnh báo và tạm ngưng khi ví hết tiền', renewals: 'Lập hoá đơn gia hạn dịch vụ', domain_renewals: 'Lập hoá đơn gia hạn tên miền', dunning: 'Nhắc nợ, phí trả chậm, tạm ngưng', commissions: 'Chuyển hoa hồng cộng tác viên vào ví', servers: 'Kiểm tra kết nối máy chủ', metrics: 'Lấy số liệu CPU, RAM, mạng', usage: 'Đọc mức dùng để tính tiền', backups: 'Chạy lịch sao lưu', autoscale: 'Tự nâng gói khi CPU cao', groups: 'Thêm bớt máy trong nhóm Auto Scaling', ha: 'Chuyển máy khỏi node hỏng', domains: 'Đồng bộ hạn tên miền', cleanup: 'Dọn dữ liệu cũ' }
async function go(k: string) { busy.value = k; await run(() => api.post('/api/admin/scheduler/' + k), 'Đã chạy xong'); busy.value = '' }
</script>
<template><h1 style="margin-bottom: 16px">{{ t('Việc định kỳ') }}</h1><section class="panel"><table><tbody><tr v-for="k in meta.mods.tasks" :key="k"><td><b>{{ t(L[k] || k) }}</b><div class="mono small mute">{{ k }}</div></td><td class="r"><button class="btn sm" :disabled="!!busy" @click="go(k)">{{ busy === k ? t('Đang chạy…') : t('Chạy ngay') }}</button></td></tr></tbody></table></section></template>
