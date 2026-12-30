<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import RFB from '@novnc/novnc/lib/rfb'
import { t } from './i18n'
const p = defineProps<{ ws: string; password?: string }>()
const el = ref<HTMLElement>(), state = ref('Đang kết nối…')
let rfb: any
onMounted(() => {
  const C = (RFB as any).default || RFB
  rfb = new C(el.value, p.ws, { credentials: { password: p.password || '' }, wsProtocols: ['binary'] })
  rfb.scaleViewport = true
  rfb.addEventListener('connect', () => { state.value = ''; rfb.focus() })
  rfb.addEventListener('disconnect', (e: any) => (state.value = e.detail.clean ? 'Đã ngắt kết nối.' : 'Mất kết nối tới màn hình. Đóng rồi mở lại để lấy phiên mới.'))
  rfb.addEventListener('securityfailure', () => (state.value = 'Máy chủ từ chối mật khẩu màn hình.'))
})
onUnmounted(() => rfb?.disconnect())
const cad = () => { rfb?.sendCtrlAltDel(); rfb?.focus() }
const full = () => el.value?.requestFullscreen()
</script>
<template>
  <div class="stack tight"><div class="row between"><span class="mute" role="status">{{ state ? t(state) : t('Đã kết nối') }}</span><div class="row"><button class="btn sm" @click="cad">Ctrl+Alt+Del</button><button class="btn sm" @click="full">{{ t('Toàn màn hình') }}</button></div></div><div ref="el" style="background: #000; height: min(70vh, 620px); border-radius: 6px; overflow: hidden" /></div>
</template>
