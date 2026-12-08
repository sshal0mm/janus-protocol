import { computed, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue';
import { getApiBase, useJanusApi } from './useJanusApi';

/**
 * Phoenix Perpetuals, shared across the Discover page and market pages.
 * Data comes only from janus-api (`/api/phoenix/*`, `/api/ws/phoenix`): the browser never calls
 * Phoenix, so Phoenix never sees a user's IP next to their Shield address.
 */

export interface PhoenixMarket {
  symbol: string;
  name: string;
  asset_class: 'crypto' | 'equities' | 'commodities' | string | null;
  classifications: string[] | null;
  logo: string | null;
  color: string | null;
  description: string | null;
  next_earnings: string | null;
  /** "bmo" before market open, "amc" after market close. */
  next_earnings_time?: string | null;
  status: string;
  max_leverage: number;
  isolated_only: boolean;
  taker_fee: number;
  maker_fee: number;
  mark_price: number | null;
  oracle_price: number | null;
  prev_day_price: number | null;
  change_24h_pct: number | null;
  volume_24h_usd: number | null;
  open_interest_usd: number | null;
  funding_rate_hourly: number | null;
  funding_rate_8h: number | null;
  funding_rate_annual: number | null;
  /** 24h hourly closes, included for the busiest markets. */
  spark?: number[];
}

export interface PhoenixBook {
  symbol: string;
  bids: [number, number][];
  asks: [number, number][];
  best_bid: number | null;
  best_ask: number | null;
  mid: number | null;
  spread: number | null;
}

const markets = ref<PhoenixMarket[]>([]);
const loaded = ref(false);
const loadError = ref<string | null>(null);
const book = ref<PhoenixBook | null>(null);
const live = ref(false);
let inflight: Promise<void> | null = null;

async function loadMarkets() {
  if (inflight) return inflight;
  inflight = (async () => {
    try {
      const res = await useJanusApi().getPhoenixMarkets();
      markets.value = (res.markets || []).filter((m: PhoenixMarket) => m.status === 'active');
      seedSparks(markets.value);
      loadError.value = null;
    } catch (e) {
      loadError.value = e instanceof Error ? e.message : 'Phoenix markets are unavailable right now.';
    } finally {
      loaded.value = true;
      inflight = null;
    }
  })();
  return inflight;
}

/**
 * Live numbers from the socket: `k` names the fields, `d` maps symbol -> values in that order.
 * Only changed markets are sent; names, logos and fees stay from the HTTP list.
 */
function applyStats(keys: string[] | undefined, d: Record<string, unknown[]> | undefined) {
  if (!keys || !d || !markets.value.length) return;
  let touched = false;
  const next = markets.value.map((m) => {
    const row = d[m.symbol];
    if (!row) return m;
    touched = true;
    const u: Record<string, unknown> = { ...m };
    keys.forEach((k, i) => (u[k] = row[i] ?? null));
    return u as unknown as PhoenixMarket;
  });
  if (touched) markets.value = next;
}

/** Market list only, loaded once on demand (no live stream): for search and other light uses. */
export function usePhoenixMarketList() {
  return { markets, ensure: () => (markets.value.length ? Promise.resolve() : loadMarkets()) };
}

/** Market list + live updates. Pass a symbol ref to also stream that market's order book. */
export function usePhoenixPerps(symbol?: Ref<string | null>) {
  let ws: WebSocket | null = null;
  let retry: ReturnType<typeof setTimeout> | null = null;
  let closed = false;

  function connect() {
    if (typeof window === 'undefined' || closed) return;
    const base = getApiBase().replace(/^http/, 'ws');
    const q = symbol?.value ? `?symbol=${encodeURIComponent(symbol.value)}` : '';
    try {
      ws = new WebSocket(`${base}/api/ws/phoenix${q}`);
      ws.onopen = () => {
        live.value = true;
        // The symbol may have resolved after the socket was created: (re)subscribe now.
        if (symbol?.value) ws?.send(JSON.stringify({ symbol: symbol.value }));
      };
      ws.onmessage = (ev) => {
        try {
          const msg = JSON.parse(String(ev.data));
          if (msg.type === 'stats') {
            applyStats(msg.k, msg.d);
          } else if (msg.type === 'orderbook' && (!symbol?.value || msg.data?.symbol === symbol.value)) {
            book.value = msg.data;
          }
        } catch {
          /* ignore a malformed frame */
        }
      };
      ws.onclose = () => {
        live.value = false;
        if (!closed) retry = setTimeout(connect, 3000);
      };
      ws.onerror = () => (live.value = false);
    } catch {
      live.value = false;
    }
  }

  onMounted(() => {
    if (!markets.value.length) void loadMarkets();
    connect();
  });
  onBeforeUnmount(() => {
    closed = true;
    if (retry) clearTimeout(retry);
    ws?.close();
  });
  if (symbol) {
    watch(symbol, (s) => {
      book.value = null;
      if (ws && ws.readyState === WebSocket.OPEN && s) ws.send(JSON.stringify({ symbol: s }));
    });
  }

  const bySymbol = computed(() => new Map(markets.value.map((m) => [m.symbol, m])));
  return { markets, bySymbol, loaded, loadError, book, live, reload: loadMarkets };
}

// ---- Formatting helpers shared by perps cards, rows and pages ----

export function perpPrice(p: number | null | undefined): string {
  if (p === null || p === undefined || !Number.isFinite(p)) return '—';
  const d = p >= 1000 ? 1 : p >= 1 ? 2 : p >= 0.1 ? 4 : p >= 0.001 ? 5 : 7;
  return `$${p.toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d })}`;
}

export function compactUsd(v: number | null | undefined): string {
  const n = Number(v);
  if (!Number.isFinite(n) || n <= 0) return '—';
  if (n >= 1e9) return `$${(n / 1e9).toFixed(2)}B`;
  if (n >= 1e6) return `$${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `$${(n / 1e3).toFixed(0)}K`;
  return `$${n.toFixed(0)}`;
}

export function pctChange(v: number | null | undefined): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return '—';
  return `${Math.abs(v).toFixed(2)}%`;
}

/** Market logo through our proxy (Phoenix's CDN never sees the viewer). */
export function perpLogo(m: Pick<PhoenixMarket, 'logo'> | null | undefined): string | null {
  return m?.logo ? `${getApiBase()}/api/logo?u=${encodeURIComponent(m.logo)}` : null;
}

export type PerpClass = 'crypto' | 'stocks' | 'commodities' | 'fx';
/** Phoenix leaves FX pairs (EURUSD, USDJPY, GBPUSD) without an asset class. */
export function perpClass(m: Pick<PhoenixMarket, 'asset_class'>): PerpClass {
  if (m.asset_class === 'equities') return 'stocks';
  if (m.asset_class === 'commodities') return 'commodities';
  if (m.asset_class === 'crypto') return 'crypto';
  return 'fx';
}
export const PERP_CLASS_LABEL: Record<PerpClass, string> = {
  crypto: 'Crypto',
  stocks: 'Stocks',
  commodities: 'Commodities',
  fx: 'FX',
};

export function perpPath(symbol: string): string {
  return `/perps/${encodeURIComponent(symbol.toUpperCase())}`;
}

// ---- 24h sparklines (hourly closes), shared cache so cards don't refetch ----
const sparkCache = ref<Record<string, number[]>>({});
const sparkPending = new Set<string>();
const sparkRetried = new Set<string>();
/** The market list carries sparklines for the busiest markets: use them, no extra requests. */
function seedSparks(list: PhoenixMarket[]) {
  const add: Record<string, number[]> = {};
  for (const m of list) if (m.spark?.length && !sparkCache.value[m.symbol]) add[m.symbol] = m.spark;
  if (Object.keys(add).length) sparkCache.value = { ...sparkCache.value, ...add };
}
export function useSparks() {
  const api = useJanusApi();
  /** Anything still missing comes in one batched request, never one per card. */
  async function want(symbols: string[]) {
    const todo = symbols.filter((s) => !sparkCache.value[s] && !sparkPending.has(s));
    if (!todo.length) return;
    todo.forEach((s) => sparkPending.add(s));
    try {
      const got = await api.getPhoenixSparks(todo);
      sparkCache.value = { ...sparkCache.value, ...got };
    } catch {
      // Cosmetic, but try once more a little later (the server may have been busy).
      const again = todo.filter((s) => !sparkRetried.has(s));
      again.forEach((s) => sparkRetried.add(s));
      if (again.length) setTimeout(() => void want(again), 3000);
    } finally {
      todo.forEach((s) => sparkPending.delete(s));
    }
  }
  return { sparks: sparkCache, want };
}
