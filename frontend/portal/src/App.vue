<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, dropSession, session } from '@shared/api'
import { money, time } from '@shared/fmt'
import Host from '@shared/Host.vue'
import { lang, t, theme } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import { inApp, switchServer, watchNotes } from '@shared/native'
import { can, cart, cfg, cur, LEGAL, loadMe } from './state'
const route = useRoute(), router = useRouter(), open = ref(false), bell = ref(false), notes = ref<any[]>([])
const nav = computed(() => ([
  { l: [{ to: '/', t: 'Tổng quan', i: 'home', exact: true }, { to: '/services', t: 'Dịch vụ', i: 'server', p: 'services' }, { to: '/domains', t: 'Tên miền', i: 'globe', p: 'domains', f: 'domains' }, { to: '/dns', t: 'DNS', i: 'link', p: 'domains', f: 'dns' }, { to: '/vpcs', t: 'Mạng riêng', i: 'network', p: 'services', f: 'cloud' }, { to: '/scaling', t: 'Auto Scaling', i: 'layers', p: 'services', f: 'cloud' }, { to: '/monitors', t: 'Giám sát', i: 'bell', p: 'services', f: 'monitors' }] },
  { g: 'AI', l: [{ to: '/ai', t: 'AI Gateway', i: 'spark', p: 'ai', f: 'ai_models' }, { to: '/assistant', t: 'Trợ lý', i: 'chat', f: 'ai_chat' }] },
  { g: 'Thanh toán', l: [{ to: '/invoices', t: 'Hoá đơn', i: 'receipt', p: 'billing' }, { to: '/wallet', t: 'Ví', i: 'wallet', p: 'billing' }, { to: '/quotes', t: 'Báo giá', i: 'book', p: 'billing' }] },
  { g: 'Hỗ trợ', l: [{ to: '/tickets', t: 'Phiếu hỗ trợ', i: 'life', p: 'tickets' }, { to: '/kb', t: 'Hướng dẫn', i: 'book' }, { to: '/downloads', t: 'Tải về', i: 'download' }, { to: '/status', t: 'Trạng thái', i: 'chart' }, { to: '/developers', t: 'REST API', i: 'plug' }] },
  { g: 'Tài khoản', l: [{ to: '/account', t: 'Tài khoản', i: 'user' }, { to: '/affiliate', t: 'Cộng tác viên', i: 'percent', f: 'affiliate' }, { to: '/reseller', t: 'Đại lý', i: 'users', r: true }] },
] as { g?: string; l: any[] }[]).map(g => ({ ...g, l: g.l.filter((x: any) => (!x.p || can(x.p)) && (!x.f || cfg.features[x.f] !== false) && (!x.r || session.me?.is_reseller)) })).filter(g => g.l.length))
const pub = computed(() => [{ to: '/store', t: 'Sản phẩm' }, ...(cfg.features.domains !== false ? [{ to: '/domain-search', t: 'Tên miền' }] : []), ...(cfg.features.ai_models !== false ? [{ to: '/ai-models', t: 'Mô hình AI' }] : []), { to: '/kb', t: 'Hướng dẫn' }, { to: '/status', t: 'Trạng thái' }, { to: '/contact', t: 'Liên hệ' }])
watch(() => route.fullPath, () => { open.value = false; bell.value = false })
watch(() => session.token, tk => { if (tk && !session.me) loadMe().catch(() => {}) })
const ref0 = new URLSearchParams(location.search).get('ref')
if (ref0) { localStorage.setItem('cmp_ref', ref0); api.post('/api/public/affiliate/' + encodeURIComponent(ref0)).catch(() => {}) }
async function show() { bell.value = !bell.value; if (bell.value) { notes.value = await api.get('/api/client/notifications').catch(() => []); api.post('/api/client/notifications/read').catch(() => {}) } }
watchNotes(() => api.get('/api/client/notifications'))
async function out() { await api.post('/api/auth/logout').catch(() => {}); dropSession(); if (session.token) { await loadMe().catch(() => {}); router.push('/') } else router.push('/login') }
</script>
<template>
  <a href="#main" class="skip">{{ t('Tới nội dung chính') }}</a>
  <p v-if="cfg.demo" class="note warn" style="border-radius: 0; justify-content: center">{{ t('Bản demo chỉ để xem. Mọi thay đổi sẽ không được lưu.') }}</p>
  <RouterView v-if="route.meta.bare" />
  <div v-else-if="session.token" class="shell" :class="{ open }">
    <button v-if="open" class="scrim" :aria-label="t('Đóng')" @click="open = false" />
    <nav :aria-label="t('Trình đơn')"><RouterLink to="/" class="brand"><img v-if="cfg.brand.logo_url" :src="cfg.brand.logo_url" :alt="cfg.brand.name" /><template v-else><i><Icon i="cloud" :s="15" /></i>{{ cfg.brand.name }}</template></RouterLink>
      <RouterLink to="/store" class="btn pri" style="margin: 14px 0 6px; justify-content: center; color: var(--brand-ink)"><Icon i="plus" />{{ t('Mua dịch vụ') }}</RouterLink>
      <template v-for="(g, i) in nav" :key="i"><div v-if="g.g" class="grp">{{ t(g.g) }}</div><RouterLink v-for="x in g.l" :key="x.to" :to="x.to" :class="{ 'router-link-active': !x.exact && route.path.startsWith(x.to) }" :active-class="x.exact ? '' : 'router-link-active'"><Icon :i="x.i" />{{ t(x.t) }}</RouterLink></template><button v-if="inApp" class="btn ghost sm" style="margin-top: 12px" @click="switchServer">{{ t('Đổi máy chủ') }}</button></nav>
    <div style="min-width: 0">
      <div v-if="session.me?.impersonated" class="note warn" style="border-radius: 0; justify-content: center">{{ t('Bạn đang xem bằng tài khoản {x}.', { x: session.me.email }) }} <a href="#" @click.prevent="out">{{ t('Thoát') }}</a></div>
      <div v-else-if="session.me && !session.me.email_verified_at" class="note warn" style="border-radius: 0; justify-content: center">{{ t('Địa chỉ email chưa được xác minh.') }} <a href="#" @click.prevent="api.post('/api/client/verify-email')">{{ t('Gửi lại thư') }}</a></div>
      <header class="top"><button class="btn icon ghost burger" :aria-label="t('Trình đơn')" @click="open = true"><Icon i="menu" /></button><span class="grow" /><RouterLink v-if="can('billing') && session.me" to="/wallet" class="btn ghost num"><Icon i="wallet" />{{ money(session.me.balance, session.me.currency) }}</RouterLink><RouterLink to="/cart" class="btn ghost" :aria-label="t('Giỏ hàng')"><Icon i="cart" /><b v-if="cart.length">{{ cart.length }}</b></RouterLink>
        <div style="position: relative"><button class="btn icon ghost" :aria-label="t('Thông báo')" :aria-expanded="bell" @click="show"><Icon i="bell" /></button><div v-if="bell" class="panel pop"><p v-if="!notes.length" class="pad mute">{{ t('Chưa có thông báo.') }}</p><div v-for="n in notes" :key="n.id" class="pad" style="border-bottom: 1px solid var(--line)"><RouterLink v-if="n.link?.startsWith('/')" :to="n.link">{{ n.title }}</RouterLink><b v-else style="font-weight: 550">{{ n.title }}</b><p v-if="n.body" class="small">{{ n.body }}</p><span class="small mute">{{ time(n.created_at) }}</span></div></div></div>
        <button class="btn icon ghost" :aria-label="t('Đổi nền sáng/tối')" @click="theme = theme === 'dark' ? 'light' : 'dark'"><Icon :i="theme === 'dark' ? 'sun' : 'moon'" /></button><button class="btn ghost" @click="lang = lang === 'vi' ? 'en' : 'vi'">{{ lang === 'vi' ? 'EN' : 'VI' }}</button><button class="btn icon ghost" :aria-label="t('Đăng xuất')" @click="out"><Icon i="out" /></button></header>
      <main id="main" class="page"><RouterView :key="route.path.split('/').slice(0, 3).join('/')" /></main>
    </div>
  </div>
  <div v-else>
    <header class="top pubtop"><RouterLink to="/store" class="brand"><img v-if="cfg.brand.logo_url" :src="cfg.brand.logo_url" :alt="cfg.brand.name" /><template v-else><i><Icon i="cloud" :s="15" /></i>{{ cfg.brand.name }}</template></RouterLink>
      <nav class="publinks" :class="{ on: open }" :aria-label="t('Trình đơn')"><RouterLink v-for="x in pub" :key="x.to" :to="x.to">{{ t(x.t) }}</RouterLink></nav><span class="grow" />
      <select v-if="cfg.currencies.length > 1" v-model="cur" class="in sm curpick" style="width: auto" :aria-label="t('Tiền tệ')"><option v-for="c in cfg.currencies" :key="c.code">{{ c.code }}</option></select>
      <button class="btn ghost sm" @click="lang = lang === 'vi' ? 'en' : 'vi'">{{ lang === 'vi' ? 'EN' : 'VI' }}</button><RouterLink to="/cart" class="btn ghost sm" :aria-label="t('Giỏ hàng')"><Icon i="cart" /><b v-if="cart.length">{{ cart.length }}</b></RouterLink><RouterLink to="/login" class="btn sm">{{ t('Đăng nhập') }}</RouterLink><button class="btn icon ghost sm burger" :aria-label="t('Trình đơn')" :aria-expanded="open" @click="open = !open"><Icon i="menu" /></button></header>
    <main id="main" class="page" style="max-width: 1180px; min-height: 70vh"><RouterView :key="route.path.split('/').slice(0, 3).join('/')" /></main>
    <footer class="page small mute row between" style="max-width: 1180px; border-top: 1px solid var(--line)"><span>{{ cfg.brand.name }}<template v-if="cfg.brand.address"> · {{ cfg.brand.address }}</template><template v-if="cfg.brand.tax_id"> · {{ t('MST') }} {{ cfg.brand.tax_id }}</template></span><span class="row"><a v-if="inApp" href="#" @click.prevent="switchServer">{{ t('Đổi máy chủ') }}</a><a v-if="cfg.brand.email" :href="'mailto:' + cfg.brand.email">{{ cfg.brand.email }}</a><RouterLink to="/developers">REST API</RouterLink><RouterLink v-for="x in cfg.brand.pages || []" :key="x" :to="'/legal/' + x">{{ t(LEGAL[x] || x) }}</RouterLink><a v-if="cfg.brand.terms_url" :href="cfg.brand.terms_url">{{ t('Điều khoản') }}</a><a v-if="cfg.brand.privacy_url" :href="cfg.brand.privacy_url">{{ t('Quyền riêng tư') }}</a></span></footer>
  </div>
  <Host />
</template>
<style>
.skip { position: absolute; left: -999px; top: 8px; z-index: 99; background: var(--surface); padding: 8px 12px } .skip:focus { left: 8px }
.pop { position: absolute; right: 0; top: 42px; width: min(360px, calc(100vw - 24px)); max-height: 70vh; overflow: auto; z-index: 40; box-shadow: 0 10px 30px rgb(0 0 0 / .18) }
.publinks { display: flex; gap: 4px; margin-left: 18px } .publinks a { color: var(--ink-2); padding: 7px 10px; border-radius: 6px; font-weight: 550 } .publinks a:hover { color: var(--ink); text-decoration: none; background: var(--mute-bg) } .publinks a.router-link-active { color: var(--accent) }
@media (max-width: 520px) { .curpick { display: none } }
@media (max-width: 900px) { .publinks { display: none } .publinks.on { display: grid; position: absolute; top: 100%; left: 0; right: 0; margin: 0; padding: 10px; background: var(--surface); border-bottom: 1px solid var(--line) } .page { padding-bottom: 32px } }
</style>
