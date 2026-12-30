<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, setToken } from '@shared/api'
import Field from '@shared/Field.vue'
import { t } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import { inApp, switchServer } from '@shared/native'
import { openUrl, toast } from '@shared/ui'
import { b64, unb64 } from '@shared/webauthn'
import { cfg, cur, loadMe } from '../state'
const route = useRoute(), router = useRouter()
const mode = computed(() => route.meta.mode as string)
const f = reactive<any>({ email: '', password: '', totp: '' }), more = ref(false), otp = ref(false), busy = ref(false), err = ref(''), done = ref('')
const social = computed(() => (inApp ? [] : [['google', 'Google'], ['github', 'GitHub'], ['oidc', 'SSO']].filter(x => cfg.login[x[0]])))
const next = () => { const n = String(route.query.next || '/'); router.replace(n.startsWith('/') && !n.startsWith('//') ? n : '/') }
async function enter(tk: string, temp = false) { setToken(tk, temp); await loadMe(); next() }
async function go(fn: () => Promise<any>) { busy.value = true; err.value = ''; try { await fn() } catch (e: any) { if (e.code === 'totp_required') otp.value = true; else err.value = e.message } busy.value = false }
const login = () => go(async () => enter((await api.post('/api/auth/login', f)).token))
const register = () => go(async () => { const r = await api.post('/api/auth/register', { ...f, currency: cur.value, language: 'vi', ref: localStorage.getItem('cmp_ref') || undefined }); if (r.token) await enter(r.token); else done.value = 'Đã tạo tài khoản. Kiểm tra hộp thư để xác minh.' })
const forgot = () => go(async () => { await api.post('/api/auth/forgot', { email: f.email }); done.value = 'Nếu email này có tài khoản, chúng tôi đã gửi liên kết đặt lại mật khẩu.' })
const reset = () => go(async () => { await api.post('/api/auth/reset', { token: route.query.token, password: f.password }); toast('Đã đặt mật khẩu mới. Mời đăng nhập.'); router.replace('/login') })
const provider = (p: string) => go(async () => { const r = await api.get('/api/auth/social/' + p); sessionStorage.cmpSocial = r.state; openUrl(r.url, true) })
const passkey = () => go(async () => {
  const o = await api.post('/api/auth/passkey/options'), k = o.publicKey
  let c: any; try { c = await navigator.credentials.get({ publicKey: { ...k, challenge: unb64(k.challenge), allowCredentials: (k.allowCredentials || []).map((x: any) => ({ ...x, id: unb64(x.id) })) } }) } catch { throw new Error(t('Bạn đã huỷ hoặc hết thời gian.')) }
  await enter((await api.post('/api/auth/passkey/login', { token: o.token, id: c.id, client_data: b64(c.response.clientDataJSON), auth_data: b64(c.response.authenticatorData), signature: b64(c.response.signature) })).token)
})
onMounted(() => {
  if (mode.value === 'verify') go(async () => { await api.post('/api/auth/verify', { token: route.query.token }); done.value = 'Email đã được xác minh.' })
  if (mode.value === 'login-as') go(async () => { const tk = location.hash.replace(/^#/, ''); history.replaceState(null, '', '/login-as'); await enter((await api.post('/api/auth/exchange', { token: tk })).token, true) })
  if (mode.value === 'social') go(async () => { const st = String(route.query.state || ''); if (!st || st !== sessionStorage.cmpSocial) throw new Error(t('Phiên đăng nhập đã hết hạn. Mời thử lại.')); sessionStorage.removeItem('cmpSocial'); const r = await api.post('/api/auth/social/' + route.params.provider, { state: st, code: route.query.code }); if (r.token) await enter(r.token); else done.value = r.message || 'Đã liên kết tài khoản.' })
})
const title = computed(() => ({ login: 'Đăng nhập', register: 'Tạo tài khoản', forgot: 'Quên mật khẩu', reset: 'Đặt mật khẩu mới', verify: 'Xác minh email', 'login-as': 'Đang mở tài khoản', social: 'Đang đăng nhập' })[mode.value]!)
const base = [{ key: 'last_name', label: 'Họ và tên đệm', auto: 'family-name' }, { key: 'first_name', label: 'Tên', required: true, auto: 'given-name' }, { key: 'email', label: 'Email', type: 'email', required: true, auto: 'email', wide: true }, { key: 'phone', label: 'Điện thoại', auto: 'tel', wide: true }]
const biz = [{ key: 'company', label: 'Công ty', auto: 'organization', wide: true }, { key: 'tax_id', label: 'Mã số thuế' }, { key: 'city', label: 'Tỉnh/thành', auto: 'address-level1' }, { key: 'address', label: 'Địa chỉ', auto: 'street-address', wide: true }]
</script>
<template>
  <main id="main" style="min-height: 100vh; display: grid; place-items: center; padding: 24px 16px">
    <div class="stack" style="width: min(430px, 100%)">
      <RouterLink to="/store" class="brand" style="justify-content: center; font-size: 19px"><img v-if="cfg.brand.logo_url" :src="cfg.brand.logo_url" :alt="cfg.brand.name" /><template v-else><i><Icon i="cloud" :s="15" /></i>{{ cfg.brand.name }}</template></RouterLink>
      <div class="panel pad stack" style="padding: 24px">
        <h1>{{ t(title) }}</h1>
        <div v-if="err" class="note bad" role="alert"><Icon i="warn" /><span>{{ err }}</span></div>
        <div v-if="done" class="note" role="status"><Icon i="check" /><span>{{ t(done) }}</span></div>
        <form v-if="mode === 'login'" class="stack" @submit.prevent="login">
          <template v-if="!otp"><Field v-model="f.email" :f="{ label: 'Email', type: 'email', required: true, auto: 'username' }" /><Field v-model="f.password" :f="{ label: 'Mật khẩu', type: 'password', required: true, auto: 'current-password' }" /></template>
          <Field v-else v-model="f.totp" :f="{ label: 'Mã xác thực 6 số', required: true, auto: 'one-time-code', help: 'Mở ứng dụng xác thực trên điện thoại để lấy mã.' }" />
          <button class="btn pri big" :disabled="busy">{{ t('Đăng nhập') }}</button><div class="row between"><RouterLink to="/forgot">{{ t('Quên mật khẩu?') }}</RouterLink><RouterLink v-if="cfg.features.registration !== false" :to="{ path: '/register', query: route.query }">{{ t('Tạo tài khoản') }}</RouterLink></div>
          <template v-if="!otp && !inApp"><button type="button" class="btn" :disabled="busy" @click="passkey"><Icon i="key" />{{ t('Đăng nhập bằng passkey') }}</button><button v-for="s in social" :key="s[0]" type="button" class="btn" @click="provider(s[0])">{{ t('Tiếp tục với {x}', { x: s[1] }) }}</button></template>
        </form>
        <form v-else-if="mode === 'register' && !done" class="stack" @submit.prevent="register">
          <div class="form"><Field v-for="x in base" :key="x.key" v-model="f[x.key]" :f="x" /><Field v-model="f.password" :f="{ label: 'Mật khẩu', type: 'password', required: true, auto: 'new-password', wide: true, help: 'Ít nhất 10 ký tự.' }" /></div>
          <button v-if="!more" type="button" class="btn ghost sm" style="justify-self: start" @click="more = true"><Icon i="plus" />{{ t('Thêm thông tin công ty để xuất hoá đơn') }}</button><div v-else class="form"><Field v-for="x in biz" :key="x.key" v-model="f[x.key]" :f="x" /></div>
          <label class="chk small"><input v-model="f.marketing_opt_in" type="checkbox" />{{ t('Nhận tin khuyến mãi qua email') }}</label>
          <p v-if="cfg.brand.terms_url" class="small mute">{{ t('Khi tạo tài khoản, bạn đồng ý với') }} <a :href="cfg.brand.terms_url" target="_blank" rel="noopener">{{ t('điều khoản dịch vụ') }}</a>.</p>
          <button class="btn pri big" :disabled="busy">{{ t('Tạo tài khoản') }}</button><RouterLink :to="{ path: '/login', query: route.query }">{{ t('Đã có tài khoản? Đăng nhập') }}</RouterLink>
        </form>
        <form v-else-if="mode === 'forgot' && !done" class="stack" @submit.prevent="forgot"><Field v-model="f.email" :f="{ label: 'Email', type: 'email', required: true, auto: 'username' }" /><button class="btn pri big" :disabled="busy">{{ t('Gửi liên kết') }}</button></form>
        <form v-else-if="mode === 'reset'" class="stack" @submit.prevent="reset"><Field v-model="f.password" :f="{ label: 'Mật khẩu mới', type: 'password', required: true, auto: 'new-password', help: 'Ít nhất 10 ký tự.' }" /><button class="btn pri big" :disabled="busy">{{ t('Đặt mật khẩu') }}</button></form>
        <p v-else-if="busy" class="mute">{{ t('Đang xử lý…') }}</p>
        <a v-if="inApp" href="#" @click.prevent="switchServer">{{ t('Đổi máy chủ') }}</a><RouterLink v-if="mode !== 'login' && mode !== 'register'" to="/login">{{ t('Về trang đăng nhập') }}</RouterLink>
      </div>
    </div>
  </main>
</template>
