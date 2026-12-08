<script setup lang="ts">
import JanusWordmark from './JanusWordmark.vue';
import VenueLogo from './predictions/VenueLogo.vue';
import PhoenixLogo from './perps/PhoenixLogo.vue';
import { onBeforeUnmount, onMounted, ref } from 'vue';

// One partner at a time: each slides down in from the top and replaces the last.
const PARTNERS = ['world', 'jupiter', 'phoenix'] as const;
const idx = ref(0);
let timer: ReturnType<typeof setInterval> | undefined;
onMounted(() => {
  timer = setInterval(() => (idx.value = (idx.value + 1) % PARTNERS.length), 2400);
});
onBeforeUnmount(() => clearInterval(timer));
</script>

<template>
  <footer class="site-foot">
    <div class="foot-inner">
      <div class="foot-brand">
        <NuxtLink to="/predictions" aria-label="Janus home"><JanusWordmark :height="34" /></NuxtLink>
        <span class="powered">
          Powered by
          <span class="pw-slot" aria-label="World, Jupiter and Phoenix">
            <Transition name="pw-drop">
              <span v-if="PARTNERS[idx] === 'world'" key="world" class="pw"><VenueLogo venue="world" :size="18" /> World</span>
              <span v-else-if="PARTNERS[idx] === 'jupiter'" key="jupiter" class="pw"><VenueLogo venue="jupiter_prediction" :size="18" /> Jupiter</span>
              <span v-else key="phoenix" class="pw"><PhoenixLogo :height="13" /></span>
            </Transition>
          </span>
        </span>
      </div>
      <nav class="foot-links" aria-label="Footer">
        <NuxtLink to="/proof">Privacy Proof</NuxtLink>
        <NuxtLink to="/terms">Terms of Use</NuxtLink>
        <NuxtLink to="/privacy">Privacy Policy</NuxtLink>
      </nav>
    </div>
  </footer>
</template>

<style scoped>
.site-foot {
  margin-top: 40px;
}
.foot-inner {
  max-width: var(--jn-page-max);
  margin: 0 auto;
  padding: 22px var(--jn-page-pad) 28px;
  display: flex;
  align-items: center;
  gap: 24px;
  flex-wrap: wrap;
  position: relative;
}
.foot-inner::before {
  content: '';
  position: absolute;
  top: 0;
  left: var(--jn-page-pad);
  right: var(--jn-page-pad);
  height: 1px;
  background: rgb(255 255 255 / 0.06);
}
.foot-brand {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.foot-brand a {
  text-decoration: none;
}
.powered {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--jn-text-subtle);
}
/* Fixed box the partners take turns in, so the footer never grows or jumps. */
.pw-slot {
  position: relative;
  display: inline-block;
  width: 108px;
  height: 22px;
  overflow: hidden;
}
.pw-slot .pw {
  position: absolute;
  left: 0;
  top: 0;
  height: 22px;
}
.pw-drop-enter-active,
.pw-drop-leave-active {
  transition: transform 420ms cubic-bezier(0.65, 0, 0.35, 1), opacity 420ms ease;
}
.pw-drop-enter-from {
  transform: translateY(-100%);
  opacity: 0;
}
.pw-drop-leave-to {
  transform: translateY(100%);
  opacity: 0;
}
@media (prefers-reduced-motion: reduce) {
  .pw-drop-enter-active,
  .pw-drop-leave-active {
    transition: opacity 200ms ease;
  }
  .pw-drop-enter-from,
  .pw-drop-leave-to {
    transform: none;
  }
}
.pw {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  color: var(--jn-text);
}
.foot-links {
  margin-left: auto;
  display: flex;
  gap: 18px;
  flex-wrap: wrap;
}
.foot-links a {
  font-size: 13px;
  font-weight: 600;
  color: var(--jn-brand-text);
  text-decoration: none;
}
.foot-links a:hover {
  color: #c4b5fd;
  text-decoration: underline;
  text-underline-offset: 3px;
}
@media (max-width: 720px) {
  .site-foot {
    margin-bottom: 64px;
  }
  .foot-links {
    margin-left: 0;
  }
}
</style>
