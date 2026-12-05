import { onBeforeUnmount, onMounted, ref } from 'vue';

function getApiBase(): string {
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

async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const base = getApiBase();
  const res = await fetch(`${base}${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers || {}),
    },
  });
  const text = await res.text();
  let json: any = null;
  try {
    json = text ? JSON.parse(text) : {};
  } catch {
    json = { raw: text };
  }
  if (!res.ok) {
    throw new Error(json?.message || json?.error || `HTTP ${res.status}`);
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

    relayPrivacyDeposit: (is_spl: boolean, payload: Record<string, any>) =>
      apiFetch<any>('/api/privacy/relay/deposit', {
        method: 'POST',
        body: JSON.stringify({ is_spl, payload }),
      }),

    relayPrivacyWithdraw: (is_spl: boolean, payload: Record<string, any>) =>
      apiFetch<any>('/api/privacy/relay/withdraw', {
        method: 'POST',
        body: JSON.stringify({ is_spl, payload }),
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

    getAuditHistory: () => apiFetch<{ audits: any[] }>('/api/audit/history'),

    // Jupiter Perps v2/v1 + Native Jupiter Candles
    getPerpsMarkets: () => apiFetch<{ markets: any[] }>('/api/perps/markets'),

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
    getPredictionEvents: (limit = 24, venue?: string) =>
      apiFetch<{ active_venues: string[]; events: any[] }>(
        `/api/predictions/events?limit=${limit}${venue ? `&venue=${encodeURIComponent(venue)}` : ''}`,
      ),

    getPredictionOrderbook: (venue: string, marketId: string) =>
      apiFetch<any>(
        `/api/predictions/orderbook/${encodeURIComponent(venue)}/${encodeURIComponent(marketId)}`,
      ),

    getPredictionTrades: (venue: string, marketId: string) =>
      apiFetch<any>(
        `/api/predictions/trades/${encodeURIComponent(venue)}/${encodeURIComponent(marketId)}`,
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
      }),

    executePredictionOrder: (body: {
      venue: string;
      signed_transaction_base64: string;
      context?: any;
    }) =>
      apiFetch<any>('/api/predictions/execute', {
        method: 'POST',
        body: JSON.stringify(body),
      }),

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
