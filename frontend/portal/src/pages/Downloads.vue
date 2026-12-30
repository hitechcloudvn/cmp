<script setup lang="ts">
import { t } from '@shared/i18n'
import Load from '@shared/Load.vue'
import { openUrl } from '@shared/ui'
</script>
<template><h1 style="margin-bottom: 18px">{{ t('Tải về') }}</h1><Load v-slot="{ d }" url="/api/client/downloads"><section class="panel"><p v-if="!d.length" class="empty">{{ t('Chưa có tệp nào.') }}</p><table v-else><tbody><tr v-for="x in d" :key="x.id"><td><b>{{ x.title }}</b><div class="small mute">{{ x.category }}<template v-if="x.description"> · {{ x.description }}</template></div></td><td class="r"><button class="btn sm" @click="openUrl(x.url)">{{ t('Tải về') }}</button></td></tr></tbody></table></section></Load></template>
