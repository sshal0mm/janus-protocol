<script setup lang="ts">
/**
 * Market card. Kept deliberately simple: what it is, the chance, and a one-tap Yes/No.
 * Binary markets lead with the big number; multi-outcome events show their top two.
 */
import { computed } from 'vue';
import {
  buyCents,
  cardTitle,
  isSportsEvent,
  closesLabel,
  compactUsdFromMicro,
  effectiveCloseUnix,
  fmtCents,
  isTradable,
  midProbabilityPct,
  sortOutcomes,
} from '../../composables/usePredictionMarkets';
import VenueLogo from './VenueLogo.vue';
import LeagueLogo from './LeagueLogo.vue';
import OutcomeName from './OutcomeName.vue';

const props = defineProps<{ event: any }>();
const emit = defineEmits<{ (e: 'open', market?: any, side?: 'yes' | 'no'): void }>();

const outcomes = computed(() => sortOutcomes(props.event.markets, props.event.category, props.event.title));
const tradable = computed(() => outcomes.value.filter(isTradable));
const isBinary = computed(() => (props.event.markets?.length || 0) === 1);
const binary = computed(() => (isBinary.value ? props.event.markets[0] : null));
const binaryPct = computed(() => (binary.value ? midProbabilityPct(binary.value) : null));
const rows = computed(() => (tradable.value.length ? tradable.value : outcomes.value).slice(0, 2));
// The feed trims each event to the outcomes a card shows; market_count is the real total.
const more = computed(() => Math.max(0, (props.event.market_count ?? props.event.markets?.length ?? 0) - rows.value.length));
</script>

<template>
  <article class="mk" tabindex="0" @click="emit('open')" @keydown.enter.self="emit('open')">
    <header class="mk-head">
      <LeagueLogo v-if="event.image_url && isSportsEvent(event)" :src="event.image_url" :size="40" :radius="12" />
      <img v-else-if="event.image_url" :src="event.image_url" alt="" class="mk-img" loading="lazy" decoding="async" />
      <span v-else class="mk-img mk-img-empty" />
      <h3 class="mk-title" :title="event.title">{{ cardTitle(event) }}</h3>
    </header>

    <template v-if="isBinary && binary">
      <div class="mk-big">
        <strong v-tick="binaryPct" class="mono">{{ binaryPct ?? '—' }}<small>%</small></strong>
        <span>chance</span>
      </div>
      <div class="mk-actions">
        <button type="button" class="mk-btn yes" :disabled="!isTradable(binary)" @click.stop="emit('open', binary, 'yes')">
          Yes <span v-tick="buyCents(binary, 'yes')" class="mono">{{ fmtCents(buyCents(binary, 'yes')) }}</span>
        </button>
        <button type="button" class="mk-btn no" :disabled="!isTradable(binary)" @click.stop="emit('open', binary, 'no')">
          No <span v-tick="buyCents(binary, 'no')" class="mono">{{ fmtCents(buyCents(binary, 'no')) }}</span>
        </button>
      </div>
    </template>

    <ul v-else class="mk-rows">
      <li v-for="m in rows" :key="m.market_id" class="mk-row">
        <span class="mk-row-name">
          <img v-if="m.image_url && m.image_url !== event.image_url" :src="m.image_url" alt="" class="mk-team" loading="lazy" />
          <span><OutcomeName :text="m.title" /></span>
        </span>
        <strong v-tick="midProbabilityPct(m)" class="mono mk-row-pct">{{ midProbabilityPct(m) ?? '—' }}%</strong>
        <span class="mk-row-btns">
          <button type="button" class="mk-chip yes" :disabled="!isTradable(m)" @click.stop="emit('open', m, 'yes')">Yes</button>
          <button type="button" class="mk-chip no" :disabled="!isTradable(m)" @click.stop="emit('open', m, 'no')">No</button>
        </span>
      </li>
      <li v-if="more" class="mk-more">+{{ more }} more</li>
    </ul>

    <footer class="mk-foot">
      <span v-if="event.is_live" class="mk-live"><i /> Live</span>
      <span class="mono">{{ compactUsdFromMicro(event.volume_micro_usd) }} Vol</span>
      <span class="mk-dot">·</span>
      <span :class="{ 'mk-inplay': event.is_live }">{{ closesLabel(effectiveCloseUnix(event), event.is_live) }}</span>
      <VenueLogo :venue="event.venue" :size="15" with-name class="mk-venue" />
    </footer>
  </article>
</template>

<style scoped>
.mk {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 16px;
  border-radius: 18px;
  background: var(--jn-surface);
  cursor: pointer;
  transition: transform 160ms ease, box-shadow 160ms ease;
  min-height: 188px;
}
.mk:hover {
  background: var(--jn-surface-hover);
  box-shadow:
    inset 0 0 0 1px var(--jn-edge-strong),
    0 12px 32px -12px rgb(124 58 237 / 0.55);
  transform: translateY(-2px);
}
.mk:active {
  transform: scale(0.99);
}
.mk:focus-visible {
  outline: 2px solid var(--jn-brand-text);
  outline-offset: 2px;
}
.mk-head {
  display: flex;
  gap: 12px;
  /* A one-line title centres on the logo; two lines fill the logo's height. */
  align-items: center;
  min-height: 40px;
}
.mk-img {
  width: 40px;
  height: 40px;
  border-radius: 12px;
  object-fit: cover;
  flex-shrink: 0;
}
.mk-inplay {
  color: #22c55e;
}
.mk-img-empty {
  background: var(--jn-brand-tint);
}
.mk-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  line-height: 1.3;
  letter-spacing: -0.01em;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.mk-big {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin-top: auto;
}
.mk-big strong {
  font-size: 30px;
  font-weight: 700;
  letter-spacing: -0.03em;
  line-height: 1;
}
.mk-big small {
  font-size: 18px;
  margin-left: 1px;
}
.mk-big span {
  color: var(--jn-text-muted);
  font-size: 13px;
}
.mk-actions {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.mk-btn {
  height: 38px;
  border: 0;
  border-radius: 12px;
  font-weight: 600;
  font-size: 14px;
  cursor: pointer;
  transition: background-color 120ms ease, transform 80ms ease;
}
.mk-btn span {
  opacity: 0.85;
  margin-left: 4px;
}
.mk-btn.yes,
.mk-chip.yes {
  background: rgb(34 197 94 / 0.12);
  color: #4ade80;
}
.mk-btn.no,
.mk-chip.no {
  background: rgb(239 68 68 / 0.12);
  color: #f87171;
}
.mk-btn.yes:hover:not(:disabled),
.mk-chip.yes:hover:not(:disabled) {
  background: #16a34a;
  color: #fff;
}
.mk-btn.no:hover:not(:disabled),
.mk-chip.no:hover:not(:disabled) {
  background: #dc2626;
  color: #fff;
}
.mk-btn:active:not(:disabled),
.mk-chip:active:not(:disabled) {
  transform: scale(0.96);
}
.mk-btn:disabled,
.mk-chip:disabled {
  opacity: 0.4;
  cursor: default;
}
.mk-rows {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
  /* Fill the space between title and footer evenly, whatever the row count. */
  flex: 1;
  justify-content: space-evenly;
}
.mk-row {
  display: grid;
  grid-template-columns: 1fr auto auto;
  align-items: center;
  gap: 10px;
  font-size: 14px;
}
.mk-row-name {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  color: var(--jn-text-muted);
}
.mk-row-name > span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mk-team {
  width: 18px;
  height: 18px;
  border-radius: 50%;
  object-fit: contain;
  flex-shrink: 0;
}
.mk-row-pct {
  font-size: 15px;
}
.mk-row-btns {
  display: flex;
  gap: 4px;
}
.mk-chip {
  border: 0;
  border-radius: 8px;
  padding: 4px 9px;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.mk-more {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.mk-foot {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  /* Brand purple so volume and dates read at a glance. */
  color: #a78bfa;
}
.mk-dot {
  opacity: 0.6;
}
.mk-venue {
  margin-left: auto;
}
.mk-live {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: #4ade80;
  font-weight: 600;
  margin-right: 2px;
}
.mk-live i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
  animation: mk-pulse 1.6s ease-in-out infinite;
}
@keyframes mk-pulse {
  50% {
    opacity: 0.35;
  }
}
@media (prefers-reduced-motion: reduce) {
  .mk-live i {
    animation: none;
  }
}
</style>
