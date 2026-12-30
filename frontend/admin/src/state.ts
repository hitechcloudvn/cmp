import { reactive } from 'vue'
import { api, session } from '@shared/api'
import { currencies } from '@shared/fmt'
export const meta = reactive<{ res: any[]; mods: any; brand: any }>({ res: [], mods: { modules: [], gateways: [], registrars: [], tasks: [], events: [], errors: [] }, brand: {} })
export async function loadMe() {
  if (!session.token) return
  const [me, m, mods] = await Promise.all([api.get('/api/admin/me'), api.get('/api/admin/meta'), api.get('/api/admin/modules')])
  session.me = me; meta.res = Array.isArray(m) ? m : m.resources; meta.mods = mods
}
export async function loadConfig() { const c = await api.get('/api/public/config'); meta.brand = c.brand; for (const x of c.currencies) currencies[x.code] = x }
/** Quyền dạng `billing.read`, `billing.*` hoặc `*`. */
export const can = (p: string) => (session.me?.permissions || []).some((x: string) => x === '*' || x === p || x === p.split('.')[0] + '.*' || (p.endsWith('.read') && x === p.replace('.read', '.write')))
export const res = (n: string) => meta.res.find(r => r.name === n)
/** Bản ghi có trang riêng thì mở trang đó, còn lại mở biểu mẫu chung. */
export const link = (n: string, id: any) => ({ clients: '/clients/', services: '/services/', invoices: '/invoices/', tickets: '/tickets/' } as Record<string, string>)[n]?.concat(id) || `/r/${n}/${encodeURIComponent(id)}`
export const SECTIONS: Record<string, [string, string]> = { clients: ['Khách hàng', 'users'], catalog: ['Bán hàng', 'cart'], domains: ['Tên miền', 'globe'], billing: ['Tài chính', 'receipt'], services: ['Dịch vụ', 'server'], infra: ['Hạ tầng', 'network'], support: ['Hỗ trợ', 'life'], ai: ['AI', 'spark'], settings: ['Hệ thống', 'gear'] }
