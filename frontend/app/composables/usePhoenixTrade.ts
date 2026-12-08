import {
  ComputeBudgetProgram,
  PublicKey,
  TransactionInstruction,
  TransactionMessage,
  VersionedTransaction,
  type Keypair,
} from '@solana/web3.js';
import { ref } from 'vue';
import { useJanusApi, type PhoenixBuild, type PhoenixOrderReq, type PhoenixPosition } from './useJanusApi';
import { bytesToBase64 } from './useSessionKey';

/**
 * Phoenix execution from the Shield, with no wallet pop-ups:
 *  - Tx 1, once per Shield: Phoenix register (maxPositions 32). The Shield signs and pays;
 *    Janus hands it to Phoenix, whose onboarder co-signs and sends it.
 *  - Auto-deposit: if Phoenix cross-margin is below `transfer_usd`, wrap USDC -> phUSD and
 *    deposit the shortfall into subaccount 0 first.
 *  - Tx 2, every trade: ComputeBudget + order (+ collateral move + TP/SL) in ONE transaction,
 *    so a stop loss is on-chain from the same slot the position opens.
 * Blockhash and priority fee come warm from janus-api, so building never waits on the RPC.
 */

/** Solana's hard limit for a serialized transaction. */
const MAX_TX_BYTES = 1232;

export type TradeStep =
  | 'idle'
  | 'registering'
  | 'depositing'
  | 'building'
  | 'signing'
  | 'sending'
  | 'confirming'
  | 'withdrawing'
  | 'done'
  | 'failed';

function toIx(ix: PhoenixBuild['instructions'][number]): TransactionInstruction {
  return new TransactionInstruction({
    programId: new PublicKey(ix.programId),
    keys: ix.keys.map((k) => ({ pubkey: new PublicKey(k.pubkey), isSigner: k.isSigner, isWritable: k.isWritable })),
    data: Uint8Array.from(ix.data) as any,
  });
}

/** ComputeBudget first, then Phoenix's instructions, signed by the Shield. Returns base64. */
export function compileAndSign(build: PhoenixBuild, shield: Keypair): string {
  const ixs = [
    ComputeBudgetProgram.setComputeUnitLimit({ units: build.cu_limit }),
    ComputeBudgetProgram.setComputeUnitPrice({ microLamports: build.context.cu_price_micro_lamports }),
    ...build.instructions.map(toIx),
  ];
  const msg = new TransactionMessage({
    payerKey: shield.publicKey,
    recentBlockhash: build.context.blockhash,
    instructions: ixs,
  }).compileToV0Message();
  const tx = new VersionedTransaction(msg);
  // Only the Shield's slot is filled; Phoenix adds its onboarder signature for register.
  tx.sign([shield]);
  const bytes = tx.serialize();
  if (bytes.length > MAX_TX_BYTES) throw new Error('This order is too large for one Solana transaction. Try it without TP / SL.');
  return bytesToBase64(bytes);
}

/** Turn Phoenix / RPC errors into a sentence a trader understands. */
export function tradeErrorText(e: unknown): string {
  const m = e instanceof Error ? e.message : String(e);
  if (/insufficient|0x1\b|not enough/i.test(m)) return 'Not enough funds in your Shield for this order and its fees.';
  if (/collateral|transfer must be greater/i.test(m)) return 'Your Shield has no USDC on Phoenix yet. Add funds first.';
  if (/blockhash/i.test(m)) return 'The network moved on before the order landed. Please try again.';
  if (/slippage|price/i.test(m) && /exceed|limit/i.test(m)) return 'The price moved past your limit. Nothing was filled.';
  return m.length > 160 ? `${m.slice(0, 157)}…` : m;
}

export function usePhoenixTrade() {
  const api = useJanusApi();
  const step = ref<TradeStep>('idle');
  const lastSignature = ref<string | null>(null);

  async function waitFor(signature: string, timeoutMs = 45_000) {
    const until = Date.now() + timeoutMs;
    while (Date.now() < until) {
      const s = await api.getTxStatus(signature).catch(() => null);
      if (s?.status === 'confirmed') return;
      if (s?.status === 'failed') throw new Error('The transaction failed on-chain. Nothing was traded.');
      await new Promise((r) => setTimeout(r, 1200));
    }
    throw new Error('Still waiting for Solana to confirm. Check your positions in a moment.');
  }

  /** Ensure this Shield is registered on Phoenix and holds enough cross-margin for `needUsd`. */
  async function ensureReady(shield: Keypair, needUsd: number) {
    const authority = shield.publicKey.toBase58();
    const state = await api.getPhoenixTrader(authority);
    if (!state.registered) {
      step.value = 'registering';
      const build = await api.buildPhoenixRegister(authority);
      const signed = compileAndSign(build, shield);
      const { signature } = await api.sendPhoenixRegister(authority, signed);
      await waitFor(signature);
    }
    const cross = Number(state.cross_collateral_usd || 0);
    const shortfall = needUsd - cross;
    if (shortfall > 0.005) {
      step.value = 'depositing';
      const depUsd = Math.max(0.01, Math.ceil(shortfall * 1e6) / 1e6);
      const depBuild = await api.buildPhoenixDeposit(authority, depUsd);
      const depSigned = compileAndSign(depBuild, shield);
      const { signature } = await api.sendSignedTx(depSigned);
      await waitFor(signature);
    }
  }

  /** Deposit USDC into Phoenix subaccount 0 (wrap via Ember + DepositFunds). */
  async function depositToPhoenix(shield: Keypair, amountUsd: number) {
    lastSignature.value = null;
    try {
      const authority = shield.publicKey.toBase58();
      const state = await api.getPhoenixTrader(authority);
      if (!state.registered) {
        step.value = 'registering';
        const reg = await api.buildPhoenixRegister(authority);
        const regSigned = compileAndSign(reg, shield);
        const { signature } = await api.sendPhoenixRegister(authority, regSigned);
        await waitFor(signature);
      }
      step.value = 'depositing';
      const build = await api.buildPhoenixDeposit(authority, amountUsd);
      const signed = compileAndSign(build, shield);
      const { signature } = await api.sendSignedTx(signed);
      lastSignature.value = signature;
      step.value = 'confirming';
      await waitFor(signature);
      step.value = 'done';
      return signature;
    } catch (e) {
      step.value = 'failed';
      throw new Error(tradeErrorText(e));
    }
  }

  /** Withdraw USDC from Phoenix subaccount 0 back to the Shield (instant Ember unwrap, ~0.19% Ember fee). */
  async function withdrawFromPhoenix(shield: Keypair, amountUsd: number) {
    lastSignature.value = null;
    try {
      step.value = 'withdrawing';
      const build = await api.buildPhoenixWithdraw(shield.publicKey.toBase58(), amountUsd);
      step.value = 'signing';
      const signed = compileAndSign(build, shield);
      step.value = 'sending';
      const { signature } = await api.sendSignedTx(signed);
      lastSignature.value = signature;
      step.value = 'confirming';
      await waitFor(signature);
      step.value = 'done';
      return signature;
    } catch (e) {
      step.value = 'failed';
      throw new Error(tradeErrorText(e));
    }
  }

  /** Register once + auto-deposit shortfall (if any), then the order (+ collateral + TP/SL). */
  async function placeOrder(shield: Keypair, order: Omit<PhoenixOrderReq, 'authority'>) {
    lastSignature.value = null;
    try {
      await ensureReady(shield, order.reduce_only ? 0 : Number(order.transfer_usd || 0));
      step.value = 'building';
      const build = await api.buildPhoenixOrder({ ...order, authority: shield.publicKey.toBase58() });
      step.value = 'signing';
      const signed = compileAndSign(build, shield);
      step.value = 'sending';
      const { signature } = await api.sendSignedTx(signed);
      lastSignature.value = signature;
      step.value = 'confirming';
      await waitFor(signature);
      step.value = 'done';
      return signature;
    } catch (e) {
      step.value = 'failed';
      throw new Error(tradeErrorText(e));
    }
  }

  /** Market-close an open isolated Phoenix position (reduce-only opposite side). */
  async function closePosition(shield: Keypair, pos: PhoenixPosition) {
    return placeOrder(shield, {
      symbol: pos.symbol,
      side: pos.side === 'long' ? 'short' : 'long',
      kind: 'market',
      quantity: pos.size_base,
      reduce_only: true,
      transfer_usd: 0,
    });
  }

  return {
    step,
    lastSignature,
    ensureRegistered: (s: Keypair) => ensureReady(s, 0),
    depositToPhoenix,
    withdrawFromPhoenix,
    placeOrder,
    closePosition,
  };
}
