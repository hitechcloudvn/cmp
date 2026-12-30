import { reactive } from 'vue'
export class ApiError extends Error { constructor(public code: string, message: string, public status: number) { super(message) } }
/** Địa chỉ API đặt trong /config.js lúc chạy, nên cùng một bản dựng dùng được cho mọi máy chủ. Trống = cùng tên miền. */
export const apiBase = () => ((window.CMP?.app && localStorage.getItem('cmp_server')) || window.CMP?.api || '').replace(/\/$/, '')
/** Địa chỉ mà bên ngoài gọi tới được. */
export const siteUrl = () => apiBase() || location.origin
let key = 'cmp'
export const session = reactive({ token: '' as string, me: null as any })
export function initSession(name: string) { key = window.CMP?.app ? name + ':' + apiBase() : name; session.token = sessionStorage.getItem(key) || localStorage.getItem(key) || '' }
/** `temp`: chỉ giữ trong tab này (đăng nhập hộ khách). */
export function setToken(t: string, temp = false) {
  session.token = t; session.me = null
  sessionStorage.removeItem(key)
  if (temp) sessionStorage.setItem(key, t)
  else if (t) localStorage.setItem(key, t)
  else localStorage.removeItem(key)
}
export function dropSession() { if (sessionStorage.getItem(key)) { sessionStorage.removeItem(key); session.token = localStorage.getItem(key) || ''; session.me = null } else setToken('') }
let onExpired = () => {}
export const whenExpired = (f: () => void) => { onExpired = f }
export async function request(method: string, path: string, body?: any): Promise<Response> {
  const headers: Record<string, string> = {}
  if (session.token) headers.authorization = `Bearer ${session.token}`
  if (body !== undefined) headers['content-type'] = 'application/json'
  let r: Response
  try { r = await fetch(apiBase() + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) }) } catch { throw new ApiError('network', 'Không kết nối được máy chủ. Kiểm tra mạng rồi thử lại.', 0) }
  if (!r.ok) {
    const e = (await r.json().catch(() => null))?.error
    if (r.status === 401 && session.token && e?.code === 'unauthorized' && !path.startsWith('/api/auth')) { dropSession(); onExpired() }
    throw new ApiError(e?.code || 'http', e?.message || `Máy chủ trả lỗi ${r.status}.`, r.status)
  }
  return r
}
const call = async (m: string, p: string, b?: any) => (await request(m, p, b)).json()
export const api = { get: (p: string) => call('GET', p), post: (p: string, b: any = {}) => call('POST', p, b), put: (p: string, b: any = {}) => call('PUT', p, b), del: (p: string) => call('DELETE', p) }
