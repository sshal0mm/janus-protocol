import { onBeforeUnmount, onMounted, ref } from 'vue';
import { log } from './useLog';

export function getApiBase(): string {
  try {
    const cfg = useRuntimeConfig();
    if (cfg?.public?.apiBase) {
      return String(cfg.public.apiBase).replace(/\/$/, '');
    }
  } catch {
    // Running outside Nuxt setup (e.g., Vitest unit specs).
  }
  return 'http://127.0.0.1:8080';
}

/** Error from the Janus API, carrying the server's `error_id` so logs on both sides line up. */
export class ApiError extends Error {
  status: number;
  code?: string;
  errorId?: string;
  path: string;
  constructor(message: string, opts: { status: number; code?: string; errorId?: string; path: string }) {
    super(message);
    this.name = 'ApiError';
    this.status = opts.status;
    this.code = opts.code;
    this.errorId = opts.errorId;
    this.path = opts.path;
  }
}

type FetchInit = RequestInit & { timeoutMs?: number };

/** Identical GETs already in flight share one request (no duplicate work, one answer). */
const inflight = new Map<string, Promise<unknown>>();

/**
 * Every request has a deadline (default 15s), so no caller can hang forever waiting
 * on the network: a stuck request becomes a clean, logged timeout error.
 */
async function apiFetch<T>(path: string, init?: FetchInit): Promise<T> {
  const method = (init?.method || 'GET').toUpperCase();
  const url = `${getApiBase()}${path}`;
  if (method === 'GET') {
    const existing = inflight.get(url);
    if (existing) return existing as Promise<T>;
    const p = doFetch<T>(url, path, method, init).finally(() => inflight.delete(url));
    inflight.set(url, p);
    return p;
  }
  return doFetch<T>(url, path, method, init);
}

async function doFetch<T>(url: string, path: string, method: string, init?: FetchInit): Promise<T> {
  const { timeoutMs = 15_000, ...rest } = init || {};
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  const logPath = path.split('?')[0];
  let res: Response;
  try {
    res = await fetch(url, {
      ...rest,
      signal: ctrl.signal,
      headers: { 'Content-Type': 'application/json', ...(rest.headers || {}) },
    });
  } catch (err) {
    const timedOut = ctrl.signal.aborted;
    const e = new ApiError(timedOut ? `Request timed out after ${Math.round(timeoutMs / 1000)}s` : 'Network error: Janus API unreachable', {
      status: 0,
      code: timedOut ? 'timeout' : 'network',
      path: logPath!,
    });
    log.warn('api', e, { method, path: logPath, cause: String((err as Error)?.message || err) });
    throw e;
  } finally {
    clearTimeout(timer);
  }
  const text = await res.text();
  let json: any = null;
  try {
    json = text ? JSON.parse(text) : {};
  } catch {
    json = { raw: text };
  }
  if (!res.ok) {
    const e = new ApiError(json?.message || json?.error || `HTTP ${res.status}`, {
      status: res.status,
      code: json?.error,
      errorId: json?.error_id,
      path: logPath!,
    });
    (res.status >= 500 ? log.error : log.warn)('api', e, { method, path: logPath });
    throw e;
  }
  return json as T;
}

export function useJanusApi() {
  return {
    getHealth: () =>
      apiFetch<{
        status: string;
        world_enabled: boolean;
        prediction_venues: string[];
        ofac_sol_count: number;
      }>('/api/health'),

    getWalletBalances: (wallet: string) =>
      apiFetch<{
        wallet: string;
        sol_lamports: number;
        sol: number;
        usdc_micro: number;
        usdc: number;
      }>(`/api/wallet/balances?wallet=${encodeURIComponent(wallet)}`),

    getWalletSignatures: (wallet: string, limit = 10) =>
      apiFetch<{ wallet: string; signatures: string[] }>(
        `/api/wallet/signatures?wallet=${encodeURIComponent(wallet)}&limit=${limit}`,
      ),

    // Privacy Cash Engine proxy & Timing Shield
    getPrivacyTelemetry: () => apiFetch<any>('/api/privacy/telemetry'),

    scoreTimingShield: (body: {
      asset: 'sol' | 'usdc';
      deposit_next_index: number;
      current_next_index: number;
      seconds_waited: number;
      bucket_usdc_micro: number;
      allow_custom?: boolean;
    }) =>
      apiFetch<any>('/api/privacy/timing-shield', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    getPrivacyUtxosRange: (start: number, end: number, token?: 'sol' | 'usdc') =>
      apiFetch<any>(
        `/api/privacy/utxos/range?start=${start}&end=${end}${token && token !== 'sol' ? `&token=${encodeURIComponent(token)}` : ''}`,
      ),

    postPrivacyUtxosIndices: (encrypted_outputs: string[], token?: 'sol' | 'usdc') =>
      apiFetch<any>('/api/privacy/utxos/indices', {
        method: 'POST',
        body: JSON.stringify({ encrypted_outputs, token }),
      }),

    getPrivacyMerkleProof: (commitments: string, token?: 'sol' | 'usdc') =>
      apiFetch<any>(
        `/api/privacy/merkle/proof?commitments=${encodeURIComponent(commitments)}${token && token !== 'sol' ? `&token=${encodeURIComponent(token)}` : ''}`,
      ),

    getPrivacyAlt: () => apiFetch<{ address: string; data_base64: string }>('/api/privacy/alt'),

    checkPrivacyUtxoIndexed: (encryptedHex: string, token = 'usdc') =>
      apiFetch<{ exists?: boolean }>(
        `/api/privacy/utxos/check/${encodeURIComponent(encryptedHex)}?token=${encodeURIComponent(token)}`,
      ),

    checkPrivacyNullifiers: (pdas: string[]) =>
      apiFetch<{ spent: boolean[] }>('/api/privacy/nullifiers/check', {
        method: 'POST',
        body: JSON.stringify({ pdas }),
      }),

    relayPrivacyDeposit: (is_spl: boolean, payload: Record<string, any>) =>
      apiFetch<any>('/api/privacy/relay/deposit', {
        method: 'POST',
        body: JSON.stringify({ is_spl, payload }),
        timeoutMs: 75_000,
      }),

    relayPrivacyWithdraw: (is_spl: boolean, payload: Record<string, any>) =>
      apiFetch<any>('/api/privacy/relay/withdraw', {
        method: 'POST',
        body: JSON.stringify({ is_spl, payload }),
        timeoutMs: 75_000,
      }),

    // Gasless USDC -> SOL gas swap via Jupiter Ultra v1
    buildGasSwapOrder: (taker_pubkey: string, amount_usdc_micro: number) =>
      apiFetch<GasSwapOrderRes>('/api/shield/gas-swap/order', {
        method: 'POST',
        body: JSON.stringify({ taker_pubkey, amount_usdc_micro }),
        timeoutMs: 15_000,
      }),

    executeGasSwap: (signed_transaction_base64: string, request_id: string) =>
      apiFetch<GasSwapExecuteRes>('/api/shield/gas-swap/execute', {
        method: 'POST',
        body: JSON.stringify({ signed_transaction_base64, request_id }),
        timeoutMs: 45_000,
      }),

    // Compliance & 6-Vector Forensic Auditor
    screenWallet: (wallet: string, owner?: string) =>
      apiFetch<any>('/api/compliance/screen', {
        method: 'POST',
        body: JSON.stringify({ wallet, owner }),
      }),

    syncOfac: () => apiFetch<any>('/api/compliance/sync-ofac', { method: 'POST' }),

    checkExitPolicy: (root_wallet: string, recipient: string) =>
      apiFetch<{ allowed: boolean; error?: string }>('/api/compliance/exit-check', {
        method: 'POST',
        body: JSON.stringify({ root_wallet, recipient }),
      }),

    auditUnlinkability: (root_wallet: string, session_wallet: string, max_hops = 3) =>
      apiFetch<any>('/api/audit/unlinkability', {
        method: 'POST',
        body: JSON.stringify({ root_wallet, session_wallet, max_hops }),
      }),

    // Jupiter Perps v2/v1 + Native Jupiter Candles
    getPerpsMarkets: () => apiFetch<{ markets: any[] }>('/api/perps/markets'),

    // Phoenix Perpetuals: every call goes through janus-api, never browser -> Phoenix.
    getPhoenixMarkets: () => apiFetch<{ venue: string; markets: any[]; fetched_at_ms: number }>('/api/phoenix/markets'),
    getPhoenixSparks: (symbols: string[]) =>
      apiFetch<Record<string, number[]>>(`/api/phoenix/sparks?symbols=${encodeURIComponent(symbols.join(','))}`),
    getPhoenixCandles: (symbol: string, interval = '15m', limit = 140) =>
      apiFetch<{
        asset: string;
        interval: string;
        source: string;
        candles: { time: number; open: number; high: number; low: number; close: number; volume: number }[];
      }>(`/api/phoenix/candles?symbol=${encodeURIComponent(symbol)}&interval=${encodeURIComponent(interval)}&limit=${limit}`),
    getPhoenixOrderbook: (symbol: string) =>
      apiFetch<{ symbol: string; bids: [number, number][]; asks: [number, number][]; mid: number | null; spread: number | null }>(
        `/api/phoenix/orderbook?symbol=${encodeURIComponent(symbol)}`,
      ),
    /** `limit` recent fills are scanned server-side; only the `top` largest are sent back. */
    getPhoenixFills: (symbol: string, limit = 100, top?: number) =>
      apiFetch<{ symbol: string; fills: { side: 'long' | 'short'; size: number; notional_usd: number; price: number; time: string; signature: string }[] }>(
        `/api/phoenix/fills?symbol=${encodeURIComponent(symbol)}&limit=${limit}${top ? `&top=${top}` : ''}`,
      ),

    getPerpsCandles: (asset: string, interval = '15m', limit = 140) =>
      apiFetch<{
        asset: string;
        interval: string;
        source: string;
        candles: { time: number; open: number; high: number; low: number; close: number; volume: number }[];
      }>(`/api/perps/candles?asset=${encodeURIComponent(asset)}&interval=${encodeURIComponent(interval)}&limit=${limit}`),

    getPerpsPositions: (wallet: string) =>
      apiFetch<any>(`/api/perps/positions?wallet=${encodeURIComponent(wallet)}`),

    getPerpsLimitOrders: (wallet: string) =>
      apiFetch<any>(`/api/perps/orders/limit?wallet=${encodeURIComponent(wallet)}`),

    getPerpsTrades: (wallet: string) =>
      apiFetch<any>(`/api/perps/trades?wallet=${encodeURIComponent(wallet)}`),

    sizePerpsTicket: (body: {
      asset: string;
      side: 'long' | 'short';
      max_loss_budget_micro: number;
      stop_loss_price_micro: number;
      max_allowed_leverage_x: number;
    }) =>
      apiFetch<any>('/api/perps/size', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    buildPerpsIncrease: (body: {
      asset: string;
      inputToken: string;
      inputTokenAmount?: string;
      side: string;
      maxSlippageBps: string;
      leverage?: string;
      sizeUsdDelta?: string;
      walletAddress: string;
      tpsl?: { receiveToken: string; triggerPrice: string; requestType: string }[];
    }) =>
      apiFetch<any>('/api/perps/increase', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    buildPerpsLimitOrder: (body: {
      asset: string;
      inputToken: string;
      inputTokenAmount?: string;
      side: string;
      triggerPrice: string;
      leverage?: string;
      sizeUsdDelta?: string;
      walletAddress: string;
    }) =>
      apiFetch<any>('/api/perps/orders/limit', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    buildPerpsDecrease: (body: {
      positionPubkey: string;
      receiveToken: string;
      sizeUsdDelta?: string;
      entirePosition?: boolean;
      maxSlippageBps: string;
    }) =>
      apiFetch<any>('/api/perps/decrease', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    buildPerpsCloseAll: (wallet_address: string) =>
      apiFetch<{ serializedTxs: { serializedTxBase64: string; positionPubkey?: string }[]; txMetadata: any }>(
        '/api/perps/close-all',
        {
          method: 'POST',
          body: JSON.stringify({ wallet_address }),
        },
      ),

    createPerpsTpsl: (body: {
      walletAddress: string;
      positionPubkey: string;
      tpsl: {
        receiveToken: string;
        triggerPrice: string;
        requestType: 'tp' | 'sl';
        entirePosition: boolean;
        sizeUsdDelta?: string;
      }[];
    }) =>
      apiFetch<any>('/api/perps/tpsl', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    patchPerpsTpsl: (body: { positionRequestPubkey: string; triggerPrice: string }) =>
      apiFetch<any>('/api/perps/tpsl', {
        method: 'PATCH',
        body: JSON.stringify(body),
      }),

    deletePerpsTpsl: (position_request_pubkey: string) =>
      apiFetch<any>('/api/perps/tpsl', {
        method: 'DELETE',
        body: JSON.stringify({ position_request_pubkey }),
      }),

    executePerpsTx: (action: string, serializedTxBase64: string) =>
      apiFetch<{ action: string; txid: string }>('/api/perps/execute', {
        method: 'POST',
        body: JSON.stringify({ action, serializedTxBase64 }),
      }),

    // Pluggable Predictions (Jupiter Prediction + World)
    /** One page of a home-feed tab, merged across venues, each event trimmed to `markets` outcomes. */
    getPredictionFeed: (q: { section: string; category?: string; start?: number; limit?: number; markets?: number }) =>
      apiFetch<{ section: string; next_start: number; has_more: boolean; events: any[] }>(
        `/api/predictions/feed?section=${encodeURIComponent(q.section)}${q.category ? `&category=${encodeURIComponent(q.category)}` : ''}&start=${q.start ?? 0}&limit=${q.limit ?? 40}&markets=${q.markets ?? 4}`,
      ),
    getPredictionEvents: (limit = 24, venue?: string) =>
      apiFetch<{ active_venues: string[]; events: any[] }>(
        `/api/predictions/events?limit=${limit}${venue ? `&venue=${encodeURIComponent(venue)}` : ''}`,
      ),

    getPredictionEvent: (eventId: string, venue?: string) =>
      apiFetch<{ event: any }>(
        `/api/predictions/events/${encodeURIComponent(eventId)}${venue ? `?venue=${encodeURIComponent(venue)}` : ''}`,
      ),

    getPredictionOrderbook: (venue: string, marketId: string) =>
      apiFetch<any>(
        `/api/predictions/orderbook/${encodeURIComponent(venue)}/${encodeURIComponent(marketId)}`,
      ),

    getPredictionTrades: (venue: string, marketId: string) =>
      apiFetch<any>(
        `/api/predictions/trades/${encodeURIComponent(venue)}/${encodeURIComponent(marketId)}`,
      ),

    /** Full-text market search across every enabled venue (Jupiter native search + World). */
    searchPredictionEvents: (q: string, limit = 12) =>
      apiFetch<{ query: string; events: any[] }>(
        `/api/predictions/search?q=${encodeURIComponent(q)}&limit=${limit}`,
      ),

    /** Probability history `[[unix_ts, pct 0–100], ...]` (~7 days on Jupiter). */
    getPredictionHistory: (venue: string, marketId: string, points = 240) =>
      apiFetch<{ market_id: string; points: [number, number][] }>(
        `/api/predictions/history/${encodeURIComponent(venue)}/${encodeURIComponent(marketId)}?points=${points}`,
      ),

    getRelatedPredictionEvents: (venue: string, eventId: string, category?: string) =>
      apiFetch<{ events: any[] }>(
        `/api/predictions/related/${encodeURIComponent(venue)}/${encodeURIComponent(eventId)}${
          category ? `?category=${encodeURIComponent(category)}` : ''
        }`,
      ),

    getPredictionPositions: (ownerPubkey: string, venue = 'jupiter_prediction') =>
      apiFetch<any>(
        `/api/predictions/positions?venue=${encodeURIComponent(venue)}&owner_pubkey=${encodeURIComponent(ownerPubkey)}`,
      ),

    buildPredictionOrder: (body: {
      venue: string;
      owner_pubkey: string;
      market_id: string;
      position_pubkey?: string;
      is_yes: boolean;
      is_buy: boolean;
      deposit_amount_micro: number;
      contracts_micro?: number;
      output_mint?: string;
      input_mint?: string;
    }) =>
      apiFetch<any>('/api/predictions/order', {
        method: 'POST',
        body: JSON.stringify(body),
        timeoutMs: 30_000,
      }),

    executePredictionOrder: (body: {
      venue: string;
      signed_transaction_base64: string;
      context?: any;
    }) =>
      apiFetch<any>('/api/predictions/execute', {
        method: 'POST',
        body: JSON.stringify(body),
        timeoutMs: 45_000,
      }),

    /** Venue quote before committing (World). Jupiter answers 501 and the UI estimates instead. */
    getPredictionQuote: (venue: string, inputMint: string, outputMint: string, amountMicro: number) =>
      apiFetch<{ out_amount: number | null; min_out_amount: number | null; price_impact_pct: number | null; slippage_bps: number | null; quoted_at: number }>(
        `/api/predictions/quote?venue=${encodeURIComponent(venue)}&input_mint=${encodeURIComponent(inputMint)}&output_mint=${encodeURIComponent(outputMint)}&amount=${Math.round(amountMicro)}`,
        { timeoutMs: 8_000 },
      ),

    getComments: (room: string) =>
      apiFetch<{ room: string; total: number; comments: { room: string; id: number; handle: string; body: string; ts: number }[] }>(
        `/api/comments/${encodeURIComponent(room)}`,
      ),
    postComment: (body: { room: string; body: string; author_pubkey: string; signed_at_ms: number; signature: string }) =>
      apiFetch<{ comment: { id: number; handle: string; body: string; ts: number; room: string } }>('/api/comments', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    // ---- Phoenix execution (instructions built server-side; the Shield signs in the browser) ----
    getExecContext: () =>
      apiFetch<{ blockhash: string; last_valid_block_height: number; cu_price_micro_lamports: number }>('/api/exec/context'),
    getPhoenixTrader: (authority: string) =>
      apiFetch<{
        registered: boolean;
        state: string;
        cross_collateral_usd?: number;
        total_collateral_usd?: number;
        positions?: PhoenixPosition[];
      }>(`/api/phoenix/trader/${encodeURIComponent(authority)}`),
    buildPhoenixRegister: (authority: string) =>
      apiFetch<PhoenixBuild>('/api/phoenix/register/build', { method: 'POST', body: JSON.stringify({ authority }) }),
    sendPhoenixRegister: (authority: string, transaction: string) =>
      apiFetch<{ signature: string }>('/api/phoenix/register/send', {
        method: 'POST',
        body: JSON.stringify({ authority, transaction }),
        timeoutMs: 30_000,
      }),
    buildPhoenixDeposit: (authority: string, amount_usd: number) =>
      apiFetch<PhoenixBuild>('/api/phoenix/deposit/build', {
        method: 'POST',
        body: JSON.stringify({ authority, amount_usd }),
      }),
    buildPhoenixWithdraw: (authority: string, amount_usd: number) =>
      apiFetch<PhoenixBuild>('/api/phoenix/withdraw/build', {
        method: 'POST',
        body: JSON.stringify({ authority, amount_usd }),
      }),
    buildPhoenixOrder: (body: PhoenixOrderReq) =>
      apiFetch<PhoenixBuild>('/api/phoenix/order/build', { method: 'POST', body: JSON.stringify(body) }),
    sendSignedTx: (transaction: string) =>
      apiFetch<{ signature: string }>('/api/exec/send', { method: 'POST', body: JSON.stringify({ transaction }), timeoutMs: 30_000 }),

    /** On-chain status of a submitted signature: pending | confirmed | failed. */
    getTxStatus: (signature: string) =>
      apiFetch<{ status: 'pending' | 'confirmed' | 'failed'; slot?: number }>(`/api/tx/status/${encodeURIComponent(signature)}`, { timeoutMs: 10_000 }),

    closePredictionPosition: (body: {
      venue: string;
      owner_pubkey: string;
      position_pubkey: string;
      amount_micro?: number;
    }) =>
      apiFetch<any>('/api/predictions/close', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    claimPredictionPayout: (body: {
      venue: string;
      owner_pubkey: string;
      position_pubkey: string;
    }) =>
      apiFetch<any>('/api/predictions/claim', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

    // Viewing Key attestation verifier
    verifyViewingKeyEnvelope: (envelope: any, expected_attestor?: string) =>
      apiFetch<any>('/api/viewing-key/verify', {
        method: 'POST',
        body: JSON.stringify({ envelope, expected_attestor }),
      }),
  };
}

export function usePriceStream() {
  const latest = ref<{ timestamp_unix: number; sol: any; btc: any; eth: any } | null>(null);
  const wsConnected = ref(false);
  let ws: WebSocket | null = null;
  let retryTimer: ReturnType<typeof setTimeout> | null = null;

  function connect() {
    if (typeof window === 'undefined') return;
    const base = getApiBase().replace(/^http/, 'ws');
    try {
      ws = new WebSocket(`${base}/api/ws/prices`);
      ws.onopen = () => {
        wsConnected.value = true;
      };
      ws.onmessage = (ev) => {
        try {
          latest.value = JSON.parse(String(ev.data));
        } catch {
          // Ignore malformed frame.
        }
      };
      ws.onclose = () => {
        wsConnected.value = false;
        retryTimer = setTimeout(connect, 3000);
      };
      ws.onerror = () => {
        wsConnected.value = false;
      };
    } catch {
      wsConnected.value = false;
    }
  }

  onMounted(connect);
  onBeforeUnmount(() => {
    if (retryTimer) clearTimeout(retryTimer);
    ws?.close();
  });

  return { latest, wsConnected };
}

export interface PhoenixIx {
  programId: string;
  keys: { pubkey: string; isSigner: boolean; isWritable: boolean }[];
  data: number[];
}
export interface PhoenixBuild {
  instructions: PhoenixIx[];
  cu_limit: number;
  context: { blockhash: string; last_valid_block_height: number; cu_price_micro_lamports: number };
}
export interface PhoenixPosition {
  venue: 'phoenix';
  symbol: string;
  logo?: string | null;
  subaccount_index: number;
  is_isolated: boolean;
  side: 'long' | 'short';
  base_lots: number;
  size_base: number;
  entry_price_usd: number | null;
  mark_price_usd: number | null;
  notional_usd: number | null;
  unrealized_pnl_usd: number | null;
  collateral_usd: number;
  stop_loss_triggers?: any[];
  take_profit_triggers?: any[];
}
export interface PhoenixOrderReq {
  authority: string;
  symbol: string;
  side: 'long' | 'short';
  kind: 'market' | 'limit';
  quantity: number;
  price?: number | null;
  post_only?: boolean;
  reduce_only?: boolean;
  transfer_usd?: number;
  take_profit?: number | null;
  stop_loss?: number | null;
}
export interface GasSwapOrderRes {
  request_id: string;
  transaction_base64: string;
  in_amount_micro: number;
  out_lamports: number;
  out_sol: number;
  gasless: boolean;
  router: string;
  fee_bps: number;
  in_usd: number;
  out_usd: number;
}
export interface GasSwapExecuteRes {
  signature: string;
  status: string;
  slot?: number;
  output_amount_result?: string;
}
