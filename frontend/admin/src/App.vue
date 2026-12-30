<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, dropSession, session } from '@shared/api'
import { time, word } from '@shared/fmt'
import Host from '@shared/Host.vue'
import { lang, t, theme } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import { inApp, switchServer, watchNotes } from '@shared/native'
import { can, meta, SECTIONS } from './state'
const route = useRoute(), router = useRouter(), open = ref(false), bell = ref(false), notes = ref<any[]>([]), q = ref(''), hits = ref<any[] | null>(null), sel = ref(0), box = ref<HTMLInputElement>()
/** Màn hình không sinh từ khai báo tài nguyên. */
const extra: Record<string, any[]> = {
  catalog: [{ to: '/orders/new', t: 'Đặt hàng hộ khách', p: 'orders.write' }], billing: [{ to: '/invoices/new', t: 'Lập hoá đơn', p: 'billing.write' }, { to: '/reports', t: 'Báo cáo', p: 'reports.read' }], infra: [{ to: '/racks', t: 'Sơ đồ tủ rack', p: 'infra.read' }, { to: '/modules', t: 'Danh mục module', p: 'infra.read' }],
  support: [{ to: '/tickets', t: 'Phiếu hỗ trợ', p: 'support.read', top: true }], ai: [{ to: '/ai-profit', t: 'Lãi lỗ AI', p: 'reports.read' }], settings: [{ to: '/settings', t: 'Cài đặt', p: 'settings.read', top: true }, { to: '/scheduler', t: 'Việc định kỳ', p: 'settings.read' }, { to: '/import', t: 'Nhập và xuất', p: 'settings.read' }, { to: '/developers', t: 'REST API', p: 'settings.read' }],
}
const nav = computed(() => Object.entries(SECTIONS).map(([k, [label, icon]]) => { const r = meta.res.filter(x => x.section === k && can(x.perm + '.read')).map(x => ({ to: '/r/' + x.name, t: x.label })), e = (extra[k] || []).filter(x => can(x.p)); return { k, label, icon, l: [...e.filter(x => x.top), ...r, ...e.filter(x => !x.top)] } }).filter(s => s.l.length))
const here = (to: string) => route.path === to || route.path.startsWith(to + '/')
const sec = computed(() => { const p = route.path; if (p.startsWith('/clients/')) return 'clients'; if (p.startsWith('/services/')) return 'services'; if (p.startsWith('/invoices/')) return 'billing'; if (p.startsWith('/ai-')) return 'ai'; return nav.value.find(s => s.l.some(x => here(x.to)))?.k || '' })
const shown = ref('')
watch(sec, s => { if (s) shown.value = s }, { immediate: true })
watch(() => route.fullPath, () => { open.value = false; bell.value = false; hits.value = null; q.value = '' })
let tm: any, seq = 0
function type() { clearTimeout(tm); sel.value = 0; if (q.value.trim().length < 2) { hits.value = null; return } tm = setTimeout(async () => { const s = ++seq; const r = await api.get('/api/admin/search?q=' + encodeURIComponent(q.value)).catch(() => []); if (s === seq) hits.value = r }, 200) }
const urls: Record<string, string> = { client: '/clients/', service: '/services/', invoice: '/invoices/', ticket: '/tickets/', domain: '/r/domains/' }
const go = (h: any) => h && router.push((urls[h.kind] || '/r/' + h.kind + 's/') + h.id)
const key = (e: KeyboardEvent) => { if ((e.key === 'k' && (e.ctrlKey || e.metaKey)) || (e.key === '/' && !/INPUT|TEXTAREA|SELECT/.test((e.target as any).tagName))) { e.preventDefault(); box.value?.focus() } }
addEventListener('keydown', key); onUnmounted(() => removeEventListener('keydown', key))
async function show() { bell.value = !bell.value; if (bell.value) notes.value = await api.get('/api/admin/notifications').catch(() => []) }
watchNotes(() => api.get('/api/admin/notifications'))
async function out() { await api.post('/api/auth/logout').catch(() => {}); dropSession(); router.push('/login') }
</script>
<template>
  <RouterView v-if="route.meta.bare" />
  <div v-else-if="session.me" class="shell" :class="{ open }">
    <button v-if="open" class="scrim" :aria-label="t('Đóng')" @click="open = false" />
    <nav :aria-label="t('Trình đơn')"><RouterLink to="/" class="brand" style="padding: 4px 10px 12px"><i><Icon i="cloud" :s="15" /></i>{{ meta.brand.name || 'HiTechCloud' }} CMP</RouterLink><RouterLink to="/" active-class="" :class="{ 'router-link-active': route.path === '/' }"><Icon i="home" />{{ t('Tổng quan') }}</RouterLink>
      <template v-for="s in nav" :key="s.k"><button class="sec" :class="{ on: sec === s.k }" :aria-expanded="shown === s.k" @click="shown = shown === s.k ? '' : s.k"><Icon :i="s.icon" /><span class="grow" style="text-align: left">{{ t(s.label) }}</span><Icon :i="shown === s.k ? 'down' : 'right'" :s="14" /></button><template v-if="shown === s.k"><RouterLink v-for="x in s.l" :key="x.to" :to="x.to" class="sub" :class="{ 'router-link-active': here(x.to) }">{{ t(x.t) }}</RouterLink></template></template>
      <RouterLink to="/assistant"><Icon i="chat" />{{ t('Trợ lý') }}</RouterLink><RouterLink to="/account"><Icon i="user" />{{ t('Tài khoản') }}</RouterLink><button v-if="inApp" class="btn ghost sm" style="margin-top: 12px" @click="switchServer">{{ t('Đổi máy chủ') }}</button></nav>
    <div style="min-width: 0"><header class="top"><button class="btn icon ghost burger" :aria-label="t('Trình đơn')" @click="open = true"><Icon i="menu" /></button>
        <div class="grow" style="position: relative; max-width: 520px"><input ref="box" v-model="q" type="search" class="in" :placeholder="t('Tìm khách, dịch vụ, IP, hoá đơn, phiếu')" :aria-label="t('Tìm nhanh')" @input="type" @keydown.down.prevent="sel = Math.min(sel + 1, (hits?.length || 1) - 1)" @keydown.up.prevent="sel = Math.max(0, sel - 1)" @keydown.enter.prevent="go(hits?.[sel])" @keydown.esc="hits = null; box?.blur()" /><div v-if="hits" class="panel pop" style="left: 0; right: 0; width: auto; padding: 6px"><p v-if="!hits.length" class="pad mute">{{ t('Không tìm thấy') }}</p><button v-for="(h, i) in hits" :key="h.kind + h.id" class="btn ghost" :style="{ width: '100%', justifyContent: 'flex-start', height: 'auto', padding: '7px 10px', background: i === sel ? 'var(--mute-bg)' : '' }" @click="go(h)"><span style="text-align: left; white-space: normal"><b>{{ h.title }}</b> <span class="small mute">{{ word(h.kind) }} · {{ h.sub }}</span></span></button></div></div><span class="grow" />
        <div style="position: relative"><button class="btn icon ghost" :aria-label="t('Thông báo')" :aria-expanded="bell" @click="show"><Icon i="bell" /></button><div v-if="bell" class="panel pop"><p v-if="!notes.length" class="pad mute">{{ t('Chưa có thông báo.') }}</p><div v-for="n in notes" :key="n.id" class="pad" style="border-bottom: 1px solid var(--line)"><RouterLink v-if="n.link?.startsWith('/')" :to="n.link">{{ n.title }}</RouterLink><b v-else style="font-weight: 550">{{ n.title }}</b><div class="small mute">{{ time(n.created_at) }}</div></div></div></div>
        <button class="btn icon ghost" :aria-label="t('Đổi nền sáng/tối')" @click="theme = theme === 'dark' ? 'light' : 'dark'"><Icon :i="theme === 'dark' ? 'sun' : 'moon'" /></button><button class="btn ghost" @click="lang = lang === 'vi' ? 'en' : 'vi'">{{ lang === 'vi' ? 'EN' : 'VI' }}</button><button class="btn icon ghost" :aria-label="t('Đăng xuất')" @click="out"><Icon i="out" /></button></header>
      <main id="main" class="page"><RouterView :key="route.path" /></main></div>
  </div>
  <div v-else class="skel" style="margin: 40px" />
  <Host />
</template>
<style>
.sec { display: flex; align-items: center; gap: 10px; width: 100%; padding: 7px 10px; border: 0; background: none; border-radius: var(--r); color: var(--ink-2); font-weight: 500; cursor: pointer } .sec:hover { background: var(--mute-bg); color: var(--ink) } .sec.on { color: var(--ink); font-weight: 600 }
.pop { position: absolute; right: 0; top: 42px; width: min(360px, calc(100vw - 24px)); max-height: 70vh; overflow: auto; z-index: 40; box-shadow: 0 10px 30px rgb(0 0 0 / .18) }
</style>
