<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, setToken } from '@shared/api'
import Field from '@shared/Field.vue'
import { t } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import { inApp, switchServer } from '@shared/native'
import { loadMe, meta } from '../state'
const f = reactive({ email: '', password: '', totp: '' }), otp = ref(false), err = ref(''), busy = ref(false), route = useRoute(), router = useRouter()
async function go() { busy.value = true; err.value = ''; try { const r = await api.post('/api/auth/staff/login', f); setToken(r.token); await loadMe(); const n = String(route.query.next || '/'); router.replace(n.startsWith('/') && !n.startsWith('//') ? n : '/') } catch (e: any) { if (e.code === 'totp_required') otp.value = true; else err.value = e.message } busy.value = false }
</script>
<template><main style="min-height: 100vh; display: grid; place-items: center; padding: 20px"><div class="stack" style="width: min(390px, 100%)"><div class="brand" style="justify-content: center; font-size: 19px"><i><Icon i="cloud" :s="15" /></i>{{ meta.brand.name || 'HiTechCloud' }} CMP</div><form class="panel stack" style="padding: 24px" @submit.prevent="go"><h1>{{ t('Đăng nhập quản trị') }}</h1><div v-if="err" class="note bad" role="alert">{{ err }}</div><template v-if="!otp"><Field v-model="f.email" :f="{ label: 'Email', type: 'email', required: true, auto: 'username' }" /><Field v-model="f.password" :f="{ label: 'Mật khẩu', type: 'password', required: true, auto: 'current-password' }" /></template><Field v-else v-model="f.totp" :f="{ label: 'Mã xác thực 6 số', required: true, auto: 'one-time-code' }" /><button class="btn pri big" :disabled="busy">{{ t('Đăng nhập') }}</button><a v-if="inApp" href="#" @click.prevent="switchServer">{{ t('Đổi máy chủ') }}</a></form></div></main></template>
