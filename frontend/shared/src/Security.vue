<script setup lang="ts">
// Mật khẩu, hai lớp, passkey, phiên. Dùng cho cả khách và nhân viên.
import { ref } from 'vue'
import { api } from './api'
import { time } from './fmt'
import { t } from './i18n'
import Load from './Load.vue'
import Qr from './Qr.vue'
import { ask, copy, run, toast } from './ui'
import { b64, unb64 } from './webauthn'
const p = defineProps<{ me: any; passkeys?: boolean }>()
const emit = defineEmits(['changed'])
const cur = ref(''), pw = ref(''), setup = ref<any>(null), code = ref(''), pk = ref<any>(null), ss = ref<any>(null)
const curF = { key: 'current_password', label: 'Mật khẩu hiện tại', type: 'password', auto: 'current-password' }
async function change() { if (await run(() => api.post('/api/auth/password', { current_password: cur.value, password: pw.value }), 'Đã đổi mật khẩu. Các phiên khác đã bị đăng xuất.')) { cur.value = pw.value = ''; ss.value?.reload() } }
async function begin() { const v = await ask({ title: t('Bật xác thực hai lớp'), fields: [curF], ok: t('Tiếp tục') }); if (v) setup.value = await run(() => api.post('/api/auth/totp/setup', v)) }
async function enable() { if (await run(() => api.post('/api/auth/totp/enable', { code: code.value }), 'Đã bật xác thực hai lớp')) { setup.value = null; code.value = ''; emit('changed') } }
async function off() { const v = await ask({ title: t('Tắt xác thực hai lớp?'), text: t('Tài khoản sẽ chỉ còn được bảo vệ bằng mật khẩu.'), danger: true, ok: t('Tắt'), fields: [curF, { key: 'code', label: 'Mã xác thực' }] }); if (v && (await run(() => api.post('/api/auth/totp/disable', v), 'Đã tắt xác thực hai lớp'))) emit('changed') }
async function addKey() {
  const v = await ask({ title: t('Thêm passkey'), text: t('Dùng vân tay, khuôn mặt hoặc khoá bảo mật để đăng nhập thay cho mật khẩu.'), fields: [{ key: 'name', label: 'Tên thiết bị', required: true }], ok: t('Tiếp tục') }); if (!v) return
  try {
    const o = await api.post('/api/auth/passkey/register-options'); const k = o.publicKey
    const c: any = await navigator.credentials.create({ publicKey: { ...k, challenge: unb64(k.challenge), user: { ...k.user, id: unb64(k.user.id) }, excludeCredentials: (k.excludeCredentials || []).map((x: any) => ({ ...x, id: unb64(x.id) })) } })
    await api.post('/api/auth/passkey/register', { token: o.token, name: v.name, client_data: b64(c.response.clientDataJSON), attestation: b64(c.response.attestationObject) }); toast('Đã thêm passkey'); pk.value.reload()
  } catch (e: any) { toast(e.name === 'NotAllowedError' ? 'Bạn đã huỷ hoặc hết thời gian.' : e.message, true) }
}
const drop = async (u: string, r: any) => { if (await run(() => api.del(u), 'Đã thu hồi')) r.reload() }
</script>
<template>
  <div class="cols two">
    <form class="panel pad stack" @submit.prevent="change"><h2>{{ t('Đổi mật khẩu') }}</h2><div class="field"><label for="pw0">{{ t('Mật khẩu hiện tại') }}</label><input id="pw0" v-model="cur" type="password" class="in" autocomplete="current-password" /></div><div class="field"><label for="pw1">{{ t('Mật khẩu mới') }}</label><input id="pw1" v-model="pw" type="password" class="in" autocomplete="new-password" minlength="10" required /><span class="hint">{{ t('Ít nhất 10 ký tự.') }}</span></div><button class="btn pri" style="justify-self: start">{{ t('Đổi mật khẩu') }}</button></form>
    <section class="panel pad stack"><h2>{{ t('Xác thực hai lớp') }}</h2>
      <template v-if="me.totp_enabled"><p class="mute">{{ t('Đang bật. Mỗi lần đăng nhập cần thêm mã từ ứng dụng xác thực.') }}</p><button class="btn danger" style="justify-self: start" @click="off">{{ t('Tắt') }}</button></template>
      <template v-else-if="setup"><p>{{ t('Quét mã bằng Google Authenticator, 1Password hoặc ứng dụng tương tự, rồi nhập mã 6 số.') }}</p><Qr :v="setup.uri" /><button class="btn sm mono" style="justify-self: start; white-space: normal" @click="copy(setup.secret)">{{ setup.secret }}</button><form class="row" @submit.prevent="enable"><input v-model="code" class="in" style="width: 150px" inputmode="numeric" autocomplete="one-time-code" maxlength="6" :aria-label="t('Mã xác thực')" placeholder="000000" /><button class="btn pri">{{ t('Bật') }}</button></form></template>
      <template v-else><p class="mute">{{ t('Chưa bật. Kẻ biết mật khẩu có thể vào tài khoản của bạn.') }}</p><button class="btn pri" style="justify-self: start" @click="begin">{{ t('Bật xác thực hai lớp') }}</button></template>
    </section>
    <section v-if="passkeys" class="panel"><header><h2>Passkey</h2><button class="btn sm" @click="addKey">{{ t('Thêm passkey') }}</button></header><Load ref="pk" v-slot="{ d }" url="/api/auth/passkeys"><p v-if="!d.length" class="empty">{{ t('Chưa có passkey nào.') }}</p><table v-else><tbody><tr v-for="k in d" :key="k.id"><td>{{ k.name }}<div class="small mute">{{ time(k.created_at) }}</div></td><td class="r"><button class="btn sm danger" @click="drop('/api/auth/passkeys/' + k.id, pk)">{{ t('Xoá') }}</button></td></tr></tbody></table></Load></section>
    <section class="panel"><header><h2>{{ t('Phiên đang đăng nhập') }}</h2></header><Load ref="ss" v-slot="{ d }" url="/api/auth/sessions"><table><tbody><tr v-for="s in d" :key="s.id"><td><div style="overflow-wrap: anywhere">{{ s.user_agent || '—' }}</div><div class="small mute">{{ s.ip }} · {{ time(s.created_at) }}<template v-if="s.impersonated"> · {{ t('nhân viên đăng nhập hộ') }}</template></div></td><td class="r"><button class="btn sm danger" @click="drop('/api/auth/sessions/' + s.id, ss)">{{ t('Đăng xuất') }}</button></td></tr></tbody></table></Load></section>
  </div>
</template>
