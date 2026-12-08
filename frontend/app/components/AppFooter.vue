<script setup lang="ts">
import JanusWordmark from './JanusWordmark.vue';
import VenueLogo from './predictions/VenueLogo.vue';
import PhoenixLogo from './perps/PhoenixLogo.vue';
</script>

<template>
  <footer class="site-foot">
    <div class="foot-inner">
      <div class="foot-brand">
        <NuxtLink to="/predictions" aria-label="Janus home"><JanusWordmark :height="34" /></NuxtLink>
        <span class="powered" aria-label="Powered by Phoenix and World">
          Powered by
          <span class="pw"><PhoenixLogo :height="13" /><span class="sr-only">Phoenix</span></span>
          <span class="pw-sep" aria-hidden="true">·</span>
          <span class="pw"><VenueLogo venue="world" :size="17" /> World</span>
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
.pw-sep {
  color: var(--jn-text-subtle);
  opacity: 0.6;
}
.pw {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  color: var(--jn-text);
}
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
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
