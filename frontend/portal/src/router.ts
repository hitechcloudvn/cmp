import { createRouter, createWebHashHistory, createWebHistory } from 'vue-router'
import { session, whenExpired } from '@shared/api'
const pg = import.meta.glob('./pages/*.vue')
const v = (n: string) => pg[`./pages/${n}.vue`]
const pub = { pub: true }
export const router = createRouter({
  history: window.CMP?.app ? createWebHashHistory() : createWebHistory(),
  scrollBehavior: (_t, _f, s) => s || { top: 0 },
  routes: [
    { path: '/', component: v('Home'), meta: { home: true } },
    { path: '/store/:group?', component: v('Store'), meta: pub }, { path: '/configure/:slug', component: v('Configure'), meta: pub }, { path: '/cart', component: v('Cart'), meta: pub }, { path: '/domain-search', component: v('DomainSearch'), meta: pub }, { path: '/ai-models', component: v('AiModels'), meta: pub },
    { path: '/kb', component: v('Kb'), meta: pub }, { path: '/kb/:slug', component: v('Kb'), meta: pub }, { path: '/status', component: v('Status'), meta: pub }, { path: '/news', component: v('News'), meta: pub }, { path: '/contact', component: v('Contact'), meta: pub }, { path: '/developers', component: v('Developers'), meta: pub }, { path: '/legal/:slug', component: v('Legal'), meta: pub },
    ...['login', 'register', 'forgot', 'reset', 'verify', 'login-as'].map(m => ({ path: '/' + m, component: v('Auth'), meta: { pub: true, mode: m, bare: true } })),
    { path: '/login/:provider', component: v('Auth'), meta: { pub: true, mode: 'social', bare: true } },
    { path: '/services', component: v('Services') }, { path: '/services/:id', component: v('Service') }, { path: '/domains', component: v('Domains') }, { path: '/domains/:id', component: v('Domain') }, { path: '/dns', component: v('Dns') }, { path: '/dns/:id', component: v('Zone') },
    { path: '/invoices', component: v('Invoices') }, { path: '/invoices/:id', component: v('Invoice') }, { path: '/wallet', component: v('Wallet') }, { path: '/quotes', component: v('Quotes') },
    { path: '/tickets', component: v('Tickets') }, { path: '/tickets/:id', component: v('Ticket') }, { path: '/monitors', component: v('Monitors') }, { path: '/monitors/:id', component: v('Monitor') }, { path: '/vpcs', component: v('Vpcs') }, { path: '/scaling', component: v('Scaling') },
    { path: '/ai/:tab?', component: v('Ai') }, { path: '/assistant', component: v('Helper') }, { path: '/affiliate', component: v('Affiliate') }, { path: '/reseller/:tab?', component: v('Reseller') }, { path: '/downloads', component: v('Downloads') }, { path: '/account/:tab?', component: v('Account') },
    { path: '/:x(.*)', component: v('Missing'), meta: pub },
  ],
})
router.beforeEach(to => { if (session.token || to.meta.pub) return; return to.meta.home ? '/store' : { path: '/login', query: { next: to.fullPath } } })
whenExpired(() => router.push({ path: '/login', query: { next: router.currentRoute.value.fullPath } }))
// Bản mới vừa được cài, tệp cũ không còn: tải lại trang.
router.onError((e, to) => { if (/dynamically imported|Failed to fetch|Importing a module/.test(e.message) && !sessionStorage.cmpReload) { sessionStorage.cmpReload = 1; location.href = router.resolve(to).href } })
router.afterEach(() => sessionStorage.removeItem('cmpReload'))
