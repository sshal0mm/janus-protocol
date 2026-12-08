<script setup lang="ts">
/**
 * "Private by Default": how an order travels, with live numbers from the privacy pool
 * (anonymity set = notes in the shielded pool). Numbers come from /api/privacy/telemetry;
 * if that is down the card still explains the route and says the stats are unavailable.
 */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import MIcon from '../ui/MIcon.vue';
import VenueLogo from './VenueLogo.vue';
import PrivacyCashMark from '../PrivacyCashMark.vue';
import TokenIcon from '../TokenIcon.vue';
import { useJanusApi } from '../../composables/useJanusApi';
import { log } from '../../composables/useLog';
import { agoLabel } from '../../composables/usePredictionMarkets';

defineProps<{ venue: string; venueLabel: string }>();

const api = useJanusApi();
const tele = ref<any>(null);
const teleAt = ref<number | null>(null);
const teleErr = ref(false);
let timer: ReturnType<typeof setInterval> | null = null;

async function load() {
  try {
    tele.value = await api.getPrivacyTelemetry();
    teleAt.value = Date.now();
    teleErr.value = false;
  } catch (e) {
    teleErr.value = true;
    log.warn('privacy-card', e);
  }
}
onMounted(() => {
  void load();
  timer = setInterval(() => !document.hidden && void load(), 60_000);
});
onBeforeUnmount(() => timer && clearInterval(timer));

// The last step names whoever fills the order. With both venues, it alternates World and
// Jupiter, sliding left like a marquee.
const VENUES = [
  { id: 'world', name: 'World' },
  { id: 'jupiter_prediction', name: 'Jupiter' },
];
const venueIdx = ref(0);
let venueTimer: ReturnType<typeof setInterval> | null = null;
onMounted(() => {
  const reduce = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
  if (!reduce) venueTimer = setInterval(() => (venueIdx.value = (venueIdx.value + 1) % VENUES.length), 2600);
});
onBeforeUnmount(() => venueTimer && clearInterval(venueTimer));

const fmt = (n: unknown) => (typeof n === 'number' ? new Intl.NumberFormat('en-US').format(n) : '—');
const usdcNotes = computed(() => tele.value?.trees?.usdc?.next_index ?? null);
const solNotes = computed(() => tele.value?.trees?.sol?.next_index ?? null);
const withdrawFee = computed(() => {
  const r = tele.value?.relayer_config?.withdraw_fee_rate;
  return typeof r === 'number' ? `${(r * 100).toFixed(2)}%` : '—';
});
const updatedLabel = computed(() => {
  if (!teleAt.value) return teleErr.value ? 'Live stats unavailable' : 'Loading live stats…';
  const d = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' }).format(teleAt.value);
  return `Updated ${d} · ${agoLabel(teleAt.value)}`;
});

const steps = computed(() => [
  { icon: 'account_balance_wallet', title: 'Your Wallet', note: 'Funds the pool once. Never touches a market.' },
  {
    icon: 'shield_lock',
    brand: 'privacy-cash',
    title: 'Privacy Cash Pool',
    note: usdcNotes.value !== null ? `Hidden among ${fmt(usdcNotes.value)} USDC deposits.` : 'Breaks the link between deposit and trade.',
    live: usdcNotes.value !== null,
  },
  { icon: 'key', title: 'Janus Shield', note: 'A fresh key that signs every order for you.' },
]);
</script>

<template>
  <section class="jn-card pc" aria-labelledby="pc-title">
    <header class="pc-head">
      <span class="pc-badge"><MIcon name="verified_user" :size="16" fill /></span>
      <div>
        <h2 id="pc-title" class="pc-title">Private by Default</h2>
        <p class="pc-sub">
          Same markets and prices as
          <template v-if="venue === 'all'">
            <VenueLogo venue="world" :size="14" with-name class="pc-v" /> and
            <VenueLogo venue="jupiter_prediction" :size="14" with-name class="pc-v" />.
          </template>
          <template v-else>
            <VenueLogo :venue="venue" :size="14" with-name class="pc-v" />.
          </template>
        </p>
      </div>
    </header>

    <ol class="pc-route" aria-label="How an order travels">
      <li v-for="(s, i) in steps" :key="s.title" class="pc-step" :style="{ '--i': i }">
        <span class="pc-node" :class="{ fill: !(s as any).brand }">
          <PrivacyCashMark v-if="(s as any).brand === 'privacy-cash'" :size="20" />
          <MIcon v-else :name="s.icon" :size="16" />
        </span>
        <span class="pc-copy">
          <strong>{{ s.title }}</strong>
          <span>
            <i v-if="s.live" class="pc-live" aria-hidden="true" />
            {{ s.note }}
          </span>
        </span>
      </li>
      <li class="pc-step pc-venue" :style="{ '--i': 3 }">
        <span class="pc-marquee">
          <Transition name="pc-slide">
            <span :key="venue === 'all' ? VENUES[venueIdx]!.id : venue" class="pc-slide-item">
              <span class="pc-node venue">
                <VenueLogo :venue="venue === 'all' ? VENUES[venueIdx]!.id : venue" :size="20" />
              </span>
              <span class="pc-copy">
                <strong>{{ venue === 'all' ? VENUES[venueIdx]!.name : venueLabel }}</strong>
                <span>Fills the order. Sees only your Shield.</span>
              </span>
            </span>
          </Transition>
        </span>
      </li>
    </ol>

    <dl class="pc-stats">
      <div>
        <dt><TokenIcon symbol="USDC" :size="16" /> USDC Pool</dt>
        <dd class="mono">{{ fmt(usdcNotes) }}</dd>
      </div>
      <div>
        <dt><TokenIcon symbol="SOL" :size="16" /> SOL Pool</dt>
        <dd class="mono">{{ fmt(solNotes) }}</dd>
      </div>
      <div>
        <dt>Withdraw Fee</dt>
        <dd class="mono">{{ withdrawFee }}</dd>
      </div>
    </dl>

    <footer class="pc-foot" :class="{ bad: teleErr && !teleAt }">
      <MIcon name="schedule" :size="14" />
      <span>{{ updatedLabel }}</span>
    </footer>
  </section>
</template>

<style scoped>
.pc {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  background:
    radial-gradient(120% 80% at 100% 0%, rgb(124 58 237 / 0.16), transparent 60%),
    var(--jn-card-bg);
  border-color: transparent;
}
.pc-head {
  display: flex;
  gap: 10px;
  align-items: flex-start;
}
.pc-badge {
  width: 32px;
  height: 32px;
  border-radius: 10px;
  display: grid;
  place-items: center;
  color: #c4b5fd;
  background: var(--jn-brand-tint);
  border: 1px solid var(--jn-brand-tint-edge);
  flex-shrink: 0;
}
.pc-title {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
  letter-spacing: -0.01em;
}
.pc-sub {
  margin: 2px 0 0;
  font-size: var(--jn-text-xs);
  color: var(--jn-text-muted);
  line-height: 1.45;
}
.pc-route {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  /* The route takes all the spare height; the steps share it evenly. */
  flex: 1;
  gap: 8px;
  position: relative;
}
/* The rail joining the steps, with a pulse travelling down it. */
.pc-route::before {
  content: '';
  position: absolute;
  left: 25px;
  top: 24px;
  bottom: 24px;
  width: 2px;
  background: linear-gradient(var(--jn-brand-tint-edge), rgb(139 92 246 / 0.08));
}
.pc-route::after {
  content: '';
  position: absolute;
  left: 24px;
  top: 24px;
  width: 4px;
  height: 18px;
  border-radius: 2px;
  background: linear-gradient(transparent, #a78bfa, transparent);
  animation: pc-flow 2.8s ease-in-out infinite;
}
/* Travels the whole rail, however tall the steps are. */
@keyframes pc-flow {
  0% {
    top: 24px;
    opacity: 0;
  }
  15% {
    opacity: 1;
  }
  85% {
    opacity: 1;
  }
  100% {
    top: calc(100% - 42px);
    opacity: 0;
  }
}
.pc-step {
  display: flex;
  gap: 12px;
  align-items: center;
  /* Each step sits in its own filled field, easy to follow top to bottom. */
  padding: 8px 10px;
  border-radius: 14px;
  background: rgb(255 255 255 / 0.045);
  position: relative;
  flex: 1;
}
.pc-venue {
  overflow: hidden;
  min-height: 52px;
}
.pc-marquee {
  position: relative;
  flex: 1;
  min-width: 0;
  height: 36px;
}
.pc-slide-item {
  position: absolute;
  inset: 0;
  display: flex;
  gap: 12px;
  align-items: center;
}
.pc-slide-enter-active,
.pc-slide-leave-active {
  transition: transform 520ms cubic-bezier(0.65, 0, 0.35, 1), opacity 520ms ease;
}
.pc-slide-enter-from {
  transform: translateX(110%);
  opacity: 0;
}
.pc-slide-leave-to {
  transform: translateX(-110%);
  opacity: 0;
}
.pc-v {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-weight: 600;
  color: var(--jn-text);
  vertical-align: middle;
}
.pc-node {
  width: 32px;
  height: 32px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: #0f0d18;
  border: 1px solid var(--jn-brand-tint-edge);
  color: #c4b5fd;
  flex-shrink: 0;
  z-index: 1;
}
/* Wallet and key: solid purple, not just a purple ring. */
.pc-node.fill {
  background: var(--jn-brand);
  border-color: var(--jn-brand);
  color: #fff;
  box-shadow: 0 0 0 4px rgb(124 58 237 / 0.18);
}
.pc-node.venue {
  display: flex;
  justify-content: center;
}
.pc-node.venue :deep(.venue-logo) + :deep(.venue-logo) {
  margin-left: -6px;
}
.pc-copy {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.pc-copy strong {
  font-size: var(--jn-text-sm);
  font-weight: 600;
}
.pc-copy span {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-muted);
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.pc-live {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
  box-shadow: 0 0 0 3px rgb(34 197 94 / 0.15);
}
.pc-stats {
  margin: 0;
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
}
.pc-stats div {
  padding: 8px;
  border-radius: 10px;
  background: rgb(255 255 255 / 0.03);
  min-width: 0;
}
.pc-stats dt {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 10px;
  color: var(--jn-text-subtle);
  line-height: 1.3;
}
.pc-stats dd {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 4px 0 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--jn-text);
}
.pc-foot {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  color: var(--jn-text-subtle);
}
.pc-foot.bad {
  color: #fbbf24;
}
@media (prefers-reduced-motion: reduce) {
  .pc-route::after {
    animation: none;
    opacity: 0;
  }
}
/* These lines stay on one line each, never wrapping inside the card. */
.pc-sub,
.pc-copy span,
.pc-stats dt {
  white-space: nowrap;
}
.pc-copy span {
  overflow: hidden;
  text-overflow: ellipsis;
}
.pc-v {
  gap: 4px;
  color: var(--jn-text);
}
@media (max-width: 720px) {
  .pc-sub,
  .pc-copy span {
    font-size: 11px;
  }
}
</style>
