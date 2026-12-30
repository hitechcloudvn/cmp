import { createRouter, createWebHashHistory, createWebHistory } from 'vue-router'
import { session, whenExpired } from '@shared/api'
const pg = import.meta.glob('./pages/*.vue')
const v = (n: string) => pg[`./pages/${n}.vue`]
export const router = createRouter({
  history: window.CMP?.app ? createWebHashHistory() : createWebHistory(),
  scrollBehavior: (_t, _f, s) => s || { top: 0 },
  routes: [
    { path: '/login', component: v('Login'), meta: { bare: true } }, { path: '/', component: v('Home') },
    { path: '/r/:name', component: v('List') }, { path: '/r/:name/:id', component: v('Edit') },
    { path: '/clients/:id', component: v('Client') }, { path: '/services/:id', component: v('Service') }, { path: '/invoices/new', component: v('InvoiceNew') }, { path: '/invoices/:id', component: v('Invoice') }, { path: '/tickets', component: v('Tickets') }, { path: '/tickets/:id', component: v('Ticket') },
    { path: '/orders/new', component: v('Order') }, { path: '/modules', component: v('Modules') }, { path: '/racks', component: v('Racks') }, { path: '/reports/:name?', component: v('Reports') }, { path: '/ai-profit', component: v('AiProfit') }, { path: '/ai-sync/:id', component: v('AiSync') },
    { path: '/settings/:key?', component: v('Settings') }, { path: '/scheduler', component: v('Scheduler') }, { path: '/import', component: v('Import') }, { path: '/developers', component: v('Developers') }, { path: '/assistant', component: v('Helper') }, { path: '/account/:tab?', component: v('Account') },
    { path: '/:x(.*)', component: v('Missing') },
  ],
})
router.beforeEach(to => { if (!session.token && to.path !== '/login') return { path: '/login', query: { next: to.fullPath } } })
whenExpired(() => router.push({ path: '/login', query: { next: router.currentRoute.value.fullPath } }))
router.onError((e, to) => { if (/dynamically imported|Failed to fetch|Importing a module/.test(e.message) && !sessionStorage.cmpReload) { sessionStorage.cmpReload = 1; location.href = router.resolve(to).href } })
router.afterEach(() => sessionStorage.removeItem('cmpReload'))
