import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, '..');
const require = createRequire(path.join(rootDir, 'frontend', 'package.json'));

const {
  ComputeBudgetProgram,
  Keypair,
  PublicKey,
  SystemProgram,
  TransactionInstruction,
  TransactionMessage,
  VersionedTransaction,
} = require('@solana/web3.js');
const {
  createAssociatedTokenAccountIdempotentInstruction,
  createTransferInstruction,
  getAssociatedTokenAddressSync,
} = require('@solana/spl-token');

const API_BASE = process.env.API_BASE || 'http://127.0.0.1:8080';
const PHOENIX_PROGRAM = 'EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih';
const EMBER_PROGRAM = 'EMBERpYNE6ehWmXymZZS2skiFmCa9V5dp14e1iduM5qy';
const JANUS_GUARD_PROGRAM = 'JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf';
const SYSVAR_INSTRUCTIONS = 'Sysvar1nstructions1111111111111111111111111';
const USDC_MINT = 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v';
const ATA_PROGRAM = 'ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL';
const DEMO_ROOT = 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa';
const DEMO_SHIELD = '2yJpvykzisFt2FbVPX54KSxwPswwgVytZhmBV6xrqAu1';
const OFAC_SDN_SOL = '42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi';
const MAX_TX_BYTES = 1232;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function loadEnv(envPath) {
  const env = {};
  const raw = fs.readFileSync(envPath, 'utf8');
  for (const line of raw.split('\n')) {
    const t = line.trim();
    if (!t || t.startsWith('#')) continue;
    const eq = t.indexOf('=');
    if (eq === -1) continue;
    env[t.slice(0, eq).trim()] = t.slice(eq + 1).trim();
  }
  return env;
}

function redact(addr) {
  if (!addr || addr.length < 10) return addr || '';
  return `${addr.slice(0, 4)}…${addr.slice(-4)}`;
}

function sanitizeMsg(msg) {
  return String(msg || '').replace(/\b[1-9A-HJ-NP-Za-km-z]{32,44}\b/g, (m) => redact(m));
}

async function apiJson(route, opts = {}) {
  const res = await fetch(`${API_BASE}${route}`, {
    ...opts,
    headers: { 'Content-Type': 'application/json', ...(opts.headers || {}) },
  });
  const text = await res.text();
  let json;
  try {
    json = text ? JSON.parse(text) : {};
  } catch {
    json = { raw: text };
  }
  return { status: res.status, ok: res.ok, json };
}

async function rpcCall(rpcUrl, method, params) {
  const res = await fetch(rpcUrl, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'User-Agent': 'janus-sim/1.0' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  const json = await res.json();
  if (!res.ok || json.error) {
    throw new Error(`RPC ${method} failed: ${sanitizeMsg(JSON.stringify(json.error || res.status))}`);
  }
  return json.result;
}

function toIx(ix) {
  return new TransactionInstruction({
    programId: new PublicKey(ix.programId),
    keys: ix.keys.map((k) => ({
      pubkey: new PublicKey(k.pubkey),
      isSigner: Boolean(k.isSigner),
      isWritable: Boolean(k.isWritable),
    })),
    data: Buffer.from(ix.data),
  });
}

function compileRawV0(payerStr, blockhash, rawIxs, cuLimit, cuPrice) {
  const ixs = [
    ComputeBudgetProgram.setComputeUnitLimit({ units: cuLimit }),
    ComputeBudgetProgram.setComputeUnitPrice({ microLamports: cuPrice }),
    ...rawIxs,
  ];
  const msg = new TransactionMessage({
    payerKey: new PublicKey(payerStr),
    recentBlockhash: blockhash,
    instructions: ixs,
  }).compileToV0Message();
  const tx = new VersionedTransaction(msg);
  return Buffer.from(tx.serialize());
}

async function simulateBase64(rpcUrl, b64) {
  const bytes = Buffer.from(b64, 'base64').length;
  const r = await rpcCall(rpcUrl, 'simulateTransaction', [
    b64,
    {
      encoding: 'base64',
      sigVerify: false,
      replaceRecentBlockhash: true,
      commitment: 'confirmed',
    },
  ]);
  const v = r?.value || r;
  return {
    ok: v?.err === null,
    err: v?.err ?? null,
    unitsConsumed: v?.unitsConsumed ?? null,
    bytes,
    fitsLimit: bytes <= MAX_TX_BYTES,
    logs: Array.isArray(v?.logs) ? v.logs.map(sanitizeMsg) : [],
  };
}

async function simulateV0(rpcUrl, payerStr, blockhash, rawIxs, cuLimit, cuPrice) {
  const buf = compileRawV0(payerStr, blockhash, rawIxs, cuLimit, cuPrice);
  const sim = await simulateBase64(rpcUrl, buf.toString('base64'));
  return { ...sim, bytes: buf.length, fitsLimit: buf.length <= MAX_TX_BYTES };
}

function pickKeyLogs(logs) {
  return logs.filter(
    (l) =>
      /Program log:|failed|error|Success|Trader|Deposit|Withdraw|Wrap|Unwrap|Place|Transfer|Burn/i.test(l) &&
      !/^Program \S+ consumed/.test(l),
  );
}

async function findFreshStandIn(rpcUrl) {
  for (const page of [1, 2]) {
    const res = await rpcCall(rpcUrl, 'getTokenAccounts', {
      mint: USDC_MINT,
      limit: 50,
      page,
    });
    const list = (res?.token_accounts || []).filter((a) => Number(a.amount || 0) >= 50_000_000);
    if (!list.length) continue;

    const seen = new Set();
    const owners = [];
    for (const a of list) {
      if (!a.owner || seen.has(a.owner)) continue;
      seen.add(a.owner);
      owners.push(a.owner);
    }
    const acctRes = await rpcCall(rpcUrl, 'getMultipleAccounts', [owners, { encoding: 'base64' }]);
    const infos = acctRes?.value || [];

    const funded = [];
    for (let i = 0; i < owners.length; i++) {
      const info = infos[i];
      if (
        info &&
        info.owner === '11111111111111111111111111111111' &&
        Number(info.lamports || 0) >= 250_000_000
      ) {
        funded.push(owners[i]);
      }
    }

    for (const owner of funded.slice(0, 20)) {
      const tr = await apiJson(`/api/phoenix/trader/${encodeURIComponent(owner)}`);
      if (tr.ok && !tr.json.registered) {
        return { freshStandIn: owner, page };
      }
    }
  }
  throw new Error('No suitable unregistered EOA USDC (>=50) + SOL (>=0.25) stand-in wallet found');
}

async function findRegisteredPhoenixTraders(rpcUrl) {
  const [emberSigs, phxSigs] = await Promise.all([
    rpcCall(rpcUrl, 'getSignaturesForAddress', [EMBER_PROGRAM, { limit: 150 }]),
    rpcCall(rpcUrl, 'getSignaturesForAddress', [PHOENIX_PROGRAM, { limit: 40 }]),
  ]);
  const okSigs = [
    ...(emberSigs || []).filter((s) => s.err === null).map((s) => s.signature),
    ...(phxSigs || []).filter((s) => s.err === null).map((s) => s.signature),
  ];
  const seenPayers = new Set();
  const retailClean = [];
  const retailDeposit = [];
  const retailLowPos = [];

  for (const sig of okSigs) {
    if (retailClean.length >= 3) break;
    const tx = await rpcCall(rpcUrl, 'getTransaction', [
      sig,
      { encoding: 'jsonParsed', maxSupportedTransactionVersion: 1 },
    ]);
    const keys = tx?.transaction?.message?.accountKeys || [];
    const k0 = keys[0];
    const payer = typeof k0 === 'string' ? k0 : k0?.pubkey;
    if (!payer || seenPayers.has(payer)) continue;
    seenPayers.add(payer);

    const [tr, bal] = await Promise.all([
      apiJson(`/api/phoenix/trader/${encodeURIComponent(payer)}`),
      apiJson(`/api/wallet/balances?wallet=${encodeURIComponent(payer)}`),
    ]);
    if (!tr.ok || !tr.json?.registered) continue;
    const rawSubaccounts = tr.json.raw?.subaccounts || [];
    const subCount = rawSubaccounts.length;
    const openPosCount = Array.isArray(tr.json.positions) ? tr.json.positions.length : 0;
    if (subCount > 6 || openPosCount > 4) continue;
    const isSpline = rawSubaccounts.some(
      (s) => Array.isArray(s?.splines) && s.splines.length > 0,
    );
    const cross = Number(tr.json.cross_collateral_usd || 0);
    const sol = Number(bal.json?.sol || 0);
    const usdc = Number(bal.json?.usdc || 0);
    if (sol < 0.05) continue;

    const crossSymbols = new Set();
    for (const sub of rawSubaccounts) {
      if (Number(sub?.subaccountIndex ?? -1) !== 0) continue;
      for (const p of sub.positions || []) {
        if (p?.symbol) crossSymbols.add(String(p.symbol).toUpperCase());
      }
      for (const sym of Object.keys(sub.margin?.positions || {})) {
        if (sym) crossSymbols.add(String(sym).toUpperCase());
      }
    }

    const entry = { authority: payer, crossCollateralUsd: cross, crossSymbols, sol, usdc, isSpline, needsDeposit: cross < 15 };
    if (!isSpline && subCount <= 2 && openPosCount === 0 && cross >= 15) {
      retailClean.push(entry);
    } else if (!isSpline && subCount <= 2 && openPosCount === 0 && usdc >= 25) {
      retailDeposit.push(entry);
    } else if (!isSpline && (cross >= 15 || usdc >= 25)) {
      retailLowPos.push(entry);
    }
    if (seenPayers.size >= 80 && retailClean.length + retailDeposit.length >= 4) break;
  }
  const combined = [...retailClean, ...retailDeposit, ...retailLowPos].slice(0, 8);
  if (combined.length) return combined;
  throw new Error('No qualifying registered Phoenix traders found across Ember/Phoenix signatures');
}

function dedupeAtaCreates(ixValues) {
  const seenAtas = new Set();
  const out = [];
  for (const ix of ixValues) {
    if (ix.programId === ATA_PROGRAM && Array.isArray(ix.keys) && ix.keys[1]?.pubkey) {
      const ataKey = ix.keys[1].pubkey;
      if (seenAtas.has(ataKey)) continue;
      seenAtas.add(ataKey);
    }
    out.push(ix);
  }
  return out;
}

async function runPhoenixSuite(rpcUrl, freshStandIn, regTraders) {
  const marketsRes = await apiJson('/api/phoenix/markets');
  const allMarkets = marketsRes.json?.markets || [];
  const preferred = ['SOL', 'ETH', 'BTC', 'SUI', 'AVAX', 'LINK', 'DOGE', 'NVDA'];

  const sizes = {};
  let simA1Report = { ok: false };
  try {
    const [regRes, depRes, wdrFreshRes] = await Promise.all([
      apiJson('/api/phoenix/register/build', {
        method: 'POST',
        body: JSON.stringify({ authority: freshStandIn }),
      }),
      apiJson('/api/phoenix/deposit/build', {
        method: 'POST',
        body: JSON.stringify({ authority: freshStandIn, amount_usd: 20 }),
      }),
      apiJson('/api/phoenix/withdraw/build', {
        method: 'POST',
        body: JSON.stringify({ authority: freshStandIn, amount_usd: 10 }),
      }),
    ]);
    for (const [label, r] of [
      ['register/build', regRes],
      ['deposit/build(fresh)', depRes],
      ['withdraw/build(fresh)', wdrFreshRes],
    ]) {
      if (!r.ok || !Array.isArray(r.json?.instructions)) {
        throw new Error(`Phoenix ${label} failed (${r.status}): ${sanitizeMsg(JSON.stringify(r.json))}`);
      }
    }

    const bh = regRes.json.context.blockhash;
    const cuPrice = regRes.json.context.cu_price_micro_lamports || 50_000;
    sizes.register = compileRawV0(freshStandIn, bh, regRes.json.instructions.map(toIx), regRes.json.cu_limit, cuPrice).length;
    sizes.deposit = compileRawV0(freshStandIn, bh, depRes.json.instructions.map(toIx), depRes.json.cu_limit, cuPrice).length;
    sizes.withdraw_fresh = compileRawV0(freshStandIn, bh, wdrFreshRes.json.instructions.map(toIx), wdrFreshRes.json.cu_limit, cuPrice).length;

    const rawA1 = [...regRes.json.instructions, ...depRes.json.instructions, ...wdrFreshRes.json.instructions];
    const bytesA1Raw = compileRawV0(freshStandIn, bh, rawA1.map(toIx), 500_000, cuPrice).length;
    let a1Ixs = rawA1;
    let a1Deduped = false;
    if (bytesA1Raw > MAX_TX_BYTES) {
      a1Ixs = dedupeAtaCreates(rawA1);
      a1Deduped = true;
    }
    const bytesA1Final = compileRawV0(freshStandIn, bh, a1Ixs.map(toIx), 500_000, cuPrice).length;
    let simA1;
    let simA1b = null;
    if (bytesA1Final <= MAX_TX_BYTES) {
      simA1 = await simulateV0(rpcUrl, freshStandIn, bh, a1Ixs.map(toIx), 500_000, cuPrice);
    } else {
      simA1 = { ok: false, err: `exceeds_${MAX_TX_BYTES}_bytes`, bytes: bytesA1Final, fitsLimit: false, unitsConsumed: null, logs: [] };
    }
    if (!simA1.ok) {
      const regDep = [...regRes.json.instructions, ...depRes.json.instructions].map(toIx);
      const r1b = await simulateV0(rpcUrl, freshStandIn, bh, regDep, 350_000, cuPrice);
      simA1b = { ok: r1b.ok, err: r1b.err, unitsConsumed: r1b.unitsConsumed, bytes: r1b.bytes, keyLogs: pickKeyLogs(r1b.logs) };
    }
    simA1Report = {
      deduped_ata_creates: a1Deduped,
      raw_bytes_before_dedupe: bytesA1Raw,
      ok: simA1.ok,
      err: simA1.err,
      unitsConsumed: simA1.unitsConsumed,
      bytes: simA1.bytes,
      fitsLimit: simA1.fitsLimit,
      keyLogs: pickKeyLogs(simA1.logs).slice(0, 14),
      fallback_register_deposit_only: simA1b,
    };
  } catch (err) {
    simA1Report = { ok: false, error: sanitizeMsg(err?.message || err) };
  }

  let bestMeta = { sym: null, mark: null, qty: null, tp: null, sl: null, trader: null, crossCollateralUsd: null };
  let simA2Report = { ok: false };
  let simA3Report = { ok: false };
  let simA4Report = { ok: false };
  const candidateNotes = [];

  for (const regTrader of regTraders) {
    let targetMkt = null;
    for (const s of preferred) {
      const m = allMarkets.find(
        (x) => x.symbol === s && Number(x.mark_price) > 0 && !regTrader.crossSymbols.has(s),
      );
      if (m) {
        targetMkt = m;
        break;
      }
    }
    if (!targetMkt) {
      targetMkt = allMarkets.find(
        (m) => Number(m.mark_price) > 0 && !regTrader.crossSymbols.has(String(m.symbol || '').toUpperCase()),
      );
    }
    if (!targetMkt?.mark_price) continue;

    const sym = targetMkt.symbol;
    const mark = Number(targetMkt.mark_price);
    const dec = Math.min(6, Math.max(0, Number(targetMkt.base_lots_decimals ?? 2)));
    const minLot = 1 / 10 ** dec;
    const qty = Math.max(minLot, Number((10 / mark).toFixed(dec)));
    const priceDec = mark >= 100 ? 2 : mark >= 1 ? 3 : 4;
    const tp = Number((mark * 1.15).toFixed(priceDec));
    const sl = Number((mark * 0.90).toFixed(priceDec));

    const trader = regTrader.authority;
    let preDepIxs = [];
    if (regTrader.needsDeposit) {
      const depRegRes = await apiJson('/api/phoenix/deposit/build', {
        method: 'POST',
        body: JSON.stringify({ authority: trader, amount_usd: 20 }),
      });
      if (depRegRes.ok && Array.isArray(depRegRes.json?.instructions)) {
        preDepIxs = depRegRes.json.instructions;
      }
      await sleep(500);
    }

    const runRegisteredCase = async (label, route, body, fallbackCu) => {
      try {
        let r = await apiJson(route, { method: 'POST', body: JSON.stringify(body) });
        if (!r.ok && JSON.stringify(r.json).includes('rate_limited')) {
          await sleep(1200);
          r = await apiJson(route, { method: 'POST', body: JSON.stringify(body) });
        }
        if (!r.ok || !Array.isArray(r.json?.instructions)) {
          return { ok: false, error: `${label} build failed (${r.status}): ${sanitizeMsg(JSON.stringify(r.json))}` };
        }
        const cuPrice = r.json.context?.cu_price_micro_lamports || 50_000;
        const standaloneBytes = compileRawV0(trader, r.json.context.blockhash, r.json.instructions.map(toIx), r.json.cu_limit, cuPrice).length;
        sizes[label] = standaloneBytes;
        const ixs = [...preDepIxs, ...r.json.instructions].map(toIx);
        const sim = await simulateV0(
          rpcUrl,
          trader,
          r.json.context.blockhash,
          ixs,
          regTrader.needsDeposit ? fallbackCu : r.json.cu_limit,
          cuPrice,
        );
        const out = {
          prepended_deposit: regTrader.needsDeposit,
          ok: sim.ok,
          err: sim.err,
          unitsConsumed: sim.unitsConsumed,
          bytes: sim.bytes,
          fitsLimit: sim.fitsLimit,
          keyLogs: pickKeyLogs(sim.logs).slice(0, 14),
        };
        if (!sim.ok) {
          out.tailLogs = sim.logs.slice(-15);
        }
        return out;
      } catch (err) {
        return { ok: false, error: sanitizeMsg(err?.message || err) };
      }
    };

    const a2 = await runRegisteredCase(
      'order_market',
      '/api/phoenix/order/build',
      { authority: trader, symbol: sym, side: 'long', kind: 'market', quantity: qty, transfer_usd: 10 },
      700_000,
    );
    await sleep(600);
    const a3 = await runRegisteredCase(
      'order_tp_sl',
      '/api/phoenix/order/build',
      { authority: trader, symbol: sym, side: 'long', kind: 'market', quantity: qty, transfer_usd: 10, take_profit: tp, stop_loss: sl },
      700_000,
    );
    await sleep(600);
    const a4 = await runRegisteredCase(
      'withdraw_reg',
      '/api/phoenix/withdraw/build',
      { authority: trader, amount_usd: 5 },
      550_000,
    );

    bestMeta = {
      sym,
      mark,
      qty,
      tp,
      sl,
      trader: redact(trader),
      crossCollateralUsd: regTrader.crossCollateralUsd,
    };
    simA2Report = a2;
    simA3Report = a3;
    simA4Report = a4;

    if (a2.ok && a3.ok && a4.ok) break;

    candidateNotes.push({ trader: redact(trader), symbol: sym, a2_ok: a2.ok, a3_ok: a3.ok, a4_ok: a4.ok, err: a2.err || a3.err || a4.err });
    await sleep(600);
  }

  return {
    ok: simA1Report.ok && simA2Report.ok && simA3Report.ok && simA4Report.ok,
    registered_trader_used: bestMeta.trader,
    registered_cross_collateral_usd: bestMeta.crossCollateralUsd,
    order_symbol: bestMeta.sym,
    mark_price: bestMeta.mark,
    order_qty: bestMeta.qty,
    tp: bestMeta.tp,
    sl: bestMeta.sl,
    candidates_tried: candidateNotes,
    standalone_bytes: sizes,
    sim_a1_fresh_register_deposit_withdraw: simA1Report,
    sim_a2_registered_market_long: simA2Report,
    sim_a3_registered_market_long_tp_sl: simA3Report,
    sim_a4_registered_instant_withdraw: simA4Report,
  };
}

async function runPredictionSuite(rpcUrl, venue, ownerPubkey) {
  let evRes = await apiJson(`/api/predictions/events?venue=${encodeURIComponent(venue)}&limit=20`);
  if (!evRes.ok || !(evRes.json?.events || []).length) {
    if (venue === 'jupiter_prediction') {
      evRes = await apiJson('/api/predictions/feed?section=trending&limit=20');
    }
  }
  const events = evRes.json?.events || [];
  const candidates = [];
  for (const ev of events) {
    for (const m of ev.markets || []) {
      const st = String(m.status || 'open').toLowerCase();
      if (st !== 'open' && st !== 'active') continue;
      if (venue === 'world' && !m.yes_mint) continue;
      const p = Number(m.yes_price ?? 0.5);
      candidates.push({ m, score: Math.abs(p - 0.5) });
    }
  }
  candidates.sort((a, b) => a.score - b.score);

  const depositMicro = venue === 'jupiter_prediction' ? 6_000_000 : 2_000_000;
  const attempts = [];
  for (const { m } of candidates.slice(0, 5)) {
    const body = {
      venue,
      owner_pubkey: ownerPubkey,
      market_id: m.market_id,
      is_yes: true,
      is_buy: true,
      deposit_amount_micro: depositMicro,
    };
    if (venue === 'world' && m.yes_mint) body.output_mint = m.yes_mint;

    const built = await apiJson('/api/predictions/order', {
      method: 'POST',
      body: JSON.stringify(body),
    });
    if (!built.ok || !built.json?.transaction_base64) {
      attempts.push({ market_id: m.market_id, build_status: built.status, build_err: sanitizeMsg(JSON.stringify(built.json)) });
      continue;
    }
    const sim = await simulateBase64(rpcUrl, built.json.transaction_base64);
    if (sim.ok) {
      return {
        ok: true,
        venue,
        market_id: m.market_id,
        title: m.title || m.market_id,
        deposit_usd: depositMicro / 1e6,
        unitsConsumed: sim.unitsConsumed,
        bytes: sim.bytes,
        fitsLimit: sim.fitsLimit,
        err: sim.err,
        keyLogs: pickKeyLogs(sim.logs).slice(0, 10),
        prior_skipped: attempts.length,
      };
    }
    attempts.push({
      market_id: m.market_id,
      sim_err: sim.err,
      unitsConsumed: sim.unitsConsumed,
      keyLogs: pickKeyLogs(sim.logs).slice(0, 6),
    });
  }
  return { ok: false, venue, error: 'No candidate succeeded', attempts };
}

function buildAssertExitUnlinkabilityIxNode(sessionPk, rootPk, salt) {
  const usdcPk = new PublicKey(USDC_MINT);
  const rootUsdcAta = getAssociatedTokenAddressSync(usdcPk, rootPk);
  const h0 = crypto.createHash('sha256').update(Buffer.concat([salt, rootPk.toBuffer()])).digest();
  const h1 = crypto.createHash('sha256').update(Buffer.concat([salt, rootUsdcAta.toBuffer()])).digest();
  const data = Buffer.concat([Buffer.from([2]), salt, Buffer.from([2]), h0, h1]);
  return new TransactionInstruction({
    programId: new PublicKey(JANUS_GUARD_PROGRAM),
    keys: [
      { pubkey: sessionPk, isSigner: true, isWritable: false },
      { pubkey: new PublicKey(SYSVAR_INSTRUCTIONS), isSigner: false, isWritable: false },
    ],
    data,
  });
}

function buildAnchorReceiptIxNode(sessionPk, venueId = 1) {
  const nonce = BigInt(Date.now());
  const nonceBuf = Buffer.alloc(8);
  nonceBuf.writeBigUInt64LE(nonce);
  const guardPk = new PublicKey(JANUS_GUARD_PROGRAM);
  const [receiptPda] = PublicKey.findProgramAddressSync(
    [Buffer.from('janus_receipt'), sessionPk.toBuffer(), nonceBuf],
    guardPk,
  );
  const commitment = crypto.createHash('sha256').update(Buffer.from(`janus-sim-${nonce}`)).digest();
  const aspRoot = crypto.createHash('sha256').update(Buffer.from('janus-asp-root')).digest();
  const issuedAtBuf = Buffer.alloc(8);
  issuedAtBuf.writeBigInt64LE(BigInt(Math.floor(Date.now() / 1000)));
  const data = Buffer.concat([Buffer.from([1]), nonceBuf, commitment, aspRoot, Buffer.from([venueId]), issuedAtBuf]);
  return new TransactionInstruction({
    programId: guardPk,
    keys: [
      { pubkey: sessionPk, isSigner: true, isWritable: true },
      { pubkey: receiptPda, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data,
  });
}

async function runShieldExitSuite(rpcUrl, freshStandIn) {
  const randomDest = Keypair.generate().publicKey.toBase58();
  const [exitOk, exitBad, ctxRes] = await Promise.all([
    apiJson('/api/compliance/exit-check', {
      method: 'POST',
      body: JSON.stringify({ root_wallet: randomDest, recipient: freshStandIn }),
    }),
    apiJson('/api/compliance/exit-check', {
      method: 'POST',
      body: JSON.stringify({ root_wallet: freshStandIn, recipient: freshStandIn }),
    }),
    apiJson('/api/exec/context'),
  ]);

  if (!ctxRes.ok || !ctxRes.json?.blockhash) {
    throw new Error(`GET /api/exec/context failed: ${sanitizeMsg(JSON.stringify(ctxRes.json))}`);
  }
  const bh = ctxRes.json.blockhash;
  const cuPrice = ctxRes.json.cu_price_micro_lamports || 50_000;
  const fromPk = new PublicKey(freshStandIn);
  const toPk = new PublicKey(randomDest);
  const distinctRootPk = Keypair.generate().publicKey;
  const usdcPk = new PublicKey(USDC_MINT);

  const solIxs = [
    buildAssertExitUnlinkabilityIxNode(fromPk, distinctRootPk, crypto.randomBytes(32)),
    SystemProgram.transfer({
      fromPubkey: fromPk,
      toPubkey: toPk,
      lamports: 10_000_000, // 0.01 SOL
    }),
  ];
  const simSol = await simulateV0(rpcUrl, freshStandIn, bh, solIxs, 80_000, cuPrice);

  const fromAta = getAssociatedTokenAddressSync(usdcPk, fromPk);
  const toAta = getAssociatedTokenAddressSync(usdcPk, toPk);
  const usdcIxs = [
    buildAssertExitUnlinkabilityIxNode(fromPk, distinctRootPk, crypto.randomBytes(32)),
    createAssociatedTokenAccountIdempotentInstruction(fromPk, toAta, toPk, usdcPk),
    createTransferInstruction(fromAta, toAta, fromPk, 5_000_000), // $5 USDC
  ];
  const simUsdc = await simulateV0(rpcUrl, freshStandIn, bh, usdcIxs, 140_000, cuPrice);

  return {
    ok: exitOk.status === 200 && exitBad.status === 403 && simSol.ok && simUsdc.ok,
    compliance_exit_distinct_http: exitOk.status,
    compliance_exit_same_wallet_http: exitBad.status,
    sol_exit_sim: {
      ok: simSol.ok,
      err: simSol.err,
      unitsConsumed: simSol.unitsConsumed,
      bytes: simSol.bytes,
      fitsLimit: simSol.fitsLimit,
      keyLogs: pickKeyLogs(simSol.logs).slice(0, 6),
    },
    usdc_exit_sim: {
      ok: simUsdc.ok,
      err: simUsdc.err,
      unitsConsumed: simUsdc.unitsConsumed,
      bytes: simUsdc.bytes,
      fitsLimit: simUsdc.fitsLimit,
      keyLogs: pickKeyLogs(simUsdc.logs).slice(0, 6),
    },
  };
}

async function runGuardAndSecuritySuite(rpcUrl, freshStandIn, healthJson) {
  const ctxRes = await apiJson('/api/exec/context');
  if (!ctxRes.ok || !ctxRes.json?.blockhash) {
    throw new Error(`GET /api/exec/context failed: ${sanitizeMsg(JSON.stringify(ctxRes.json))}`);
  }
  const bh = ctxRes.json.blockhash;
  const cuPrice = ctxRes.json.cu_price_micro_lamports || 50_000;
  const fromPk = new PublicKey(freshStandIn);
  const ofacPk = new PublicKey(OFAC_SDN_SOL);
  const randPayer = Keypair.generate().publicKey;

  const selfExitIxs = [
    buildAssertExitUnlinkabilityIxNode(fromPk, fromPk, crypto.randomBytes(32)),
    SystemProgram.transfer({ fromPubkey: fromPk, toPubkey: fromPk, lamports: 10_000_000 }),
  ];
  const anchorIxs = [buildAnchorReceiptIxNode(fromPk, 1)];
  const ofacTxBuf = compileRawV0(
    randPayer.toBase58(),
    bh,
    [SystemProgram.transfer({ fromPubkey: randPayer, toPubkey: ofacPk, lamports: 1_000 })],
    50_000,
    cuPrice,
  );

  const [simSelfExitAbort, simAnchorReceipt, execOfacRes, nullifierSysRes, walletSigsRes, auditDemoRes] =
    await Promise.all([
      simulateV0(rpcUrl, freshStandIn, bh, selfExitIxs, 80_000, cuPrice),
      simulateV0(rpcUrl, freshStandIn, bh, anchorIxs, 100_000, cuPrice),
      apiJson('/api/exec/send', {
        method: 'POST',
        body: JSON.stringify({ transaction: ofacTxBuf.toString('base64') }),
      }),
      apiJson('/api/privacy/nullifiers/check', {
        method: 'POST',
        body: JSON.stringify({ pdas: [SystemProgram.programId.toBase58()] }),
      }),
      apiJson(`/api/wallet/signatures?wallet=${DEMO_ROOT}&limit=5`),
      apiJson('/api/audit/unlinkability', {
        method: 'POST',
        body: JSON.stringify({ root_wallet: DEMO_ROOT, session_wallet: DEMO_SHIELD }),
      }),
    ]);

  const selfExitAborted0x6001 =
    !simSelfExitAbort.ok &&
    Array.isArray(simSelfExitAbort.err?.InstructionError) &&
    simSelfExitAbort.err.InstructionError[1]?.Custom === 24577;

  const ofacSyncCount = Array.isArray(healthJson?.ofac_sync_history) ? healthJson.ofac_sync_history.length : 0;
  const nullifierSystemSpent = nullifierSysRes.json?.spent?.[0];
  const walletSigCount = Array.isArray(walletSigsRes.json?.signatures) ? walletSigsRes.json.signatures.length : 0;
  const auditGrade = auditDemoRes.json?.grade ?? null;
  const auditTruncated = auditDemoRes.json?.truncated ?? null;

  const ok =
    selfExitAborted0x6001 &&
    simAnchorReceipt.ok &&
    ofacSyncCount > 0 &&
    execOfacRes.status === 403 &&
    nullifierSysRes.status === 200 &&
    nullifierSystemSpent === false &&
    walletSigsRes.status === 200 &&
    walletSigCount > 0 &&
    auditDemoRes.status === 200 &&
    auditGrade === 'A+' &&
    auditTruncated === false;

  return {
    ok,
    guard_tag2_self_exit_abort: {
      ok: selfExitAborted0x6001,
      err: simSelfExitAbort.err,
      unitsConsumed: simSelfExitAbort.unitsConsumed,
      bytes: simSelfExitAbort.bytes,
    },
    guard_tag1_anchor_receipt_sim: {
      ok: simAnchorReceipt.ok,
      err: simAnchorReceipt.err,
      unitsConsumed: simAnchorReceipt.unitsConsumed,
      bytes: simAnchorReceipt.bytes,
      fitsLimit: simAnchorReceipt.fitsLimit,
      keyLogs: pickKeyLogs(simAnchorReceipt.logs).slice(0, 6),
    },
    health_ofac_sync_count: ofacSyncCount,
    exec_send_ofac_index1_http: execOfacRes.status,
    nullifier_system_program_http: nullifierSysRes.status,
    nullifier_system_program_spent: nullifierSystemSpent,
    wallet_signatures_http: walletSigsRes.status,
    wallet_signatures_count: walletSigCount,
    audit_demo_http: auditDemoRes.status,
    audit_demo_grade: auditGrade,
    audit_demo_truncated: auditTruncated,
  };
}

async function isolate(name, fn) {
  try {
    return await fn();
  } catch (err) {
    return { ok: false, suite: name, error: sanitizeMsg(err?.message || err) };
  }
}

async function main() {
  const env = loadEnv(path.join(rootDir, '.env'));
  if (!env.SOLANA_RPC_URL) throw new Error('SOLANA_RPC_URL missing from .env');

  const health = await apiJson('/api/health');
  if (!health.ok) {
    throw new Error(`Local janus-api not healthy on ${API_BASE}: ${health.status}`);
  }

  const activePredVenues = Array.isArray(health.json?.prediction_venues)
    ? health.json.prediction_venues
    : ['world'];
  const jupEnabled = activePredVenues.includes('jupiter_prediction');

  const [{ freshStandIn, page }, regTraders] = await Promise.all([
    findFreshStandIn(env.SOLANA_RPC_URL),
    findRegisteredPhoenixTraders(env.SOLANA_RPC_URL),
  ]);

  const [phoenix, jupPred, worldPred, shieldExit, guardAndSecurity] = await Promise.all([
    isolate('phoenix_perps', () => runPhoenixSuite(env.SOLANA_RPC_URL, freshStandIn, regTraders)),
    jupEnabled
      ? isolate('jupiter_prediction', () => runPredictionSuite(env.SOLANA_RPC_URL, 'jupiter_prediction', freshStandIn))
      : Promise.resolve({ ok: true, skipped: true, venue: 'jupiter_prediction', reason: 'Disabled (World-only mode)' }),
    isolate('world_prediction', () => runPredictionSuite(env.SOLANA_RPC_URL, 'world', freshStandIn)),
    isolate('shield_exits', () => runShieldExitSuite(env.SOLANA_RPC_URL, freshStandIn)),
    isolate('guard_and_security', () => runGuardAndSecuritySuite(env.SOLANA_RPC_URL, freshStandIn, health.json)),
  ]);

  const report = {
    timestamp_utc: new Date().toISOString(),
    cost_spent_usd: 0,
    active_prediction_venues: activePredVenues,
    stand_in_discovery: {
      helius_page: page,
      fresh_shield_stand_in: redact(freshStandIn),
      registered_phoenix_candidates: regTraders.map((r) => ({
        address: redact(r.authority),
        cross_collateral_usd: r.crossCollateralUsd,
        needs_deposit: r.needsDeposit,
      })),
    },
    phoenix_perps: phoenix,
    jupiter_prediction: jupPred,
    world_prediction: worldPred,
    shield_exits_and_compliance: shieldExit,
    janus_guard_and_security: guardAndSecurity,
  };

  console.log(JSON.stringify(report, null, 2));

  if (!(phoenix.ok && jupPred.ok && worldPred.ok && shieldExit.ok && guardAndSecurity.ok)) {
    process.exitCode = 1;
  }
}

main().catch((err) => {
  console.error('MAINNET_SIM_E2E_FAILED:', sanitizeMsg(err?.stack || err?.message || err));
  process.exit(1);
});
