<script setup lang="ts">
/**
 * Predictions home. Trending by default; the header's second row switches to Live or a
 * category. Prices move live (stream), the featured carousel advances on its own while the
 * user isn't interacting with it.
 */
import { ChevronLeft, ChevronRight } from 'lucide-vue-next';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import PredEventCard from '../../components/predictions/PredEventCard.vue';
import PredMatchCard from '../../components/predictions/PredMatchCard.vue';
import MIcon from '../../components/ui/MIcon.vue';
import PredPrivacyCard from '../../components/predictions/PredPrivacyCard.vue';
import PredProbChart, { type ProbSeries } from '../../components/predictions/PredProbChart.vue';
import VenueLogo from '../../components/predictions/VenueLogo.vue';
import UiSkeleton from '../../components/ui/UiSkeleton.vue';
import UiStateBlock from '../../components/ui/UiStateBlock.vue';
import { useJanusApi } from '../../composables/useJanusApi';
import { streamStatus } from '../../composables/useLiveStream';
import { eventPath, setEventIntent } from '../../composables/useNavIntent';
import { predSection, usePredFeed } from '../../composables/usePredFeed';
import OutcomeName from '../../components/predictions/OutcomeName.vue';
import {
  SERIES_COLORS,
  buyCents,
  closesLabel,
  compactUsdFromMicro,
  effectiveCloseUnix,
  fmtCents,
  isTradable,
  midProbabilityPct,
  seedEvent,
  sortOutcomes,
} from '../../composables/usePredictionMarkets';

const api = useJanusApi();
const feed = usePredFeed();
const { events, loading, loadErr, hasMore, loadingMore } = feed;
onMounted(feed.start);
onBeforeUnmount(feed.stop);

const title = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const byVolume = (a: any, b: any) =>
  Number(b.volume_24h_micro_usd || b.volume_micro_usd / 30 || 0) - Number(a.volume_24h_micro_usd || a.volume_micro_usd / 30 || 0);

const SECTION_TITLES: Record<string, string> = { trending: 'All Trending Markets', live: 'Live Now', upcoming: 'Upcoming', new: 'New Markets' };
const sectionTitle = computed(() => SECTION_TITLES[predSection.value] ?? title(predSection.value));
// The server orders each tab (volume, soonest start, newest), so the list shows as it comes.
// Trending already shows curated rows above, so its full grid is capped: 12 cards, then the
// user asks for more. The footer is always within reach.
const TRENDING_PAGE = 12;
const trendingCap = ref(TRENDING_PAGE);
watch(predSection, () => (trendingCap.value = TRENDING_PAGE));
function interleaveWorldEvents(baseList: any[], extras: any[] = []): any[] {
  const tradable = baseList.filter((e) => (e.markets || []).some(isTradable));
  const worldPool = new Map<string, any>();
  for (const e of [...tradable, ...extras]) {
    if (e?.venue === 'world' && (e.markets || []).some(isTradable) && !worldPool.has(e.event_id)) {
      worldPool.set(e.event_id, e);
    }
  }
  const featuredWorld = [...worldPool.values()].sort(byVolume).slice(0, 3);
  if (!featuredWorld.length) return tradable;
  const featuredIds = new Set(featuredWorld.map((e) => e.event_id));
  const rest = tradable.filter((e) => !featuredIds.has(e.event_id));
  const out: any[] = [];
  let r = 0;
  let w = 0;
  const slots = new Set([1, 4, 7]);
  const total = rest.length + featuredWorld.length;
  for (let i = 0; i < total; i++) {
    if (slots.has(i) && w < featuredWorld.length) {
      out.push(featuredWorld[w++]!);
    } else if (r < rest.length) {
      out.push(rest[r++]!);
    } else if (w < featuredWorld.length) {
      out.push(featuredWorld[w++]!);
    }
  }
  return out;
}

const worldExtras = computed(() =>
  predSection.value === 'trending'
    ? [
        ...feed.feedFor('sports').events,
        ...feed.feedFor('crypto').events,
        ...feed.feedFor('politics').events,
      ]
    : [],
);
const list = computed(() => {
  if (predSection.value !== 'trending') return events.value;
  return interleaveWorldEvents(events.value, worldExtras.value).slice(0, trendingCap.value);
});
const canShowMore = computed(() =>
  predSection.value === 'trending' ? events.value.length > trendingCap.value || hasMore.value : hasMore.value,
);
function showMore() {
  if (predSection.value !== 'trending') return void feed.more();
  trendingCap.value += TRENDING_PAGE;
  if (events.value.length < trendingCap.value && hasMore.value) void feed.more();
}

// Scroll loading (other tabs): the next page loads before the user reaches the end, twice.
const AUTO_LOADS = 2;
const autoLoads = ref(0);
watch(predSection, () => (autoLoads.value = 0));
const sentinel = ref<HTMLElement | null>(null);
let io: IntersectionObserver | null = null;
onMounted(() => {
  io = new IntersectionObserver(
    (ents) => {
      // Load ahead automatically twice; after that the user asks for more, so the footer
      // is always reachable instead of the page growing forever.
      if (predSection.value === 'trending') return;
      if (ents.some((e) => e.isIntersecting) && autoLoads.value < AUTO_LOADS) {
        autoLoads.value++;
        void feed.more();
      }
    },
    { rootMargin: '600px 0px' },
  );
  watch(sentinel, (el, old) => {
    if (old) io?.unobserve(old);
    if (el) io?.observe(el);
  }, { immediate: true });
});
onBeforeUnmount(() => io?.disconnect());

// ---- Trending page sections (World's layout: featured + ranked list, then curated rows) ----
const onTrending = computed(() => predSection.value === 'trending');
watch(onTrending, (on) => feed.show(on ? ['upcoming', 'sports', 'politics', 'crypto'] : []), { immediate: true });
onBeforeUnmount(() => feed.show([]));
const ranked = computed(() =>
  onTrending.value ? interleaveWorldEvents([...feed.feedFor('trending').events].sort(byVolume), worldExtras.value) : [],
);
const isUpDown = (e: any) => /up or down/i.test(String(e.title || ''));
const upDown = computed(() =>
  feed
    .feedFor('upcoming')
    .events.filter((e) => isUpDown(e) && Number(e.volume_micro_usd || 0) > 0 && (e.markets || []).some(isTradable))
    .slice(0, 4),
);
const games = computed(() =>
  feed
    .feedFor('sports')
    .events.filter((e) => {
      const t = String(e.title || '').toLowerCase();
      // A real head-to-head: at least two tradable sides named in the title.
      return / vs/.test(t) && (e.markets || []).filter((m: any) => isTradable(m) && t.includes(String(m.title || '').trim().toLowerCase())).length >= 2;
    })
    .slice(0, 6),
);
const politics = computed(() => feed.feedFor('politics').events.slice(0, 4));
const cryptoTop = computed(() => feed.feedFor('crypto').events.filter((e) => !isUpDown(e)).slice(0, 4));
function viewAll(key: string) {
  predSection.value = key;
  window.scrollTo({ top: 0, behavior: 'smooth' });
}

// ---- Featured carousel ----
const heroCandidates = computed(() => {
  const curated = ranked.value.filter(
    (e) => !isUpDown(e) && Number(e.volume_micro_usd || 0) > 0 && (e.markets || []).some(isTradable),
  );
  return (curated.length >= 3 ? curated : ranked.value).slice(0, 6);
});
const heroIdx = ref(0);
const hero = computed(() => heroCandidates.value[heroIdx.value % Math.max(1, heroCandidates.value.length)] ?? null);
const heroOutcomes = computed(() => sortOutcomes(hero.value?.markets, hero.value?.category, hero.value?.title).filter(isTradable).slice(0, 4));

const SLIDE_MS = 7000;
const paused = ref(false);
const reduceMotion = typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
let slideTimer: ReturnType<typeof setTimeout> | null = null;
function schedule() {
  if (slideTimer) clearTimeout(slideTimer);
  slideTimer = null;
  if (paused.value || reduceMotion || heroCandidates.value.length < 2) return;
  slideTimer = setTimeout(() => {
    if (!document.hidden) heroIdx.value = (heroIdx.value + 1) % heroCandidates.value.length;
    schedule();
  }, SLIDE_MS);
}
const prevHero = computed(() => heroCandidates.value[(heroIdx.value - 1 + heroCandidates.value.length) % Math.max(1, heroCandidates.value.length)]);
const nextHero = computed(() => heroCandidates.value[(heroIdx.value + 1) % Math.max(1, heroCandidates.value.length)]);
function go(i: number) {
  heroIdx.value = i;
  schedule();
}
watch([paused, () => heroCandidates.value.length], schedule);
onMounted(schedule);
onBeforeUnmount(() => slideTimer && clearTimeout(slideTimer));

// Chart series per event, cached, and the next slide prefetched so swaps are instant.
const seriesCache = new Map<string, ProbSeries[]>();
const heroSeries = ref<ProbSeries[]>([]);
const heroChartLoading = ref(false);
async function seriesFor(ev: any): Promise<ProbSeries[]> {
  const hit = seriesCache.get(ev.event_id);
  if (hit) return hit;
  const outs = sortOutcomes(ev.markets, ev.category, ev.title).filter(isTradable).slice(0, 4);
  const res = await Promise.all(
    outs.map((m) => api.getPredictionHistory(ev.venue || 'jupiter_prediction', m.market_id, 200).catch(() => ({ points: [] }))),
  );
  const s = outs.map((m, i) => ({
    id: m.market_id,
    label: outs.length === 1 ? 'Yes' : m.title,
    color: outs.length === 1 ? '#53e67f' : SERIES_COLORS[i % SERIES_COLORS.length]!,
    points: (res[i] as any)?.points || [],
  }));
  if (s.some((x) => x.points.length)) seriesCache.set(ev.event_id, s);
  return s;
}
let heroReq = 0;
watch(
  () => hero.value?.event_id,
  async () => {
    const ev = hero.value;
    if (!ev) return;
    const req = ++heroReq;
    heroChartLoading.value = !seriesCache.has(ev.event_id);
    const s = await seriesFor(ev);
    if (req !== heroReq) return;
    heroSeries.value = s;
    heroChartLoading.value = false;
    const next = heroCandidates.value[(heroIdx.value + 1) % heroCandidates.value.length];
    if (next) void seriesFor(next);
  },
  { immediate: true },
);

function openEvent(ev: any, market?: any, side?: 'yes' | 'no') {
  seedEvent(ev);
  setEventIntent({ eventId: ev.event_id, marketId: market?.market_id, side });
  void navigateTo(eventPath(ev));
}

// Tab title names the tab you're on, so several open Janus tabs are tellable apart.
useHead({ title: () => `${predSection.value === "trending" ? "Trending" : sectionTitle.value} prediction markets · Janus` });
</script>

<template>
  <div class="pred-home">
    <section v-if="hero" class="hero-wrap">
      <div
        class="hero"
        @mouseenter="paused = true"
        @mouseleave="paused = false"
        @focusin="paused = true"
        @focusout="paused = false"
      >
        <Transition name="hero-swap" mode="out-in">
          <article :key="hero.event_id" class="hero-slide">
            <header class="hero-head" @click="openEvent(hero)">
              <img v-if="hero.image_url" :src="hero.image_url" alt="" class="hero-img" />
              <div>
                <span class="hero-meta">
                  {{ title(hero.category || 'Market') }} · <VenueLogo :venue="hero.venue" :size="13" with-name />
                  <span v-if="hero.is_live" class="hero-live"><i /> Live</span>
                </span>
                <h2 class="hero-title">{{ hero.title }}</h2>
              </div>
            </header>
            <div class="hero-body">
              <ul class="hero-outcomes">
                <li v-for="m in heroOutcomes" :key="m.market_id" class="hero-row">
                  <button type="button" class="hero-name" @click="openEvent(hero, m)">
                    <img v-if="m.image_url && m.image_url !== hero.image_url" :src="m.image_url" alt="" class="hero-team" loading="lazy" />
                    <OutcomeName :text="m.title" />
                  </button>
                  <strong v-tick="midProbabilityPct(m)" class="mono hero-pct">{{ midProbabilityPct(m) }}%</strong>
                  <span class="hero-btns">
                    <button type="button" class="hb yes" @click="openEvent(hero, m, 'yes')">Yes {{ fmtCents(buyCents(m, 'yes')) }}</button>
                    <button type="button" class="hb no" @click="openEvent(hero, m, 'no')">No {{ fmtCents(buyCents(m, 'no')) }}</button>
                  </span>
                </li>
              </ul>
              <div class="hero-chart">
                <PredProbChart :series="heroSeries" :loading="heroChartLoading" :height="220" />
              </div>
            </div>
          </article>
        </Transition>
        <footer class="hero-foot">
          <span class="mono">{{ compactUsdFromMicro(hero.volume_micro_usd) }} Vol · <span :class="{ 'in-play': hero.is_live }">{{ closesLabel(effectiveCloseUnix(hero), hero.is_live) }}</span></span>
          <div class="pager" role="tablist" aria-label="Featured markets">
            <button
              v-for="(c, i) in heroCandidates"
              :key="c.event_id"
              type="button"
              role="tab"
              class="pager-dot"
              :class="{ on: i === heroIdx % heroCandidates.length, paused }"
              :aria-selected="i === heroIdx % heroCandidates.length"
              :aria-label="c.title"
              :style="{ '--slide': `${SLIDE_MS}ms` }"
              @click="go(i)"
            ><i /></button>
          </div>
          <div class="hero-nav">
            <button v-if="heroCandidates.length > 1" type="button" class="hero-step" :title="prevHero?.title" @click="go((heroIdx - 1 + heroCandidates.length) % heroCandidates.length)">
              <ChevronLeft :size="14" /><span>{{ prevHero?.title }}</span>
            </button>
            <button v-if="heroCandidates.length > 1" type="button" class="hero-step" :title="nextHero?.title" @click="go((heroIdx + 1) % heroCandidates.length)">
              <span>{{ nextHero?.title }}</span><ChevronRight :size="14" />
            </button>
          </div>
        </footer>
      </div>
      <PredPrivacyCard venue="world" venue-label="World" class="hero-side" />
    </section>

    <div v-else-if="loading && !events.length" class="hero-wrap">
      <UiSkeleton width="100%" height="330px" radius="22px" />
      <UiSkeleton width="100%" height="330px" radius="22px" class="hero-side" />
    </div>

    <template v-if="onTrending && !loading">
      <section v-if="upDown.length" class="row-sec">
        <header class="row-head">
          <h2><MIcon name="trending_up" :size="22" /> Up or Down</h2>
          <button type="button" class="view-all" @click="viewAll('crypto')"> View All <ChevronRight :size="14" /></button>
        </header>
        <div class="grid">
          <PredEventCard v-for="ev in upDown" :key="`${ev.venue}:${ev.event_id}`" :event="ev" @open="(m?: any, side?: 'yes' | 'no') => openEvent(ev, m, side)" />
        </div>
      </section>

      <section v-if="games.length" class="row-sec">
        <header class="row-head">
          <h2><MIcon name="sports_soccer" :size="20" /> Top Sports</h2>
          <button type="button" class="view-all" @click="viewAll('sports')"> View All <ChevronRight :size="14" /></button>
        </header>
        <div class="grid g3">
          <PredMatchCard v-for="ev in games" :key="`${ev.venue}:${ev.event_id}`" :event="ev" @open="(m?: any, side?: 'yes' | 'no') => openEvent(ev, m, side)" />
        </div>
      </section>

      <section v-if="politics.length" class="row-sec">
        <header class="row-head">
          <h2><MIcon name="gavel" :size="20" /> Politics</h2>
          <button type="button" class="view-all" @click="viewAll('politics')"> View All <ChevronRight :size="14" /></button>
        </header>
        <div class="grid">
          <PredEventCard v-for="ev in politics" :key="`${ev.venue}:${ev.event_id}`" :event="ev" @open="(m?: any, side?: 'yes' | 'no') => openEvent(ev, m, side)" />
        </div>
      </section>

      <section v-if="cryptoTop.length" class="row-sec">
        <header class="row-head">
          <h2><MIcon name="toll" :size="20" /> Crypto</h2>
          <button type="button" class="view-all" @click="viewAll('crypto')"> View All <ChevronRight :size="14" /></button>
        </header>
        <div class="grid">
          <PredEventCard v-for="ev in cryptoTop" :key="`${ev.venue}:${ev.event_id}`" :event="ev" @open="(m?: any, side?: 'yes' | 'no') => openEvent(ev, m, side)" />
        </div>
      </section>

      <section class="row-sec why">
        <div class="why-cards">
          <article class="why-card">
            <MIcon name="visibility_off" :size="22" />
            <h3>Unlinkable by Design</h3>
            <p>Your wallet funds a privacy pool once. Every trade comes from your Shield, never from you.</p>
          </article>
          <article class="why-card">
            <MIcon name="storefront" :size="22" />
            <h3>Same Markets, Same Prices</h3>
            <p>Live World prediction liquidity, routed through your Shield. Nothing marked up, nothing hidden.</p>
          </article>
          <article class="why-card">
            <MIcon name="bolt" :size="22" />
            <h3>Live to the Moment</h3>
            <p>Prices stream in as they move. Every order is re-quoted before you sign.</p>
          </article>
        </div>
      </section>
    </template>

    <div class="sec-head">
      <h1>{{ sectionTitle }}</h1>
      <span class="live-state" :class="streamStatus" aria-live="polite">
        <i />{{ streamStatus === 'live' ? 'Live prices' : streamStatus === 'connecting' ? 'Connecting…' : 'Live quotes' }}
      </span>
    </div>

    <div v-if="loading && !events.length" class="grid">
      <UiSkeleton v-for="i in 8" :key="i" width="100%" height="188px" radius="18px" />
    </div>
    <UiStateBlock v-else-if="loadErr && !events.length" kind="error" title="Markets Didn't Load" :description="loadErr" @retry="feed.reload()" />
    <UiStateBlock v-else-if="!list.length" kind="empty" :title="predSection === 'live' ? 'Nothing live right now' : predSection === 'upcoming' ? 'Nothing scheduled yet' : 'No markets here yet'" />
    <TransitionGroup v-else :key="predSection" tag="div" name="card-in" appear class="grid">
      <PredEventCard
        v-for="(ev, i) in list"
        :key="`${ev.venue}:${ev.event_id}`"
        :event="ev"
        :style="{ '--i': Math.min(i % 40, 12) }"
        @open="(m?: any, side?: 'yes' | 'no') => openEvent(ev, m, side)"
      />
    </TransitionGroup>
    <div v-if="list.length" ref="sentinel" class="more-state" aria-live="polite">
      <template v-if="loadingMore"><span class="spin" /> Loading more markets…</template>
      <button v-else-if="canShowMore" type="button" class="more-btn" @click="showMore">Show More Markets</button>
      <span v-else>You've seen every market here.</span>
    </div>
  </div>
</template>

<style scoped>
.pred-home {
  display: flex;
  flex-direction: column;
  gap: 20px;
  padding-top: 8px;
}
.hero-wrap {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 380px;
  gap: 20px;
  align-items: stretch;
}
/* Featured surfaces carry the purple tint; plain cards stay neutral. */
.hero {
  position: relative;
  min-width: 0;
  border-radius: 22px;
  padding: 22px 22px 16px;
  background:
    radial-gradient(90% 120% at 100% 0%, rgb(124 58 237 / 0.18), transparent 60%),
    radial-gradient(60% 80% at 0% 100%, rgb(124 58 237 / 0.07), transparent 70%),
    linear-gradient(to bottom right, rgb(255 255 255 / 0.055) 0%, transparent 55%),
    #0a0a0a;
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-height: 330px;
}
.hero-slide {
  display: flex;
  flex-direction: column;
  gap: 18px;
  flex: 1;
}
.hero-head {
  display: flex;
  gap: 14px;
  align-items: center;
  cursor: pointer;
}
.hero-img {
  width: 56px;
  height: 56px;
  border-radius: 14px;
  object-fit: cover;
}
.hero-meta {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--jn-text-muted);
}
.hero-live {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: #4ade80;
  font-weight: 600;
}
.hero-live i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
}
.hero-title {
  margin: 4px 0 0;
  font-size: 24px;
  font-weight: 700;
  letter-spacing: -0.02em;
  line-height: 1.2;
}
.hero-body {
  display: grid;
  grid-template-columns: minmax(0, 0.85fr) minmax(0, 1.15fr);
  gap: 24px;
  align-items: center;
}
.hero-outcomes {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.hero-row {
  display: grid;
  grid-template-columns: 1fr auto;
  grid-template-areas: 'name pct' 'btns btns';
  gap: 6px 10px;
  align-items: center;
}
.hero-name {
  grid-area: name;
  text-align: left;
  background: none;
  border: 0;
  padding: 0;
  color: var(--jn-text);
  font-size: 14px;
  font-weight: 500;
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hero-pct {
  grid-area: pct;
  font-size: 17px;
}
.hero-btns {
  grid-area: btns;
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px;
}
.hb {
  height: 32px;
  border: 0;
  border-radius: 10px;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color 120ms ease, transform 80ms ease;
}
.hb.yes {
  background: rgb(34 197 94 / 0.12);
  color: #4ade80;
}
.hb.no {
  background: rgb(239 68 68 / 0.12);
  color: #f87171;
}
.hb.yes:hover {
  background: #16a34a;
  color: #fff;
}
.hb.no:hover {
  background: #dc2626;
  color: #fff;
}
.hb:active {
  transform: scale(0.96);
}
.hero-foot {
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.pager {
  display: flex;
  gap: 6px;
  margin: 0 auto;
}
.pager-dot {
  width: 18px;
  height: 4px;
  border-radius: 2px;
  border: 0;
  padding: 0;
  background: rgb(255 255 255 / 0.14);
  cursor: pointer;
  overflow: hidden;
  transition: width 200ms ease;
}
.pager-dot.on {
  width: 36px;
}
.pager-dot i {
  display: block;
  height: 100%;
  width: 0;
  background: #a78bfa;
}
/* The active dot fills over the slide's lifetime: you can see when it will advance. */
.pager-dot.on i {
  animation: fill var(--slide) linear forwards;
}
.pager-dot.on.paused i {
  animation-play-state: paused;
}
@keyframes fill {
  to {
    width: 100%;
  }
}
.hero-open {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  background: none;
  border: 0;
  color: var(--jn-brand-text);
  font-weight: 600;
  font-size: 13px;
  cursor: pointer;
}
.hero-swap-enter-active,
.hero-swap-leave-active {
  transition: opacity 260ms ease, transform 260ms ease;
}
.hero-swap-enter-from {
  opacity: 0;
  transform: translateX(14px);
}
.hero-swap-leave-to {
  opacity: 0;
  transform: translateX(-14px);
}
.sec-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-top: 8px;
}
.sec-head h1 {
  margin: 0;
  font-size: 22px;
  font-weight: 700;
  letter-spacing: -0.02em;
}
.live-state {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.live-state i {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #22c55e;
  box-shadow: 0 0 0 3px rgb(34 197 94 / 0.15);
  animation: blip 2s ease-in-out infinite;
}
.live-state.connecting i,
.live-state.offline i {
  background: #fbbf24;
  box-shadow: none;
}
@keyframes blip {
  50% {
    box-shadow: 0 0 0 6px rgb(34 197 94 / 0.04);
  }
}
.grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
}
.card-in-enter-active {
  transition: opacity 320ms ease, transform 320ms ease;
  transition-delay: calc(var(--i) * 25ms);
}
.card-in-enter-from {
  opacity: 0;
  transform: translateY(8px);
}
@media (max-width: 1100px) {
  .grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .hero-wrap {
    grid-template-columns: minmax(0, 1fr);
  }
  .hero-side {
    display: none;
  }
}
@media (max-width: 820px) {
  .grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .hero-body {
    grid-template-columns: minmax(0, 1fr);
  }
  .hero-chart {
    order: -1;
  }
}
@media (max-width: 560px) {
  .grid {
    grid-template-columns: 1fr;
  }
  .hero {
    padding: 16px;
  }
  .hero-title {
    font-size: 19px;
  }
  .hero-foot {
    flex-wrap: wrap;
    gap: 10px;
  }
  .hero-nav {
    display: none;
  }
}
@media (prefers-reduced-motion: reduce) {
  .hero-swap-enter-active,
  .hero-swap-leave-active,
  .card-in-enter-active {
    transition: none;
  }
  .live-state i {
    animation: none;
  }
}

.hero-nav {
  display: flex;
  gap: 6px;
  min-width: 0;
}
.hero-step {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  max-width: 180px;
  height: 28px;
  padding: 0 10px;
  border: 0;
  border-radius: 999px;
  background: rgb(255 255 255 / 0.05);
  color: var(--jn-text-muted);
  font-size: 12px;
  cursor: pointer;
}
.hero-step span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hero-step:hover {
  color: var(--jn-text);
  background: rgb(139 92 246 / 0.16);
}
.more-state {
  display: flex;
  justify-content: center;
  align-items: center;
  gap: 8px;
  padding: 18px 0 8px;
  font-size: 13px;
  color: var(--jn-text-subtle);
}
.more-btn {
  border: 0;
  border-radius: 999px;
  height: 34px;
  padding: 0 16px;
  /* Same deep purple as Sign up and the other primary buttons. */
  background: var(--jn-brand);
  color: #fff;
  font-weight: 600;
  cursor: pointer;
}
.more-btn:hover {
  background: var(--jn-brand-hover);
}
.spin {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  border: 2px solid rgb(167 139 250 / 0.25);
  border-top-color: #a78bfa;
  animation: spin 0.8s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}
@media (max-width: 720px) {
  .hero-step {
    max-width: 120px;
  }
}

.row-sec {
  display: flex;
  flex-direction: column;
  gap: 14px;
  margin-top: 14px;
}
.row-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.row-head h2 {
  margin: 0;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 22px;
  font-weight: 700;
}
.row-head h2 .m-icon {
  color: #a78bfa;
}
.view-all {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 34px;
  padding: 0 14px;
  border: 0;
  border-radius: 999px;
  background: var(--jn-brand);
  color: #fff;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}
.view-all:hover {
  background: var(--jn-brand-hover);
}
.grid.g3 {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.why {
  display: block;
}
.why-cards {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 16px;
}
.why-card {
  justify-content: center;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 22px;
  border-radius: 20px;
  background: var(--jn-surface);
}
.why-card .m-icon {
  color: #a78bfa;
}
.why-card h3 {
  margin: 4px 0 0;
  font-size: 17px;
}
.why-card p {
  margin: 0;
  font-size: 14px;
  line-height: 1.55;
  color: var(--jn-text-muted);
}
@media (max-width: 1100px) {
  .grid.g3 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .why {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (max-width: 720px) {
  .grid.g3,
  .why-cards {
    grid-template-columns: minmax(0, 1fr);
  }
}
.hero-team {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  object-fit: contain;
  vertical-align: middle;
  margin-right: 6px;
}
.in-play {
  color: #22c55e;
}
</style>
