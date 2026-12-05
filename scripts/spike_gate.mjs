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
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  const ms = Date.now() - t0;
  const json = await res.json();
  if (!res.ok || json.error) {
    throw new Error(`RPC ${method} failed (${res.status}): ${JSON.stringify(json.error || json)}`);
  }
  return { result: json.result, ms };
}

async function deriveSessionFromSig(sigBytes, index) {
  const label = new TextEncoder().encode(`Janus v1 — Session #${index}`);
  const combined = new Uint8Array(sigBytes.length + label.length);
  combined.set(sigBytes, 0);
  combined.set(label, sigBytes.length);
  const digest = await crypto.subtle.digest('SHA-256', combined);
  return Keypair.fromSeed(new Uint8Array(digest));
}

async function main() {
  const env = loadEnv(path.join(rootDir, '.env'));
  if (!env.SOLANA_RPC_URL) throw new Error('Missing SOLANA_RPC_URL in .env');
  if (!env.JUPITER_API_KEY) throw new Error('Missing JUPITER_API_KEY in .env');

  const report = { timestamp_utc: new Date().toISOString() };

  // 1. Helius RPC v1 Check (Privacy Cash + Manifest)
  const programs = {
    privacy_cash: '9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD',
    manifest_clob: 'MNFSTqtC93rEfYHB6hF82sKdZpUDFWkViLByLd1k1Ms',
  };
  report.helius_rpc = {};
  for (const [name, pid] of Object.entries(programs)) {
    const { result: sigs, ms: sigMs } = await rpcCall(env.SOLANA_RPC_URL, 'getSignaturesForAddress', [pid, { limit: 5 }]);
    const okSig = sigs.find((s) => s.err === null) || sigs[0];
    const { result: tx, ms: txMs } = await rpcCall(env.SOLANA_RPC_URL, 'getTransaction', [
      okSig.signature,
      { encoding: 'jsonParsed', maxSupportedTransactionVersion: 1 },
    ]);
    report.helius_rpc[name] = {
      ok: true,
      sig_ms: sigMs,
      tx_ms: txMs,
      tx_version: tx?.version ?? 'legacy',
      compute_units: tx?.meta?.computeUnitsConsumed ?? null,
    };
  }

  // 2. Jupiter Keyed & Live Endpoints Check
  const jupHeaders = { 'x-api-key': env.JUPITER_API_KEY };
  const predRes = await fetch('https://api.jup.ag/prediction/v1/events?limit=3', { headers: jupHeaders });
  const predJson = await predRes.json();
  const perpsRes = await fetch('https://perps-api.jup.ag/v1/market-stats?mint=So11111111111111111111111111111111111111112', {
    headers: jupHeaders,
  });
  const perpsJson = await perpsRes.json();
  let priceRes = await fetch('https://api.jup.ag/price/v3?ids=So11111111111111111111111111111111111111112', {
    headers: jupHeaders,
  });
  let priceSource = 'api.jup.ag/price/v3';
  if (!priceRes.ok) {
    priceRes = await fetch('https://lite-api.jup.ag/price/v3?ids=So11111111111111111111111111111111111111112');
    priceSource = 'lite-api.jup.ag/price/v3';
  }
  const priceJson = await priceRes.json();

  report.jupiter = {
    prediction_http: predRes.status,
    prediction_events_count: Array.isArray(predJson?.data) ? predJson.data.length : 0,
    perps_http: perpsRes.status,
    perps_sol_price: perpsJson?.price ?? null,
    price_http: priceRes.status,
    price_source: priceSource,
    sol_usd_price: priceJson?.['So11111111111111111111111111111111111111112']?.usdPrice ?? null,
  };

  // 3. Privacy Cash Relayer Check
  const cfgRes = await fetch('https://api3.privacycash.org/config');
  const cfgJson = await cfgRes.json();
  const rootRes = await fetch('https://api3.privacycash.org/merkle/root');
  const rootJson = await rootRes.json();
  report.privacy_cash_relayer = {
    config_http: cfgRes.status,
    withdraw_fee_rate: cfgJson.withdraw_fee_rate,
    withdraw_rent_fee: cfgJson.withdraw_rent_fee,
    merkle_http: rootRes.status,
    next_index: rootJson.nextIndex,
  };

  // 4. Deterministic Session Keypair + Light Poseidon Hasher Check
  const mockSig = new Uint8Array(64).fill(7);
  const k1 = await deriveSessionFromSig(mockSig, 0);
  const k2 = await deriveSessionFromSig(mockSig, 0);
  const k3 = await deriveSessionFromSig(mockSig, 1);
  const lightWasm = await WasmFactory.getInstance();
  const poseidonOut = lightWasm.poseidonHashString(['12345', '67890']);
  report.client_crypto = {
    deterministic_match: k1.publicKey.toBase58() === k2.publicKey.toBase58(),
    index_isolation: k1.publicKey.toBase58() !== k3.publicKey.toBase58(),
    poseidon_ok: typeof poseidonOut === 'string' && poseidonOut.length > 0,
  };

  // 5. Groth16 Circuit Verification Key Load Check
  const wasmPath = path.join(rootDir, 'frontend/public/circuits/transaction2.wasm');
  const zkeyPath = path.join(rootDir, 'frontend/public/circuits/transaction2.zkey');
  const wasmBytes = fs.statSync(wasmPath).size;
  const zkeyBytes = fs.statSync(zkeyPath).size;
  const tVk = Date.now();
  const vk = await snarkjs.zKey.exportVerificationKey(zkeyPath);
  const vkMs = Date.now() - tVk;
  report.groth16_circuit = {
    wasm_bytes: wasmBytes,
    zkey_bytes: zkeyBytes,
    vk_extract_ms: vkMs,
    protocol: vk.protocol,
    curve: vk.curve,
    n_public: vk.nPublic,
  };

  console.log(JSON.stringify(report, null, 2));
  if (globalThis.curve_bn128) {
    await globalThis.curve_bn128.terminate();
  }
}

main().catch((err) => {
  console.error('SPIKE_GATE_FAILED:', err.message);
  process.exit(1);
});
