<script setup lang="ts">
import { ref } from 'vue'
import { api } from '@shared/api'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import Qr from '@shared/Qr.vue'
import { ask, run } from '@shared/ui'
const box = ref<any>(null), link = ref('')
async function on() { const r = await run(() => api.post('/api/client/telegram')); if (r) link.value = r.url }
async function off() { if ((await ask({ title: t('Ngừng nhận tin qua Telegram?'), ok: t('Ngừng') })) && (await run(() => api.del('/api/client/telegram'), 'Đã ngừng'))) { link.value = ''; box.value.reload() } }
</script>
<template><Load ref="box" v-slot="{ d }" url="/api/client/telegram" :every="link ? 5000 : 0"><section class="panel" style="max-width: 640px"><header><h2>Telegram</h2><span class="badge" :class="d.linked ? 'good' : ''">{{ d.linked ? t('Đã nối') : t('Chưa nối') }}</span></header><div class="pad stack"><p>{{ t('Nhận tin về hoá đơn, dịch vụ, tên miền, phiếu hỗ trợ và giám sát ngay trong Telegram. Email vẫn gửi như cũ.') }}</p><p v-if="!d.available" class="mute">{{ t('Nhà cung cấp chưa bật Telegram.') }}</p><button v-else-if="d.linked" class="btn" style="justify-self: start" @click="off">{{ t('Ngừng nhận tin') }}</button><template v-else-if="link"><p>{{ t('Mở liên kết trên điện thoại hoặc quét mã rồi bấm Start. Liên kết dùng được trong 15 phút.') }}</p><div class="row"><Qr :v="link" :s="160" /><a class="btn pri" :href="link" target="_blank" rel="noopener noreferrer">{{ t('Mở Telegram') }}</a></div></template><button v-else class="btn pri" style="justify-self: start" @click="on">{{ t('Nối Telegram') }}</button></div></section></Load></template>
