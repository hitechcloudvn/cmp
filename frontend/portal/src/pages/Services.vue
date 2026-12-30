<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import Badge from '@shared/Badge.vue'
import { day, money, word } from '@shared/fmt'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
const router = useRouter(), q = ref(''), all = ref(false)
const pick = (d: any[]) => d.filter(s => (all.value || !['terminated', 'cancelled'].includes(s.status)) && (s.name + s.domain + s.ips.join() + s.product).toLowerCase().includes(q.value.toLowerCase()))
</script>
<template>
  <div class="head"><h1>{{ t('Dịch vụ') }}</h1><div class="row"><label class="chk small"><input v-model="all" type="checkbox" />{{ t('Gồm cả đã xoá') }}</label><input v-model="q" type="search" class="in" style="width: 230px" :placeholder="t('Tên, IP, tên miền')" :aria-label="t('Tìm')" /></div></div>
  <Load v-slot="{ d }" url="/api/client/services" :every="20000"><section class="panel tw"><div v-if="!pick(d).length" class="empty"><p>{{ d.length ? t('Không có dịch vụ nào khớp.') : t('Bạn chưa có dịch vụ nào.') }}</p><RouterLink to="/store" class="btn pri">{{ t('Mua dịch vụ') }}</RouterLink></div>
    <table v-else><thead><tr><th>{{ t('Tên') }}</th><th>IP</th><th>{{ t('Trạng thái') }}</th><th>{{ t('Tới hạn') }}</th><th class="r">{{ t('Giá') }}</th></tr></thead><tbody><tr v-for="s in pick(d)" :key="s.id" class="link" @click="router.push('/services/' + s.id)"><td><RouterLink :to="'/services/' + s.id" @click.stop><b>{{ s.name }}</b></RouterLink><div class="small mute">{{ s.domain || s.product }}<template v-if="s.location"> · {{ s.location }}</template></div></td><td class="mono">{{ s.ips[0] || '—' }}<span v-if="s.ips.length > 1" class="mute"> +{{ s.ips.length - 1 }}</span></td><td><Badge :v="s.status === 'active' && s.power ? s.power : s.status" /></td><td class="nowrap">{{ s.cycle === 'hourly' ? word('hourly') : day(s.next_due_at) }}</td><td class="r">{{ money(s.recurring_amount, s.currency) }}</td></tr></tbody></table></section></Load>
</template>
