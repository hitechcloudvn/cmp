import { ref, watchEffect } from 'vue'
import en from './en.json'
// Khoá bắt đầu bằng ~ là nhãn do máy chủ gửi về.
const dict = en as Record<string, string>
export const lang = ref<string>(localStorage.getItem('cmp_lang') || (navigator.language.startsWith('en') ? 'en' : 'vi'))
watchEffect(() => { document.documentElement.lang = lang.value; localStorage.setItem('cmp_lang', lang.value) })
/** Chuỗi gốc là tiếng Việt; tiếng Anh tra trong en.json, thiếu thì giữ tiếng Việt. `{x}` được thay bằng tham số. */
export function t(s: string, p?: Record<string, any>): string {
  let o = lang.value === 'en' ? dict[s] ?? dict['~' + s] ?? s : s
  if (p) for (const k in p) o = o.replaceAll(`{${k}}`, String(p[k]))
  return o
}
export const theme = ref<string>(localStorage.getItem('cmp_theme') || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'))
watchEffect(() => { document.documentElement.dataset.theme = theme.value; localStorage.setItem('cmp_theme', theme.value) })
