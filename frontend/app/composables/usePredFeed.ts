/**
 * The predictions home feed, one list per tab (Trending, Live, Upcoming, New) or category.
 * Pages load as the user scrolls (World-style: every top market is a scroll away, no search
 * needed). The first page refreshes every 60s in place; prices move live over the stream.
 */
import { computed, reactive, ref, watch } from 'vue';
import { useJanusApi } from './useJanusApi';
import { log } from './useLog';
import { trackMarkets } from './useLiveStream';

export const SECTIONS = ['trending', 'live', 'upcoming', 'new'] as const;
/** Category tabs, in the order Jupiter and World users already know. */
export const CATEGORY_ORDER = ['sports', 'politics', 'crypto', 'economics', 'finance', 'tech', 'culture', 'esports', 'weather', 'mentions'];

/** Which list the predictions home shows: a section above, or a category. */
export const predSection = ref<string>('trending');

const PAGE = 40;

interface FeedState {
  events: any[];
  next: number;
  hasMore: boolean;
  loading: boolean;
  loadingMore: boolean;
  err: string | null;
  at: number;
}
const feeds = reactive(new Map<string, FeedState>());
function stateFor(key: string): FeedState {
  let f = feeds.get(key);
  if (!f) {
    feeds.set(key, { events: [], next: 0, hasMore: true, loading: false, loadingMore: false, err: null, at: 0 });
    f = feeds.get(key)!;
  }
  return f;
}
const query = (key: string) =>
  (SECTIONS as readonly string[]).includes(key) ? { section: key } : { section: 'trending', category: key };

const seqs = new Map<string, number>();
/** Load (or refresh) the first page. A refresh keeps any further pages the user scrolled to. */
async function loadFirst(key: string, silent = false) {
  const f = stateFor(key);
  const my = (seqs.get(key) || 0) + 1;
  seqs.set(key, my);
  if (!silent || !f.events.length) f.loading = !f.events.length;
  try {
    const res = await useJanusApi().getPredictionFeed({ ...query(key), start: 0, limit: PAGE });
    if (seqs.get(key) !== my) return;
    const first = res.events || [];
    const ids = new Set(first.map((e) => `${e.venue}:${e.event_id}`));
    const rest = f.next > PAGE ? f.events.slice(first.length).filter((e) => !ids.has(`${e.venue}:${e.event_id}`)) : [];
    f.events = [...first, ...rest];
    if (f.next <= PAGE) {
      f.next = res.next_start;
      f.hasMore = res.has_more;
    }
    f.err = null;
    f.at = Date.now();
  } catch (err) {
    if (seqs.get(key) !== my) return;
    log.warn('feed', err, { key, silent });
    // Keep showing the last good list; only an empty list shows the error.
    if (!f.events.length) f.err = err instanceof Error ? err.message : String(err);
  } finally {
    if (seqs.get(key) === my) f.loading = false;
  }
}

async function loadMore(key: string) {
  const f = stateFor(key);
  if (f.loadingMore || f.loading || !f.hasMore) return;
  f.loadingMore = true;
  try {
    const res = await useJanusApi().getPredictionFeed({ ...query(key), start: f.next, limit: PAGE });
    const have = new Set(f.events.map((e) => `${e.venue}:${e.event_id}`));
    const add = (res.events || []).filter((e) => !have.has(`${e.venue}:${e.event_id}`));
    f.events = [...f.events, ...add];
    f.next = res.next_start;
    // Stop when the venues say so, or when a page brought nothing new.
    f.hasMore = res.has_more && add.length > 0;
  } catch (err) {
    log.warn('feed', err, { key, stage: 'more' });
  } finally {
    f.loadingMore = false;
  }
}

const current = computed(() => stateFor(predSection.value));
const events = computed(() => current.value.events);
const loading = computed(() => current.value.loading);
const loadErr = computed(() => current.value.err);
const liveCount = computed(() => feeds.get('live')?.events.length || 0);

// Extra lists shown on screen besides the current tab (the Trending page's sections).
const shown = ref<string[]>([]);

// Live prices for every list on screen (each event carries the outcomes a card shows).
let untrack: (() => void) | null = null;
watch(
  () => [current.value.events, ...shown.value.map((k) => stateFor(k).events)],
  (lists) => {
    untrack?.();
    untrack = trackMarkets((lists as any[][]).flat().flatMap((e) => e.markets || []));
  },
);

let users = 0;
let timer: ReturnType<typeof setInterval> | null = null;
function ensure(key: string) {
  const f = stateFor(key);
  if (!f.events.length && !f.loading) void loadFirst(key);
  else if (Date.now() - f.at > 60_000) void loadFirst(key, true);
}
watch(predSection, (k) => users > 0 && ensure(k));
function onVisible() {
  if (!document.hidden) ensure(predSection.value);
}

export function usePredFeed() {
  function start() {
    users++;
    if (users === 1) {
      ensure(predSection.value);
      ensure('live');
      timer = setInterval(() => {
        if (document.hidden) return;
        void loadFirst(predSection.value, true);
        shown.value.forEach((k) => void loadFirst(k, true));
        if (predSection.value !== 'live') void loadFirst('live', true);
      }, 60_000);
      document.addEventListener('visibilitychange', onVisible);
    }
  }
  function stop() {
    users = Math.max(0, users - 1);
    if (users === 0) {
      if (timer) clearInterval(timer);
      timer = null;
      document.removeEventListener('visibilitychange', onVisible);
    }
  }
  return {
    events,
    loading,
    loadErr,
    liveCount,
    hasMore: computed(() => current.value.hasMore),
    loadingMore: computed(() => current.value.loadingMore),
    more: () => loadMore(predSection.value),
    reload: () => loadFirst(predSection.value),
    feedFor: (key: string) => stateFor(key),
    /** Load extra lists for on-page sections and stream their prices too. */
    show: (keys: string[]) => {
      shown.value = keys;
      keys.forEach(ensure);
    },
    start,
    stop,
  };
}
