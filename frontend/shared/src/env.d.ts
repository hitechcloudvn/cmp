declare module '@novnc/novnc/lib/rfb'
declare module '*.vue' { import type { DefineComponent } from 'vue'; const c: DefineComponent<{}, {}, any>; export default c }
/** `app`: đang chạy trong ứng dụng cài trên máy, địa chỉ máy chủ do người dùng chọn. */
interface Window { CMP?: { api?: string; app?: boolean } }
