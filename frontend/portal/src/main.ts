import { createApp } from 'vue'
import '@shared/style.css'
import { initSession, session } from '@shared/api'
import { initNative } from '@shared/native'
import App from './App.vue'
import { router } from './router'
import { loadConfig, loadMe } from './state'
initSession('cmp_portal')
initNative()
const root = document.getElementById('app')!
async function boot() {
  root.innerHTML = ''
  try {
    await loadConfig()
    if (session.token) await loadMe().catch(() => {})
    createApp(App).use(router).mount(root)
  } catch (e: any) {
    const p = document.createElement('div'); p.className = 'empty'; p.style.minHeight = '80vh'; p.style.alignContent = 'center'
    const m = document.createElement('p'); m.textContent = e.message
    const b = document.createElement('button'); b.className = 'btn pri'; b.textContent = 'Thử lại'; b.onclick = boot
    p.append(m, b); root.append(p)
  }
}
boot()
