import { reactive, ref } from 'vue'
import { native, toBase64 } from './native'
export const toasts = reactive<{ id: number; text: string; bad: boolean }[]>([])
let id = 0
export function toast(text: string, bad = false) { const x = { id: ++id, text, bad }; toasts.push(x); setTimeout(() => { const i = toasts.findIndex(y => y.id === x.id); if (i >= 0) toasts.splice(i, 1) }, bad ? 8000 : 3500) }
export const dialog = ref<any>(null)
/** Hộp hỏi lại. `type` bắt người dùng gõ đúng chữ đó trước khi làm việc không hoàn lại được. */
export const ask = (o: { title: string; text?: string; ok?: string; danger?: boolean; type?: string; fields?: any[]; value?: any; wide?: boolean }): Promise<any | null> => new Promise(done => { dialog.value = { ...o, value: { ...(o.value || {}) }, done: (v: any) => { dialog.value = null; done(v) } } })
export async function run<T>(f: () => Promise<T>, ok?: string): Promise<T | undefined> { try { const r = await f(); if (ok) toast(ok); return r } catch (e: any) { toast(e.message, true) } }
export async function copy(s: string, msg = 'Đã sao chép') { try { await navigator.clipboard.writeText(s); toast(msg) } catch { toast('Trình duyệt không cho sao chép', true) } }
export function save(name: string, content: string, type = 'text/plain') { if (native) { native.save(name, toBase64(content)).then(ok => ok !== false && toast('Đã lưu tệp'), e => toast(String(e?.message || e), true)); return } const a = document.createElement('a'); a.href = URL.createObjectURL(new Blob([content], { type })); a.download = name; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 1000) }
/** Chỉ mở địa chỉ web thật, không mở javascript: hay data:. */
export function openUrl(u: string, same = false) { if (!/^https?:\/\//i.test(u)) return toast('Địa chỉ không hợp lệ', true); if (native) return void native.open(u).catch(() => toast('Không mở được trình duyệt', true)); same ? location.assign(u) : window.open(u, '_blank', 'noopener') }
