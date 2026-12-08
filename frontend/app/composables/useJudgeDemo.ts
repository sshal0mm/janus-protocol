import {
  clearActiveSession,
  connectedLabel,
  connectedProvider,
  demoMode,
  demoPhxCrossUsd,
  demoPhxPositions,
  demoPredPositions,
  rootPubkey,
  vaultBalances,
} from './walletState';

export function useJudgeDemo() {
  async function startJudgeDemo(): Promise<string> {
    const [{ Keypair }, { useSessionKey }] = await Promise.all([
      import('@solana/web3.js'),
      import('./useSessionKey'),
    ]);
    const demoRoot = Keypair.generate();
    const demoRootPk = demoRoot.publicKey.toBase58();
    const sig = new Uint8Array(64);
    for (let i = 0; i < 64; i++) {
      sig[i] = (demoRoot.publicKey.toBytes()[i % 32]! ^ ((i * 29 + 7) & 0xff)) & 0xff;
    }
    const domain = typeof window !== 'undefined' ? window.location.host || 'janus.sshal0mm.dev' : 'janus.sshal0mm.dev';
    demoPhxPositions.value = [];
    demoPhxCrossUsd.value = 0;
    demoPredPositions.value = [];
    demoMode.value = true;
    vaultBalances.value = {
      sol: 0.05,
      usdc: 250.0,
      solLamports: 50_000_000,
      usdcMicro: 250_000_000,
    };
    const { deriveAndActivate } = useSessionKey();
    try {
      await deriveAndActivate({
        signMessage: async () => sig,
        sessionPin: 'janus-demo',
        sessionIndex: 0,
        domain,
        cluster: 'mainnet-beta',
      });
    } catch (err) {
      demoMode.value = false;
      vaultBalances.value = null;
      throw err;
    }

    connectedProvider.value = 'judge-demo';
    connectedLabel.value = 'Judge Demo ($0)';
    rootPubkey.value = demoRootPk;
    return demoRootPk;
  }

  function exitJudgeDemo() {
    clearActiveSession();
    connectedProvider.value = null;
    connectedLabel.value = null;
    rootPubkey.value = null;
  }

  function adjustDemoBalances(deltaUsdc: number, deltaSol = 0) {
    const cur = vaultBalances.value ?? { sol: 0.05, usdc: 0, solLamports: 50_000_000, usdcMicro: 0 };
    const nextUsdc = Math.max(0, Number((cur.usdc + deltaUsdc).toFixed(6)));
    const nextSol = Math.max(0, Number((cur.sol + deltaSol).toFixed(6)));
    vaultBalances.value = {
      usdc: nextUsdc,
      sol: nextSol,
      usdcMicro: Math.round(nextUsdc * 1_000_000),
      solLamports: Math.round(nextSol * 1_000_000_000),
    };
  }

  function openDemoPerp(params: {
    symbol: string;
    side: 'long' | 'short';
    quantity: number;
    entryPrice: number;
    marginUsd: number;
  }) {
    if ((vaultBalances.value?.usdc ?? 0) + 1e-6 < params.marginUsd) {
      throw new Error('Insufficient simulated USDC in your Shield.');
    }
    adjustDemoBalances(-params.marginUsd);
    const subIdx = demoPhxPositions.value.length + 1;
    const pos = {
      symbol: params.symbol,
      subaccount_index: subIdx,
      side: params.side,
      size_base: params.quantity,
      entry_price_usd: params.entryPrice,
      margin_usd: params.marginUsd,
      unrealized_pnl_usd: 0,
      is_demo: true,
    };
    demoPhxPositions.value = [...demoPhxPositions.value, pos];
    return `sim_phx_open_${Date.now().toString(36)}`;
  }

  function closeDemoPerp(pos: { symbol: string; subaccount_index: number }, markPrice?: number) {
    const idx = demoPhxPositions.value.findIndex(
      (p) => p.symbol === pos.symbol && p.subaccount_index === pos.subaccount_index,
    );
    if (idx < 0) throw new Error('Simulated Phoenix position not found.');
    const target = demoPhxPositions.value[idx]!;
    const px = markPrice && markPrice > 0 ? markPrice : target.entry_price_usd;
    const diff = target.side === 'long' ? px - target.entry_price_usd : target.entry_price_usd - px;
    const pnl = Number((diff * target.size_base).toFixed(4));
    const released = Math.max(0, Number((Number(target.margin_usd || 0) + pnl).toFixed(6)));
    demoPhxCrossUsd.value = Number((demoPhxCrossUsd.value + released).toFixed(6));
    demoPhxPositions.value = demoPhxPositions.value.filter((_, i) => i !== idx);
    return { sig: `sim_phx_close_${Date.now().toString(36)}`, released };
  }

  function moveDemoPhoenixToShield(amountUsd?: number): { sig: string; netUsd: number } {
    const amt = Math.min(demoPhxCrossUsd.value, amountUsd ?? demoPhxCrossUsd.value);
    if (amt < 0.01) throw new Error('No simulated Phoenix margin available to move.');
    const netUsd = Number((amt * 0.9981).toFixed(6));
    demoPhxCrossUsd.value = Math.max(0, Number((demoPhxCrossUsd.value - amt).toFixed(6)));
    adjustDemoBalances(netUsd);
    return { sig: `sim_ember_unwrap_${Date.now().toString(36)}`, netUsd };
  }

  function tradeDemoPrediction(params: {
    venue: string;
    eventId: string;
    marketId: string;
    title: string;
    side: 'yes' | 'no';
    action: 'buy' | 'sell';
    priceProb: number;
    amountUsd: number;
    sharesToSell?: number;
  }): { sig: string; shares: number; proceedsUsd: number } {
    const p = Math.min(0.99, Math.max(0.01, params.priceProb || 0.5));
    if (params.action === 'buy') {
      if ((vaultBalances.value?.usdc ?? 0) + 1e-6 < params.amountUsd) {
        throw new Error('Insufficient simulated USDC in your Shield.');
      }
      const shares = Number((params.amountUsd / p).toFixed(4));
      adjustDemoBalances(-params.amountUsd);
      const existing = demoPredPositions.value.find(
        (x) => x.marketId === params.marketId && x.isYes === (params.side === 'yes'),
      );
      if (existing) {
        const nextShares = Number((Number(existing.contracts || 0) + shares).toFixed(4));
        const nextVal = Math.round(nextShares * p * 1_000_000);
        existing.contracts = nextShares;
        existing.contractsMicro = Math.round(nextShares * 1_000_000);
        existing.valueUsd = nextVal;
        existing.payoutUsd = Math.round(nextShares * 1_000_000);
        demoPredPositions.value = [...demoPredPositions.value];
      } else {
        demoPredPositions.value = [
          ...demoPredPositions.value,
          {
            pubkey: `sim_pos_${params.marketId}_${params.side}`,
            venue: params.venue,
            eventId: params.eventId,
            marketId: params.marketId,
            isYes: params.side === 'yes',
            contracts: shares,
            contractsMicro: Math.round(shares * 1_000_000),
            valueUsd: Math.round(shares * p * 1_000_000),
            payoutUsd: Math.round(shares * 1_000_000),
            unrealizedPnlUsd: 0,
            marketMetadata: { title: params.title },
            is_demo: true,
          },
        ];
      }
      return { sig: `sim_pred_buy_${Date.now().toString(36)}`, shares, proceedsUsd: params.amountUsd };
    }

    const idx = demoPredPositions.value.findIndex(
      (x) => x.marketId === params.marketId && x.isYes === (params.side === 'yes'),
    );
    if (idx < 0) throw new Error('No open simulated position for this outcome.');
    const cur = demoPredPositions.value[idx]!;
    const sellCount = Math.min(Number(cur.contracts || 0), Number(params.sharesToSell || cur.contracts || 0));
    if (sellCount <= 0) throw new Error('Enter shares to sell.');
    const proceedsUsd = Number((sellCount * p).toFixed(4));
    adjustDemoBalances(proceedsUsd);
    const rem = Number((Number(cur.contracts || 0) - sellCount).toFixed(4));
    if (rem <= 0.0001) {
      demoPredPositions.value = demoPredPositions.value.filter((_, i) => i !== idx);
    } else {
      cur.contracts = rem;
      cur.contractsMicro = Math.round(rem * 1_000_000);
      cur.valueUsd = Math.round(rem * p * 1_000_000);
      cur.payoutUsd = Math.round(rem * 1_000_000);
      demoPredPositions.value = [...demoPredPositions.value];
    }
    return { sig: `sim_pred_sell_${Date.now().toString(36)}`, shares: sellCount, proceedsUsd };
  }

  return {
    demoMode,
    demoPhxPositions,
    demoPhxCrossUsd,
    demoPredPositions,
    startJudgeDemo,
    exitJudgeDemo,
    adjustDemoBalances,
    openDemoPerp,
    closeDemoPerp,
    moveDemoPhoenixToShield,
    tradeDemoPrediction,
  };
}
