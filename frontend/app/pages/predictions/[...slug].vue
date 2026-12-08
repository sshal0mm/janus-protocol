<script setup lang="ts">
import PredComments from '../../components/predictions/PredComments.vue';
import { trackMarkets } from '../../composables/useLiveStream';
import MIcon from '../../components/ui/MIcon.vue';
import {
  ArrowLeft,
  ArrowUpRight,
  ChevronDown,
  Compass,
  ExternalLink,
  EyeOff,
  Link2,
  RefreshCw,
} from 'lucide-vue-next';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useRoute } from 'vue-router';
import PredOrderBook from '../../components/predictions/PredOrderBook.vue';
import PredProbChart, { type ProbSeries } from '../../components/predictions/PredProbChart.vue';
import VenueLogo from '../../components/predictions/VenueLogo.vue';
import UiConfirmModal from '../../components/ui/UiConfirmModal.vue';
import UiSkeleton from '../../components/ui/UiSkeleton.vue';
import UiStateBlock from '../../components/ui/UiStateBlock.vue';
import { useJanusApi } from '../../composables/useJanusApi';
import {
  SERIES_COLORS,
  buyCents,
  closesLabel,
  compactUsdFromMicro,
  effectiveCloseUnix,
  fmtCents,
  isTradable,
  midProbabilityPct,
  nowMs,
  sortOutcomes,
  seedEvent,
  takeSeed,
  usePendingOrders,
  type PendingOrder,
} from '../../composables/usePredictionMarkets';
import { log } from '../../composables/useLog';
import { eventPath, parseEventPath, takeEventIntent } from '../../composables/useNavIntent';
import { formatMicroUsd, useSessionKey } from '../../composables/useSessionKey';
import { useJudgeDemo } from '../../composables/useJudgeDemo';
import { useOnboarding } from '../../composables/useOnboarding';
import { signBase64TxWithKeypair, useSolanaWallet } from '../../composables/useSolanaWallet';
import { useToast } from '../../composables/useToast';
import OutcomeName from '../../components/predictions/OutcomeName.vue';

const emit = defineEmits<{ (e: 'open-connect'): void; (e: 'open-session'): void }>();

const route = useRoute();
const api = useJanusApi();
const toast = useToast();
const { rootPubkey } = useSolanaWallet();
const { demoMode, demoPredPositions, tradeDemoPrediction } = useJudgeDemo();
const { activeSession, vaultBalances, refreshVaultBalances } = useSessionKey();
const { feesModalOpen, sessionModalTab, openGasOnSession } = useOnboarding();

const slugParts = computed(() => {
  const s = route.params.slug;
  return (Array.isArray(s) ? s : [s]).filter(Boolean).map(String);
});
const parsed = computed(() => parseEventPath(slugParts.value));
const eventId = computed(() => parsed.value?.eventId ?? decodeURIComponent(slugParts.value[0] || ''));
const venueHint = computed<string | undefined>(() => parsed.value?.venue);

const eventData = ref<any>(null);
const loading = ref(true);
const loadErr = ref<string | null>(null);

const selectedMarketId = ref<string>('');
const outcomeSide = ref<'yes' | 'no'>('yes');
const tradeAction = ref<'buy' | 'sell'>('buy');
const stakeUsd = ref<number | null>(null);
const sellShares = ref<number | null>(null);

const inspectorTab = ref<'book' | 'trades'>('book');
// Books for every visible outcome, kept warm in the background, so switching outcomes shows
// a book at once and the open one refreshes every couple of seconds.
const booksById = ref<Record<string, any>>({});
const orderbook = computed(() => (selectedMarket.value ? booksById.value[selectedMarket.value.market_id] ?? null : null));
// Order books start collapsed; a row click opens that outcome's book.
const inspectorOpen = ref(false);
const bookLoading = ref(false);
const recentTrades = ref<any[]>([]);
const tradesLoading = ref(false);
const positions = ref<any[]>([]);

const chartSeries = ref<ProbSeries[]>([]);
const chartLoading = ref(false);
const historyById = ref<Record<string, [number, number][]>>({});
const related = ref<any[]>([]);

const showAllOutcomes = ref(false);
const showClosed = ref(false);
const rulesOpen = ref(false);

const executing = ref(false);
const ticketErr = ref<string | null>(null);
const confirmTarget = ref<{ action: 'sell' | 'claim'; pos: any } | null>(null);
const confirmBusy = ref(false);
let bookTimer: ReturnType<typeof setInterval> | null = null;

const venue = computed(() => eventData.value?.venue || venueHint.value || 'jupiter_prediction');
const venueLabel = computed(() => (venue.value === 'world' ? 'World' : 'Jupiter'));

/** Apply route-selected outcome/side to a freshly loaded (or seeded) event. */
let loadIntent: ReturnType<typeof takeEventIntent> = null;
function applySelection(ev: any, keepCurrent: boolean) {
  const markets: any[] = sortOutcomes(ev?.markets, ev?.category, ev?.title);
  if (keepCurrent && markets.some((m) => m.market_id === selectedMarketId.value)) return;
  const intent = loadIntent;
  const requestedMarket = intent?.marketId || '';
  outcomeSide.value = intent?.side === 'no' ? 'no' : 'yes';
  const match = markets.find((m) => m.market_id === requestedMarket) || markets.find(isTradable) || markets[0];
  if (match) selectedMarketId.value = match.market_id;
}

/**
 * Seeded + linearizable: render the list's copy of the event instantly, then replace it with
 * the fresh one. A sequence number drops responses for an event the user already left.
 */
let eventSeq = 0;
async function loadEvent() {
  const seq = ++eventSeq;
  const id = eventId.value;
  loadErr.value = null;
  loadIntent = takeEventIntent(id);
  // Old links (/predictions/POLY-1?venue=…) still work, then the bar shows the clean form.
  if (!parsed.value && id) {
    const v = String(route.query.venue || 'jupiter_prediction');
    void navigateTo(eventPath({ venue: v, event_id: id }), { replace: true });
    return;
  }
  const seed = takeSeed(venueHint.value, id);
  if (seed) {
    eventData.value = seed;
    applySelection(seed, false);
    loading.value = false;
  } else {
    loading.value = true;
  }
  try {
    const res = await api.getPredictionEvent(id, venueHint.value);
    if (seq !== eventSeq) return;
    eventData.value = res.event;
    applySelection(res.event, Boolean(seed));
  } catch (err) {
    if (seq !== eventSeq) return;
    log.warn('event', err, { eventId: id });
    // Keep the seeded view if we have one; only show an error when there is nothing to show.
    if (!seed) loadErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (seq === eventSeq) loading.value = false;
  }
}

/** All outcomes, best first. */
const outcomes = computed(() => sortOutcomes(eventData.value?.markets, eventData.value?.category, eventData.value?.title));
const openOutcomes = computed(() => outcomes.value.filter(isTradable));
const closedOutcomes = computed(() => outcomes.value.filter((m) => !isTradable(m)));
const visibleOutcomes = computed(() => (showAllOutcomes.value ? openOutcomes.value : openOutcomes.value.slice(0, 8)));
const isBinary = computed(() => (eventData.value?.markets?.length || 0) === 1);

const selectedMarket = computed(() => {
  const markets: any[] = eventData.value?.markets || [];
  return markets.find((m) => m.market_id === selectedMarketId.value) || markets[0] || null;
});

const bookInFlight = new Set<string>();
async function fetchBook(marketId: string) {
  if (bookInFlight.has(marketId)) return;
  bookInFlight.add(marketId);
  try {
    const ob = await api.getPredictionOrderbook(venue.value, marketId);
    if (ob) booksById.value = { ...booksById.value, [marketId]: ob };
  } catch (e) {
    // Keep the last good book; a transient upstream error shouldn't blank it.
    log.warn('book', e, { marketId });
  } finally {
    bookInFlight.delete(marketId);
  }
}

let tradesSeq = 0;
async function loadMarketFeeds(silent = false) {
  if (!selectedMarket.value || !eventData.value) return;
  if (silent && document.hidden) return;
  const marketId = selectedMarket.value.market_id;
  const my = ++tradesSeq;
  if (!silent) {
    bookLoading.value = !booksById.value[marketId];
    tradesLoading.value = true;
  }
  try {
    const [, trRes] = await Promise.all([
      fetchBook(marketId),
      api.getPredictionTrades(venue.value, marketId).catch((e) => (log.warn('trades', e, { marketId }), { data: [] })),
    ]);
    if (my !== tradesSeq || selectedMarket.value?.market_id !== marketId) return;
    recentTrades.value = Array.isArray(trRes?.data) ? trRes.data.slice(0, 20) : [];
  } finally {
    if (my === tradesSeq) {
      bookLoading.value = false;
      tradesLoading.value = false;
    }
  }
}

/** Warm the books of the outcomes on screen, a few at a time, so a click shows one at once. */
async function prefetchBooks() {
  if (document.hidden || !eventData.value) return;
  const ids = visibleOutcomes.value.map((m) => m.market_id).filter((id) => id !== selectedMarket.value?.market_id);
  for (let i = 0; i < ids.length; i += 3) {
    await Promise.all(ids.slice(i, i + 3).map(fetchBook));
  }
}
let liveBookTimer: ReturnType<typeof setInterval> | null = null;
let prefetchTimer: ReturnType<typeof setInterval> | null = null;

/** Chart: the leading 4 outcomes (or YES for a binary market), plus the selected one if it is further down. */
async function loadHistory() {
  if (!eventData.value) return;
  const leaders = openOutcomes.value.slice(0, 4);
  const sel = selectedMarket.value;
  const ids = new Set(leaders.map((m) => m.market_id));
  const plotted = sel && !ids.has(sel.market_id) && isTradable(sel) ? [...leaders.slice(0, 3), sel] : leaders;
  chartLoading.value = true;
  const forEvent = eventData.value.event_id;
  const missing = plotted.filter((m) => !historyById.value[m.market_id]);
  const results = await Promise.all(
    missing.map((m) =>
      api
        .getPredictionHistory(venue.value, m.market_id, 300)
        .then((r) => [m.market_id, r.points || []] as const)
        // Upstream rate limits are transient: leave the entry missing so the next load retries.
        .catch((e) => (log.warn('history', e, { marketId: m.market_id }), null)),
    ),
  );
  if (eventData.value?.event_id !== forEvent) return;
  const next = { ...historyById.value };
  for (const r of results) if (r) next[r[0]] = r[1] as [number, number][];
  historyById.value = next;
  chartSeries.value = plotted.map((m, i) => ({
    id: m.market_id,
    label: isBinary.value ? 'Yes' : m.title,
    color: isBinary.value ? '#53e67f' : SERIES_COLORS[i % SERIES_COLORS.length]!,
    points: next[m.market_id] || [],
  }));
  chartLoading.value = false;
}

/** 24h change in points for an outcome, when we have its history. */
function dayChange(marketId: string): number | null {
  const pts = historyById.value[marketId];
  if (!pts || pts.length < 2) return null;
  const last = pts[pts.length - 1]!;
  const target = last[0] - 86400;
  const base = pts.find(([t]) => t >= target) ?? pts[0]!;
  const d = Math.round(last[1] - base[1]);
  return d === 0 ? null : d;
}

async function loadRelated() {
  if (!eventData.value) return;
  try {
    const res = await api.getRelatedPredictionEvents(venue.value, eventData.value.event_id, eventData.value.category);
    related.value = res.events || [];
  } catch (e) {
    log.warn('related', e);
    related.value = [];
  }
}

let posSeq = 0;
async function loadPositions() {
  const seq = ++posSeq;
  if (!activeSession.value) {
    positions.value = [];
    return;
  }
  if (demoMode.value) {
    const eid = eventData.value?.event_id;
    positions.value = eid ? demoPredPositions.value.filter((p) => p.eventId === eid) : demoPredPositions.value;
    return;
  }
  try {
    const res = await api.getPredictionPositions(activeSession.value.pubkey, venue.value);
    if (seq !== posSeq) return;
    positions.value = Array.isArray(res?.data) ? res.data : Array.isArray(res?.positions) ? res.positions : [];
  } catch (e) {
    if (seq !== posSeq) return;
    // Keep the last known positions rather than blanking them on a transient failure.
    log.warn('positions', e);
  }
}

onMounted(async () => {
  await loadEvent();
  void loadHistory();
  void loadRelated();
  await Promise.all([loadMarketFeeds(), loadPositions()]);
  // The open book refreshes every 2s; trades every 10s; the other books every 20s.
  liveBookTimer = setInterval(() => {
    if (!document.hidden && selectedMarket.value && inspectorOpen.value) void fetchBook(selectedMarket.value.market_id);
  }, 2000);
  bookTimer = setInterval(() => void loadMarketFeeds(true), 10_000);
  void prefetchBooks();
  prefetchTimer = setInterval(() => void prefetchBooks(), 20_000);
});
// ---- Live: stream prices into this event's markets, and extend the chart as they move.
let untrackLive: (() => void) | null = null;
watch(
  () => eventData.value,
  (ev) => {
    untrackLive?.();
    untrackLive = ev?.markets?.length ? trackMarkets(ev.markets) : null;
  },
);
let lastChartPush = 0;
watch(
  () => chartSeries.value.map((s) => {
    const m = eventData.value?.markets?.find((x: any) => x.market_id === s.id);
    return m ? midProbabilityPct(m) : null;
  }),
  (pcts) => {
    const now = Date.now();
    if (now - lastChartPush < 2000 || !chartSeries.value.length) return;
    lastChartPush = now;
    const t = Math.floor(now / 1000);
    chartSeries.value = chartSeries.value.map((s, i) => {
      const p = pcts[i];
      if (p == null || !s.points.length) return s;
      return { ...s, points: [...s.points, [t, p] as [number, number]] };
    });
  },
);

onBeforeUnmount(() => {
  untrackLive?.();
  if (bookTimer) clearInterval(bookTimer);
  if (liveBookTimer) clearInterval(liveBookTimer);
  if (prefetchTimer) clearInterval(prefetchTimer);
  if (quoteTimer) clearTimeout(quoteTimer);
});

watch(selectedMarketId, () => {
  void loadMarketFeeds();
  void loadHistory();
});
watch([activeSession, () => demoPredPositions.value], () => void loadPositions());
watch(
  () => slugParts.value.join('/'),
  async (n, o) => {
    if (!n || n === o) return;
    historyById.value = {};
    booksById.value = {};
    chartSeries.value = [];
    showAllOutcomes.value = false;
    await loadEvent();
    void loadHistory();
    void loadRelated();
    void loadMarketFeeds();
  },
);

function formatDate(unix: number | null | undefined): string {
  if (!unix || unix <= 0) return 'TBD';
  try {
    return new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric' }).format(
      new Date(unix * 1000),
    );
  } catch {
    return 'TBD';
  }
}

const activeSharePriceCents = computed(() =>
  selectedMarket.value ? buyCents(selectedMarket.value, outcomeSide.value) : null,
);

const matchingPosition = computed(() => {
  if (!selectedMarket.value || !positions.value.length) return null;
  return (
    positions.value.find(
      (p) =>
        (p.marketId === selectedMarket.value.market_id || p.marketPubkey === selectedMarket.value.market_id) &&
        Boolean(p.isYes) === (outcomeSide.value === 'yes'),
    ) ?? null
  );
});
const heldShares = computed(() => {
  const p = matchingPosition.value;
  if (!p) return 0;
  if (p.contractsMicro != null && Number(p.contractsMicro) > 0) {
    return Number(p.contractsMicro) / 1_000_000;
  }
  return Number(p.contracts || 0) || 0;
});

const eventPositions = computed(() => {
  const ids = new Set((eventData.value?.markets || []).map((m: any) => m.market_id));
  return positions.value.filter((p) => ids.has(p.marketId) || ids.has(p.marketPubkey));
});

const stake = computed(() => Number(stakeUsd.value || 0));
const estSharesOut = computed(() => {
  const px = activeSharePriceCents.value;
  if (!px || stake.value <= 0) return 0;
  return (stake.value * 100) / px;
});
const roiPct = computed(() => {
  const sh = liveQuote.value?.shares ?? estSharesOut.value;
  return stake.value > 0 && sh > 0 ? ((sh - stake.value) / stake.value) * 100 : 0;
});
const sellProceeds = computed(() => {
  const bid = outcomeSide.value === 'yes' ? selectedMarket.value?.yes_bid_bps : selectedMarket.value?.no_bid_bps;
  if (typeof bid !== 'number' || !sellShares.value) return null;
  return (Number(sellShares.value) * bid) / 10_000;
});

const minStakeUsd = computed(() => (venue.value === 'world' ? 1 : 5));
const stakeTooSmall = computed(() => tradeAction.value === 'buy' && stake.value > 0 && stake.value < minStakeUsd.value);
const vaultUsdc = computed(() => (activeSession.value && vaultBalances.value ? vaultBalances.value.usdc : null));
// The vault pays network fees and new-account rent in SOL. Measured by simulation
// (2026-12-05): a first Jupiter buy costs ~0.0059 SOL, a World buy ~0.0015 SOL. +25% headroom.
// The server enforces the same minimums.
const MIN_VAULT_SOL = computed(() => (tradeAction.value === 'sell' ? 0.0005 : venue.value === 'world' ? 0.0025 : 0.0075));
const lowVaultSol = computed(
  () => Boolean(activeSession.value && vaultBalances.value && vaultBalances.value.sol < MIN_VAULT_SOL.value),
);
const overBalance = computed(
  () => tradeAction.value === 'buy' && vaultUsdc.value !== null && stake.value > vaultUsdc.value,
);

// ---- Pre-trade quote. World quotes wallet-free, so the ticket shows the venue's real fill
// (shares, price impact, slippage) before the user commits. Jupiter has no such endpoint, so
// we show our estimate and say it is one. A quote stays usable for 20s (coyote time): a refresh
// in flight never disables the button.
const USDC_MINT = 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v';
const QUOTE_TTL_MS = 20_000;
const quote = ref<{ key: string; shares: number; minShares: number | null; impactPct: number | null; slippageBps: number | null; at: number } | null>(null);
const quoteErr = ref<string | null>(null);
const quoteLoading = ref(false);
let quoteSeq = 0;
let quoteTimer: ReturnType<typeof setTimeout> | null = null;
const quoteKey = computed(() => `${selectedMarket.value?.market_id}|${outcomeSide.value}|${stake.value}`);
const liveQuote = computed(() =>
  quote.value && quote.value.key === quoteKey.value && Date.now() - quote.value.at < QUOTE_TTL_MS ? quote.value : null,
);
async function fetchQuote() {
  const m = selectedMarket.value;
  const mint = outcomeSide.value === 'yes' ? m?.yes_mint : m?.no_mint;
  if (venue.value !== 'world' || tradeAction.value !== 'buy' || !mint || stake.value < 1) {
    quoteErr.value = null;
    return;
  }
  const seq = ++quoteSeq;
  const key = quoteKey.value;
  quoteLoading.value = true;
  try {
    const q = await api.getPredictionQuote('world', USDC_MINT, mint, stake.value * 1e6);
    if (seq !== quoteSeq) return;
    quote.value = {
      key,
      shares: Number(q.out_amount || 0) / 1e6,
      minShares: q.min_out_amount ? q.min_out_amount / 1e6 : null,
      impactPct: q.price_impact_pct,
      slippageBps: q.slippage_bps,
      at: Date.now(),
    };
    quoteErr.value = null;
  } catch (e) {
    if (seq !== quoteSeq) return;
    const msg = e instanceof Error ? e.message : String(e);
    quoteErr.value = /route|liquidity|not found/i.test(msg) ? 'no_liquidity' : 'unavailable';
    log.info('quote', e, { marketId: m?.market_id });
  } finally {
    if (seq === quoteSeq) quoteLoading.value = false;
  }
}
watch([quoteKey, tradeAction], () => {
  if (quoteTimer) clearTimeout(quoteTimer);
  quoteTimer = setTimeout(() => void fetchQuote(), 350);
});
const sharesOut = computed(() => liveQuote.value?.shares ?? estSharesOut.value);
const sharesAreQuoted = computed(() => Boolean(liveQuote.value));
const noLiquidity = computed(() => tradeAction.value === 'buy' && quoteErr.value === 'no_liquidity');
const highImpact = computed(() => (liveQuote.value?.impactPct ?? 0) > 0.05);

function addStake(n: number) {
  stakeUsd.value = Math.round((stake.value + n) * 100) / 100;
}
function maxStake() {
  if (vaultUsdc.value !== null) stakeUsd.value = Math.floor(vaultUsdc.value * 100) / 100;
}

/** Hit stop: after a send, the ticket holds a beat on "Order sent" before resetting. */
const ctaHit = ref(false);
const ctaLabel = computed(() => {
  if (ctaHit.value) return '✓ Order Sent';
  if (!rootPubkey.value) return 'Connect Wallet to Trade';
  if (!activeSession.value) return 'Unlock Shield';
  if (executing.value) return 'Signing Privately…';
  const side = outcomeSide.value === 'yes' ? 'Yes' : 'No';
  if (tradeAction.value === 'sell') {
    if (matchingPosition.value && Number(sellShares.value || 0) > 0 && lowVaultSol.value) {
      return 'Get SOL Gas in Shield';
    }
    return `Sell ${side}`;
  }
  if (stake.value <= 0) return 'Enter an Amount';
  if (overBalance.value) return (vaultUsdc.value ?? 0) <= 0 ? 'Fund Your Shield' : 'Add More USDC to Shield';
  if (lowVaultSol.value) return 'Get SOL Gas in Shield';
  if (noLiquidity.value) return 'No Liquidity Right Now';
  return `Buy ${side}`;
});
const ctaDisabled = computed(() => {
  if (ctaHit.value) return true;
  if (!rootPubkey.value || !activeSession.value) return false;
  if (executing.value) return true;
  if (tradeAction.value === 'sell') return !matchingPosition.value || !(Number(sellShares.value) > 0);
  if (stake.value <= 0 || stakeTooSmall.value || noLiquidity.value) return true;
  if (overBalance.value || lowVaultSol.value) return false;
  return false;
});

// ---- Timeline & Payout: where this market is in its life, in plain words (as Jupiter shows it).
const timelineOpen = ref(true);
const whenFmt = (unix: number) =>
  new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit' }).format(new Date(unix * 1000));
const timeline = computed(() => {
  const ev = eventData.value;
  if (!ev) return [];
  const now = nowMs.value / 1000;
  const m = selectedMarket.value;
  const closeAt = Number(m?.close_time_unix || effectiveCloseUnix(ev) || 0) || null;
  const resolveAt = Number(m?.resolve_at_unix || 0) || null;
  const startsAt = Number(ev.starts_at_unix || 0) || null;
  const openAt = venue.value === 'world' ? Number(ev.open_time_unix || 0) || null : null;
  const closed = !!closeAt && closeAt <= now && !ev.is_live;
  const steps: { key: string; title: string; note: string; when?: string; state: 'done' | 'now' | 'next' }[] = [
    {
      key: 'open',
      title: 'Market Open',
      note: 'Buy and sell any time before it closes.',
      when: openAt ? whenFmt(openAt) : undefined,
      state: 'done',
    },
  ];
  if (startsAt && (ev.is_live || startsAt > now)) {
    steps.push({
      key: 'start',
      title: ev.is_live ? 'In play' : 'Event starts',
      note: ev.is_live ? 'Prices move with the action. You can still trade.' : 'Prices start moving fast once it begins.',
      when: ev.is_live ? undefined : whenFmt(startsAt),
      state: ev.is_live ? 'now' : 'next',
    });
  }
  steps.push({
    key: 'close',
    title: closed ? 'Market closed' : 'Market closes',
    note: 'Trading stops and the result is decided from the rules above.',
    when: closeAt ? `${closed ? 'Closed' : 'Closes by'} ${whenFmt(closeAt)}` : 'Closes when the result is known',
    state: closed ? 'done' : 'next',
  });
  steps.push({
    key: 'payout',
    title: 'Projected Payout',
    note: 'If you are right, each share pays $1.00 once the result is final. Claim it from your Portfolio.',
    when: resolveAt ? `Expected ${whenFmt(resolveAt)}` : undefined,
    state: closed ? 'now' : 'next',
  });
  return steps;
});

/**
 * Row click: opens that outcome's book (or closes it if it's already open).
 * Yes/No buttons: pick the outcome for the ticket; another outcome's book closes.
 */
function selectOutcome(m: any, side?: 'yes' | 'no') {
  const same = selectedMarket.value?.market_id === m.market_id;
  if (!side) inspectorOpen.value = same ? !inspectorOpen.value : true;
  else if (!same) inspectorOpen.value = false;
  selectedMarketId.value = m.market_id;
  if (side) outcomeSide.value = side;
}

async function copyLink() {
  try {
    await navigator.clipboard.writeText(window.location.href);
    toast.success('Link Copied');
  } catch {
    /* clipboard blocked */
  }
}

/**
 * Venue errors arrive as "Venue returned API error (400): {json}". Map the ones the vault
 * simulation hit to plain language; otherwise surface the venue's own message, not raw JSON.
 */
function friendlyOrderError(raw: string): string {
  if (/INSUFFICIENT_FUNDS|insufficient funds|insufficient_usdc/i.test(raw)) return 'Not enough USDC in your Shield for this order.';
  if (/needs at least .* SOL|insufficient_sol/i.test(raw)) return 'Your Shield needs a little SOL to pay network fees.';
  if (/timed out/i.test(raw)) return 'The venue took too long to answer. Nothing was sent. Try again.';
  if (/Network error/i.test(raw)) return 'Cannot reach Janus right now. Nothing was sent.';
  if (/price impact/i.test(raw)) return 'Not enough liquidity at this price. Try a smaller amount.';
  if (/SlippageLimitExceeded|15001|slippage/i.test(raw)) return 'The price moved or the book is too thin. Try a smaller amount.';
  if (/AccountNotFound/i.test(raw)) return 'Your Shield needs a little SOL to pay network fees.';
  if (/route_not_found|Route not found/i.test(raw))
    return 'No liquidity for this outcome right now. Try again shortly or a smaller amount.';
  if (/\b429\b|Too many requests/i.test(raw)) return 'The venue is busy. Wait a few seconds and try again.';
  const m = raw.match(/"(?:msg|message)"\s*:\s*"([^"]+)"/);
  return m ? m[1]! : raw;
}

const { pending, track } = usePendingOrders();
const eventPending = computed(() => pending.filter((p) => p.eventId === eventData.value?.event_id));

/**
 * Optimistic but truthful: the moment the venue accepts the signed order we show it as
 * "Confirming" and move the vault balance; the chain then confirms or fails it. Balances and
 * positions are always re-read afterwards, so any optimistic number is replaced by the truth.
 */
function trackOrder(signature: string | null | undefined, o: Omit<PendingOrder, 'id' | 'status' | 'at' | 'signature'>) {
  if (!signature) {
    // The venue accepted it but returned no signature: say exactly that.
    toast.success('Order Submitted', `${o.title}. Waiting for it to appear in your positions.`);
    window.setTimeout(() => void loadPositions(), 4000);
    return;
  }
  toast.success('Order Sent', 'Confirming on Solana…', signature);
  track({ ...o, signature }, (sig) => api.getTxStatus(sig), (done) => {
    void refreshVaultBalances(api.getWalletBalances);
    void loadPositions();
    if (done.status === 'confirmed') toast.success(`${done.action === 'buy' ? 'Bought' : 'Sold'} ${done.side.toUpperCase()} · Confirmed`, done.title, done.signature);
    else if (done.status === 'failed') toast.error('Order Failed On-Chain', 'No funds were spent beyond the network fee.');
    else toast.error('Not Confirmed Yet', 'Check the transaction on Solscan before retrying.');
  });
}

function hitStop() {
  ctaHit.value = true;
  window.setTimeout(() => {
    ctaHit.value = false;
  }, 900);
}

async function handleSubmitTicket() {
  ticketErr.value = null;
  if (executing.value || ctaHit.value) return;
  if (!rootPubkey.value) {
    emit('open-connect');
    return;
  }
  if (!activeSession.value) {
    emit('open-session');
    return;
  }
  if (tradeAction.value === 'buy' && overBalance.value) {
    sessionModalTab.value = 'fund';
    emit('open-session');
    return;
  }
  if (lowVaultSol.value) {
    sessionModalTab.value = 'unlock';
    openGasOnSession.value = true;
    emit('open-session');
    return;
  }
  if (!selectedMarket.value || !eventData.value) return;

  if (tradeAction.value === 'buy' && stake.value < minStakeUsd.value) {
    ticketErr.value = `Minimum buy order is $${minStakeUsd.value}.00 USDC on ${venueLabel.value}.`;
    return;
  }

  // Snapshot what the user saw at click time; later edits to the form can't change this order.
  const market = selectedMarket.value;
  const side = outcomeSide.value;
  const action = tradeAction.value;
  const v = venue.value;
  const stakeAtClick = stake.value;
  const sharesAtClick = Number(sellShares.value || 0);
  const session = activeSession.value;

  executing.value = true;
  try {
    if (demoMode.value) {
      const yesProb = (midProbabilityPct(market) ?? 50) / 100;
      const prob = side === 'yes' ? yesProb : Math.max(0.01, 1 - yesProb);
      const res = tradeDemoPrediction({
        venue: v,
        eventId: eventData.value.event_id,
        marketId: market.market_id,
        title: market.title || eventData.value.title,
        side,
        action,
        priceProb: prob,
        amountUsd: stakeAtClick,
        sharesToSell: sharesAtClick,
      });
      await loadPositions();
      if (action === 'buy') stakeUsd.value = null;
      else sellShares.value = null;
      hitStop();
      toast.success(
        `Simulated ${action === 'buy' ? 'Bought' : 'Sold'} ${side.toUpperCase()} (Live Odds)`,
        `${res.shares.toFixed(2)} shares @ ${Math.round(prob * 100)}c ($0 simulated)`,
      );
      return;
    }
    let signature: string | null = null;
    if (action === 'sell') {
      if (!matchingPosition.value) throw new Error('No open position for this outcome in Janus Shield.');
      const posKey = matchingPosition.value.pubkey || matchingPosition.value.positionPubkey;
      const built = await api.buildPredictionOrder({
        venue: v,
        owner_pubkey: session.pubkey,
        market_id: market.market_id,
        position_pubkey: posKey,
        is_yes: side === 'yes',
        is_buy: false,
        deposit_amount_micro: Math.round(sharesAtClick * 1_000_000),
        contracts_micro: Math.round(sharesAtClick * 1_000_000),
      });
      const signed = signBase64TxWithKeypair(built.transaction_base64, session.keypair, Boolean(built.requires_partial_sign));
      const receipt = await api.executePredictionOrder({ venue: v, signed_transaction_base64: signed, context: built.execution_context });
      signature = receipt.signature;
      sellShares.value = null;
    } else {
      const outputMint = side === 'yes' ? market.yes_mint : market.no_mint;
      const built = await api.buildPredictionOrder({
        venue: v,
        owner_pubkey: session.pubkey,
        market_id: market.market_id,
        is_yes: side === 'yes',
        is_buy: true,
        deposit_amount_micro: Math.round(stakeAtClick * 1_000_000),
        output_mint: outputMint || undefined,
      });
      const signed = signBase64TxWithKeypair(built.transaction_base64, session.keypair, Boolean(built.requires_partial_sign));
      const receipt = await api.executePredictionOrder({ venue: v, signed_transaction_base64: signed, context: built.execution_context });
      signature = receipt.signature;
      // Optimistic balance: reconciled by refreshVaultBalances once the chain answers.
      if (vaultBalances.value) vaultBalances.value = { ...vaultBalances.value, usdc: Math.max(0, vaultBalances.value.usdc - stakeAtClick) };
      stakeUsd.value = null;
    }
    hitStop();
    trackOrder(signature, {
      venue: v,
      eventId: eventData.value.event_id,
      marketId: market.market_id,
      title: market.title || eventData.value.title,
      side,
      action,
      amountUsd: action === 'buy' ? stakeAtClick : sharesAtClick,
    });
  } catch (err) {
    log.error('order', err, { venue: v, action, marketId: market.market_id });
    const msg = friendlyOrderError(err instanceof Error ? err.message : String(err));
    ticketErr.value = msg;
    toast.error('Order Not Sent', msg);
    // The truth may differ from any optimistic state: re-read it.
    void refreshVaultBalances(api.getWalletBalances);
  } finally {
    executing.value = false;
  }
}

async function runConfirmedPositionAction() {
  const target = confirmTarget.value;
  if (!target || !activeSession.value || confirmBusy.value) return;
  const posKey = target.pos.pubkey || target.pos.positionPubkey || target.pos.mint;
  if (!posKey) return;

  confirmBusy.value = true;
  try {
    const v = target.pos.venue || venue.value;
    const built =
      target.action === 'claim'
        ? await api.claimPredictionPayout({ venue: v, owner_pubkey: activeSession.value.pubkey, position_pubkey: posKey })
        : await api.closePredictionPosition({
            venue: v,
            owner_pubkey: activeSession.value.pubkey,
            position_pubkey: posKey,
            amount_micro: target.pos.contractsMicro ? Number(target.pos.contractsMicro) : undefined,
          });
    const signed = signBase64TxWithKeypair(built.transaction_base64, activeSession.value.keypair, Boolean(built.requires_partial_sign));
    const res = await api.executePredictionOrder({ venue: v, signed_transaction_base64: signed, context: built.execution_context });
    confirmTarget.value = null;
    trackOrder(res.signature, {
      venue: v,
      eventId: eventData.value?.event_id,
      marketId: target.pos.marketId || '',
      title: target.pos.marketMetadata?.title || 'Position',
      side: target.pos.isYes ? 'yes' : 'no',
      action: 'sell',
      amountUsd: Number(target.pos.contracts ?? Number(target.pos.contractsMicro || 0) / 1e6),
    });
  } catch (err) {
    log.error('position-action', err, { action: target.action });
    toast.error('Transaction Not Sent', friendlyOrderError(err instanceof Error ? err.message : String(err)));
  } finally {
    confirmBusy.value = false;
  }
}

// Phones: the ticket sits below the fold, so a fixed Buy Yes / Buy No bar jumps to it.
const ticketRef = ref<HTMLElement | null>(null);
function quickBuy(side: 'yes' | 'no') {
  tradeAction.value = 'buy';
  outcomeSide.value = side;
  ticketRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' });
}

function openRelated(ev: any) {
  seedEvent(ev);
  void navigateTo(eventPath({ venue: ev.venue || venue.value, event_id: ev.event_id }));
}

// Tab title: the market and its live odds (moves with the price, like Polymarket's).
useHead({
  title: () => {
    const ev = eventData.value;
    if (!ev) return 'Market · Janus';
    const pct = selectedMarket.value ? midProbabilityPct(selectedMarket.value) : null;
    return `${pct !== null ? `${pct}% · ` : ''}${ev.title} · Janus`;
  },
});
</script>

<template>
  <div class="detail-page">
    <NuxtLink to="/predictions" class="back-link pm-link">
      <ArrowLeft :size="15" /> <span>Markets</span>
    </NuxtLink>

    <div v-if="loading" class="detail-grid">
      <div class="left-col">
        <div class="jn-card pad"><UiSkeleton width="60%" height="26px" /><UiSkeleton width="100%" height="280px" radius="12px" /></div>
        <div class="jn-card pad"><UiSkeleton v-for="i in 4" :key="i" width="100%" height="48px" radius="10px" /></div>
      </div>
      <div class="right-col"><div class="jn-card pad"><UiSkeleton width="100%" height="360px" radius="12px" /></div></div>
    </div>

    <div v-else-if="loadErr || !eventData" class="jn-card">
      <UiStateBlock kind="error" title="Couldn't Load Event" :description="loadErr || 'Market event not found'" @retry="loadEvent" />
    </div>

    <div v-else class="detail-grid">
      <div class="left-col">
        <!-- Header + chart -->
        <section class="jn-card pad hero">
          <header class="hero-head">
            <img v-if="eventData.image_url" :src="eventData.image_url" alt="" class="hero-thumb" />
            <div v-else class="hero-thumb hero-thumb-fallback"><Compass :size="22" /></div>
            <div class="hero-copy">
              <div class="hero-meta text-xs text-dim">
                <span>{{ (eventData.category || 'Market').replace(/^./, (c: string) => c.toUpperCase()) }}</span>
                <span class="meta-venue"><VenueLogo :venue="venue" :size="14" with-name /></span>
                <span v-if="eventData.is_live" class="live"><i class="pm-live-dot" /> LIVE</span>
              </div>
              <h1 class="hero-title">{{ eventData.title }}</h1>
            </div>
            <div class="hero-actions">
              <button type="button" class="icon-btn" aria-label="Copy link" @click="copyLink"><Link2 :size="16" /></button>
            </div>
          </header>

          <div v-if="isBinary && selectedMarket" class="binary-big">
            <strong class="mono">{{ midProbabilityPct(selectedMarket) ?? '—' }}%</strong>
            <span class="text-dim">chance</span>
            <span
              v-if="dayChange(selectedMarket.market_id)"
              class="mono text-sm"
              :class="(dayChange(selectedMarket.market_id) ?? 0) > 0 ? 'text-yes' : 'text-no'"
            >
              {{ (dayChange(selectedMarket.market_id) ?? 0) > 0 ? '▲' : '▼' }}{{ Math.abs(dayChange(selectedMarket.market_id) ?? 0) }} today
            </span>
          </div>

          <PredProbChart :series="chartSeries" :loading="chartLoading" :height="300" :show-legend="!isBinary">
            <template #footer-left>
              <span class="mono text-xs text-dim">
                {{ compactUsdFromMicro(eventData.volume_micro_usd) }} Vol.
                <template v-if="eventData.volume_24h_micro_usd"> · {{ compactUsdFromMicro(eventData.volume_24h_micro_usd) }} 24h</template>
                · {{ eventData.is_live ? 'In play' : `Ends ${formatDate(effectiveCloseUnix(eventData))}` }}
              </span>
            </template>
          </PredProbChart>
        </section>

        <!-- Outcomes (multi-market events) -->
        <section v-if="!isBinary" class="jn-card" aria-label="Outcomes">
          <div class="out-head text-xs text-dim">
            <span>Outcome</span>
            <span class="out-head-chance">Chance</span>
            <span />
          </div>

          <div v-for="m in visibleOutcomes" :key="m.market_id" class="out-block" :class="{ selected: selectedMarket?.market_id === m.market_id }">
            <div
              class="out-row"
              role="button"
              tabindex="0"
              :aria-expanded="selectedMarket?.market_id === m.market_id && inspectorOpen"
              @click="selectOutcome(m)"
              @keydown.enter.self="selectOutcome(m)"
            >
              <div class="out-name">
                <strong class="out-title">
                  <img v-if="m.image_url && m.image_url !== eventData.image_url" :src="m.image_url" alt="" class="out-team" loading="lazy" />
                  <OutcomeName :text="m.title" />
                </strong>
                <span class="mono text-xs text-dim">{{ compactUsdFromMicro(m.volume_micro_usd) }} Vol.</span>
              </div>
              <div class="out-chance">
                <span v-tick="midProbabilityPct(m)" class="mono out-pct">{{ midProbabilityPct(m) }}%</span>
                <span
                  v-if="dayChange(m.market_id)"
                  class="mono text-xs"
                  :class="(dayChange(m.market_id) ?? 0) > 0 ? 'text-yes' : 'text-no'"
                >
                  {{ (dayChange(m.market_id) ?? 0) > 0 ? '▲' : '▼' }}{{ Math.abs(dayChange(m.market_id) ?? 0) }}
                </span>
              </div>
              <div class="out-btns">
                <button
                  type="button"
                  class="pm-btn-yes out-btn"
                  :class="{ 'is-active': selectedMarket?.market_id === m.market_id && outcomeSide === 'yes' }"
                  @click.stop="selectOutcome(m, 'yes')"
                >
                  Buy Yes {{ fmtCents(buyCents(m, 'yes')) }}
                </button>
                <button
                  type="button"
                  class="pm-btn-no out-btn"
                  :class="{ 'is-active': selectedMarket?.market_id === m.market_id && outcomeSide === 'no' }"
                  @click.stop="selectOutcome(m, 'no')"
                >
                  Buy No {{ fmtCents(buyCents(m, 'no')) }}
                </button>
              </div>
            </div>

            <!-- Inline inspector for the selected outcome; click the row again to collapse it -->
            <Transition name="insp">
            <div v-if="selectedMarket?.market_id === m.market_id && inspectorOpen" class="inspector">
              <div class="insp-bar">
                <div class="pm-tabs insp-tabs">
                  <button type="button" :class="{ active: inspectorTab === 'book' }" @click="inspectorTab = 'book'">
                    Order Book
                  </button>
                  <button type="button" :class="{ active: inspectorTab === 'trades' }" @click="inspectorTab = 'trades'">
                    Trades
                  </button>
                </div>
                <div class="segmented side-seg">
                  <button type="button" :class="{ 'active-yes': outcomeSide === 'yes' }" @click="outcomeSide = 'yes'">Yes</button>
                  <button type="button" :class="{ 'active-no': outcomeSide === 'no' }" @click="outcomeSide = 'no'">No</button>
                </div>
                <span class="live-tag" title="Updates every 2 seconds"><i /> Live</span>
                <button type="button" class="icon-btn" aria-label="Collapse" @click.stop="inspectorOpen = false">
                  <ChevronDown :size="15" class="flip" />
                </button>
              </div>
              <div v-if="inspectorTab === 'book'">
                <div v-if="bookLoading && !orderbook" class="skel-list">
                  <UiSkeleton v-for="i in 5" :key="i" width="100%" height="22px" />
                </div>
                <PredOrderBook v-else :book="orderbook" :side="outcomeSide" />
              </div>
              <div v-else>
                <div v-if="tradesLoading" class="skel-list"><UiSkeleton v-for="i in 4" :key="i" width="100%" height="22px" /></div>
                <p v-else-if="!recentTrades.length" class="text-xs text-dim empty-note">No recent fills indexed for this outcome.</p>
                <table v-else class="data-table mono trades">
                  <thead><tr><th>Side</th><th>Outcome</th><th>Price</th><th>Amount</th></tr></thead>
                  <tbody>
                    <tr v-for="(tr, i) in recentTrades" :key="i">
                      <td>{{ String(tr.action || 'fill').toUpperCase() }}</td>
                      <td :class="tr.side === 'yes' ? 'text-yes' : 'text-no'">{{ String(tr.side || '').toUpperCase() }}</td>
                      <td>{{ Math.round(Number(tr.priceUsd || 0) / 10_000) }}¢</td>
                      <td>${{ (Number(tr.amountUsd || 0) / 1_000_000).toFixed(2) }}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </div>
            </Transition>
          </div>

          <div class="out-more">
            <button v-if="openOutcomes.length > 8" type="button" class="more-btn" @click="showAllOutcomes = !showAllOutcomes">
              {{ showAllOutcomes ? 'Show fewer' : `Show ${openOutcomes.length - 8} more markets` }}
              <ChevronDown :size="14" :class="{ flip: showAllOutcomes }" />
            </button>
            <button v-if="closedOutcomes.length" type="button" class="more-btn" @click="showClosed = !showClosed">
              {{ closedOutcomes.length }} Closed / Unquoted
              <ChevronDown :size="14" :class="{ flip: showClosed }" />
            </button>
          </div>
          <ul v-if="showClosed" class="closed-list">
            <li v-for="m in closedOutcomes" :key="m.market_id" class="text-sm">
              <span><OutcomeName :text="m.title" /></span>
              <span class="mono text-xs text-dim">{{ String(m.status || 'closed') }} · {{ compactUsdFromMicro(m.volume_micro_usd) }}</span>
            </li>
          </ul>
        </section>

        <!-- Binary: order book as its own card -->
        <section v-else class="jn-card">
          <div class="insp-bar pad-x">
            <div class="pm-tabs insp-tabs">
              <button type="button" :class="{ active: inspectorTab === 'book' }" @click="inspectorTab = 'book'">Order Book</button>
              <button type="button" :class="{ active: inspectorTab === 'trades' }" @click="inspectorTab = 'trades'">Trades</button>
            </div>
            <div class="segmented side-seg">
              <button type="button" :class="{ 'active-yes': outcomeSide === 'yes' }" @click="outcomeSide = 'yes'">Yes</button>
              <button type="button" :class="{ 'active-no': outcomeSide === 'no' }" @click="outcomeSide = 'no'">No</button>
            </div>
          </div>
          <div class="pad-x pad-b">
            <PredOrderBook v-if="inspectorTab === 'book'" :book="orderbook" :side="outcomeSide" />
            <p v-else-if="!recentTrades.length" class="text-xs text-dim empty-note">No recent fills indexed.</p>
            <table v-else class="data-table mono trades">
              <thead><tr><th>Side</th><th>Outcome</th><th>Price</th><th>Amount</th></tr></thead>
              <tbody>
                <tr v-for="(tr, i) in recentTrades" :key="i">
                  <td>{{ String(tr.action || 'fill').toUpperCase() }}</td>
                  <td :class="tr.side === 'yes' ? 'text-yes' : 'text-no'">{{ String(tr.side || '').toUpperCase() }}</td>
                  <td>{{ Math.round(Number(tr.priceUsd || 0) / 10_000) }}¢</td>
                  <td>${{ (Number(tr.amountUsd || 0) / 1_000_000).toFixed(2) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>

        <!-- Rules -->
        <section class="jn-card pad rules">
          <h2 class="card-title">Rules</h2>
          <p class="rule-copy" :class="{ clamp: !rulesOpen }">
            {{ selectedMarket?.rules_primary || eventData.close_condition || 'Resolves per the venue oracle at expiration.' }}
          </p>
          <p v-if="rulesOpen && selectedMarket?.rules_secondary" class="rule-copy text-muted">{{ selectedMarket.rules_secondary }}</p>
          <button type="button" class="more-btn left" @click="rulesOpen = !rulesOpen">
            {{ rulesOpen ? 'Show less' : 'Show more' }} <ChevronDown :size="14" :class="{ flip: rulesOpen }" />
          </button>
          <div class="rule-facts text-xs">
            <div><span class="text-dim">Outcome</span><span><OutcomeName :text="selectedMarket?.title" /></span></div>
            <div><span class="text-dim">Resolves</span><span>{{ formatDate(selectedMarket?.resolve_at_unix || selectedMarket?.close_time_unix || effectiveCloseUnix(eventData)) }}</span></div>
            <div><span class="text-dim">Market</span><span class="jn-row-inline"><VenueLogo :venue="venue" :size="14" />{{ venueLabel }}</span></div>
            <a v-if="eventData.rules_pdf" :href="eventData.rules_pdf" target="_blank" rel="noopener noreferrer" class="pm-link">
              Full rules <ExternalLink :size="12" />
            </a>
          </div>
        </section>

        <section v-if="eventData" class="jn-card pad timeline" aria-labelledby="tl-title">
          <button type="button" class="tl-head" :aria-expanded="timelineOpen" @click="timelineOpen = !timelineOpen">
            <h2 id="tl-title">Timeline & Payout</h2>
            <ChevronDown :size="16" :class="{ flip: timelineOpen }" />
          </button>
          <ol v-if="timelineOpen" class="tl">
            <li v-for="st in timeline" :key="st.key" class="tl-step" :class="st.state">
              <span class="tl-dot"><MIcon v-if="st.state === 'done'" name="check" :size="12" :weight="700" /></span>
              <div class="tl-copy">
                <strong>{{ st.title }}</strong>
                <span>{{ st.note }}</span>
                <span v-if="st.when" class="mono tl-when">{{ st.when }}</span>
              </div>
            </li>
          </ol>
        </section>

        <PredComments v-if="eventData" :venue="venue" :event-id="eventData.event_id" @open-session="emit('open-session')" />
      </div>

      <!-- Ticket + positions + related -->
      <aside class="right-col">
        <div v-if="selectedMarket" ref="ticketRef" class="jn-card ticket sticky" :class="{ impact: ctaHit }">
          <div class="t-head">
            <img v-if="selectedMarket.image_url || eventData.image_url" :src="selectedMarket.image_url || eventData.image_url" alt="" class="t-thumb" />
            <div class="t-head-copy">
              <span class="t-event text-xs text-dim">{{ eventData.title }}</span>
              <strong class="t-market">
                <span :class="outcomeSide === 'yes' ? 'text-yes' : 'text-no'">{{ tradeAction === 'buy' ? 'Buy' : 'Sell' }} {{ outcomeSide === 'yes' ? 'Yes' : 'No' }}</span>
                <template v-if="!isBinary"> · <OutcomeName :text="selectedMarket.title" /></template>
              </strong>
            </div>
          </div>

          <div class="t-tabs">
            <div class="pm-tabs">
              <button type="button" :class="{ active: tradeAction === 'buy' }" @click="tradeAction = 'buy'">Buy</button>
              <button type="button" :class="{ active: tradeAction === 'sell' }" @click="tradeAction = 'sell'">Sell</button>
            </div>
            <span class="text-xs text-dim">Market order</span>
          </div>

          <div class="t-sides">
            <button type="button" class="pm-btn-yes t-side" :class="{ 'is-active': outcomeSide === 'yes' }" @click="outcomeSide = 'yes'">
              Yes <span v-tick="buyCents(selectedMarket, 'yes')">{{ fmtCents(buyCents(selectedMarket, 'yes')) }}</span>
            </button>
            <button type="button" class="pm-btn-no t-side" :class="{ 'is-active': outcomeSide === 'no' }" @click="outcomeSide = 'no'">
              No <span v-tick="buyCents(selectedMarket, 'no')">{{ fmtCents(buyCents(selectedMarket, 'no')) }}</span>
            </button>
          </div>

          <template v-if="tradeAction === 'buy'">
            <label class="amount">
              <span class="amount-label">
                Amount
                <small class="text-dim mono">Available {{ vaultUsdc !== null ? `$${vaultUsdc.toFixed(2)}` : '—' }}</small>
              </span>
              <span class="amount-input-wrap">
                <span class="amount-prefix">$</span>
                <input v-model.number="stakeUsd" type="number" inputmode="decimal" min="0" step="1" placeholder="0" class="amount-input mono" aria-label="Amount in USDC" />
              </span>
            </label>
            <div class="chips">
              <button v-for="n in [1, 5, 10, 100]" :key="n" type="button" class="chip" @click="addStake(n)">+${{ n }}</button>
              <button type="button" class="chip" :disabled="vaultUsdc === null" @click="maxStake">Max</button>
            </div>
          </template>
          <template v-else>
            <label class="amount">
              <span class="amount-label">
                Shares
                <small class="text-dim mono">Held {{ heldShares.toFixed(2) }}</small>
              </span>
              <span class="amount-input-wrap">
                <input v-model.number="sellShares" type="number" inputmode="decimal" min="0" step="1" placeholder="0" class="amount-input mono" aria-label="Shares to sell" />
              </span>
            </label>
            <div class="chips">
              <button v-for="f in [0.25, 0.5]" :key="f" type="button" class="chip" :disabled="!heldShares" @click="sellShares = Math.floor(heldShares * f * 100) / 100">
                {{ f * 100 }}%
              </button>
              <button type="button" class="chip" :disabled="!heldShares" @click="sellShares = heldShares">Max</button>
            </div>
          </template>

          <div v-if="tradeAction === 'buy' && stake > 0" class="t-summary">
            <div class="jn-row-between text-sm"><span class="text-muted">Avg price</span><span class="mono">{{ fmtCents(activeSharePriceCents) }}</span></div>
            <div class="jn-row-between text-sm">
              <span class="text-muted">Shares</span>
              <span class="mono">
                <span v-if="!sharesAreQuoted" class="text-dim" title="Estimated from the order book">≈ </span>{{ sharesOut.toFixed(2) }}
              </span>
            </div>
            <div class="jn-row-between to-win">
              <span>To win <small class="text-dim">if {{ outcomeSide === 'yes' ? 'Yes' : 'No' }}</small></span>
              <strong class="mono text-yes">${{ sharesOut.toFixed(2) }}</strong>
            </div>
            <div class="jn-row-between text-xs text-dim">
              <span class="quote-src">
                <template v-if="sharesAreQuoted"><i class="q-dot" /> {{ venueLabel }} quote</template>
                <template v-else-if="quoteLoading">Getting quote…</template>
                <template v-else>Estimate from order book</template>
              </span>
              <span class="mono">+{{ roiPct.toFixed(0) }}% return</span>
            </div>
            <p v-if="highImpact" class="text-xs impact-warn">
              Large order for this book: about {{ ((liveQuote?.impactPct ?? 0) * 100).toFixed(1) }}% price impact.
            </p>

            <details class="t-details">
              <summary>Order Details</summary>
              <div class="jn-row-between text-xs"><span class="text-dim">Route</span><span>Janus Shield → <VenueLogo :venue="venue" :size="11" /> {{ venueLabel }}</span></div>
              <div v-if="liveQuote?.minShares" class="jn-row-between text-xs"><span class="text-dim">Minimum shares</span><span class="mono">{{ liveQuote.minShares.toFixed(2) }}</span></div>
              <div class="jn-row-between text-xs">
                <span class="text-dim">Max slippage</span>
                <span class="mono">{{ liveQuote?.slippageBps ? `${(liveQuote.slippageBps / 100).toFixed(1)}%` : 'Market default' }}</span>
              </div>
              <div class="jn-row-between text-xs"><span class="text-dim">Network cost</span><span class="mono">≈ {{ venue === 'world' ? '0.0016' : '0.006' }} SOL</span></div>
              <div class="jn-row-between text-xs"><span class="text-dim">Signed by</span><span>Shield key, never your wallet</span></div>
            </details>
          </div>
          <div v-else-if="tradeAction === 'sell' && sellProceeds !== null" class="t-summary">
            <div class="jn-row-between to-win"><span>You receive</span><strong class="mono">${{ sellProceeds.toFixed(2) }}</strong></div>
            <div class="jn-row-between text-xs text-dim"><span>Network cost</span><span class="mono">≈ {{ venue === 'world' ? '0.0030' : '0.0005' }} SOL</span></div>
          </div>

          <p v-if="noLiquidity" class="text-no text-xs warn">Nobody is selling this outcome right now. Try another side or check back shortly.</p>
          <p v-if="stakeTooSmall" class="text-no text-xs warn">Minimum order is ${{ minStakeUsd }}.00 on {{ venueLabel }}.</p>
          <p v-if="tradeAction === 'sell' && !matchingPosition && activeSession" class="text-dim text-xs warn">
            No {{ outcomeSide.toUpperCase() }} shares for this outcome in your Shield.
          </p>
          <p v-if="activeSession && tradeAction === 'buy' && overBalance && stake > 0" class="text-xs warn need-warn">
            {{ (vaultUsdc ?? 0) <= 0 ? 'Your Shield has $0.00 USDC. Add USDC to place this bet.' : `Your Shield has $${vaultUsdc!.toFixed(2)} USDC. Add $${(stake - vaultUsdc!).toFixed(2)} more or lower your amount.` }}
          </p>
          <p
            v-else-if="
              activeSession &&
              lowVaultSol &&
              ((tradeAction === 'buy' && stake >= minStakeUsd && !overBalance) ||
                (tradeAction === 'sell' && matchingPosition && Number(sellShares || 0) > 0))
            "
            class="text-xs warn need-warn"
          >
            Your Shield needs a little SOL for fees. Convert $0.25+ USDC to SOL inside Your Shield (works at 0 SOL).
          </p>

          <button
            type="button"
            class="cta"
            :class="[!rootPubkey || !activeSession ? 'btn-primary' : outcomeSide === 'yes' ? 'cta-yes' : 'cta-no', { 'cta-hit': ctaHit }]"
            :disabled="ctaDisabled"
            @click="handleSubmitTicket"
          >
            {{ ctaLabel }}
          </button>
          <p v-if="ticketErr" class="text-no text-xs warn">{{ ticketErr }}</p>

          <p v-if="activeSession" class="t-private" :title="`Paid from your Shield and signed by its key. ${venueLabel} never sees your wallet.`">
            <MIcon name="shield_lock" :size="14" fill />
            <span>Private order · {{ venueLabel }} never sees your wallet</span>
          </p>
          <p class="t-fees-row">
            <button type="button" class="t-fees-link" @click="feesModalOpen = true">See fees &amp; steps</button>
          </p>
        </div>

        <div v-if="activeSession || eventPending.length" class="jn-card pad pos-card">
          <div class="jn-row-between">
            <strong class="card-title">Your Positions</strong>
            <button type="button" class="icon-btn" aria-label="Refresh positions" @click="loadPositions"><RefreshCw :size="13" /></button>
          </div>
          <div v-for="o in eventPending" :key="o.id" class="jn-well pos-row pending-row" :class="o.status">
            <div class="jn-row-between">
              <span class="text-sm"><OutcomeName :text="o.title" /></span>
              <span class="mono text-xs" :class="o.side === 'yes' ? 'text-yes' : 'text-no'">{{ o.action.toUpperCase() }} {{ o.side.toUpperCase() }}</span>
            </div>
            <div class="jn-row-between text-xs">
              <span class="pend-status">
                <i class="pend-dot" />
                {{ o.status === 'confirming' ? 'Confirming on Solana…' : o.status === 'confirmed' ? 'Confirmed' : o.status === 'failed' ? 'Failed on-chain' : 'Not Confirmed Yet' }}
              </span>
              <a :href="`https://solscan.io/tx/${o.signature}`" target="_blank" rel="noopener noreferrer" class="text-purple jn-row-inline">
                Transaction <ArrowUpRight :size="11" />
              </a>
            </div>
          </div>
          <p v-if="eventPositions.length === 0 && !eventPending.length" class="text-xs text-dim empty-note">Fills from your Shield show up here.</p>
          <div v-else class="pos-list">
            <div v-for="(pos, idx) in eventPositions" :key="pos.pubkey || idx" class="jn-well pos-row">
              <div class="jn-row-between">
                <span class="text-sm">{{ pos.marketMetadata?.title || 'Position' }}</span>
                <span class="mono text-xs" :class="pos.isYes ? 'text-yes' : 'text-no'">{{ pos.isYes ? 'YES' : 'NO' }}</span>
              </div>
              <div class="jn-row-between mono text-xs text-muted">
                <span>{{ pos.contracts || (Number(pos.contractsMicro || 0) / 1_000_000).toFixed(2) }} shares</span>
                <span>{{ formatMicroUsd(pos.valueUsd || pos.payoutUsd || 0) }}</span>
              </div>
              <div class="jn-row-inline">
                <button type="button" class="jn-mini-btn" @click="confirmTarget = { action: 'sell', pos }">Sell</button>
                <button v-if="pos.claimable" type="button" class="btn-primary jn-mini-btn" @click="confirmTarget = { action: 'claim', pos }">Claim</button>
                <a v-if="pos.pubkey" :href="`https://solscan.io/account/${pos.pubkey}`" target="_blank" rel="noopener noreferrer" class="text-xs text-purple jn-row-inline">
                  Solscan <ArrowUpRight :size="11" />
                </a>
              </div>
            </div>
          </div>
        </div>

        <div v-if="related.length" class="jn-card related">
          <h2 class="card-title related-title">Related</h2>
          <button v-for="ev in related" :key="ev.event_id" type="button" class="rel-row" @click="openRelated(ev)">
            <img v-if="ev.image_url" :src="ev.image_url" alt="" class="rel-thumb" loading="lazy" />
            <span class="rel-copy">
              <span class="rel-title">{{ ev.title }}</span>
              <span class="mono text-xs text-dim">{{ compactUsdFromMicro(ev.volume_micro_usd) }} Vol.</span>
            </span>
          </button>
        </div>
      </aside>
    </div>

    <UiConfirmModal
      :open="Boolean(confirmTarget)"
      :title="confirmTarget?.action === 'claim' ? 'Claim Winning Payout?' : 'Sell Outcome Position?'"
      :description="
        confirmTarget?.action === 'claim'
          ? 'Redeem winning shares 1:1 into USDC, paid back into your Shield.'
          : 'Submit a market close order for this position from your Shield.'
      "
      :confirm-label="confirmTarget?.action === 'claim' ? 'Claim' : 'Sell position'"
      :danger="confirmTarget?.action === 'sell'"
      :busy="confirmBusy"
      @confirm="runConfirmedPositionAction"
      @cancel="confirmTarget = null"
    />
    <div v-if="selectedMarket && eventData && isTradable(selectedMarket)" class="m-buybar">
      <span class="m-buybar-name"><OutcomeName :text="selectedMarket.title || eventData.title" /></span>
      <button type="button" class="pm-btn-yes m-buybar-btn" @click="quickBuy('yes')">
        Yes {{ fmtCents(buyCents(selectedMarket, 'yes')) }}
      </button>
      <button type="button" class="pm-btn-no m-buybar-btn" @click="quickBuy('no')">
        No {{ fmtCents(buyCents(selectedMarket, 'no')) }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.detail-page {
  /* Centered reading column, matching the index. */
  margin: 0 auto;
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.meta-venue {
  color: var(--jn-text-muted);
}
.m-buybar {
  display: none;
}
.ticket {
  scroll-margin-top: 72px;
}
.back-link {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--jn-text-sm);
  width: fit-content;
}

.detail-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 360px;
  gap: 16px;
  align-items: start;
}
.left-col,
.right-col {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-width: 0;
}
.pad {
  padding: 18px 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.pad-x {
  padding-left: 16px;
  padding-right: 16px;
}
.pad-b {
  padding-bottom: 14px;
}
.card-title {
  margin: 0;
  font-size: var(--jn-text-body);
  font-weight: 700;
}
.icon-btn {
  border: 0;
  background: transparent;
  color: var(--jn-text-subtle);
  padding: 7px;
  border-radius: var(--jn-r-tab);
  display: inline-flex;
}
.icon-btn:hover:not(:disabled) {
  color: var(--jn-text);
  background: var(--jn-hover-faint);
}
.icon-btn.on {
  color: var(--jn-brand-text);
  background: var(--jn-brand-tint);
}

/* Header */
.hero-head {
  display: flex;
  align-items: center;
  gap: 14px;
}
.hero-thumb {
  width: 60px;
  height: 60px;
  border-radius: var(--jn-r-row);
  object-fit: cover;
  flex-shrink: 0;
}
.hero-thumb-fallback {
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--jn-edge);
  color: var(--jn-brand-text);
}
.hero-copy {
  flex: 1;
  min-width: 0;
}
.hero-meta {
  display: flex;
  gap: 10px;
  align-items: center;
  margin-bottom: 3px;
}
.live {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: #4ade80;
  font-weight: 700;
}
.hero-title {
  margin: 0;
  font-size: 1.45rem;
  font-weight: 700;
  line-height: 1.2;
}
.hero-actions {
  display: flex;
  gap: 2px;
  align-self: flex-start;
}
.binary-big {
  display: flex;
  align-items: baseline;
  gap: 8px;
}
.binary-big strong {
  font-size: 1.9rem;
  color: var(--pm-yes);
}

/* Outcomes */
.out-head,
.out-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 110px 290px;
  align-items: center;
  gap: 12px;
}
.out-head {
  padding: 12px 18px;
}
.out-head-chance {
  text-align: center;
}
.out-block {
  margin: 0 8px;
  border-radius: 14px;
  transition: background-color 140ms ease;
}
.out-block.selected {
  background: rgb(139 92 246 / 0.1);
}
.out-row {
  padding: 12px 18px 12px 16px;
  cursor: pointer;
}
.out-row {
  border-radius: 14px;
}
.out-row:hover {
  background: var(--jn-hover-faint);
}
.out-name {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.out-name strong {
  font-size: var(--jn-text-body);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.out-chance {
  display: flex;
  align-items: baseline;
  justify-content: center;
  gap: 6px;
}
.out-pct {
  font-size: 1.35rem;
  font-weight: 700;
}
.out-btns {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.out-btn {
  padding: 10px 8px;
  border-radius: var(--jn-r-control);
  font-size: var(--jn-text-sm);
}
.inspector {
  padding: 0 18px 14px 16px;
}
.insp-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 8px;
}
.insp-tabs {
  flex: 1;
}
.side-seg > button {
  padding: 4px 12px;
}
.segmented > button.active-yes {
  background: var(--pm-yes-fill);
  color: #fff;
}
.segmented > button.active-no {
  background: var(--pm-no-fill);
  color: #fff;
}
.skel-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 6px 0;
}
.empty-note {
  margin: 0;
  padding: 12px 0;
}
.trades td,
.trades th {
  padding: 7px 10px;
  font-size: var(--jn-text-xs);
}
.out-more {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 10px;
}
.more-btn {
  border: 0;
  background: transparent;
  color: var(--jn-brand-text);
  font-size: var(--jn-text-sm);
  font-weight: 600;
  padding: 8px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.more-btn:hover:not(:disabled) {
  color: #c4b5fd;
  background: transparent;
  text-decoration: underline;
  text-underline-offset: 3px;
}
.more-btn.left {
  align-self: flex-start;
  padding: 0;
}
.flip {
  transform: rotate(180deg);
}
.closed-list {
  list-style: none;
  margin: 0;
  padding: 0 18px 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.closed-list li {
  display: flex;
  justify-content: space-between;
  color: var(--jn-text-muted);
}

/* Rules */
.rules {
  gap: 10px;
}
.rule-copy {
  margin: 0;
  font-size: var(--jn-text-sm);
  line-height: 1.6;
  white-space: pre-line;
}
.rule-copy.clamp {
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.rule-facts {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 24px;
  padding-top: 10px;
}
.rule-facts > div {
  display: flex;
  gap: 8px;
}

/* Ticket */
.sticky {
  position: sticky;
  top: 74px;
}
.ticket {
  /* The ticket is where money moves: it carries the purple tint. */
  background:
    radial-gradient(110% 70% at 100% 0%, rgb(124 58 237 / 0.18), transparent 65%),
    linear-gradient(to bottom right, rgb(255 255 255 / 0.055) 0%, transparent 55%),
    #0a0a0a !important;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.t-head {
  display: flex;
  align-items: center;
  gap: 10px;
}
.t-thumb {
  width: 40px;
  height: 40px;
  border-radius: var(--jn-r-tab);
  object-fit: cover;
  flex-shrink: 0;
}
.t-head-copy {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.t-event,
.t-market {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.t-market {
  font-size: var(--jn-text-body);
}
.t-tabs {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-top: -6px;
}
.t-sides {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.t-side {
  padding: 13px 8px;
  border-radius: var(--jn-r-control);
  font-size: var(--jn-text-body);
}
.amount {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.amount-label {
  display: flex;
  flex-direction: column;
  font-size: var(--jn-text-body);
  font-weight: 600;
}
.amount-label small {
  font-weight: 400;
  font-size: var(--jn-text-xs);
}
.amount-input-wrap {
  display: flex;
  align-items: baseline;
  justify-content: flex-end;
  flex: 1;
  min-width: 0;
}
.amount-prefix {
  font-size: 2rem;
  font-weight: 700;
  color: var(--jn-text-subtle);
}
.amount-input {
  border: 0;
  background: transparent;
  padding: 0;
  font-size: 2rem;
  font-weight: 700;
  text-align: right;
  /* Grow with the typed value so the "$" prefix stays attached to the number. */
  field-sizing: content;
  width: auto;
  min-width: 1.2ch;
  max-width: 180px;
}
.amount-input:focus {
  background: transparent;
}
.amount-input::-webkit-outer-spin-button,
.amount-input::-webkit-inner-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.chips {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}
.chip:hover:not(:disabled) {
  border-color: var(--jn-brand-tint-edge);
  color: var(--jn-brand-text);
}
.chip {
  padding: 5px 10px;
  font-size: var(--jn-text-xs);
  font-weight: 600;
  border-radius: var(--jn-r-tab);
}
.quote-src {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.q-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
}
.impact-warn {
  margin: 2px 0 0;
  color: #fbbf24;
}
.t-details {
  margin-top: 4px;
  padding-top: 6px;
}
.t-details summary {
  cursor: pointer;
  list-style: none;
  font-size: var(--jn-text-xs);
  color: var(--jn-brand-text);
  font-weight: 600;
  padding: 2px 0;
}
.t-details summary::-webkit-details-marker {
  display: none;
}
.t-details summary::after {
  content: ' ▾';
}
.t-details[open] summary::after {
  content: ' ▴';
}
.t-details > div {
  padding: 3px 0;
}
/* Hit stop + impact frame on a sent order: the CTA holds "Order sent" for a beat and the
   ticket gives a single soft pulse. */
.cta-hit {
  background: var(--pm-yes-solid, #16a34a) !important;
  color: #fff !important;
  animation: jn-hit 260ms cubic-bezier(0.2, 0.9, 0.3, 1.4);
}
.ticket.impact {
  box-shadow: 0 0 0 1px var(--jn-brand-tint-edge), 0 0 32px rgb(124 58 237 / 0.25);
  transition: box-shadow 120ms ease-out;
}
@keyframes jn-hit {
  0% {
    transform: scale(0.96);
  }
  60% {
    transform: scale(1.02);
  }
  100% {
    transform: scale(1);
  }
}
.pending-row .pend-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.pend-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #fbbf24;
  animation: jn-blink 1s steps(2) infinite;
}
.pending-row.confirmed .pend-dot {
  background: #22c55e;
  animation: none;
}
.pending-row.failed .pend-dot,
.pending-row.unconfirmed .pend-dot {
  background: #ef4444;
  animation: none;
}
@keyframes jn-blink {
  50% {
    opacity: 0.25;
  }
}
@media (prefers-reduced-motion: reduce) {
  .cta-hit,
  .pend-dot {
    animation: none;
  }
}
.t-summary {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 10px;
}
.to-win {
  font-size: var(--jn-text-body);
  font-weight: 600;
}
.to-win strong {
  font-size: 1.5rem;
}
.warn {
  margin: 0;
}
.need-warn {
  color: #fbbf24;
}
.cta {
  width: 100%;
  padding: 13px 16px;
  font-size: var(--jn-text-body);
  font-weight: 700;
}
.cta-yes {
  background: var(--pm-yes-fill);
  border-color: var(--pm-yes-fill);
  color: #fff;
}
.cta-yes:hover:not(:disabled) {
  background: var(--pm-yes-fill-hover);
  border-color: var(--pm-yes-fill-hover);
}
.cta-no {
  background: var(--pm-no-fill);
  border-color: var(--pm-no-fill);
  color: #fff;
}
.cta-no:hover:not(:disabled) {
  background: var(--pm-no-fill-hover);
  border-color: var(--pm-no-fill-hover);
}
.t-private {
  margin: 2px 0 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  font-size: 11px;
  color: var(--jn-text-muted);
  white-space: nowrap;
  min-width: 0;
}
.t-private > span {
  overflow: hidden;
  text-overflow: ellipsis;
}
.t-private :deep(.m-icon) {
  color: #a78bfa;
}
.t-fees-row {
  margin: 0;
  text-align: center;
  font-size: 11px;
}
.t-fees-link {
  border: 0;
  background: none;
  padding: 0;
  color: #c4b5fd;
  font: inherit;
  cursor: pointer;
  text-decoration: underline;
}

.pos-card {
  padding: 16px;
}
.pos-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.pos-row {
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.related {
  padding: 14px 8px 8px;
}
.related-title {
  padding: 0 8px 8px;
}
.rel-row {
  all: unset;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px;
  border-radius: var(--jn-r-tab);
  width: calc(100% - 16px);
}
.rel-row:hover {
  background: var(--jn-brand-tint);
}
.rel-row:hover .rel-title {
  color: var(--jn-brand-text);
}
.rel-thumb {
  width: 34px;
  height: 34px;
  border-radius: 8px;
  object-fit: cover;
  flex-shrink: 0;
}
.rel-copy {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.rel-title {
  font-size: var(--jn-text-sm);
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (max-width: 1080px) {
  .out-head,
  .out-row {
    grid-template-columns: minmax(0, 1fr) 80px 220px;
  }
}
@media (max-width: 980px) {
  .detail-grid {
    grid-template-columns: 1fr;
  }
  .sticky {
    position: static;
  }
}
@media (max-width: 980px) {
  .m-buybar {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 44;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 8px;
    padding: 10px 12px calc(10px + env(safe-area-inset-bottom));
    background: rgb(10 10 10 / 0.95);
    backdrop-filter: blur(12px);
    border-top: 1px solid var(--jn-edge);
  }
  .m-buybar-name {
    font-size: var(--jn-text-sm);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .m-buybar-btn {
    padding: 10px 14px;
    border-radius: var(--jn-r-control);
    font-size: var(--jn-text-sm);
    white-space: nowrap;
  }
  .detail-page {
    padding-bottom: 72px;
  }
}
@media (max-width: 720px) {
  /* Sit above the app's bottom tab bar. */
  .m-buybar {
    bottom: calc(58px + env(safe-area-inset-bottom));
    padding-bottom: 10px;
  }
}
@media (max-width: 640px) {
  .out-head {
    display: none;
  }
  .out-row {
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-areas: 'name chance' 'btns btns';
  }
  .out-name {
    grid-area: name;
  }
  .out-chance {
    grid-area: chance;
  }
  .out-btns {
    grid-area: btns;
  }
  .hero-title {
    font-size: 1.2rem;
  }
}
.insp-enter-active,
.insp-leave-active {
  transition: opacity 180ms ease, transform 180ms ease;
}
.insp-enter-from,
.insp-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}
.live-tag {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11px;
  color: var(--jn-text-subtle);
}
.live-tag i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #22c55e;
  animation: jn-live 1.6s ease-in-out infinite;
}
@keyframes jn-live {
  50% {
    opacity: 0.35;
  }
}

.timeline {
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.tl-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  border: 0;
  background: none;
  padding: 0;
  color: var(--jn-text);
  cursor: pointer;
}
.tl-head h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
}
.tl {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
}
.tl-step {
  position: relative;
  display: flex;
  gap: 12px;
  padding-bottom: 16px;
}
.tl-step:last-child {
  padding-bottom: 0;
}
/* The rail between steps; filled purple up to where the market is now. */
.tl-step:not(:last-child)::before {
  content: '';
  position: absolute;
  left: 9px;
  top: 22px;
  bottom: 2px;
  width: 2px;
  border-radius: 2px;
  background: rgb(255 255 255 / 0.08);
}
.tl-step.done:not(:last-child)::before {
  background: rgb(139 92 246 / 0.55);
}
.tl-dot {
  flex-shrink: 0;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: rgb(255 255 255 / 0.08);
  color: #fff;
}
.tl-step.done .tl-dot {
  background: #7c3aed;
}
.tl-step.now .tl-dot {
  background: rgb(139 92 246 / 0.2);
  box-shadow: inset 0 0 0 2px #a78bfa;
}
.tl-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 13px;
  color: var(--jn-text-muted);
  line-height: 1.45;
}
.tl-copy strong {
  font-size: 14px;
  color: var(--jn-text);
}
.tl-step.next .tl-copy strong {
  color: var(--jn-text-muted);
}
.tl-when {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.out-title {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}
.out-team {
  width: 24px;
  height: 24px;
  border-radius: 50%;
  object-fit: contain;
  flex-shrink: 0;
}
</style>
