<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRoute } from 'vue-router'
import { api, session } from '@shared/api'
import Field from '@shared/Field.vue'
import { t } from '@shared/i18n'
import { run } from '@shared/ui'
import { cfg } from '../state'
const f = reactive<any>({ name: '', email: session.me?.email || '', subject: String(useRoute().query.subject || ''), body: '' }), sent = ref(false)
const fields = [{ key: 'name', label: 'Tên của bạn' }, { key: 'email', label: 'Email', type: 'email', required: true }, { key: 'subject', label: 'Về việc', required: true, wide: true }, { key: 'body', label: 'Nội dung', type: 'textarea', required: true, rows: 6 }]
const chats = [['Telegram', cfg.brand.telegram], ['Zalo', cfg.brand.zalo], ['Messenger', cfg.brand.messenger]].filter(x => /^https:\/\//.test(x[1] || ''))
async function send() { if (await run(() => api.post('/api/public/contact', f))) sent.value = true }
</script>
<template><h1 style="margin-bottom: 16px">{{ t('Liên hệ') }}</h1><div class="cols side"><div v-if="sent" class="panel empty"><h2>{{ t('Đã gửi') }}</h2><p>{{ t('Chúng tôi sẽ trả lời qua email.') }}</p></div><form v-else class="panel pad stack" @submit.prevent="send"><div class="form"><Field v-for="x in fields" :key="x.key" v-model="f[x.key]" :f="x" /></div><button class="btn pri" style="justify-self: start">{{ t('Gửi') }}</button></form><dl class="panel pad kv" style="margin: 0"><template v-if="cfg.brand.phone"><dt>{{ t('Điện thoại') }}</dt><dd><a :href="'tel:' + cfg.brand.phone">{{ cfg.brand.phone }}</a></dd></template><template v-for="x in chats" :key="x[0]"><dt>{{ x[0] }}</dt><dd><a :href="x[1]" target="_blank" rel="noopener noreferrer">{{ t('Nhắn tin') }}</a></dd></template><template v-if="cfg.brand.email"><dt>Email</dt><dd><a :href="'mailto:' + cfg.brand.email">{{ cfg.brand.email }}</a></dd></template><template v-if="cfg.brand.address"><dt>{{ t('Địa chỉ') }}</dt><dd>{{ cfg.brand.address }}</dd></template><dt>{{ t('Đã có tài khoản') }}</dt><dd><RouterLink to="/tickets">{{ t('Mở phiếu hỗ trợ') }}</RouterLink></dd></dl></div></template>
