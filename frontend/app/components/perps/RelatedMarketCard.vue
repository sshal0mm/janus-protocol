<script setup lang="ts">
import { computed } from 'vue';
import { eventPath } from '../../composables/useNavIntent';
import { seedEvent } from '../../composables/usePredictionMarkets';

/** Compact prediction-market card for a perps page: volume, question, leading outcome and its odds. */
const props = defineProps<{ event: any }>();

const vol = computed(() => {
  const v = Number(props.event.volume_micro_usd || 0) / 1e6;
  if (v >= 1e6) return `$${(v / 1e6).toFixed(v >= 1e7 ? 0 : 1)}M vol`;
  if (v >= 1e3) return `$${Math.round(v / 1e3)}K vol`;
  return `$${Math.round(v)} vol`;
});
/** Yes price of a market as a whole percent (mid of bid/ask, falling back to whichever exists). */
function yesPct(m: any): number | null {
  const b = Number(m?.yes_bid_bps);
  const a = Number(m?.yes_ask_bps);
  const px = b > 0 && a > 0 ? (a + b) / 2 : a > 0 ? a : b > 0 ? b : null;
  return px === null ? null : Math.round(px / 100);
}
const lead = computed(() => {
  const ms: any[] = (props.event.markets || []).filter((m: any) => (m.status || 'open') !== 'closed');
  if (!ms.length) return null;
  if (ms.length === 1) return { label: 'Yes', pct: yesPct(ms[0]) };
  const best = ms.map((m) => ({ label: m.title, pct: yesPct(m) })).sort((a, b) => (b.pct ?? -1) - (a.pct ?? -1))[0]!;
  return best;
});
</script>

<template>
  <NuxtLink :to="eventPath(event)" class="rc" @click="seedEvent(event)">
    <span class="rc-vol">{{ vol }}</span>
    <strong class="rc-title">{{ event.title }}</strong>
    <span v-if="lead" class="rc-lead">
      <span class="rc-out">{{ lead.label }}</span>
      <span v-if="lead.pct !== null" class="rc-pct mono">{{ lead.pct }}%</span>
    </span>
  </NuxtLink>
</template>

<style scoped>
.rc {
  transition: transform 160ms ease, box-shadow 160ms ease, background 160ms ease;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 14px 16px;
  min-height: 132px;
  border-radius: 18px;
  background: var(--jn-surface);
  color: inherit;
  text-decoration: none;
  min-width: 0;
}
.rc:hover {
  background: var(--jn-surface-hover);
  box-shadow:
    inset 0 0 0 1px var(--jn-edge-strong),
    0 12px 32px -12px rgb(124 58 237 / 0.55);
  transform: translateY(-2px);
}
.rc-vol {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
}
.rc-title {
  font-size: var(--jn-text-sm);
  line-height: 1.35;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.rc-lead {
  display: flex;
  gap: 6px;
  align-items: baseline;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  min-width: 0;
}
.rc-out {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.rc-pct {
  color: var(--jn-brand-text);
}
</style>
