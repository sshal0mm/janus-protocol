<script setup lang="ts">
import MIcon from '../ui/MIcon.vue';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import PerpLogo from './PerpLogo.vue';
import { perpPath, perpPrice, usePhoenixMarketList, type PhoenixMarket } from '../../composables/usePhoenixPerps';
import { usePerpFavorites } from '../../composables/usePerpFavorites';

/**
 * Strip under the nav, scrolling as a marquee. Like Phoenix's "Top Movers", the label is a menu:
 * pick which list scrolls (the same lists as the perps home page) and which number each item shows.
 * Hover pauses it; with reduced motion it becomes a plain horizontal scroller. Choices are remembered.
 */
// Shares the page's market list (kept live by the page's stream); no second connection.
const { markets, ensure } = usePhoenixMarketList();
const { favorites } = usePerpFavorites();

type ListId = 'gainers' | 'losers' | 'featured' | 'traded' | 'earnings' | 'favorites';
type ValueId = 'pct' | 'abs' | 'price';
const LISTS: { id: ListId; label: string; icon: string }[] = [
  { id: 'gainers', label: 'Top Gainers', icon: 'trending_up' },
  { id: 'losers', label: 'Top Losers', icon: 'trending_down' },
  { id: 'featured', label: 'Featured', icon: 'auto_awesome' },
  { id: 'traded', label: 'Most Traded', icon: 'query_stats' },
  { id: 'earnings', label: 'Upcoming Earnings', icon: 'event' },
  { id: 'favorites', label: 'Favorites', icon: 'star' },
];
const VALUES: { id: ValueId; label: string; icon: string }[] = [
  { id: 'pct', label: 'Percent Change', icon: 'percent' },
  { id: 'abs', label: 'Absolute Change', icon: 'attach_money' },
  { id: 'price', label: 'Price', icon: 'sell' },
];

const list = ref<ListId>('gainers');
const value = ref<ValueId>('pct');
const open = ref(false);
const PREF = 'janus.perps.ticker';
onMounted(() => {
  void ensure();
  try {
    const p = JSON.parse(localStorage.getItem(PREF) || '{}');
    if (LISTS.some((l) => l.id === p.list)) list.value = p.list;
    if (VALUES.some((v) => v.id === p.value)) value.value = p.value;
  } catch {
    // Fresh defaults.
  }
  document.addEventListener('click', close);
  document.addEventListener('keydown', onKey);
});
onBeforeUnmount(() => {
  document.removeEventListener('click', close);
  document.removeEventListener('keydown', onKey);
});
watch([list, value], () => {
  try {
    localStorage.setItem(PREF, JSON.stringify({ list: list.value, value: value.value }));
  } catch {
    // Not saved; still applies now.
  }
});
function close() {
  open.value = false;
}
function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape') open.value = false;
}
function pick(l: ListId) {
  list.value = l;
  open.value = false;
}
function pickValue(v: ValueId) {
  value.value = v;
  open.value = false;
}

const current = computed(() => LISTS.find((l) => l.id === list.value)!);
const liquid = computed(() => markets.value.filter((m) => m.change_24h_pct !== null && (m.volume_24h_usd ?? 0) > 5_000));
const byVolume = computed(() => [...markets.value].sort((a, b) => (b.volume_24h_usd ?? 0) - (a.volume_24h_usd ?? 0)));

const items = computed<PhoenixMarket[]>(() => {
  switch (list.value) {
    case 'gainers':
      return liquid.value.filter((m) => m.change_24h_pct! > 0).sort((a, b) => b.change_24h_pct! - a.change_24h_pct!).slice(0, 20);
    case 'losers':
      return liquid.value.filter((m) => m.change_24h_pct! < 0).sort((a, b) => a.change_24h_pct! - b.change_24h_pct!).slice(0, 20);
    case 'featured': {
      const f = byVolume.value.filter((m) => m.classifications?.includes('featured'));
      return (f.length >= 5 ? f : byVolume.value).slice(0, 20);
    }
    case 'traded':
      return byVolume.value.slice(0, 20);
    case 'earnings': {
      const today = new Date().toISOString().slice(0, 10);
      return markets.value
        .filter((m) => m.next_earnings && m.next_earnings >= today)
        .sort((a, b) => a.next_earnings!.localeCompare(b.next_earnings!))
        .slice(0, 20);
    }
    case 'favorites':
      return favorites.value.map((s) => markets.value.find((m) => m.symbol.toUpperCase() === s)).filter((m): m is PhoenixMarket => !!m);
  }
  return [];
});
const emptyText = computed(() =>
  list.value === 'favorites'
    ? 'No favorites yet. Tap the star on any market to pin it here.'
    : list.value === 'earnings'
      ? 'No earnings coming up.'
      : 'Nothing to show right now.',
);

/** Absolute 24h change in dollars, worked back from the mark price and the percent change. */
function absChange(m: PhoenixMarket): number | null {
  const pct = m.change_24h_pct;
  if (pct === null || pct === undefined || !m.mark_price) return null;
  return m.mark_price - m.mark_price / (1 + pct / 100);
}
const up = (m: PhoenixMarket) => (m.change_24h_pct ?? 0) >= 0;
function shown(m: PhoenixMarket): string {
  if (value.value === 'price') return perpPrice(m.mark_price);
  if (m.change_24h_pct === null || m.change_24h_pct === undefined) return '—';
  const sign = up(m) ? '+' : '−';
  if (value.value === 'abs') return `${sign}${perpPrice(Math.abs(absChange(m) ?? 0))}`;
  return `${sign}${Math.abs(m.change_24h_pct).toFixed(2)}%`;
}

// A short list (a few favorites) sits still; repeating it to scroll would show each market twice.
const scrolls = computed(() => items.value.length >= 6);
// About 3.5s per item keeps the pace readable whatever the count.
const duration = computed(() => `${Math.max(30, items.value.length * 3.5)}s`);
</script>

<template>
  <div class="tick" :aria-label="`${current.label}, scrolling`">
    <div class="tick-menu-wrap">
      <button type="button" class="tick-label" :aria-expanded="open" aria-haspopup="menu" @click.stop="open = !open">
        <MIcon :name="current.icon" :size="16" :fill="list === 'favorites'" />
        {{ current.label }}
        <MIcon name="expand_more" :size="18" class="chev" :class="{ flip: open }" />
      </button>
      <div v-if="open" class="tick-menu" role="menu" @click.stop>
        <button
          v-for="l in LISTS"
          :key="l.id"
          type="button"
          role="menuitemradio"
          :aria-checked="list === l.id"
          :class="{ on: list === l.id }"
          @click="pick(l.id)"
        >
          <MIcon :name="l.icon" :size="17" :fill="l.id === 'favorites'" />
          <span class="grow">{{ l.label }}</span>
          <span v-if="l.id === 'favorites' && favorites.length" class="count">{{ favorites.length }}</span>
          <MIcon v-if="list === l.id" name="check" :size="17" class="tick-check" />
        </button>
        <hr />
        <p class="tick-menu-h">Display Value</p>
        <button
          v-for="v in VALUES"
          :key="v.id"
          type="button"
          role="menuitemradio"
          :aria-checked="value === v.id"
          :class="{ on: value === v.id }"
          @click="pickValue(v.id)"
        >
          <MIcon :name="v.icon" :size="17" />
          <span class="grow">{{ v.label }}</span>
          <MIcon v-if="value === v.id" name="check" :size="17" class="tick-check" />
        </button>
      </div>
    </div>
    <div class="tick-viewport">
      <div v-if="items.length" :key="list" class="tick-track" :class="{ still: !scrolls }" :style="{ '--dur': duration }">
        <template v-for="copy in scrolls ? 2 : 1" :key="copy">
          <NuxtLink
            v-for="m in items"
            :key="`${copy}-${m.symbol}`"
            :to="perpPath(m.symbol)"
            class="tick-item"
            :aria-hidden="copy === 2 ? 'true' : undefined"
            :tabindex="copy === 2 ? -1 : undefined"
          >
            <PerpLogo :market="m" :size="18" :radius="5" />
            <strong>{{ m.symbol }}</strong>
            <span class="mono" :class="value === 'price' ? 'text-muted' : up(m) ? 'up' : 'down'">{{ shown(m) }}</span>
          </NuxtLink>
        </template>
      </div>
      <p v-else-if="markets.length" class="tick-empty">{{ emptyText }}</p>
    </div>
  </div>
</template>

<style scoped>
.tick {
  /* Same box as the page content below it (max width minus the side gutters). */
  width: calc(100% - 2 * var(--jn-page-pad));
  max-width: calc(var(--jn-page-max) - 2 * var(--jn-page-pad));
  margin: 0 auto;
  display: flex;
  align-items: stretch;
  height: 40px;
  background: var(--jn-surface);
  position: relative;
  z-index: 30;
}
.tick-menu-wrap {
  position: relative;
  display: flex;
  z-index: 3;
  flex-shrink: 0;
  background: var(--jn-surface);
  border-right: 1px solid var(--jn-divider);
}
.tick-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0 10px 0 14px;
  border: 0;
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 700;
  white-space: nowrap;
  color: #fb923c;
  background: var(--jn-surface);
  cursor: pointer;
}
.tick-label:hover {
  color: #fdba74;
}
.chev {
  color: var(--jn-text-subtle);
  transition: transform 160ms ease;
}
.chev.flip {
  transform: rotate(180deg);
}
.tick-menu {
  position: absolute;
  top: calc(100% + 6px);
  left: 6px;
  min-width: 236px;
  padding: 6px;
  border-radius: 14px;
  background: #17171c;
  border: 1px solid var(--jn-edge);
  box-shadow: 0 18px 40px -12px rgb(0 0 0 / 0.75);
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.tick-menu button {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 9px 10px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: var(--jn-text);
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 500;
  text-align: left;
  cursor: pointer;
}
.tick-menu button:hover,
.tick-menu button.on {
  background: var(--jn-control-bg);
}
.grow {
  flex: 1;
}
.tick-check {
  color: var(--jn-brand-text);
}
.count {
  font-size: 11px;
  font-weight: 700;
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--jn-brand);
  color: #fff;
}
.tick-menu hr {
  border: 0;
  border-top: 1px solid var(--jn-divider);
  margin: 4px 2px;
}
.tick-menu-h {
  margin: 4px 10px 2px;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--jn-text-subtle);
}
.tick-viewport {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  -webkit-mask-image: linear-gradient(90deg, transparent 0px, transparent 10px, #000 52px, #000 calc(100% - 40px), transparent);
  mask-image: linear-gradient(90deg, transparent 0px, transparent 10px, #000 52px, #000 calc(100% - 40px), transparent);
  display: flex;
  align-items: center;
}
.tick-track {
  display: flex;
  width: max-content;
  height: 100%;
  padding-left: 44px;
  animation: tick-scroll var(--dur) linear infinite;
}
.tick-track.still {
  animation: none;
}
.tick:hover .tick-track,
.tick:focus-within .tick-track {
  animation-play-state: paused;
}
@keyframes tick-scroll {
  from {
    transform: translateX(0);
  }
  to {
    transform: translateX(-50%);
  }
}
.tick-item {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 0 18px;
  font-size: var(--jn-text-sm);
  color: var(--jn-text);
  text-decoration: none;
  white-space: nowrap;
}
.tick-item:hover strong {
  color: var(--jn-brand-text);
}
.tick-empty {
  margin: 0;
  padding: 0 24px;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-subtle);
  white-space: nowrap;
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
@media (prefers-reduced-motion: reduce) {
  .tick-track {
    animation: none;
  }
  .tick-viewport {
    overflow-x: auto;
    scrollbar-width: none;
  }
}
</style>
