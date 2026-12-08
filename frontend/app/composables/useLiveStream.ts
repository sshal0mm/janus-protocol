/**
 * Live prices and market chat over one WebSocket to the Janus API (`/api/stream`).
 *
 * Components call `track(markets)` with the market objects they render; every price update
 * is written straight into those objects, so the numbers on screen move the instant the venue
 * moves (and `v-tick` flashes them). Streams are for display: tickets still re-quote with the
 * venue before anything is signed.
 */
import { ref } from 'vue';
import { getApiBase } from './useJanusApi';
import { log } from './useLog';

interface Tick {
  id: string;
  yb: number | null;
  ya: number | null;
  nb: number | null;
  na: number | null;
  ts: number;
}
export interface ChatMessage {
  room: string;
  id: number;
  handle: string;
  body: string;
  ts: number;
}

export const streamStatus = ref<'connecting' | 'live' | 'offline'>('connecting');
export const lastTickAt = ref<number | null>(null);

const refs = new Map<string, number>();
const targets = new Map<string, Set<any>>();
const chatListeners = new Set<(m: ChatMessage) => void>();
let room: string | null = null;
let ws: WebSocket | null = null;
let retry = 0;
let retryTimer: ReturnType<typeof setTimeout> | null = null;

export const streamKey = (m: any) => `${m?.venue || 'jupiter_prediction'}:${m?.market_id}`;

function send(obj: unknown) {
  if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify(obj));
}
function sendIds(op: 'sub' | 'unsub', ids: string[]) {
  for (let i = 0; i < ids.length; i += 100) send({ op, ids: ids.slice(i, i + 100) });
}

function apply(m: any, t: Tick) {
  let { yb, ya, nb, na } = t;
  // Venue books mirror: if one side is missing, derive it from the other.
  if (nb == null && na == null && (yb != null || ya != null)) {
    nb = ya != null ? 10_000 - ya : null;
    na = yb != null ? 10_000 - yb : null;
  }
  if (m.yes_bid_bps !== yb) m.yes_bid_bps = yb;
  if (m.yes_ask_bps !== ya) m.yes_ask_bps = ya;
  if (m.no_bid_bps !== nb) m.no_bid_bps = nb;
  if (m.no_ask_bps !== na) m.no_ask_bps = na;
  m.live_at = t.ts;
}

function connect() {
  if (typeof window === 'undefined') return;
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  streamStatus.value = 'connecting';
  const url = `${getApiBase().replace(/^http/, 'ws')}/api/stream`;
  try {
    ws = new WebSocket(url);
  } catch (err) {
    log.warn('stream', err);
    scheduleReconnect();
    return;
  }
  ws.onopen = () => {
    retry = 0;
    streamStatus.value = 'live';
    sendIds('sub', [...refs.keys()]);
    if (room) send({ op: 'room', room });
  };
  ws.onmessage = (ev) => {
    let msg: any;
    try {
      msg = JSON.parse(String(ev.data));
    } catch {
      return;
    }
    if (msg.t === 'px' && Array.isArray(msg.d)) {
      for (const t of msg.d as Tick[]) {
        const set = targets.get(t.id);
        if (set) for (const m of set) apply(m, t);
      }
      lastTickAt.value = Date.now();
    } else if (msg.t === 'chat' && msg.m) {
      for (const cb of chatListeners) cb(msg.m as ChatMessage);
    }
  };
  ws.onclose = () => {
    streamStatus.value = 'offline';
    ws = null;
    scheduleReconnect();
  };
  ws.onerror = () => {
    // onclose follows; log once per outage.
    if (retry === 0) log.warn('stream', new Error('Live price stream disconnected'));
  };
}

function scheduleReconnect() {
  if (retryTimer) return;
  const delay = Math.min(10_000, 500 * 2 ** retry++);
  retryTimer = setTimeout(() => {
    retryTimer = null;
    connect();
  }, delay);
}

if (typeof window !== 'undefined') {
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden && !ws) {
      if (retryTimer) clearTimeout(retryTimer);
      retryTimer = null;
      retry = 0;
      connect();
    }
  });
}

/** Stream prices into these market objects until the returned function is called. */
export function trackMarkets(markets: any[]): () => void {
  connect();
  const fresh: string[] = [];
  const mine: [string, any][] = [];
  for (const m of markets) {
    if (!m?.market_id) continue;
    const k = streamKey(m);
    let set = targets.get(k);
    if (!set) targets.set(k, (set = new Set()));
    if (set.has(m)) continue;
    set.add(m);
    mine.push([k, m]);
    const n = refs.get(k) || 0;
    refs.set(k, n + 1);
    if (n === 0) fresh.push(k);
  }
  if (fresh.length) sendIds('sub', fresh);
  return () => {
    const gone: string[] = [];
    for (const [k, m] of mine) {
      targets.get(k)?.delete(m);
      const n = (refs.get(k) || 1) - 1;
      if (n <= 0) {
        refs.delete(k);
        targets.delete(k);
        gone.push(k);
      } else refs.set(k, n);
    }
    if (gone.length) sendIds('unsub', gone);
  };
}

/** Join a market's chat room (one at a time); returns a leave function. */
export function joinChat(roomId: string, cb: (m: ChatMessage) => void): () => void {
  connect();
  room = roomId;
  send({ op: 'room', room: roomId });
  chatListeners.add(cb);
  return () => {
    chatListeners.delete(cb);
    if (room === roomId) {
      room = null;
      send({ op: 'room', room: null });
    }
  };
}

if (typeof window !== 'undefined') {
  (window as any).__janus = {
    ...((window as any).__janus || {}),
    stream: () => ({ status: streamStatus.value, lastTickAt: lastTickAt.value, tracked: refs.size }),
  };
}
