import { reactive } from 'vue'
import { lang, t } from './i18n'
export const currencies = reactive<Record<string, any>>({})
export const n = (v: any) => { const x = Number(v); return Number.isFinite(x) ? x : 0 }
const loc = () => (lang.value === 'en' ? 'en-US' : 'vi-VN')
export const num = (v: any, d = 2) => new Intl.NumberFormat(loc(), { maximumFractionDigits: d }).format(n(v))
export function money(v: any, cur = 'VND') {
  if (v === null || v === undefined || v === '') return '—'
  const c = currencies[cur]
  const d = c?.decimals ?? (cur === 'VND' ? 0 : 2)
  const x = n(v)
  // Giá theo giờ thường lẻ hơn đơn vị nhỏ nhất của tiền tệ.
  const s = new Intl.NumberFormat(loc(), { minimumFractionDigits: Math.abs(x) > 0 && Math.abs(x) < 1000 && x % 1 ? 2 : d, maximumFractionDigits: Math.abs(x) < 1000 && x % 1 ? Math.max(d, 4) : d }).format(x)
  return `${c?.prefix || ''}${s}${c ? (c.suffix ? ' ' + c.suffix : '') : ' ' + cur}`
}
export const compact = (v: any) => new Intl.NumberFormat(loc(), { notation: 'compact', maximumFractionDigits: 1 }).format(n(v))
export const day = (v: any) => (v ? new Date(v).toLocaleDateString(loc(), { day: '2-digit', month: '2-digit', year: 'numeric' }) : '—')
export const time = (v: any) => (v ? new Date(v).toLocaleString(loc(), { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit' }) : '—')
export const bytes = (v: any) => { let x = n(v); const u = ['B', 'KB', 'MB', 'GB', 'TB', 'PB']; let i = 0; while (x >= 1000 && i < 5) { x /= 1000; i++ } return `${num(x, x < 10 ? 1 : 0)} ${u[i]}` }
export const CYCLES = ['hourly', 'monthly', 'quarterly', 'semiannually', 'annually', 'biennially', 'triennially', 'onetime']
const words: Record<string, string> = {
  hourly: 'Theo giờ', monthly: 'Hằng tháng', quarterly: '3 tháng', semiannually: '6 tháng', annually: 'Hằng năm', biennially: '2 năm', triennially: '3 năm', onetime: 'Một lần', free: 'Miễn phí',
  active: 'Hoạt động', pending: 'Đang chờ', suspended: 'Tạm ngưng', terminated: 'Đã xoá', cancelled: 'Đã huỷ', fraud: 'Nghi gian lận', inactive: 'Ngừng', closed: 'Đã đóng', expired: 'Hết hạn', failed: 'Lỗi', processing: 'Đang xử lý', provisioning: 'Đang khởi tạo', redemption: 'Chờ chuộc', transferred: 'Đã chuyển đi',
  paid: 'Đã trả', unpaid: 'Chưa trả', refunded: 'Đã hoàn', draft: 'Nháp', sent: 'Đã gửi', accepted: 'Đã nhận', declined: 'Từ chối', queued: 'Chờ chạy', running: 'Đang chạy', stopped: 'Đang tắt', done: 'Xong', ready: 'Sẵn sàng', creating: 'Đang tạo', deleting: 'Đang xoá',
  open: 'Đang mở', customer_reply: 'Khách vừa trả lời', answered: 'Đã trả lời', on_hold: 'Tạm giữ', low: 'Thấp', normal: 'Bình thường', medium: 'Vừa', high: 'Cao', urgent: 'Khẩn cấp', online: 'Trực tuyến', down: 'Mất kết nối', up: 'Hoạt động', paused: 'Đang tắt', ping: 'Gửi thử', unknown: 'Chưa rõ', free_ip: 'Trống', used: 'Đang dùng', reserved: 'Giữ chỗ', cooldown: 'Đang nghỉ', review: 'Chờ duyệt', ok: 'Tốt',
  invoice: 'Hoá đơn', topup: 'Nạp ví', credit_note: 'Phiếu giảm', investigating: 'Đang tìm hiểu', identified: 'Đã rõ nguyên nhân', monitoring: 'Đang theo dõi', resolved: 'Đã xử lý', maintenance: 'Bảo trì', scheduled: 'Đã lên lịch', minor: 'Nhẹ', major: 'Nghiêm trọng', critical: 'Rất nghiêm trọng', info: 'Thông tin',
  start: 'Bật', stop: 'Tắt ngay', shutdown: 'Tắt máy', reboot: 'Khởi động lại', console: 'Màn hình', reinstall: 'Cài lại', rescue: 'Chế độ cứu hộ', unrescue: 'Thoát cứu hộ', sso: 'Vào bảng điều khiển', change_password: 'Đổi mật khẩu', config: 'Tải cấu hình', kubeconfig: 'Tải kubeconfig', rotate: 'Đổi khoá', buckets: 'Danh sách bucket',
  create: 'Tạo', suspend: 'Tạm ngưng', unsuspend: 'Mở lại', terminate: 'Xoá dịch vụ', change_package: 'Áp cấu hình gói', renew: 'Gia hạn', usage: 'Đọc mức dùng', status: 'Đọc trạng thái', migrate: 'Chuyển node', ha_set: 'Bật HA', snapshot_create: 'Tạo snapshot', snapshot_restore: 'Khôi phục snapshot', snapshot_delete: 'Xoá snapshot', backup_create: 'Sao lưu', backup_restore: 'Khôi phục sao lưu', backup_delete: 'Xoá sao lưu', firewall_sync: 'Áp tường lửa', domain_order: 'Đặt tên miền', domain_renew: 'Gia hạn tên miền', domain_op: 'Thao tác tên miền', zone_sync: 'Đồng bộ DNS', ha_start: 'Khởi động ở node khác', eject: 'Tháo đĩa ảo',
  snapshot: 'Snapshot', backup: 'Sao lưu', register: 'Đăng ký', transfer: 'Chuyển về', reseller: 'Đại lý', hosting: 'Hosting', vps: 'VPS', cloud: 'Cloud', baremetal: 'Máy chủ vật lý', gpu: 'GPU', kubernetes: 'Kubernetes', storage: 'Lưu trữ', network: 'Mạng', proxy: 'Proxy', vpn: 'VPN', database: 'Cơ sở dữ liệu', email: 'Email', ssl: 'SSL', license: 'Bản quyền', security: 'Bảo mật', saas: 'Phần mềm', colocation: 'Đặt máy', service: 'Dịch vụ', telecom: 'Viễn thông', other: 'Khác', vm: 'Máy ảo', registrar: 'Nhà đăng ký', gateway: 'Cổng thanh toán', dns: 'DNS',
}
export const word = (k: any): string => (k ? t(words[k] || String(k)) : '—')
export const WORDS = words
export function tone(s: any): string {
  if (['active', 'paid', 'done', 'ready', 'online', 'running', 'accepted', 'resolved', 'ok', 'sent', 'up'].includes(s)) return 'good'
  if (['failed', 'fraud', 'down', 'critical', 'urgent', 'expired', 'redemption', 'major'].includes(s)) return 'bad'
  if (['pending', 'unpaid', 'suspended', 'queued', 'processing', 'provisioning', 'high', 'customer_reply', 'open', 'review', 'creating', 'cooldown', 'investigating', 'identified', 'monitoring', 'minor', 'deleting'].includes(s)) return 'warn'
  return 'mute'
}
/** Chu kỳ rẻ nhất tính theo tháng, để ghi “từ …/tháng”. */
export function fromPrice(pricing: any, cur: string) {
  const p = pricing?.[cur]; if (!p) return null
  const c = ['monthly', 'annually', 'quarterly', 'semiannually', 'biennially', 'triennially', 'hourly', 'onetime'].find(k => p[k])
  return c ? { cycle: c, price: p[c].price } : null
}
