<script setup lang="ts">
import { eventPath } from '../../composables/useNavIntent';
import { perpPath, perpPrice, usePhoenixMarketList } from '../../composables/usePhoenixPerps';
import { seedEvent } from '../../composables/usePredictionMarkets';
import VenueLogo from './VenueLogo.vue';
import { CandlestickChart, Clock, Compass, CornerDownLeft, Search, TrendingUp, X } from 'lucide-vue-next';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../../composables/useJanusApi';
import {
  buyCents,
  compactUsdFromMicro,
  fmtCents,
  isTradable,
  midProbabilityPct,
  sortOutcomes,
  usePredSearch,
} from '../../composables/usePredictionMarkets';

/**
 * Command-palette search (Jupiter / World pattern): opens from the nav bar or "/",
 * scopes All / Markets / Perps, shows trending + recent when empty, keyboard-first.
 */
const api = useJanusApi();
const { open, close } = usePredSearch();

// Perps come from Phoenix (all 115 markets), loaded the first time someone searches perps.
const { markets: phoenixMarkets, ensure: ensurePerps } = usePhoenixMarketList();
type PerpHit = { symbol: string; name: string; mark_price: number | null; max_leverage: number };

const query = ref('');
const scope = ref<'all' | 'markets' | 'perps'>('all');
const results = ref<any[]>([]);
const trending = ref<any[]>([]);
const loading = ref(false);
const err = ref<string | null>(null);
const active = ref(0);
const inputRef = ref<HTMLInputElement | null>(null);
const listRef = ref<HTMLElement | null>(null);

// ---- recent searches (per-browser convenience) ----
const RECENT_KEY = 'janus.search.recent.v1';
const recent = ref<string[]>([]);
function loadRecent() {
  try {
    recent.value = JSON.parse(localStorage.getItem(RECENT_KEY) || '[]').slice(0, 5);
  } catch {
    recent.value = [];
  }
}
function pushRecent(q: string) {
  const t = q.trim();
  if (!t) return;
  recent.value = [t, ...recent.value.filter((r) => r.toLowerCase() !== t.toLowerCase())].slice(0, 5);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(recent.value));
  } catch {
    /* ignore */
  }
}

// ---- data ----
let debounce: ReturnType<typeof setTimeout> | null = null;
let reqSeq = 0;
async function runSearch(q: string) {
  const seq = ++reqSeq;
  if (!q.trim()) {
    results.value = [];
    loading.value = false;
    return;
  }
  loading.value = true;
  err.value = null;
  try {
    const res = await api.searchPredictionEvents(q, 12);
    if (seq !== reqSeq) return;
    results.value = res.events || [];
  } catch (e) {
    if (seq !== reqSeq) return;
    err.value = e instanceof Error ? e.message : String(e);
    results.value = [];
  } finally {
    if (seq === reqSeq) loading.value = false;
  }
}
watch(query, (q) => {
  active.value = 0;
  if (debounce) clearTimeout(debounce);
  debounce = setTimeout(() => void runSearch(q), 220);
});

async function loadTrending() {
  if (trending.value.length) return;
  try {
    const res = await api.getPredictionEvents(30);
    trending.value = [...(res.events || [])]
      .sort((a, b) => Number(b.volume_24h_micro_usd || 0) - Number(a.volume_24h_micro_usd || 0))
      .slice(0, 6);
  } catch {
    /* empty state still useful */
  }
}

watch(open, async (o) => {
  if (!o) return;
  loadRecent();
  void loadTrending();
  void ensurePerps();
  await nextTick();
  inputRef.value?.focus();
  inputRef.value?.select();
});

// ---- view model: flat list of selectable rows, grouped for display ----
type Row =
  | { kind: 'market'; key: string; ev: any }
  | { kind: 'perp'; key: string; perp: PerpHit }
  | { kind: 'recent'; key: string; text: string };

const q = computed(() => query.value.trim().toLowerCase());
const perpRows = computed<Row[]>(() =>
  scope.value === 'markets'
    ? []
    : [...phoenixMarkets.value]
        .filter((p) => !q.value || `${p.symbol} ${p.name}`.toLowerCase().includes(q.value))
        .sort((a, b) => {
          // Exact ticker first, then by volume.
          const ea = a.symbol.toLowerCase() === q.value ? 1 : 0;
          const eb = b.symbol.toLowerCase() === q.value ? 1 : 0;
          return eb - ea || (b.volume_24h_usd ?? 0) - (a.volume_24h_usd ?? 0);
        })
        .slice(0, 8)
        .map((perp) => ({ kind: 'perp' as const, key: `perp:${perp.symbol}`, perp })),
);
const marketRows = computed<Row[]>(() => {
  if (scope.value === 'perps') return [];
  const src = q.value ? results.value : trending.value;
  return src.map((ev) => ({ kind: 'market' as const, key: `ev:${ev.venue}:${ev.event_id}`, ev }));
});
const recentRows = computed<Row[]>(() =>
  q.value ? [] : recent.value.map((text) => ({ kind: 'recent' as const, key: `r:${text}`, text })),
);
const groups = computed(() => {
  const g: { title: string; icon: any; rows: Row[] }[] = [];
  if (recentRows.value.length) g.push({ title: 'Recent', icon: Clock, rows: recentRows.value });
  if (marketRows.value.length)
    g.push({ title: q.value ? 'Markets' : 'Trending markets', icon: q.value ? Compass : TrendingUp, rows: marketRows.value });
  if (perpRows.value.length && (q.value || scope.value === 'perps' || scope.value === 'all'))
    g.push({ title: 'Perps', icon: CandlestickChart, rows: q.value || scope.value === 'perps' ? perpRows.value : perpRows.value.slice(0, 3) });
  return g;
});
const flat = computed(() => groups.value.flatMap((g) => g.rows));
const indexOf = (row: Row) => flat.value.findIndex((r) => r.key === row.key);

function leading(ev: any) {
  const m = sortOutcomes(ev.markets, ev.category, ev.title).find(isTradable);
  if (!m) return null;
  const single = (ev.markets?.length || 0) === 1;
  return { label: single ? 'Yes' : m.title, pct: midProbabilityPct(m), cents: buyCents(m, 'yes') };
}

function choose(row: Row | undefined) {
  if (!row) return;
  if (row.kind === 'recent') {
    query.value = row.text;
    return;
  }
  pushRecent(query.value);
  close();
  if (row.kind === 'market') {
    seedEvent(row.ev);
    void navigateTo(eventPath({ venue: row.ev.venue || 'jupiter_prediction', event_id: row.ev.event_id }));
  } else {
    void navigateTo(perpPath(row.perp.symbol));
  }
}

function onKey(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') {
    e.preventDefault();
    active.value = Math.min(flat.value.length - 1, active.value + 1);
    scrollActive();
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    active.value = Math.max(0, active.value - 1);
    scrollActive();
  } else if (e.key === 'Enter') {
    e.preventDefault();
    choose(flat.value[active.value]);
  } else if (e.key === 'Escape') {
    e.preventDefault();
    close();
  }
}
function scrollActive() {
  void nextTick(() => listRef.value?.querySelector('[data-active="true"]')?.scrollIntoView({ block: 'nearest' }));
}

// "/" opens search from anywhere that isn't a text field (Jupiter / Polymarket muscle memory).
function onGlobalKey(e: KeyboardEvent) {
  if (open.value) return;
  const t = e.target as HTMLElement | null;
  const typing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
  if (!typing && (e.key === '/' || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k'))) {
    e.preventDefault();
    open.value = true;
  }
}
onMounted(() => {
  window.addEventListener('keydown', onGlobalKey);
  // Warm the empty-state list in the background so the palette opens populated.
  setTimeout(() => void loadTrending(), 1500);
});
onBeforeUnmount(() => window.removeEventListener('keydown', onGlobalKey));
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="pal-backdrop" @mousedown.self="close()">
      <div class="pal jn-card" role="dialog" aria-modal="true" aria-label="Search">
        <div class="pal-input-row">
          <Search :size="17" class="text-dim" />
          <input
            ref="inputRef"
            v-model="query"
            type="text"
            class="pal-input"
            placeholder="Search markets, outcomes, perps…"
            aria-label="Search"
            autocomplete="off"
            spellcheck="false"
            role="combobox"
            :aria-expanded="flat.length > 0"
            aria-controls="pal-list"
            @keydown="onKey"
          />
          <button v-if="query" type="button" class="pal-clear" aria-label="Clear search" @click="query = ''; inputRef?.focus()">
            <X :size="14" />
          </button>
          <kbd class="pal-kbd">Esc</kbd>
        </div>

        <div class="pm-tabs pal-scopes">
          <button type="button" :class="{ active: scope === 'all' }" @click="scope = 'all'; active = 0">All</button>
          <button type="button" :class="{ active: scope === 'markets' }" @click="scope = 'markets'; active = 0">Predictions</button>
          <button type="button" :class="{ active: scope === 'perps' }" @click="scope = 'perps'; active = 0">Perps</button>
        </div>

        <div id="pal-list" ref="listRef" class="pal-list" role="listbox">
          <template v-for="g in groups" :key="g.title">
            <div class="pal-group">
              <component :is="g.icon" :size="13" />
              <span>{{ g.title }}</span>
              <span v-if="loading && g.title === 'Markets'" class="jn-spin pal-spin" />
            </div>

            <button
              v-for="row in g.rows"
              :key="row.key"
              type="button"
              class="pal-row"
              role="option"
              :data-active="indexOf(row) === active"
              :aria-selected="indexOf(row) === active"
              @mousemove="active = indexOf(row)"
              @click="choose(row)"
            >
              <template v-if="row.kind === 'market'">
                <img v-if="row.ev.image_url" :src="row.ev.image_url" alt="" class="pal-thumb" loading="lazy" decoding="async" />
                <span v-else class="pal-thumb pal-thumb-fb"><Compass :size="15" /></span>
                <span class="pal-main">
                  <span class="pal-title">
                    {{ row.ev.title }}
                    <span class="pal-tag pal-venue"><VenueLogo :venue="row.ev.venue" :size="12" with-name /></span>
                    <span v-if="row.ev.is_live" class="pal-live"><i class="pm-live-dot" />Live</span>
                  </span>
                  <span class="pal-sub">
                    {{ (row.ev.category || 'market').replace(/^./, (c: string) => c.toUpperCase()) }} ·
                    <span class="mono">{{ compactUsdFromMicro(row.ev.volume_micro_usd) }} Vol</span>
                  </span>
                </span>
                <span v-if="leading(row.ev)" class="pal-right">
                  <span class="pal-lead">{{ leading(row.ev)!.label }}</span>
                  <strong class="mono text-yes">{{ leading(row.ev)!.pct }}%</strong>
                </span>
              </template>

              <template v-else-if="row.kind === 'perp'">
                <span class="pal-thumb pal-thumb-fb pal-perp">{{ row.perp.symbol.slice(0, 1) }}</span>
                <span class="pal-main">
                  <span class="pal-title">{{ row.perp.symbol }} <span class="pal-tag">Perps</span></span>
                  <span class="pal-sub">{{ row.perp.name }} · up to {{ Math.round(row.perp.max_leverage) }}x</span>
                </span>
                <span class="pal-right pal-lead mono">{{ perpPrice(row.perp.mark_price) }}</span>
              </template>

              <template v-else>
                <Clock :size="14" class="text-dim pal-recent-ico" />
                <span class="pal-main"><span class="pal-title">{{ row.text }}</span></span>
              </template>

              <CornerDownLeft v-if="indexOf(row) === active" :size="13" class="pal-enter" />
            </button>
          </template>

          <div v-if="q && !loading && !flat.length" class="pal-empty">
            <p class="text-sm">No markets match “{{ query }}”.</p>
            <p v-if="err" class="text-xs text-no">{{ err }}</p>
            <p v-else class="text-xs text-dim">Try a team, a ticker, or a person.</p>
          </div>
          <div v-if="q && loading && !flat.length" class="pal-empty text-xs text-dim">Searching…</div>
        </div>

        <footer class="pal-foot text-xs text-dim">
          <span><kbd>↑</kbd><kbd>↓</kbd> navigate</span>
          <span><kbd>↵</kbd> open</span>
          <span class="pal-foot-private">Searches run through Janus, not your wallet.</span>
        </footer>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.pal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 100;
  background: rgb(0 0 0 / 0.6);
  backdrop-filter: blur(4px);
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding: 10vh 16px 16px;
}
.pal {
  width: 100%;
  max-width: 660px;
  max-height: 76vh;
  display: flex;
  flex-direction: column;
  background-color: #0b0a12;
  border-color: var(--jn-edge-strong);
  box-shadow: 0 24px 80px rgb(0 0 0 / 0.6), 0 0 0 1px var(--jn-brand-tint-edge);
}
.pal-input-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 14px 16px;
  border-bottom: 1px solid var(--jn-divider);
}
.pal-input {
  flex: 1;
  border: 0;
  background: transparent;
  padding: 0;
  font-size: 1rem;
}
.pal-input:focus {
  background: transparent;
}
.pal-clear {
  border: 0;
  background: var(--jn-control-bg);
  padding: 4px;
  border-radius: 50%;
  display: inline-flex;
  color: var(--jn-text-muted);
}
kbd,
.pal-kbd {
  font-family: var(--jn-font-mono);
  font-size: 11px;
  padding: 2px 6px;
  border-radius: 5px;
  border: 1px solid var(--jn-edge-strong);
  color: var(--jn-text-muted);
  background: var(--jn-control-bg);
}
.pal-scopes {
  padding: 0 16px;
  border-bottom: 1px solid var(--jn-divider);
  gap: 20px;
}
.pal-list {
  overflow-y: auto;
  padding: 6px 8px 10px;
  flex: 1;
}
.pal-group {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 10px 8px 6px;
  font-size: var(--jn-text-xs);
  font-weight: 600;
  color: var(--jn-text-subtle);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.pal-spin {
  width: 10px;
  height: 10px;
  border: 2px solid var(--jn-brand-text);
  border-right-color: transparent;
  border-radius: 50%;
}
.pal-row {
  all: unset;
  box-sizing: border-box;
  cursor: pointer;
  width: 100%;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 9px 10px;
  border-radius: var(--jn-r-row);
  position: relative;
}
.pal-row[data-active='true'] {
  background: var(--jn-brand-tint);
  box-shadow: inset 2px 0 0 var(--jn-brand);
}
.pal-thumb {
  width: 34px;
  height: 34px;
  border-radius: 9px;
  object-fit: cover;
  flex-shrink: 0;
}
.pal-thumb-fb {
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--jn-control-bg);
  color: var(--jn-brand-text);
}
.pal-perp {
  font-weight: 700;
  font-family: var(--jn-font-mono);
}
.pal-recent-ico {
  margin: 0 10px 0 10px;
}
.pal-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.pal-title {
  font-size: var(--jn-text-body);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pal-venue {
  padding-left: 3px;
}
.pal-tag {
  margin-left: 6px;
  font-size: 10px;
  font-weight: 600;
  padding: 1px 6px;
  border-radius: 5px;
  background: var(--jn-brand-tint);
  color: var(--jn-brand-text);
  vertical-align: 2px;
}
.pal-live {
  margin-left: 6px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 10px;
  color: #f87171;
  font-weight: 700;
  vertical-align: 2px;
}
.pal-sub {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
}
.pal-right {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 1px;
  flex-shrink: 0;
  max-width: 150px;
}
.pal-lead {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 150px;
}
.pal-enter {
  color: var(--jn-brand-text);
  flex-shrink: 0;
}
.pal-empty {
  padding: 28px 12px;
  text-align: center;
}
.pal-empty p {
  margin: 4px 0;
}
.pal-foot {
  display: flex;
  gap: 16px;
  align-items: center;
  padding: 10px 16px;
  border-top: 1px solid var(--jn-divider);
}
.pal-foot kbd {
  margin-right: 3px;
}
.pal-foot-private {
  margin-left: auto;
  color: var(--pm-shield);
}
@media (max-width: 640px) {
  .pal-backdrop {
    padding: 0;
  }
  .pal {
    max-width: none;
    max-height: none;
    height: 100%;
    border-radius: 0;
  }
  .pal-foot-private {
    display: none;
  }
}
</style>
