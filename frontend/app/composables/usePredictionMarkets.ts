import { reactive, ref } from 'vue';
import { log } from './useLog';

/** Shared prediction-market helpers used by the index, event page and cards. */

export function clampPct(v: number): number {
  return Math.max(1, Math.min(99, Math.round(v)));
}

/** Implied YES probability (0–100) from the market's top of book, or null when unquoted. */
export function midProbabilityPct(m: any): number | null {
  const bid = m?.yes_bid_bps;
  const ask = m?.yes_ask_bps;
  if (typeof bid === 'number' && typeof ask === 'number' && (bid > 0 || ask > 0)) {
    if (bid > 0 && ask > 0) return clampPct((bid + ask) / 200);
    return clampPct(Math.max(bid, ask) / 100);
  }
  const single = ask ?? bid;
  if (typeof single === 'number' && single > 0) return clampPct(single / 100);
  return null;
}

/** Price in cents (one decimal below 1¢ resolution is dropped) to BUY the given side. */
export function buyCents(m: any, side: 'yes' | 'no'): number | null {
  const bps = side === 'yes' ? m?.yes_ask_bps : (m?.no_ask_bps ?? m?.no_bid_bps);
  if (typeof bps !== 'number' || bps <= 0) return null;
  return Math.max(0.1, Math.min(99.9, Math.round(bps / 10) / 10));
}

export function fmtCents(c: number | null): string {
  if (c === null) return '—';
  return `${Number.isInteger(c) ? c : c.toFixed(1)}¢`;
}

export function isTradable(m: any): boolean {
  const s = String(m?.status || 'open').toLowerCase();
  return (s === 'open' || s === 'active') && midProbabilityPct(m) !== null;
}

/**
 * Open, quoted markets first, then everything else. Within each group, outcomes are ranked by
 * probability, except for sports/esports, ranked by volume: the match result trades most, so it
 * leads and props (goalscorers, totals) follow, which is what traders expect to see.
 */
export function sortOutcomes(markets: any[] | undefined, category?: string, eventTitle?: string): any[] {
  // Head-to-head games ("A vs B") rank by the match result; futures rank by probability.
  const keepOrder = /sport/i.test(String(category || '')) && / vs/i.test(String(eventTitle || ''));
  const evTitle = String(eventTitle || '').toLowerCase();
  const upDown = evTitle.includes('up or down');
  return (markets || [])
    .map((m, i) => ({ m, i }))
    .sort((a, b) => {
      const ta = isTradable(a.m) ? 1 : 0;
      const tb = isTradable(b.m) ? 1 : 0;
      if (ta !== tb) return tb - ta;
      if (upDown) return (/^up$/i.test(b.m?.title) ? 1 : 0) - (/^up$/i.test(a.m?.title) ? 1 : 0) || a.i - b.i;
      if (keepOrder) {
        // Teams named in the title first, then Draw/Tie, then props.
        const side = (m: any) => {
          const t = String(m?.title || '').trim().toLowerCase();
          return t && evTitle.includes(t) ? 2 : t === 'draw' || t === 'tie' ? 1 : 0;
        };
        return side(b.m) - side(a.m) || Number(b.m.volume_micro_usd || 0) - Number(a.m.volume_micro_usd || 0) || a.i - b.i;
      }
      return (midProbabilityPct(b.m) ?? -1) - (midProbabilityPct(a.m) ?? -1);
    })
    .map(({ m }) => m);
}

/**
 * Card title: drops a leading "League: " prefix ("UFC Fight Night: A vs B" -> "A vs B"),
 * since the card's logo already says which league. The market page keeps the full title.
 */
export function cardTitle(ev: any): string {
  const t = String(ev?.title || '');
  const m = /^([^:]{2,48}):\s+(.{3,})$/.exec(t);
  return m ? m[2]! : t;
}

/** Sports events lead with a league logo, which sits on a white tile so dark logos show. */
export function isSportsEvent(ev: any): boolean {
  // Esports logos are often white, which a white tile would hide.
  const c = String(ev?.category || '').toLowerCase();
  return c.includes('sport') && !c.includes('esport');
}

/**
 * When an event actually ends. Jupiter sometimes keeps a stale event-level close time
 * (e.g. 2025) while its open markets run to 2027, so take the latest open-market close.
 */
export function effectiveCloseUnix(ev: any): number | null {
  const times = [Number(ev?.close_time_unix || 0)];
  for (const m of ev?.markets || []) {
    if (isTradable(m)) times.push(Number(m.close_time_unix || 0));
  }
  const max = Math.max(...times.filter((t) => Number.isFinite(t)));
  return max > 0 ? max : null;
}

export function compactUsdFromMicro(micro: number | null | undefined): string {
  const usd = Number(micro || 0) / 1_000_000;
  if (usd >= 1e9) return `$${(usd / 1e9).toFixed(1)}B`;
  if (usd >= 1e6) return `$${(usd / 1e6).toFixed(1)}M`;
  if (usd >= 1e3) return `$${(usd / 1e3).toFixed(0)}K`;
  return `$${usd.toFixed(0)}`;
}

// ---- Shared clock: relative labels ("Ends in 10m") re-render as time passes, so what the
// screen says stays true instead of freezing at page load. One timer for the whole app.
export const nowMs = ref(Date.now());
if (typeof window !== 'undefined') {
  window.setInterval(() => (nowMs.value = Date.now()), 15_000);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) nowMs.value = Date.now();
  });
}

/** "12s ago" style age for freshness indicators. */
export function agoLabel(ms: number | null): string {
  if (!ms) return '';
  const s = Math.max(0, Math.round((nowMs.value - ms) / 1000));
  if (s < 5) return 'just now';
  if (s < 60) return `${s}s ago`;
  return `${Math.round(s / 60)}m ago`;
}

export function closesLabel(unix: number | null | undefined, live = false): string {
  if (live) return 'In play';
  if (!unix || unix <= 0) return 'Open-ended';
  const ms = unix * 1000 - nowMs.value;
  if (ms <= 0) return 'Awaiting result';
  const h = ms / 3_600_000;
  if (h < 1) return `Ends in ${Math.max(1, Math.round(ms / 60_000))}m`;
  if (h < 24) return `Ends in ${Math.round(h)}h`;
  try {
    const d = new Date(unix * 1000);
    const sameYear = d.getFullYear() === new Date().getFullYear();
    return new Intl.DateTimeFormat('en-US', {
      month: 'short',
      day: 'numeric',
      ...(sameYear ? {} : { year: 'numeric' }),
    }).format(d);
  } catch {
    return 'Scheduled';
  }
}

/** Display metadata for each venue. Logos are the venues' own official marks. */
const VENUES: Record<string, { name: string; short: string; logo: string }> = {
  jupiter_prediction: { name: 'Jupiter', short: 'Jupiter', logo: 'https://jup.ag/svg/jupiter-logo.svg' },
  world: { name: 'World', short: 'World', logo: 'https://docs.world.xyz/favicon.svg' },
};
export function venueMeta(venue?: string | null) {
  const v = String(venue || 'jupiter_prediction').toLowerCase();
  return VENUES[v === 'jupiter' ? 'jupiter_prediction' : v] ?? { name: v, short: v, logo: '' };
}

/** Distinct series colours for multi-outcome charts (first is the leading outcome). */
export const SERIES_COLORS = ['#3b82f6', '#f97316', '#eab308', '#a855f7', '#14b8a6'];

// ---- Watchlist (per-browser convenience; never required for correctness) ----
const WATCH_KEY = 'janus.pred.watchlist.v1';
const watchlist = ref<Set<string>>(new Set());
let watchLoaded = false;

function loadWatch() {
  if (watchLoaded) return;
  watchLoaded = true;
  try {
    const raw = localStorage.getItem(WATCH_KEY);
    if (raw) watchlist.value = new Set(JSON.parse(raw));
  } catch {
    /* storage unavailable: start empty */
  }
}

export function useWatchlist() {
  loadWatch();
  function toggle(id: string) {
    const next = new Set(watchlist.value);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    watchlist.value = next;
    try {
      localStorage.setItem(WATCH_KEY, JSON.stringify([...next]));
    } catch {
      /* ignore */
    }
  }
  return { watchlist, toggle, has: (id: string) => watchlist.value.has(id) };
}

// ---- Global search palette open state (nav bar, "/" and ⌘K all share it) ----
const searchOpen = ref(false);
export function usePredSearch() {
  return {
    open: searchOpen,
    show: () => (searchOpen.value = true),
    close: () => (searchOpen.value = false),
  };
}

// ---- Event seeds: the list already has each event's data, so opening a market renders that
// immediately and refreshes in the background (perceived latency ~0 instead of a spinner).
const seeds = new Map<string, { ev: any; at: number }>();
export function seedEvent(ev: any) {
  if (ev?.event_id) seeds.set(`${ev.venue}:${ev.event_id}`, { ev, at: Date.now() });
  if (seeds.size > 300) seeds.delete(seeds.keys().next().value!);
}
export function takeSeed(venue: string | undefined, eventId: string): any | null {
  const hit = seeds.get(`${venue || 'jupiter_prediction'}:${eventId}`) || [...seeds.values()].find((x) => x.ev.event_id === eventId);
  // Seeds older than 2 minutes are too stale to show as if current.
  return hit && Date.now() - hit.at < 120_000 ? hit.ev : null;
}

// ---- Pending orders: optimistic, but never dishonest. A sent order shows as "Confirming"
// until the chain says confirmed or failed. If neither arrives within the deadline it says
// so ("Not confirmed yet") rather than guessing. Polling is bounded: no wait is open-ended.
export type PendingStatus = 'confirming' | 'confirmed' | 'failed' | 'unconfirmed';
export interface PendingOrder {
  id: string;
  signature: string;
  venue: string;
  eventId: string;
  marketId: string;
  title: string;
  side: 'yes' | 'no';
  action: 'buy' | 'sell';
  amountUsd: number;
  status: PendingStatus;
  at: number;
}
const pending = reactive<PendingOrder[]>([]);
const CONFIRM_DEADLINE_MS = 90_000;

export function usePendingOrders() {
  function track(
    o: Omit<PendingOrder, 'id' | 'status' | 'at'>,
    getStatus: (sig: string) => Promise<{ status: string }>,
    onSettled?: (o: PendingOrder) => void,
  ): PendingOrder {
    const entry = reactive<PendingOrder>({ ...o, id: `${o.signature}`, status: 'confirming', at: Date.now() });
    pending.unshift(entry);
    if (pending.length > 20) pending.pop();
    let delay = 1500;
    const tick = async () => {
      if (entry.status !== 'confirming') return;
      try {
        const r = await getStatus(o.signature);
        if (r.status === 'confirmed' || r.status === 'failed') {
          entry.status = r.status;
          onSettled?.(entry);
          return;
        }
      } catch (err) {
        log.warn('orders', err, { stage: 'confirm-poll' });
      }
      if (Date.now() - entry.at > CONFIRM_DEADLINE_MS) {
        entry.status = 'unconfirmed';
        onSettled?.(entry);
        return;
      }
      delay = Math.min(delay * 1.4, 5000);
      window.setTimeout(tick, delay);
    };
    window.setTimeout(tick, delay);
    return entry;
  }
  function dismiss(id: string) {
    const i = pending.findIndex((p) => p.id === id);
    if (i >= 0) pending.splice(i, 1);
  }
  return { pending, track, dismiss };
}
