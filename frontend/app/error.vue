<script setup lang="ts">
/**
 * One page for every failure: unknown links (404) and anything that crashed. It says what
 * happened in plain words and offers a way back, never a dead end or a stack trace.
 */
import type { NuxtError } from '#app';
import { computed } from 'vue';
import JanusWordmark from './components/JanusWordmark.vue';
import MIcon from './components/ui/MIcon.vue';

const props = defineProps<{ error: NuxtError }>();
const notFound = computed(() => Number(props.error?.statusCode) === 404);

useHead({ title: () => (notFound.value ? 'Page not found · Janus' : 'Something went wrong · Janus') });

function home() {
  void clearError({ redirect: '/predictions' });
}
function back() {
  if (window.history.length > 1) {
    void clearError();
    window.history.back();
  } else home();
}
function retry() {
  window.location.reload();
}
</script>

<template>
  <main class="err-page">
    <NuxtLink to="/predictions" class="err-brand" aria-label="Janus home" @click.prevent="home">
      <JanusWordmark :height="34" />
    </NuxtLink>

    <section class="err-card">
      <span class="err-code mono">{{ notFound ? '404' : error?.statusCode || 'Error' }}</span>
      <span class="err-orb"><MIcon :name="notFound ? 'search_off' : 'error'" :size="28" /></span>
      <h1>{{ notFound ? "This page doesn't exist" : 'Something went wrong' }}</h1>
      <p>
        {{
          notFound
            ? 'The link may be old, or the market may have closed and been removed.'
            : 'Janus hit a problem loading this page. Nothing was sent and your funds are untouched.'
        }}
      </p>
      <div class="err-acts">
        <button type="button" class="btn-primary act" @click="home"><MIcon name="home" :size="18" /> Browse Markets</button>
        <button v-if="!notFound" type="button" class="act soft" @click="retry"><MIcon name="refresh" :size="18" /> Try Again</button>
        <button v-else type="button" class="act soft" @click="back">Go Back</button>
      </div>
    </section>
  </main>
</template>

<style scoped>
.err-page {
  min-height: 100vh;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 28px;
  padding: 24px;
  background: #000;
  color: var(--jn-text);
}
.err-brand {
  text-decoration: none;
}
.err-card {
  position: relative;
  width: min(480px, 100%);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  padding: 40px 28px 30px;
  border-radius: 24px;
  text-align: center;
  background: var(--jn-surface);
  overflow: hidden;
}
.err-code {
  position: absolute;
  top: -18px;
  left: 50%;
  transform: translateX(-50%);
  font-size: 140px;
  font-weight: 800;
  letter-spacing: -0.06em;
  color: rgb(139 92 246 / 0.08);
  pointer-events: none;
  user-select: none;
}
.err-orb {
  position: relative;
  width: 60px;
  height: 60px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: rgb(139 92 246 / 0.18);
  color: #c4b5fd;
}
h1 {
  position: relative;
  margin: 6px 0 0;
  font-size: 24px;
  letter-spacing: -0.01em;
}
p {
  position: relative;
  margin: 0;
  max-width: 360px;
  font-size: 14px;
  line-height: 1.55;
  color: var(--jn-text-muted);
}
.err-acts {
  position: relative;
  display: flex;
  gap: 10px;
  margin-top: 10px;
}
.act {
  height: 44px;
  padding: 0 18px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border-radius: 12px;
  font-weight: 700;
}
.soft {
  border: 0;
  background: rgb(255 255 255 / 0.07);
  color: var(--jn-text);
  cursor: pointer;
}
.soft:hover {
  background: rgb(139 92 246 / 0.18);
}
</style>
