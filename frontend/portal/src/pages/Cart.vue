<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { api, session } from '@shared/api'
import { money, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import { toast } from '@shared/ui'
import { cart, cfg, cur, loadMe, setCart } from '../state'
const router = useRouter(), promo = ref(''), used = ref(''), notes = ref(''), agree = ref(false), q = ref<any>(null), err = ref(''), busy = ref(false)
const items = computed(() => cart.value.map(c => c.item))
async function quote() { if (!items.value.length) { q.value = null; return } try { q.value = await api.post('/api/public/quote', { items: items.value, promo: used.value || undefined, currency: cur.value }); err.value = '' } catch (e: any) { if (used.value) { toast(e.message, true); used.value = ''; return quote() } q.value = null; err.value = e.message } }
watch([items, cur], quote, { immediate: true })
const apply = () => { used.value = promo.value.trim(); quote() }
const drop = (i: number) => setCart(cart.value.filter((_, j) => j !== i))
const lines = (i: number) => (q.value?.lines || []).filter((l: any) => l.meta?.index === i)
async function order() {
  if (!session.token) return router.push({ path: '/login', query: { next: '/cart' } })
  busy.value = true
  try {
    const r = await api.post('/api/client/orders', { items: items.value, promo: used.value || undefined, notes: notes.value })
    setCart([]); await loadMe().catch(() => {})
    toast(r.status === 'review' ? t('Đã nhận đơn {x}. Nhân viên sẽ kiểm tra trước khi xử lý.', { x: r.number }) : t('Đã đặt đơn {x}', { x: r.number }))
    router.push(r.invoice_id && !r.paid ? '/invoices/' + r.invoice_id : '/services')
  } catch (e: any) { toast(e.message, true) }
  busy.value = false
}
</script>
<template>
  <h1 style="margin-bottom: 18px">{{ t('Giỏ hàng') }}</h1>
  <div v-if="!cart.length" class="panel empty"><Icon i="cart" :s="28" /><p>{{ t('Giỏ đang trống.') }}</p><RouterLink to="/store" class="btn pri">{{ t('Xem dịch vụ') }}</RouterLink></div>
  <div v-else class="cols side">
    <section class="panel"><div v-for="(c, i) in cart" :key="i" class="pad row between" style="border-bottom: 1px solid var(--line); align-items: flex-start"><div class="grow"><b>{{ c.name }}</b><div class="small mute">{{ c.item.cycle ? word(c.item.cycle) : t('{n} năm', { n: c.item.years }) }}<template v-if="c.item.domain || c.item.hostname"> · {{ c.item.domain || c.item.hostname }}</template></div><div v-for="(l, k) in lines(i)" :key="k" class="small">{{ l.description }}</div></div><div class="row"><b class="num">{{ money(lines(i).reduce((a: number, l: any) => a + Number(l.amount), 0), cur) }}</b><RouterLink v-if="c.slug" :to="{ path: '/configure/' + c.slug, query: { edit: i } }" class="btn sm">{{ t('Sửa') }}</RouterLink><button class="btn sm danger" @click="drop(i)">{{ t('Bỏ') }}</button></div></div>
      <div class="pad field"><label for="nt">{{ t('Ghi chú cho đơn hàng') }}</label><textarea id="nt" v-model="notes" class="in" rows="2" style="min-height: 60px" /></div></section>
    <aside class="panel pad stack"><form class="row" @submit.prevent="apply"><input v-model="promo" class="in grow" style="width: auto" :placeholder="t('Mã giảm giá')" :aria-label="t('Mã giảm giá')" /><button class="btn">{{ t('Áp dụng') }}</button></form>
      <p v-if="err" class="note bad" style="margin: 0">{{ err }}</p>
      <dl v-if="q" class="kv" style="margin: 0; grid-template-columns: 1fr auto"><dt>{{ t('Tạm tính') }}</dt><dd class="num right">{{ money(q.subtotal, cur) }}</dd><template v-if="Number(q.discount)"><dt>{{ t('Giảm giá') }}</dt><dd class="num right">−{{ money(q.discount, cur) }}</dd></template><template v-if="Number(q.tax)"><dt>{{ q.tax_name }}</dt><dd class="num right">{{ money(q.tax, cur) }}</dd></template><dt style="color: var(--ink); font-weight: 650">{{ t('Tổng cộng') }}</dt><dd class="num right" style="font-size: 19px; font-weight: 700">{{ money(q.total, cur) }}</dd></dl>
      <p v-if="Number(q?.wallet_required)" class="small mute">{{ t('Dịch vụ theo giờ cần ví có ít nhất {x}.', { x: money(q.wallet_required, cur) }) }}</p>
      <label v-if="cfg.brand.terms_url" class="chk small"><input v-model="agree" type="checkbox" /><span>{{ t('Tôi đồng ý với') }} <a :href="cfg.brand.terms_url" target="_blank" rel="noopener">{{ t('điều khoản dịch vụ') }}</a></span></label>
      <button class="btn pri big" :disabled="!q || busy || (!!cfg.brand.terms_url && !agree)" @click="order">{{ session.token ? t('Đặt hàng') : t('Đăng nhập để đặt hàng') }}</button><RouterLink v-if="!session.token" :to="{ path: '/register', query: { next: '/cart' } }" class="right small">{{ t('Tạo tài khoản mới') }}</RouterLink></aside>
  </div>
</template>
