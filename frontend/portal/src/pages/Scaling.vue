<script setup lang="ts">
import { ref } from 'vue'
import { api } from '@shared/api'
import Badge from '@shared/Badge.vue'
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { ask, run } from '@shared/ui'
const box = ref<any>(null)
async function edit(g?: any) {
  const ps = (await api.get('/api/public/catalog')).groups.flatMap((x: any) => x.products).filter((p: any) => p.type === 'vm' && Object.values(p.pricing || {}).some((c: any) => c.hourly))
  const os = ps[0]?.options?.find((o: any) => o.type === 'os')
  const v = await ask({ title: g ? t('Sửa nhóm') : t('Tạo nhóm Auto Scaling'), wide: true, text: t('Hệ thống thêm máy khi CPU trung bình cao và bớt khi thấp. Máy tính tiền theo giờ, trừ ví.'), value: g ? { ...g, template: g.options?.template } : { min_size: 1, max_size: 3, cpu_up: 75, cpu_down: 25, cooldown_minutes: 10, enabled: true, template: os?.choices?.[0]?.value }, fields: [{ key: 'name', label: 'Tên nhóm', required: true }, { key: 'product_id', label: 'Gói máy', type: 'select', required: true, options: ps.map((p: any) => ({ value: p.id, label: p.name })) }, ...(os ? [{ key: 'template', label: 'Hệ điều hành', type: 'select', required: true, options: os.choices }] : []), { key: 'min_size', label: 'Ít nhất (máy)', type: 'number' }, { key: 'max_size', label: 'Nhiều nhất (máy)', type: 'number' }, { key: 'cpu_up', label: 'Thêm máy khi CPU trên (%)', type: 'number' }, { key: 'cpu_down', label: 'Bớt máy khi CPU dưới (%)', type: 'number' }, { key: 'cooldown_minutes', label: 'Nghỉ giữa hai lần (phút)', type: 'number' }, { key: 'enabled', label: 'Bật', type: 'bool' }] })
  if (!v) return
  const b: any = { ...v, options: { ...(g?.options || {}), template: v.template } }; for (const k of ['min_size', 'max_size', 'cpu_up', 'cpu_down', 'cooldown_minutes']) b[k] = Number(b[k])
  if (await run(() => (g ? api.put('/api/client/scaling-groups/' + g.id, b) : api.post('/api/client/scaling-groups', b)), 'Đã lưu')) box.value.reload()
}
async function drop(g: any) { if ((await ask({ title: t('Xoá nhóm {x}?', { x: g.name }), danger: true, ok: t('Xoá') })) && (await run(() => api.del('/api/client/scaling-groups/' + g.id), 'Đã xoá'))) box.value.reload() }
</script>
<template><div class="head"><h1>Auto Scaling</h1><button class="btn pri" @click="edit()">{{ t('Tạo nhóm') }}</button></div><Load ref="box" v-slot="{ d }" url="/api/client/scaling-groups" :every="20000"><p v-if="!d.length" class="panel empty">{{ t('Chưa có nhóm nào.') }}</p><div class="stack"><section v-for="g in d" :key="g.id" class="panel"><header><h2>{{ g.name }} <span class="mute small">{{ g.product }}</span></h2><div class="row"><span class="badge" :class="g.enabled ? 'good' : ''">{{ g.enabled ? t('Đang bật') : t('Đang tắt') }}</span><button class="btn sm" @click="edit(g)">{{ t('Sửa') }}</button><button class="btn sm danger" @click="drop(g)">{{ t('Xoá') }}</button></div></header><p class="pad mute">{{ t('{a}–{b} máy. Thêm khi CPU trên {c}%, bớt khi dưới {d}%.', { a: g.min_size, b: g.max_size, c: g.cpu_up, d: g.cpu_down }) }}</p><table v-if="g.members.length"><tbody><tr v-for="m in g.members" :key="m.id"><td><RouterLink :to="'/services/' + m.id">#{{ m.id }}</RouterLink></td><td class="mono">{{ m.ips?.join(', ') }}</td><td class="r"><Badge :v="m.status" /></td></tr></tbody></table></section></div></Load></template>
