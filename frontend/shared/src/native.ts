// Phần nối với ứng dụng cài trên máy. Trong trình duyệt thường, mọi hàm ở đây không làm gì.
import { session } from './api'
type Bridge = { open(u: string): Promise<any>; save(name: string, base64: string): Promise<any>; notify(title: string, body: string): Promise<any>; print?(): Promise<any> }
const w = window as any
export const inApp = !!w.CMP?.app
function bridge(): Bridge | null {
  const i = w.__TAURI__?.core?.invoke
  if (i) return { open: u => i('plugin:opener|open_url', { url: u }), save: (name, data) => i('save_file', { name, data }), notify: (title, body) => i('notify', { title, body }), print: /Android|iPhone|iPad/.test(navigator.userAgent) ? undefined : () => i('print_page') }
  const h = w.hcmpNative // HarmonyOS
  return h ? { open: async u => h.open(u), save: async (n, d) => h.save(n, d), notify: async (t, b) => h.notify(t, b) } : null
}
export const native = inApp ? bridge() : null
export const canPrint = !inApp || !!native?.print
export const print = () => (native?.print ? native.print() : window.print())
/** Về màn chọn máy chủ. */
export const switchServer = () => location.assign('../index.html?pick=1')
export const toBase64 = (s: string) => { const b = new TextEncoder().encode(s); let o = ''; for (let i = 0; i < b.length; i += 8192) o += String.fromCharCode(...b.subarray(i, i + 8192)); return btoa(o) }

/** Liên kết ra ngoài mở bằng trình duyệt của máy; ứng dụng để nền quá 5 phút thì hỏi khoá lại. */
export function initNative() {
  if (!native) return
  document.addEventListener('click', e => {
    const a = (e.target as Element)?.closest?.('a[href]') as HTMLAnchorElement | null
    if (!a || !/^(https?|mailto|tel):/i.test(a.getAttribute('href') || '')) return
    e.preventDefault(); native!.open(a.href).catch(() => {})
  }, true)
  let left = 0
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) left = Date.now()
    else if (left && Date.now() - left > 300000 && localStorage.getItem('cmp_lock') === '1') location.assign('../index.html')
  })
}
/** Hỏi thông báo mới mỗi phút khi ứng dụng đang mở và đẩy ra khay thông báo của máy. */
export function watchNotes(get: () => Promise<any[]>) {
  if (!native) return
  const k = 'cmp_seen:' + localStorage.getItem('cmp_server')
  const tick = async () => {
    if (!session.token) return
    const l = await get().catch(() => null); if (!l?.length) return
    const seen = +(localStorage.getItem(k) || 0), top = Math.max(...l.map(x => +x.id))
    if (seen) for (const x of l.filter(x => +x.id > seen).slice(0, 3)) native!.notify(x.title, x.body || '').catch(() => {})
    localStorage.setItem(k, String(top))
  }
  tick(); setInterval(tick, 60000)
}
