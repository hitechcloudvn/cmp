<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import { fromPrice, money, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { cfg, cur } from '../state'
const route = useRoute(), q = ref('')
const unit: Record<string, string> = { monthly: '/tháng', annually: '/năm', hourly: '/giờ', quarterly: '/3 tháng', semiannually: '/6 tháng', biennially: '/2 năm', triennially: '/3 năm', onetime: '' }
const group = computed(() => String(route.params.group || ''))
const list = (d: any) => d.groups.map((g: any) => ({ ...g, products: g.products.filter((p: any) => { const s = q.value.toLowerCase(); return s ? (p.name + ' ' + (p.description || '') + ' ' + g.name).toLowerCase().includes(s) : !group.value || g.slug === group.value }) })).filter((g: any) => g.products.length)
</script>
<template>
  <Load v-slot="{ d }" url="/api/public/catalog">
    <div class="head"><div><h1>{{ t('Dịch vụ') }}</h1><p class="sub">{{ t('Chọn gói, cấu hình rồi đặt hàng. Dịch vụ được tạo sau khi thanh toán.') }}</p></div><input v-model="q" type="search" class="in" style="width: min(280px, 100%)" :placeholder="t('Tìm dịch vụ')" :aria-label="t('Tìm dịch vụ')" /></div>
    <div class="tabs" role="navigation"><RouterLink to="/store" :class="{ on: !group }">{{ t('Tất cả') }}</RouterLink><RouterLink v-for="g in d.groups" :key="g.id" :to="'/store/' + g.slug" :class="{ on: g.slug === group }">{{ g.name }}</RouterLink></div>
    <p v-if="!list(d).length" class="empty">{{ t('Không có dịch vụ nào khớp.') }}</p>
    <section v-for="g in list(d)" :key="g.id" style="margin-bottom: 30px">
      <h2>{{ g.name }}</h2><p v-if="g.description" class="mute" style="margin: 2px 0 12px">{{ g.description }}</p>
      <div class="plans"><article v-for="p in g.products" :key="p.id" class="panel plan">
        <h3 style="font-size: 15px">{{ p.name }}</h3><p v-if="p.description" class="mute small">{{ p.description }}</p>
        <ul v-if="p.features?.length" class="feat"><li v-for="x in p.features.slice(0, 6)" :key="x">{{ x }}</li></ul>
        <div style="margin-top: auto; padding-top: 6px"><template v-if="fromPrice(p.pricing, cur)"><span v-if="Object.keys(p.pricing[cur]).length > 1 || p.options?.length" class="small mute">{{ t('từ') }}&nbsp;</span><b class="num" style="font-size: 18px">{{ money(fromPrice(p.pricing, cur)!.price, cur) }}</b><span class="mute">{{ t(unit[fromPrice(p.pricing, cur)!.cycle]) }}</span></template><span v-else class="mute">{{ t('Báo giá theo nhu cầu') }}</span></div>
        <span v-if="p.stock === 0" class="btn" aria-disabled="true">{{ t('Tạm hết hàng') }}</span><RouterLink v-else-if="fromPrice(p.pricing, cur)" :to="'/configure/' + p.slug" class="btn">{{ t('Cấu hình') }}</RouterLink><RouterLink v-else :to="{ path: '/contact', query: { subject: p.name } }" class="btn">{{ t('Yêu cầu báo giá') }}</RouterLink>
      </article></div>
    </section>
    <section v-if="d.bundles?.length && !group && !q"><h2 style="margin-bottom: 12px">{{ t('Gói kết hợp') }}</h2><div class="plans"><article v-for="b in d.bundles" :key="b.id" class="panel plan"><h3>{{ b.name }}</h3><p class="mute small">{{ b.description }}</p></article></div></section>
  </Load>
</template>
