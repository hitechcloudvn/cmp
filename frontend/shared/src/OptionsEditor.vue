<script setup lang="ts">
import PricingEditor from './PricingEditor.vue'
import { t } from './i18n'
const m = defineModel<any[] | null>()
const kinds = [['select', 'Danh sách chọn'], ['os', 'Hệ điều hành (từ thư viện)'], ['qty', 'Số lượng'], ['bool', 'Bật/tắt'], ['text', 'Chữ tự do']]
const set = (i: number, k: string, v: any) => { const l = JSON.parse(JSON.stringify(m.value || [])); l[i][k] = v; m.value = l }
const choice = (i: number, j: number, k: string, v: any) => { const l = JSON.parse(JSON.stringify(m.value)); l[i].choices[j][k] = v; m.value = l }
const add = () => (m.value = [...(m.value || []), { key: '', label: '', type: 'select', choices: [] }])
const push = (i: number) => { const l = JSON.parse(JSON.stringify(m.value)); (l[i].choices ||= []).push({ value: '', label: '' }); m.value = l }
const drop = (i: number, j?: number) => { const l = JSON.parse(JSON.stringify(m.value)); j === undefined ? l.splice(i, 1) : l[i].choices.splice(j, 1); m.value = l }
const val = (e: Event) => (e.target as HTMLInputElement).value
</script>
<template>
  <div class="stack tight">
    <div v-for="(o, i) in m || []" :key="i" class="panel pad stack tight">
      <div class="form">
        <div class="field"><label>{{ t('Tên hiển thị') }}<input class="in" :value="o.label" @change="set(i, 'label', val($event))" /></label></div>
        <div class="field"><label>{{ t('Khoá gửi cho module') }}<input class="in mono" :value="o.key" placeholder="ram_mb" @change="set(i, 'key', val($event))" /></label></div>
        <div class="field"><label>{{ t('Kiểu') }}<select class="in" :value="o.type" @change="set(i, 'type', val($event))"><option v-for="k in kinds" :key="k[0]" :value="k[0]">{{ t(k[1]) }}</option></select></label></div>
        <template v-if="o.type === 'qty'"><div v-for="k in [['min', 'Ít nhất'], ['max', 'Nhiều nhất'], ['step', 'Bước'], ['included', 'Đã gồm trong giá']]" :key="k[0]" class="field"><label>{{ t(k[1]) }}<input class="in" inputmode="numeric" :value="o[k[0]] ?? ''" @change="set(i, k[0], val($event) === '' ? undefined : Number(val($event)))" /></label></div></template>
      </div>
      <label v-if="o.type === 'qty'" class="chk"><input type="checkbox" :checked="o.add" @change="set(i, 'add', ($event.target as any).checked)" />{{ t('Cộng thêm vào cấu hình gốc của gói') }}</label>
      <details v-if="['qty', 'bool'].includes(o.type)"><summary>{{ t('Giá cộng thêm') }}</summary><PricingEditor :model-value="o.pricing" @update:model-value="set(i, 'pricing', $event)" /></details>
      <template v-if="o.type === 'select'"><div v-for="(c, j) in o.choices || []" :key="j" class="stack tight"><div class="row"><input class="in" style="flex: 1" :aria-label="t('Nhãn')" :placeholder="t('Nhãn')" :value="c.label" @change="choice(i, Number(j), 'label', val($event))" /><input class="in mono" style="flex: 1" :aria-label="t('Giá trị')" :placeholder="t('Giá trị')" :value="c.value" @change="choice(i, Number(j), 'value', val($event))" /><button type="button" class="btn sm ghost" @click="drop(i, Number(j))">{{ t('Bỏ') }}</button></div><details><summary class="small">{{ t('Giá cộng thêm') }}</summary><PricingEditor :model-value="c.pricing" @update:model-value="choice(i, Number(j), 'pricing', $event)" /></details></div><button type="button" class="btn sm" style="justify-self: start" @click="push(i)">{{ t('Thêm lựa chọn') }}</button></template>
      <button type="button" class="btn sm danger" style="justify-self: start" @click="drop(i)">{{ t('Xoá tuỳ chọn này') }}</button>
    </div>
    <button type="button" class="btn sm" style="justify-self: start" @click="add">{{ t('Thêm tuỳ chọn') }}</button>
  </div>
</template>
