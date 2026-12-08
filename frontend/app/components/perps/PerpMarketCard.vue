<script setup lang="ts">
import { computed } from 'vue';
import PerpLogo from './PerpLogo.vue';
import PerpSpark from './PerpSpark.vue';
import { perpPath, perpPrice, type PhoenixMarket } from '../../composables/usePhoenixPerps';

/** Featured-style perps card: logo, name, 24h sparkline, price, change, max leverage. */
const props = defineProps<{ market: PhoenixMarket; closes: number[]; selected?: boolean }>();
const up = computed(() => (props.market.change_24h_pct ?? 0) >= 0);
</script>

<template>
  <NuxtLink :to="perpPath(market.symbol)" class="pc" :class="{ selected }">
    <div class="pc-head">
      <PerpLogo :market="market" :size="36" />
      <div class="pc-name">
        <strong>{{ market.symbol }}</strong>
        <span class="text-dim">{{ market.name }}</span>
      </div>
      <span class="lev mono">{{ Math.round(market.max_leverage) }}x</span>
    </div>
    <PerpSpark :closes="closes" :up="up" :height="62" />
    <div class="pc-foot">
      <strong class="pc-price mono">{{ perpPrice(market.mark_price) }}</strong>
      <span v-if="market.change_24h_pct !== null" class="pc-chg mono" :class="up ? 'up' : 'down'">
        {{ up ? '↑' : '↓' }} {{ Math.abs(market.change_24h_pct).toFixed(2) }}%
      </span>
    </div>
  </NuxtLink>
</template>

<style scoped>
.pc {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 16px;
  border-radius: 18px;
  background: var(--jn-surface);
  border: 1px solid transparent;
  color: inherit;
  text-decoration: none;
  transition: transform 160ms ease, box-shadow 160ms ease;
  min-width: 0;
}
.pc:hover {
  background: var(--jn-surface-hover);
  box-shadow:
    inset 0 0 0 1px var(--jn-edge-strong),
    0 12px 32px -12px rgb(124 58 237 / 0.55);
  transform: translateY(-2px);
}
.pc:active {
  transform: scale(0.99);
}
.pc.selected {
  border-color: var(--jn-brand);
}
.pc:focus-visible {
  outline: 2px solid var(--jn-brand-text);
  outline-offset: 2px;
}
.pc-head {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.pc-name {
  display: flex;
  flex-direction: column;
  line-height: 1.25;
  min-width: 0;
}
.pc-name strong {
  font-size: var(--jn-text-body);
}
.pc-name span {
  font-size: var(--jn-text-sm);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pc-foot {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 4px 8px;
}
.pc-price {
  font-size: 1.1rem;
}
.pc-chg {
  white-space: nowrap;
  font-size: var(--jn-text-sm);
  font-weight: 600;
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
.lev {
  margin-left: auto;
  flex-shrink: 0;
  font-size: 11px;
  font-weight: 700;
  padding: 3px 9px;
  border-radius: 999px;
  background: var(--jn-brand);
  color: #fff;
  line-height: 1.2;
  align-self: center;
}
</style>
