<script setup lang="ts">
// Trò chuyện với trợ lý; mọi thao tác thay đổi đều hiện ra để người dùng duyệt.
import { nextTick, ref, watch } from 'vue'
import { api } from './api'
import { time } from './fmt'
import { t } from './i18n'
import Icon from './Icon.vue'
import Load from './Load.vue'
import { run } from './ui'
const p = defineProps<{ service?: number; human?: boolean; hints?: string[]; auto?: boolean }>()
const emit = defineEmits(['ticket'])
const c = ref<any>(null), text = ref(''), busy = ref(false), box = ref<HTMLElement>(), list = ref<any>(null), auto = ref(false)
watch(c, () => nextTick(() => box.value?.scrollTo(0, box.value.scrollHeight)))
async function send(m = text.value) {
  if (!m.trim() || busy.value) return
  busy.value = true; text.value = ''
  if (c.value) c.value = { ...c.value, messages: [...c.value.messages, { id: -1, role: 'user', content: m }] }
  const r = await run(() => api.post(p.service ? '/api/ai/agent' : '/api/ai/chat', { message: m, conversation_id: c.value?.id, service_id: p.service, mode: auto.value ? 'auto' : 'confirm' }))
  if (r) c.value = r; else text.value = m
  busy.value = false; list.value?.reload()
}
async function answer(a: any, yes: boolean) { busy.value = true; const r = await run(() => api.post(`/api/ai/actions/${a.id}/${yes ? 'approve' : 'reject'}`)); if (r) c.value = r; busy.value = false }
async function human() { const r = await run(() => api.post(`/api/ai/conversations/${c.value.id}/human`), 'Đã chuyển cho nhân viên'); if (r) emit('ticket', r.ticket_id) }
const open = async (id: number) => { const r = await run(() => api.get('/api/ai/conversations/' + id)); if (r) c.value = r }
const shown = (l: any[]) => l.filter(m => m.content && (m.role !== 'tool' || p.service))
</script>
<template>
  <div class="cols side">
    <section class="panel" style="display: grid; grid-template-rows: 1fr auto; height: min(74vh, 760px)">
      <div ref="box" class="pad stack" style="overflow-y: auto; align-content: start" aria-live="polite">
        <div v-if="!c" class="empty"><Icon i="spark" :s="28" /><p>{{ service ? t('Mô tả việc cần làm trên máy chủ. Trợ lý hỏi bạn trước khi chạy lệnh có thay đổi.') : t('Hỏi về dịch vụ, hoá đơn, tên miền hoặc nhờ làm giúp một việc.') }}</p><div class="row" style="justify-content: center"><button v-for="h in hints || []" :key="h" class="btn sm" style="white-space: normal; height: auto; padding-block: 6px" @click="send(h)">{{ h }}</button></div></div>
        <template v-for="m in shown(c?.messages || [])" :key="m.id"><details v-if="m.role === 'tool'"><summary class="small mute">{{ t('Kết quả lệnh') }}</summary><pre class="pre">{{ m.content }}</pre></details><div v-else class="bubble" :class="{ me: m.role === 'user' }">{{ m.content }}</div></template>
        <div v-for="a in c?.pending || []" :key="a.id" class="panel pad stack tight" style="border-color: var(--accent)"><b>{{ t('Trợ lý muốn thực hiện') }}</b><p>{{ a.summary }}</p><pre v-if="a.args?.command" class="pre">{{ a.args.command }}</pre><div class="row"><button class="btn pri" :disabled="busy" @click="answer(a, true)">{{ t('Cho phép') }}</button><button class="btn" :disabled="busy" @click="answer(a, false)">{{ t('Từ chối') }}</button></div></div>
        <p v-if="busy" class="mute">{{ t('Đang xử lý…') }}</p>
      </div>
      <form class="pad stack tight" style="border-top: 1px solid var(--line)" @submit.prevent="send()"><textarea v-model="text" class="in" rows="2" style="min-height: 58px" :aria-label="t('Tin nhắn')" :placeholder="t('Nhập tin nhắn')" @keydown.enter.exact.prevent="send()" /><div class="row between"><label v-if="auto !== undefined && service" class="chk small"><input v-model="auto" type="checkbox" />{{ t('Tự chạy, không hỏi lại từng lệnh') }}</label><span v-else /><button class="btn pri" :disabled="busy"><Icon i="send" />{{ t('Gửi') }}</button></div></form>
    </section>
    <aside class="stack"><button class="btn" @click="c = null">{{ t('Cuộc trò chuyện mới') }}</button><button v-if="human && c && !c.ticket_id" class="btn" @click="human">{{ t('Chuyển cho nhân viên') }}</button><section class="panel"><header><h3>{{ t('Gần đây') }}</h3></header><Load ref="list" v-slot="{ d }" url="/api/ai/conversations"><p v-if="!d.length" class="pad mute">{{ t('Chưa có cuộc trò chuyện nào.') }}</p><button v-for="x in d.slice(0, 12)" :key="x.id" class="btn ghost" style="width: 100%; justify-content: flex-start; height: auto; padding: 9px 14px; text-align: left; white-space: normal" @click="open(x.id)"><span>{{ x.title || x.first || '#' + x.id }}<br /><span class="small mute">{{ time(x.updated_at || x.created_at) }}</span></span></button></Load></section></aside>
  </div>
</template>
