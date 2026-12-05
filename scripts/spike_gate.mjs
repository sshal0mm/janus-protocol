import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, '..');
const require = createRequire(path.join(rootDir, 'frontend', 'package.json'));

const { Keypair } = require('@solana/web3.js');
const snarkjs = require('snarkjs');
const { WasmFactory } = require('@lightprotocol/hasher.rs');

function loadEnv(envPath) {
  const env = {};
  const raw = fs.readFileSync(envPath, 'utf8');
  for (const line of raw.split('\n')) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    const eq = trimmed.indexOf('=');
    if (eq === -1) continue;
    const k = trimmed.slice(0, eq).trim();
    const v = trimmed.slice(eq + 1).trim();
    env[k] = v;
  }
  return env;
}

async function rpcCall(rpcUrl, method, params) {
  const t0 = Date.now();
  const res = await fetch(rpcUrl, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'User-Agent': 'janus-gate/1.0' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  const ms = Date.now() - t0;
  const json = await res.json();
  if (!res.ok || json.error) {
    throw new Error(`RPC ${method} failed (${res.status}): ${JSON.stringify(json.error || json)}`);
  }
  return { result: json.result, ms };
}

async function main() {
  const env = loadEnv(path.join(rootDir, '.env'));
  if (!env.SOLANA_RPC_URL) throw new Error('Missing SOLANA_RPC_URL in .env');
  if (!env.JUPITER_API_KEY) throw new Error('Missing JUPITER_API_KEY in .env');

  const report = { timestamp_utc: new Date().toISOString() };

  // 1. REAL Groth16 Proof Generation & Verification (transaction2.wasm + transaction2.zkey)
  const lightWasm = await WasmFactory.getInstance();
  const mintAddress = '11111111111111111111111111111112'; // SOL field encoding
  const privateKey = '123456789';
  const publicKey = lightWasm.poseidonHashString([privateKey]);
  const inBlinding = ['111', '222'];
  const inCommitments = inBlinding.map((b) =>
    lightWasm.poseidonHashString(['0', publicKey, b, mintAddress]),
  );
  const sigs = inCommitments.map((c) => lightWasm.poseidonHashString([privateKey, c, '0']));
  const inputNullifier = inCommitments.map((c, i) =>
    lightWasm.poseidonHashString([c, '0', sigs[i]]),
  );
  const outAmount = ['1000000', '0'];
  const outPubkey = [publicKey, publicKey];
  const outBlinding = ['333', '444'];
  const outputCommitment = outAmount.map((amt, i) =>
    lightWasm.poseidonHashString([amt, outPubkey[i], outBlinding[i], mintAddress]),
  );

  const witnessInput = {
    root: '0',
    publicAmount: '1000000',
    extDataHash: '987654321',
    mintAddress,
    inputNullifier,
    inAmount: ['0', '0'],
    inPrivateKey: [privateKey, privateKey],
    inBlinding,
    inPathIndices: ['0', '0'],
    inPathElements: [Array(26).fill('0'), Array(26).fill('0')],
    outputCommitment,
    outAmount,
    outPubkey,
    outBlinding,
  };

  const wasmPath = path.join(rootDir, 'frontend/public/circuits/transaction2.wasm');
  const zkeyPath = path.join(rootDir, 'frontend/public/circuits/transaction2.zkey');
  const wasmBytes = fs.statSync(wasmPath).size;
  const zkeyBytes = fs.statSync(zkeyPath).size;

  const tProve = Date.now();
  const { proof, publicSignals } = await snarkjs.groth16.fullProve(
    witnessInput,
    wasmPath,
    zkeyPath,
  );
  const proveMs = Date.now() - tProve;

  const tVk = Date.now();
  const vk = await snarkjs.zKey.exportVerificationKey(zkeyPath);
  const vkMs = Date.now() - tVk;

  const tVer = Date.now();
  const verified = await snarkjs.groth16.verify(vk, publicSignals, proof);
  const verifyMs = Date.now() - tVer;

  if (!verified || publicSignals.length !== 7) {
    throw new Error(`Groth16 verify failed: verified=${verified}, n_signals=${publicSignals.length}`);
  }

  report.groth16_real_proof = {
    wasm_bytes: wasmBytes,
    zkey_bytes: zkeyBytes,
    prove_ms: proveMs,
    vk_extract_ms: vkMs,
    verify_ms: verifyMs,
    verified,
    n_public: publicSignals.length,
    protocol: vk.protocol,
    curve: vk.curve,
  };

  // 2. Privacy Cash Dual-Tree & Browser CORS Check
  const pcOpts = await fetch('https://api3.privacycash.org/config', {
    method: 'OPTIONS',
    headers: {
      Origin: 'http://localhost:3000',
      'Access-Control-Request-Method': 'POST',
      'Access-Control-Request-Headers': 'content-type',
      'User-Agent': 'janus-gate/1.0',
    },
  });
  const pcCfg = await fetch('https://api3.privacycash.org/config', {
    headers: { Origin: 'http://localhost:3000', 'User-Agent': 'janus-gate/1.0' },
  });
  const cfgJson = await pcCfg.json();
  const solRoot = await (await fetch('https://api3.privacycash.org/merkle/root', {
    headers: { 'User-Agent': 'janus-gate/1.0' },
  })).json();
  const usdcRoot = await (await fetch('https://api3.privacycash.org/merkle/root?token=usdc', {
    headers: { 'User-Agent': 'janus-gate/1.0' },
  })).json();

  report.privacy_cash = {
    options_http: pcOpts.status,
    cors_allow_origin: pcCfg.headers.get('access-control-allow-origin'),
    config_http: pcCfg.status,
    withdraw_fee_rate: cfgJson.withdraw_fee_rate,
    rent_fees_sol: cfgJson.rent_fees?.sol ?? cfgJson.withdraw_rent_fee,
    rent_fees_usdc: cfgJson.rent_fees?.usdc ?? cfgJson.usdc_withdraw_rent_fee,
    sol_tree_next_index: solRoot.nextIndex,
    usdc_tree_next_index: usdcRoot.nextIndex,
  };

  // 3. Jupiter Perps Live Tx-Builder Probe (/v1 & /v2)
  const jupHeaders = { 'x-api-key': env.JUPITER_API_KEY, 'Content-Type': 'application/json' };
  const poolInfoRes = await fetch(
    'https://perps-api.jup.ag/v1/pool-info?mint=So11111111111111111111111111111111111111112',
    { headers: jupHeaders },
  );
  const poolInfoJson = await poolInfoRes.json();
  const marketStatsRes = await fetch(
    'https://perps-api.jup.ag/v1/market-stats?mint=So11111111111111111111111111111111111111112',
    { headers: jupHeaders },
  );
  const marketStatsJson = await marketStatsRes.json();

  const dummyGhost = Keypair.generate().publicKey.toBase58();
  const perpsProbeBody = {
    walletAddress: dummyGhost,
    marketMint: 'So11111111111111111111111111111111111111112',
    asset: 'So11111111111111111111111111111111111111112',
    inputToken: 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v',
    inputMint: 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v',
    inputTokenAmount: '50000000',
    collateralTokenDelta: '50000000',
    leverage: '5',
    side: 'long',
    maxSlippageBps: '100',
  };

  const perpsTxProbes = {};
  for (const ver of ['v1', 'v2']) {
    const res = await fetch(`https://perps-api.jup.ag/${ver}/positions/increase`, {
      method: 'POST',
      headers: jupHeaders,
      body: JSON.stringify(perpsProbeBody),
    });
    const text = await res.text();
    let parsed = null;
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = { raw: text.slice(0, 300) };
    }
    perpsTxProbes[ver] = {
      http_status: res.status,
      keys: parsed && typeof parsed === 'object' ? Object.keys(parsed) : [],
      sample: JSON.stringify(parsed).slice(0, 350),
    };
  }

  report.jupiter_perps = {
    pool_info_http: poolInfoRes.status,
    open_fee_pct: poolInfoJson.openFeePercent,
    long_borrow_pct: poolInfoJson.longBorrowRatePercent,
    market_stats_http: marketStatsRes.status,
    sol_price: marketStatsJson.price,
    increase_tx_probes: perpsTxProbes,
  };

  // 4. Jupiter Prediction Live Events & Orderbook Probe
  const eventsRes = await fetch(
    'https://api.jup.ag/prediction/v1/events?limit=2&includeMarkets=true',
    { headers: { 'x-api-key': env.JUPITER_API_KEY } },
  );
  const eventsJson = await eventsRes.json();
  const firstEvent = eventsJson?.data?.[0];
  const openMarket = firstEvent?.markets?.find((m) => m.status === 'open') || firstEvent?.markets?.[0];
  let obProbe = { probed: false };
  if (openMarket?.marketId) {
    const obRes = await fetch(
      `https://api.jup.ag/prediction/v1/orderbook/${encodeURIComponent(openMarket.marketId)}`,
      { headers: { 'x-api-key': env.JUPITER_API_KEY } },
    );
    const obJson = await obRes.json();
    obProbe = {
      probed: true,
      market_id: openMarket.marketId,
      http_status: obRes.status,
      keys: obJson && typeof obJson === 'object' ? Object.keys(obJson) : [],
      yes_levels: Array.isArray(obJson?.yes) ? obJson.yes.length : null,
      no_levels: Array.isArray(obJson?.no) ? obJson.no.length : null,
    };
  }

  report.jupiter_prediction = {
    events_http: eventsRes.status,
    events_count: Array.isArray(eventsJson?.data) ? eventsJson.data.length : 0,
    volume_usd_raw_type: typeof firstEvent?.volumeUsd,
    orderbook: obProbe,
  };

  // 5. World OpenAPI & Helius v1 RPC Check
  const [wMetaRes, wOrdRes] = await Promise.all([
    fetch('https://docs.world.xyz/api/metadata-openapi.json'),
    fetch('https://docs.world.xyz/api/order-openapi.json'),
  ]);

  const { result: rpcSigs, ms: sigMs } = await rpcCall(
    env.SOLANA_RPC_URL,
    'getSignaturesForAddress',
    ['9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD', { limit: 3 }],
  );
  const okSig = rpcSigs.find((s) => s.err === null) || rpcSigs[0];
  const { result: tx, ms: txMs } = await rpcCall(env.SOLANA_RPC_URL, 'getTransaction', [
    okSig.signature,
    { encoding: 'jsonParsed', maxSupportedTransactionVersion: 1 },
  ]);

  report.world_and_rpc = {
    world_metadata_openapi_http: wMetaRes.status,
    world_order_openapi_http: wOrdRes.status,
    helius_sig_ms: sigMs,
    helius_tx_ms: txMs,
    tx_version: tx?.version ?? 'legacy',
    has_loaded_addresses: Boolean(tx?.meta?.loadedAddresses),
    has_token_balances: Array.isArray(tx?.meta?.postTokenBalances),
  };

  console.log(JSON.stringify(report, null, 2));
  if (globalThis.curve_bn128) {
    await globalThis.curve_bn128.terminate();
  }
}

main().catch(async (err) => {
  console.error('SPIKE_GATE_FAILED:', err.message);
  if (globalThis.curve_bn128) {
    await globalThis.curve_bn128.terminate();
  }
  process.exit(1);
});
