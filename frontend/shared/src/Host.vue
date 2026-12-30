<script setup lang="ts">
import { nextTick, ref, watch } from 'vue'
import Field from './Field.vue'
import Icon from './Icon.vue'
import { t } from './i18n'
import { dialog, toasts } from './ui'
const el = ref<HTMLDialogElement>(), typed = ref('')
watch(dialog, async d => { typed.value = ''; if (d) { await nextTick(); el.value?.showModal() } })
const ok = () => dialog.value.done(dialog.value.value)
</script>
<template>
  <dialog v-if="dialog" ref="el" :class="{ wide: dialog.wide }" aria-labelledby="dlg-t" @cancel.prevent="dialog.done(null)">
    <form @submit.prevent="ok">
      <h2 id="dlg-t">{{ dialog.title }}</h2>
      <p v-if="dialog.text" class="mute" style="white-space: pre-line">{{ dialog.text }}</p>
      <div v-if="dialog.fields" class="form"><Field v-for="f in dialog.fields" :key="f.key" :f="f" v-model="dialog.value[f.key]" /></div>
      <div v-if="dialog.type" class="field"><label for="dlg-c">{{ t('Gõ “{x}” để xác nhận', { x: dialog.type }) }}</label><input id="dlg-c" v-model="typed" class="in" autocomplete="off" /></div>
      <footer><button type="button" class="btn" @click="dialog.done(null)">{{ t('Đóng') }}</button><button class="btn pri" :class="{ danger: dialog.danger }" :disabled="!!dialog.type && typed !== dialog.type">{{ dialog.ok || t('Đồng ý') }}</button></footer>
    </form>
  </dialog>
  <div class="toasts" role="status" aria-live="polite"><div v-for="x in toasts" :key="x.id" class="toast" :class="{ bad: x.bad }"><Icon :i="x.bad ? 'warn' : 'check'" /><span>{{ t(x.text) }}</span></div></div>
</template>
