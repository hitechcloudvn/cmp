import { computed, reactive, ref } from 'vue'
import { api, session } from '@shared/api'
import { currencies } from '@shared/fmt'
export const cfg = reactive<any>({ brand: {}, features: {}, currencies: [], login: {} })
export async function loadConfig() {
  const c = await api.get('/api/public/config'); Object.assign(cfg, c)
  for (const x of c.currencies) currencies[x.code] = x
  const b = c.brand; document.title = b.name || 'HiTechCloud'
  if (/^#[0-9a-f]{6}$/i.test(b.primary_color || '')) document.documentElement.style.setProperty('--brand', b.primary_color)
}
export async function loadMe() { session.me = session.token ? await api.get('/api/client/me') : null }
const pick = ref(localStorage.getItem('cmp_cur') || '')
/** Khách đã có tài khoản thì theo tiền tệ của tài khoản. */
export const cur = computed({ get: () => session.me?.currency || (cfg.currencies.some((c: any) => c.code === pick.value) ? pick.value : cfg.currencies.find((c: any) => c.is_default)?.code || 'VND'), set: v => { pick.value = v; localStorage.setItem('cmp_cur', v) } })
export const can = (p: string) => { const l = session.me?.permissions || []; return l.includes('*') || l.includes(p) }
let saved: any[] = []
try { saved = JSON.parse(localStorage.getItem('cmp_cart') || '[]') } catch { /* giỏ hỏng thì bỏ */ }
export const cart = ref<any[]>(Array.isArray(saved) ? saved : [])
export function setCart(l: any[]) { cart.value = l; localStorage.setItem('cmp_cart', JSON.stringify(l)) }
export const addCart = (x: any) => setCart([...cart.value, x])
export const LEGAL: Record<string, string> = { terms: 'Điều khoản sử dụng', privacy: 'Quyền riêng tư', refund: 'Chính sách hoàn tiền', sla: 'Cam kết dịch vụ (SLA)' }
