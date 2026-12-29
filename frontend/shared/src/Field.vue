<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import { api } from './api'
import { word } from './fmt'
import { t } from './i18n'
import OptionsEditor from './OptionsEditor.vue'
import PricingEditor from './PricingEditor.vue'
const p = defineProps<{ f: any }>()
const m = defineModel<any>()
const id = useId()
const wide = computed(() => ['textarea', 'json', 'pricing', 'options', 'ids'].includes(p.f.type) || p.f.wide)
// ---- chọn bản ghi khác ----
const found = ref<any[]>([]), q = ref(''), label = ref(''), open = ref(false)
let timer: any
async function look() { try { found.value = await api.get(`/api/admin/lookup/${p.f.refers}?q=${encodeURIComponent(q.value)}`) } catch { found.value = [] } }
function type() { clearTimeout(timer); timer = setTimeout(look, 250) }
async function resolve() {
  if (p.f.type === 'ref' && m.value != null && m.value !== '') { if (p.f.label0) { label.value = p.f.label0; return } await look(); label.value = found.value.find(x => String(x.id) === String(m.value))?.label || `#${m.value}` }
  if (p.f.type === 'ids') { await look(); for (const i of m.value || []) names.value[i] = found.value.find(x => x.id === i)?.label || `#${i}` }
}
const names = ref<Record<string, string>>({})
if (p.f.refers) resolve()
watch(m, v => { if (p.f.type === 'ref' && (v == null || v === '')) label.value = '' })
function choose(x: any) { if (p.f.type === 'ids') { names.value[x.id] = x.label; m.value = [...new Set([...(m.value || []), x.id])] } else { m.value = x.id; label.value = x.label } open.value = false; q.value = '' }
const blur = () => setTimeout(() => (open.value = false), 180)
// ---- kiểu đặc biệt ----
const tags = computed({ get: () => (m.value || []).join(', '), set: v => (m.value = v.split(',').map((x: string) => x.trim()).filter(Boolean)) })
const raw = ref(m.value == null ? '' : JSON.stringify(m.value, null, 2)), jerr = ref('')
function parse() { if (!raw.value.trim()) { m.value = null; jerr.value = ''; return } try { m.value = JSON.parse(raw.value); jerr.value = '' } catch (e: any) { jerr.value = t('JSON chưa đúng: ') + e.message } }
const dt = computed({ get: () => { if (!m.value) return ''; const d = new Date(m.value); return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16) }, set: v => (m.value = v ? new Date(v).toISOString() : null) })
const opts = computed(() => (p.f.options || []).map((o: any) => (typeof o === 'object' ? o : { value: o, label: word(o) })))
</script>
<template>
  <div class="field" :class="{ wide }">
    <label v-if="f.type === 'bool'" class="chk"><input v-model="m" type="checkbox" /><span>{{ t(f.label) }}</span></label>
    <template v-else>
      <label :for="id">{{ t(f.label) }}<span v-if="f.required" class="mute"> *</span></label>
      <select v-if="f.type === 'select' || f.type === 'module'" :id="id" v-model="m" class="in" :required="f.required"><option v-if="!f.required" :value="null">—</option><option v-for="o in opts" :key="o.value" :value="o.value">{{ o.label }}</option></select>
      <textarea v-else-if="f.type === 'textarea'" :id="id" v-model="m" class="in" :rows="f.rows || 4" :required="f.required" :placeholder="f.placeholder" />
      <template v-else-if="f.type === 'json'"><textarea :id="id" v-model="raw" class="in mono" rows="5" spellcheck="false" @blur="parse" /><span v-if="jerr" class="small" style="color: var(--bad)">{{ jerr }}</span></template>
      <PricingEditor v-else-if="f.type === 'pricing'" v-model="m" />
      <OptionsEditor v-else-if="f.type === 'options'" v-model="m" />
      <input v-else-if="f.type === 'tags'" :id="id" v-model.lazy="tags" class="in" :placeholder="t('cách nhau bằng dấu phẩy')" />
      <input v-else-if="f.type === 'date'" :id="id" v-model="dt" type="datetime-local" class="in" />
      <div v-else-if="f.type === 'ref' || f.type === 'ids'" style="position: relative">
        <div v-if="f.type === 'ids' && m?.length" class="row" style="gap: 6px; margin-bottom: 6px"><button v-for="i in m" :key="i" type="button" class="btn sm" :aria-label="t('Bỏ') + ' ' + names[i]" @click="m = m.filter((x: any) => x !== i)">{{ names[i] || '#' + i }} ×</button></div>
        <input :id="id" class="in" role="combobox" :aria-expanded="open" autocomplete="off" :placeholder="f.type === 'ids' ? t('Tìm để thêm') : label || t('Tìm để chọn')" :value="open ? q : label" :required="f.required && !label" @focus="open = true; q = ''; look()" @input="q = ($event.target as any).value; type()" @blur="blur" />
        <button v-if="f.type === 'ref' && m && !f.required" type="button" class="btn ghost sm" style="position: absolute; right: 3px; top: 4px" :aria-label="t('Bỏ chọn')" @click="m = null">×</button>
        <div v-if="open" class="panel" style="position: absolute; z-index: 30; left: 0; right: 0; max-height: 260px; overflow: auto; box-shadow: 0 8px 24px rgb(0 0 0 / .16)"><button v-for="x in found" :key="x.id" type="button" class="btn ghost" style="width: 100%; justify-content: flex-start; border-radius: 0" @mousedown.prevent="choose(x)">{{ x.label }}</button><p v-if="!found.length" class="pad mute">{{ t('Không tìm thấy') }}</p></div>
      </div>
      <input v-else :id="id" v-model="m" class="in" :type="f.type === 'secret' || f.type === 'password' ? 'password' : f.type === 'email' ? 'email' : 'text'" :inputmode="f.type === 'number' || f.type === 'money' ? 'decimal' : undefined" :autocomplete="f.auto || (f.type === 'secret' || f.type === 'password' ? 'new-password' : 'off')" :required="f.required" :placeholder="f.placeholder || (f.set ? t('Đã lưu, để trống nếu không đổi') : '')" />
    </template>
    <span v-if="f.help" class="hint">{{ t(f.help) }}</span>
  </div>
</template>
