// Dựng hai giao diện web ở chế độ ứng dụng rồi ghép với màn chọn máy chủ vào apps/tauri/ui.
// HCMP_SERVER=https://my.example.com  gắn sẵn địa chỉ, khách mở app là vào thẳng.
// HCMP_ROLE=client|admin              giao diện dùng cho địa chỉ gắn sẵn (mặc định client).
import { execFileSync } from 'node:child_process'
import { cpSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
const here = dirname(fileURLToPath(import.meta.url)), ui = join(here, 'ui'), web = join(here, '../../frontend')
const server = (process.env.HCMP_SERVER || '').replace(/\/$/, ''), role = process.env.HCMP_ROLE === 'admin' ? 'admin' : 'client'
if (server && !/^https:\/\//.test(server)) throw new Error('HCMP_SERVER phải bắt đầu bằng https://')
rmSync(ui, { recursive: true, force: true }); mkdirSync(ui)
for (const a of ['portal', 'admin']) {
  execFileSync(process.execPath, [join(web, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'warn'], { cwd: join(web, a), env: { ...process.env, APP: '1' }, stdio: 'inherit' })
  writeFileSync(join(ui, a, 'config.js'), 'window.CMP = { app: true }\n')
}
cpSync(join(here, 'launcher'), ui, { recursive: true })
writeFileSync(join(ui, 'config.js'), `window.HCMP = ${JSON.stringify({ server, role })}\n`)
// Bản HarmonyOS dùng cùng thư mục giao diện này.
const h = join(here, '../harmony/entry/src/main/resources/rawfile/ui')
rmSync(h, { recursive: true, force: true }); cpSync(ui, h, { recursive: true })
console.log('Đã dựng', ui)
