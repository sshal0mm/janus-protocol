<script setup lang="ts">
import { computed } from 'vue';
import PerpLogo from './PerpLogo.vue';
import PerpSpark from './PerpSpark.vue';
import { perpPath, perpPrice, type PhoenixMarket } from '../../composables/usePhoenixPerps';

/** One market as a list row (Top gainers / losers, More perps): logo, name, sparkline, price, change. */
const props = withDefaults(defineProps<{ market: PhoenixMarket; closes?: number[]; showSpark?: boolean; showLev?: boolean }>(), {
  closes: () => [],
  showSpark: true,
  showLev: false,
});
const up = computed(() => (props.market.change_24h_pct ?? 0) >= 0);
const absChange = computed(() => {
  const m = props.market;
  if (m.mark_price === null || m.prev_day_price === null) return null;
  return Math.abs(m.mark_price - m.prev_day_price);
});
</script>

<template>
  <NuxtLink :to="perpPath(market.symbol)" class="pr">
    <PerpLogo :market="market" :size="34" :radius="9" />
    <div class="pr-name">
      <strong>{{ market.symbol }}</strong>
      <span class="text-dim">{{ market.name }}</span>
    </div>
    <div v-if="showSpark" class="pr-spark"><PerpSpark :closes="closes" :up="up" :height="30" :fill="false" /></div>
    <div class="pr-num mono">
      <strong>{{ perpPrice(market.mark_price) }}</strong>
      <span v-if="market.change_24h_pct !== null" :class="up ? 'up' : 'down'">
        {{ up ? '↑' : '↓' }} <template v-if="absChange !== null">{{ perpPrice(absChange) }}&nbsp;</template>({{ Math.abs(market.change_24h_pct).toFixed(2) }}%)
      </span>
    </div>
    <span v-if="showLev" class="lev mono">{{ Math.round(market.max_leverage) }}x</span>
  </NuxtLink>
</template>

<style scoped>
.pr {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) 110px auto;
  align-items: center;
  gap: 12px;
  padding: 9px 10px;
  border-radius: 12px;
  color: inherit;
  text-decoration: none;
}
.pr:hover {
  background: var(--jn-hover-faint);
}
.pr-name {
  display: flex;
  flex-direction: column;
  line-height: 1.25;
  min-width: 0;
}
.pr-name strong {
  font-size: var(--jn-text-body);
}
.pr-name span {
  font-size: var(--jn-text-sm);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pr-num {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  font-size: var(--jn-text-sm);
  line-height: 1.35;
  white-space: nowrap;
}
.pr-num strong {
  font-size: var(--jn-text-body);
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
.lev {
  font-size: 11px;
  font-weight: 700;
  padding: 2px 7px;
  border-radius: 6px;
  background: var(--jn-control-bg);
  color: var(--jn-text-muted);
}
.pr:not(:has(.lev)) {
  grid-template-columns: auto minmax(0, 1fr) 110px auto;
}
.pr:not(:has(.pr-spark)) {
  grid-template-columns: auto minmax(0, 1fr) auto auto;
}
@media (max-width: 640px) {
  .pr-spark {
    display: none;
  }
  .pr {
    grid-template-columns: auto minmax(0, 1fr) auto auto;
  }
}
</style>
