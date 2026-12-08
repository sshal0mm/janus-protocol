<script setup lang="ts">
/**
 * Head-to-head card for games ("A vs B"), in World's matchup style: each side with a
 * probability bar, what $1 pays if it wins (the multiplier), and a one-tap chance pill.
 */
import { computed } from 'vue';
import {
  SERIES_COLORS,
  buyCents,
  closesLabel,
  compactUsdFromMicro,
  isTradable,
  midProbabilityPct,
  sortOutcomes,
} from '../../composables/usePredictionMarkets';
import VenueLogo from './VenueLogo.vue';
import LeagueLogo from './LeagueLogo.vue';

const props = defineProps<{ event: any }>();
const emit = defineEmits<{ (e: 'open', market?: any, side?: 'yes' | 'no'): void }>();

// Teams first (and Draw), at most three rows.
const sides = computed(() => {
  const t = String(props.event.title || '').toLowerCase();
  // Only the sides of the match: teams named in the title, plus Draw.
  return sortOutcomes(props.event.markets, props.event.category, props.event.title)
    .filter(isTradable)
    .filter((m) => {
      const n = String(m.title || '').trim().toLowerCase();
      return n && (t.includes(n) || n === 'draw' || n === 'tie');
    })
    .slice(0, 3);
});
const league = computed(() => {
  const sub = String(props.event.subtitle || '').trim();
  if (sub && sub.length < 28) return sub;
  const pre = String(props.event.title || '').split(':')[0];
  return pre !== props.event.title && pre.length < 28 ? pre : String(props.event.category || 'Sports').replace(/^./, (c) => c.toUpperCase());
});
const when = computed(() => {
  if (props.event.is_live) return 'Live';
  const t = Number(props.event.starts_at_unix || 0);
  if (t * 1000 > Date.now()) {
    return new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' }).format(t * 1000);
  }
  return closesLabel(Number(props.event.close_time_unix || 0) || null);
});
/** What $1 returns if this side wins: 1 / price. */
function payout(m: any): string {
  const c = buyCents(m, 'yes');
  return c ? `${(100 / c).toFixed(2)}x` : '—';
}
function initials(t: string) {
  return t
    .replace(/^(fc|cf|ac|as)\s+/i, '')
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0])
    .join('')
    .toUpperCase();
}
const ownImage = (m: any) => (m.image_url && m.image_url !== props.event.image_url ? m.image_url : null);
</script>

<template>
  <article class="mc" tabindex="0" @click="emit('open')" @keydown.enter.self="emit('open')">
    <header class="mc-head">
      <span class="mc-league">
        <LeagueLogo v-if="event.image_url" :src="event.image_url" :size="28" :radius="8" />
        <span>{{ league }}</span>
      </span>
      <span class="mc-when" :class="{ live: event.is_live }"><i v-if="event.is_live" />{{ when }}</span>
    </header>
    <ul class="mc-sides">
      <li v-for="(m, i) in sides" :key="m.market_id" class="mc-side">
        <img v-if="ownImage(m)" :src="ownImage(m)!" alt="" class="mc-logo" loading="lazy" />
        <span v-else class="mc-logo mc-ini" :style="{ background: `${SERIES_COLORS[i % SERIES_COLORS.length]}33`, color: SERIES_COLORS[i % SERIES_COLORS.length] }">{{ initials(m.title) }}</span>
        <span class="mc-name">
          <span>{{ m.title }}</span>
          <i class="mc-bar" :style="{ width: `${midProbabilityPct(m) ?? 0}%`, background: m.team_color || SERIES_COLORS[i % SERIES_COLORS.length] }" />
        </span>
        <span class="mc-x mono">{{ payout(m) }}</span>
        <button type="button" class="mc-pill mono" :title="`Buy ${m.title}`" @click.stop="emit('open', m, 'yes')">
          <span v-tick="midProbabilityPct(m)">{{ midProbabilityPct(m) ?? '—' }}%</span>
        </button>
      </li>
    </ul>
    <footer class="mc-foot">
      <span class="mono">{{ compactUsdFromMicro(event.volume_micro_usd) }} Vol</span>
      <VenueLogo :venue="event.venue" :size="22" />
    </footer>
  </article>
</template>

<style scoped>
.mc {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 16px;
  border-radius: 18px;
  background: var(--jn-surface);
  cursor: pointer;
  transition: transform 160ms ease, box-shadow 160ms ease;
}
.mc:hover {
  background: var(--jn-surface-hover);
  box-shadow:
    inset 0 0 0 1px var(--jn-edge-strong),
    0 12px 32px -12px rgb(124 58 237 / 0.55);
  transform: translateY(-2px);
}
.mc:active {
  transform: scale(0.99);
}
.mc-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 13px;
}
.mc-league {
  min-width: 0;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-weight: 700;
}
.mc-league span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mc-when {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--jn-text-subtle);
  font-size: 12px;
  white-space: nowrap;
}
.mc-when.live {
  color: #4ade80;
  font-weight: 600;
}
.mc-when.live i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
}
.mc-sides {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  /* Fill the card: with fewer sides than a neighbour card, rows spread out instead of
     leaving a bare line above the footer. */
  flex: 1;
  justify-content: space-evenly;
}
.mc-side {
  display: flex;
  align-items: center;
  gap: 10px;
}
.mc-logo {
  width: 28px;
  height: 28px;
  border-radius: 50%;
  object-fit: contain;
  flex-shrink: 0;
}
.mc-ini {
  display: grid;
  place-items: center;
  font-size: 10px;
  font-weight: 800;
}
.mc-name {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 14px;
  font-weight: 600;
}
.mc-name span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mc-bar {
  height: 2px;
  border-radius: 2px;
  min-width: 4px;
  max-width: 100%;
  transition: width 400ms ease;
}
.mc-x {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.mc-pill {
  min-width: 58px;
  height: 34px;
  border: 0;
  border-radius: 999px;
  background: rgb(255 255 255 / 0.07);
  color: var(--jn-text);
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
  transition: background-color 120ms ease;
}
.mc-pill:hover {
  background: rgb(34 197 94 / 0.22);
  color: #4ade80;
}
.mc-foot {
  margin-top: auto;
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
  font-weight: 600;
  color: #a78bfa;
}
</style>
