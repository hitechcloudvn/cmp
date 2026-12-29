<script setup lang="ts">
import { ref } from 'vue'
import { useRoute } from 'vue-router'
import { api } from '@shared/api'
import { money } from '@shared/fmt'
import { t } from '@shared/i18n'
import Icon from '@shared/Icon.vue'
import Load from '@shared/Load.vue'
import { ask, toast } from '@shared/ui'
import { addCart, cart, cur } from '../state'
const q = ref(String(useRoute().query.q || '')), list = ref<any[] | null>(null), busy = ref(false)
async function find() { if (!q.value.trim()) return; busy.value = true; try { list.value = await api.get('/api/public/domains/check?q=' + encodeURIComponent(q.value.trim())) } catch (e: any) { toast(e.message, true) } busy.value = false }
if (q.value) find()
const has = (n: string) => cart.value.some(c => c.item.domain_name === n)
const add = (x: any) => { addCart({ name: x.name, item: { domain_name: x.name, action: 'register', years: 1, privacy: false } }); toast(t('Đã thêm {x} vào giỏ', { x: x.name })) }
async function transfer(name = '') { const v = await ask({ title: t('Chuyển tên miền về đây'), text: t('Mở khoá tên miền và lấy mã EPP ở nhà đăng ký hiện tại trước.'), ok: t('Thêm vào giỏ'), value: { name }, fields: [{ key: 'name', label: 'Tên miền', required: true }, { key: 'epp', label: 'Mã EPP', required: true }] }); if (v) addCart({ name: v.name, item: { domain_name: v.name.trim().toLowerCase(), action: 'transfer', years: 1, epp: v.epp } }) }
</script>
<template>
  <div class="head"><div><h1>{{ t('Tìm tên miền') }}</h1><p class="sub">{{ t('Gõ tên muốn có, kèm đuôi hoặc không.') }}</p></div><button class="btn" @click="transfer()">{{ t('Chuyển tên miền về') }}</button></div>
  <form class="row" style="margin-bottom: 18px" @submit.prevent="find"><input v-model="q" class="in grow" style="min-height: 44px" :aria-label="t('Tên miền')" placeholder="tencongty.vn" autocapitalize="off" /><button class="btn pri big" :disabled="busy"><Icon i="search" />{{ t('Tìm') }}</button><RouterLink v-if="cart.length" to="/cart" class="btn big">{{ t('Tới giỏ hàng') }} ({{ cart.length }})</RouterLink></form>
  <div v-if="list" class="panel tw" style="margin-bottom: 24px"><table><tbody><tr v-for="x in list" :key="x.name"><td><b>{{ x.name }}</b></td><td><span class="badge" :class="x.available ? 'good' : x.available === false ? 'bad' : ''">{{ x.available ? t('Còn trống') : x.available === false ? t('Đã có người dùng') : t('Chưa kiểm tra được') }}</span></td><td class="r"><template v-if="x.pricing?.[cur]">{{ money(x.pricing[cur].register, cur) }}<span class="mute">{{ t('/năm đầu') }}</span></template></td><td class="r"><button v-if="x.available === false" class="btn sm" @click="transfer(x.name)">{{ t('Chuyển về') }}</button><span v-else-if="has(x.name)" class="mute">{{ t('Trong giỏ') }}</span><button v-else-if="x.pricing?.[cur]" class="btn sm pri" @click="add(x)">{{ t('Thêm vào giỏ') }}</button></td></tr></tbody></table></div>
  <Load v-slot="{ d }" url="/api/public/tlds"><section class="panel tw"><header><h2>{{ t('Bảng giá') }}</h2></header><table><thead><tr><th>{{ t('Đuôi') }}</th><th class="r">{{ t('Đăng ký') }}</th><th class="r">{{ t('Gia hạn') }}</th><th class="r">{{ t('Chuyển về') }}</th></tr></thead><tbody><tr v-for="x in d.filter((x: any) => x.pricing?.[cur])" :key="x.tld"><td><b>.{{ x.tld }}</b> <span class="mute small">{{ x.category }}</span></td><td v-for="k in ['register', 'renew', 'transfer']" :key="k" class="r">{{ money(x.pricing[cur][k], cur) }}</td></tr></tbody></table></section></Load>
</template>
