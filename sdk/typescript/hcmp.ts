// SPDX-License-Identifier: MIT
// Copyright (c) 2026 HiTechCloud
// HiTechCloud CMP cho TypeScript/JavaScript. Không phụ thuộc thư viện nào, chạy trên Node 20+, Bun, Deno.
export class HcmpError extends Error {
  code: string; status: number
  constructor(code: string, message: string, status: number) { super(message); this.code = code; this.status = status }
}
export type Options = { url: string; key: string; timeoutMs?: number; retries?: number }
const sleep = (ms: number) => new Promise(r => setTimeout(r, ms))

export class Hcmp {
  private url: string; private key: string; private timeout: number; private retries: number
  constructor(o: Options) { this.url = o.url.replace(/\/$/, ''); this.key = o.key; this.timeout = o.timeoutMs ?? 60_000; this.retries = o.retries ?? 3 }
  get = <T = any>(path: string, query: Record<string, any> = {}) => { const q = new URLSearchParams(Object.entries(query).filter(x => x[1] != null).map(([k, v]) => [k, String(v)])); return this.request<T>('GET', path + (q.size ? '?' + q : '')) }
  /** `idempotencyKey`: đặt theo mã giao dịch của bạn để chạy lại chương trình cũng không tạo trùng. */
  post = <T = any>(path: string, body: unknown = {}, idempotencyKey: string = crypto.randomUUID()) => this.request<T>('POST', path, body, idempotencyKey)
  put = <T = any>(path: string, body: unknown = {}) => this.request<T>('PUT', path, body)
  delete = <T = any>(path: string) => this.request<T>('DELETE', path)
  /** Thử lại khi mất mạng, 429 và 502–504. POST luôn kèm khoá chống trùng nên thử lại an toàn. */
  async request<T = any>(method: string, path: string, body?: unknown, idem?: string): Promise<T> {
    for (let n = 0; ; n++) {
      let r: Response | undefined, err: unknown
      try { r = await fetch(this.url + path, { method, signal: AbortSignal.timeout(this.timeout), headers: { authorization: `Bearer ${this.key}`, ...(body === undefined ? {} : { 'content-type': 'application/json' }), ...(idem ? { 'idempotency-key': idem } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) }) } catch (e) { err = e }
      if (r?.ok) return (await r.json()) as T
      if (n < this.retries && (!r || [429, 502, 503, 504].includes(r.status))) { const w = Number(r?.headers.get('retry-after')); await sleep(w > 0 ? Math.min(w, 60) * 1000 : 500 * 2 ** n); continue }
      if (!r) throw new HcmpError('network', String((err as Error)?.message || err), 0)
      const e = ((await r.json().catch(() => null)) as any)?.error
      throw new HcmpError(e?.code || 'http', e?.message || `HTTP ${r.status}`, r.status)
    }
  }
}
/** Kiểm tra chữ ký webhook trên phần thân gốc, chưa phân tích. Sai hoặc quá 5 phút thì trả `false`. */
export async function verifyWebhook(secret: string, timestamp: string, body: string, signature: string, toleranceSec = 300): Promise<boolean> {
  if (!/^\d+$/.test(timestamp) || !/^[0-9a-f]{64}$/i.test(signature) || Math.abs(Date.now() / 1000 - Number(timestamp)) > toleranceSec) return false
  const enc = new TextEncoder(), k = await crypto.subtle.importKey('raw', enc.encode(secret), { name: 'HMAC', hash: 'SHA-256' }, false, ['verify'])
  return crypto.subtle.verify('HMAC', k, Uint8Array.from(signature.match(/../g)!, h => parseInt(h, 16)), enc.encode(`${timestamp}.${body}`))
}
