<script setup lang="ts">
import Developers from '@shared/Developers.vue'
import { session } from '@shared/api'
</script>
<template><Developers :tags="session.token ? ['client', 'ai', 'public', 'auth'] : ['public', 'auth', 'client', 'ai']" /></template>
