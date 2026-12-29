<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, session } from '@shared/api'
import { CYCLES, money, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import { addCart, cart, cur, setCart } from '../state'
const route = useRoute(), router = useRouter()
const p = ref<any>(null), err = ref(''), f = reactive<any>({ cycle: '', hostname: '', domain: '', options: {}, ssh_key_ids: [], addons: [] }), adds = ref<any[]>([]), keys = ref<any[]>([]), q = ref<any>(null), qerr = ref('')
const edit = route.query.edit != null ? Number(route.query.edit) : -1
onMounted(async () => {
  try {
    const d = await api.get('/api/public/catalog')
    p.value = d.groups.flatMap((g: any) => g.products).find((x: any) => x.slug === route.params.slug)
    adds.value = d.addons.filter((a: any) => a.product_ids?.includes(p.value?.id))
    if (!p.value) { err.value = 'Không có dịch vụ này hoặc đã ngừng bán.'; return }
    for (const o of p.value.options || []) f.options[o.key] = o.type === 'qty' ? o.min ?? 0 : o.type === 'bool' ? false : o.type === 'text' ? '' : o.choices?.[0]?.value
    f.cycle = cycles.value.includes('monthly') ? 'monthly' : cycles.value[0]
    const old = cart.value[edit]; if (old?.slug === p.value.slug) Object.assign(f, JSON.parse(JSON.stringify(old.item)))
    if (session.token && p.value.options?.some((o: any) => o.type === 'os')) keys.value = await api.get('/api/client/ssh-keys').catch(() => [])
  } catch (e: any) { err.value = e.message }
})
const cycles = computed(() => CYCLES.filter(c => p.value?.pricing?.[cur.value]?.[c]))
const item = computed(() => ({ product_id: p.value?.id, cycle: f.cycle, hostname: f.hostname || undefined, domain: f.domain || undefined, options: f.options, ssh_key_ids: f.ssh_key_ids, addons: f.addons }))
let tm: any, seq = 0
watch([item, cur], () => { clearTimeout(tm); if (f.cycle) tm = setTimeout(async () => { const s = ++seq; try { const r = await api.post('/api/public/quote', { items: [{ ...item.value, domain: f.domain || (p.value.requires_domain ? 'example.com' : undefined) }], currency: cur.value }); if (s === seq) { q.value = r; qerr.value = '' } } catch (e: any) { if (s === seq) { q.value = null; qerr.value = e.message } } }, 250) }, { deep: true })
function add() { const x = { slug: p.value.slug, name: p.value.name, item: JSON.parse(JSON.stringify(item.value)) }; if (edit >= 0 && cart.value[edit]) setCart(cart.value.map((c, i) => (i === edit ? x : c))); else addCart(x); router.push('/cart') }
const extra = (c: any) => { const a = c.pricing?.[cur.value]?.[f.cycle]?.price; return a && Number(a) ? ' (+' + money(a, cur.value) + ')' : '' }
</script>
<template>
  <p v-if="err" class="empty">{{ t(err) }} <RouterLink to="/store">{{ t('Xem các dịch vụ khác') }}</RouterLink></p>
  <div v-else-if="!p" class="skel" />
  <form v-else class="cols side" @submit.prevent="add">
    <div class="stack">
      <div><RouterLink to="/store" class="small">{{ t('Dịch vụ') }}</RouterLink><h1>{{ p.name }}</h1><p class="mute">{{ p.description }}</p></div>
      <section class="panel pad stack tight"><h2>{{ t('Chu kỳ thanh toán') }}</h2><div class="pick" role="radiogroup"><button v-for="c in cycles" :key="c" type="button" role="radio" :aria-checked="f.cycle === c" :class="{ on: f.cycle === c }" @click="f.cycle = c"><b>{{ word(c) }}</b><br /><span class="num mute">{{ money(p.pricing[cur][c].price, cur) }}</span></button></div><p v-if="f.cycle === 'hourly'" class="small mute">{{ t('Tính theo từng giờ, trừ vào ví. Ví cần có sẵn tiền.') }}</p></section>
      <section v-for="o in p.options" :key="o.key" class="panel pad stack tight">
        <template v-if="o.type === 'os'"><h2>{{ t(o.label) }}</h2><div class="pick"><button v-for="c in o.choices" :key="c.value" type="button" :aria-pressed="f.options[o.key] === c.value" :class="{ on: f.options[o.key] === c.value }" @click="f.options[o.key] = c.value">{{ c.label }}{{ extra(c) }}</button></div></template>
        <template v-else-if="o.type === 'select' || o.type === 'region'"><h2>{{ t(o.label) }}</h2><div class="pick"><button v-for="c in o.choices" :key="c.value" type="button" :aria-pressed="f.options[o.key] === c.value" :class="{ on: f.options[o.key] === c.value }" @click="f.options[o.key] = c.value">{{ c.label }}{{ extra(c) }}</button></div></template>
        <div v-else-if="o.type === 'qty'" class="row between"><label :for="'o' + o.key" style="font-weight: 600">{{ t(o.label) }}</label><div class="row"><button type="button" class="btn icon" :aria-label="t('Bớt')" @click="f.options[o.key] = Math.max(o.min ?? 0, Number(f.options[o.key]) - (o.step || 1))">−</button><input :id="'o' + o.key" v-model.number="f.options[o.key]" type="number" class="in num" style="width: 110px; text-align: center" :min="o.min ?? 0" :max="o.max" :step="o.step || 1" /><button type="button" class="btn icon" :aria-label="t('Thêm')" @click="f.options[o.key] = Math.min(o.max ?? 1e9, Number(f.options[o.key]) + (o.step || 1))">+</button></div></div>
        <label v-else-if="o.type === 'bool'" class="chk"><input v-model="f.options[o.key]" type="checkbox" />{{ t(o.label) }}{{ extra(o) }}</label>
        <div v-else class="field"><label :for="'o' + o.key">{{ t(o.label) }}</label><input :id="'o' + o.key" v-model="f.options[o.key]" class="in" /></div>
      </section>
      <section v-if="p.requires_domain || p.options?.some((o: any) => o.type === 'os')" class="panel pad form">
        <div v-if="p.requires_domain" class="field wide"><label for="dm">{{ t('Tên miền dùng cho dịch vụ') }}</label><input id="dm" v-model.trim="f.domain" class="in" required placeholder="tencongty.vn" autocapitalize="off" /><span class="hint">{{ t('Chưa có tên miền?') }} <RouterLink to="/domain-search">{{ t('Tìm và đăng ký') }}</RouterLink></span></div>
        <div v-else class="field wide"><label for="hn">{{ t('Tên máy (không bắt buộc)') }}</label><input id="hn" v-model.trim="f.hostname" class="in" placeholder="web-01" autocapitalize="off" /></div>
        <div v-if="keys.length" class="wide stack tight"><b>{{ t('Khoá SSH') }}</b><label v-for="k in keys" :key="k.id" class="chk"><input v-model="f.ssh_key_ids" type="checkbox" :value="k.id" />{{ k.name }}</label></div>
      </section>
      <section v-if="adds.length" class="panel pad stack tight"><h2>{{ t('Mua thêm') }}</h2><label v-for="a in adds" :key="a.id" class="chk"><input v-model="f.addons" type="checkbox" :value="a.id" /><span>{{ a.name }}{{ extra(a) }}<span v-if="a.description" class="small mute"> {{ a.description }}</span></span></label></section>
    </div>
    <aside class="panel" style="position: sticky; top: 72px"><header><h2>{{ t('Tạm tính') }}</h2></header><div class="pad stack">
      <p v-if="qerr" class="note bad" style="margin: 0">{{ qerr }}</p>
      <dl v-else-if="q" class="kv" style="margin: 0; grid-template-columns: 1fr auto"><dt>{{ word(f.cycle) }}</dt><dd class="num right">{{ money(q.lines[0].recurring, cur) }}</dd><template v-if="Number(q.lines[0].setup)"><dt>{{ t('Phí khởi tạo') }}</dt><dd class="num right">{{ money(q.lines[0].setup, cur) }}</dd></template><template v-if="Number(q.tax)"><dt>{{ q.tax_name }}</dt><dd class="num right">{{ money(q.tax, cur) }}</dd></template><dt style="color: var(--ink); font-weight: 650">{{ t('Trả lần đầu') }}</dt><dd class="num right" style="font-weight: 700; font-size: 17px">{{ money(q.total, cur) }}</dd></dl>
      <button class="btn pri big" :disabled="!q">{{ edit >= 0 ? t('Lưu thay đổi') : t('Thêm vào giỏ') }}</button>
      <ul v-if="p.features?.length" class="feat"><li v-for="x in p.features" :key="x">{{ x }}</li></ul></div></aside>
  </form>
</template>
