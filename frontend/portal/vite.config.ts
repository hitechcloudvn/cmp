import { fileURLToPath } from 'node:url'
import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vite'
const api = process.env.CMP_API || 'http://127.0.0.1:8088'
const proxy = Object.fromEntries(['/api', '/v1', '/mcp'].map(k => [k, { target: api, ws: true }]))
// APP=1: bản nhúng vào ứng dụng máy tính/điện thoại, dùng đường dẫn tương đối.
export default defineConfig({
  base: process.env.APP ? './' : '/',
  plugins: [vue()],
  resolve: { alias: { '@shared': fileURLToPath(new URL('../shared/src', import.meta.url)) } },
  server: { port: 5174, proxy }, preview: { port: 5174, proxy },
  build: { target: 'es2022', outDir: process.env.APP ? '../../apps/tauri/ui/portal' : 'dist', emptyOutDir: true, chunkSizeWarningLimit: 700 },
})
