<script setup lang="ts">
import { ref } from 'vue';
import SessionModal from './components/SessionModal.vue';
import TopNav from './components/TopNav.vue';

const sessionModalOpen = ref(false);
</script>

<template>
  <div class="app-shell">
    <TopNav @open-session="sessionModalOpen = true" />
    <main class="main-container">
      <NuxtPage @open-session="sessionModalOpen = true" />
    </main>
    <SessionModal :open="sessionModalOpen" @close="sessionModalOpen = false" />
  </div>
</template>
