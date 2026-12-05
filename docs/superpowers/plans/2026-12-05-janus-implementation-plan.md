# Janus Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build **Janus**, a wallet-unlinkable incognito trading terminal on Solana for live perpetuals (`Jupiter Perps`) and prediction markets (`Jupiter Prediction` live at Hour 0 + plug-and-play `World` adapter), backed by a 100% Rust (`axum`/`tokio`) server and a Nuxt/TypeScript frontend, shipping live mainnet proof before **Tuesday, Dec 8, 2026 at 4:00 PM ET**.

**Architecture:** All user funds stay inside audited mainnet protocols (`Privacy Cash` pool `9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD`, `Jupiter Perps`, `Jupiter Prediction`, and `World`)—zero custom custody programs and zero user secrets ever touch the backend. In Nuxt, Solflare `signMessage` deterministically derives both the Privacy Cash UTXO encryption key and a recoverable ephemeral `Ghost_N` trading keypair while a WebWorker runs Groth16 proving (`transaction2.wasm` + `transaction2.zkey`); the Rust `axum` backend owns Solana v1 RPC reads, multi-venue fair-value oracle checks, sanctions screening, a live 3-hop BFS on-chain linkability auditor, trade transaction construction, pluggable prediction adapters, and Viewing Key compliance exports.

**Tech Stack:** Rust `1.99.1` (`axum`, `tokio`, `reqwest`, `serde`, `solana-sdk`, `sha2`, `hkdf`, `bs58`, `ed25519-dalek`), Nuxt 3 + Vue 3 + TypeScript (`node v26.13.0`, `pnpm 10.28.0`, `@solana/web3.js`, `@solana/spl-token`, `snarkjs`, `@lightprotocol/hasher.rs`, `lightweight-charts`, `vitest`).

**Spec:** [hackathon_plan_v2.md](file:///Users/user/.gemini/antigravity/brain/8c58b2f7-378d-445d-8486-e580309674dc/hackathon_plan_v2.md)

## Global Constraints

- **Deadline:** Official close is **Tue Dec 8, 2026, 4:00 PM ET (`21:00 UTC`)**; freeze and record demo 2 hours early.
- **Workspace & Git Rules:** Scaffold at `/Users/user/dev arc/janus` (outside `hackathons/`). Never commit under `hackathons/`; zero AI attribution in any commit (`sshal0mm <nullclairvoyance@gmail.com>`).
- **Local Toolchain Reality:** `solana` and `anchor` CLIs are not installed locally (`rustc 1.99.1`, `node v26.13.0`, `pnpm 10.28.0` are installed). Zero custom on-chain Rust programs are required because Janus composes audited mainnet programs cleanly.
- **Transaction Version 1 Mandatory:** Every Solana RPC `getTransaction` call must include `"maxSupportedTransactionVersion": 1` (omitting it fails on mainnet with `-32015`).
- **Verified Live Zero-Key Endpoints:**
  - Privacy Cash Program `9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD`, ALT `HEN49U2ySJ85Vc78qprSW9y6mFDhs1NczRxyppNHjofe`, Relayer `https://api3.privacycash.org` (`0%` deposit, `0.35%` withdraw, `0.006 SOL` / `~\$0.34 USDC` rent, `917,250+` notes).
  - Jupiter Perps Program `PERPHjGBqRHArX4DySjwM6UJHiR3sWAatqfdBS2qQJu`, Market Stats `https://perps-api.jup.ag/v1/market-stats?mint=So11111111111111111111111111111111111111112` (`\$500.89M` TVL).
  - Jupiter Prediction Events: `https://api.jup.ag/prediction/v1/events` (`HTTP 200`, zero API key).
  - Fair-Value Oracle Feeds (Note: `hermes.pyth.network` returned `unauthorized`—do not depend on it): `https://lite-api.jup.ag/price/v3`, `https://api.binance.com/api/v3/ticker/24hr`, `https://api.exchange.coinbase.com/products/SOL-USD/ticker`.
- **World API (`WORLD_API_KEY` Optional Plug-In):** `https://api.world.xyz`, `https://quote-api.world.xyz`, `https://lander.world.xyz`, `CASH` mint `CASHx9KJUStyftLFWGvEVf59SGeG9sh5FfcnZMVPCASH`; `x-api-key` stays strictly server-side in Rust.
- **Visual System (Obsidian & Roman Brass):** Canvas `#090B0E`, Card `#10141A`, Input `#171C24`, Border `#222936`, Janus Brass Accent `#E5A93C` (hover `#F2BE5C`), Long/Yes/Verified `#10B981`, Short/No/Risk `#F43F5E`, Ink `#F1F5F9` / `#8B98A9` / `#556172`, `Inter` + `JetBrains Mono` (`tabular-nums`).

## Review Focus

1. **Tab crash or device switch with open positions:** Re-deriving `Ghost_N` from Solflare `signMessage("Janus v1 — Derive Session #N")` must yield the identical Ed25519 pubkey across reloads with zero backend state or on-chain linkage (pinned in Task 5).
2. **Accidental 1-hop SOL gas funding or shared fee payer:** The 3-hop BFS Linkability Auditor must detect direct SOL/SPL transfers or shared fee payers (`linked: true` with exact signature) and return `linked: false, link_count: 0` for relayer-funded sessions (pinned in Task 2).
3. **Non-bucket correlation or exiting profits straight to root wallet:** Bucket validation must flag non-standard sizes (`\$25 / \$50 / \$100 / \$500`), and exit tx construction must refuse `recipient == root_wallet` (pinned in Task 1 & Task 5).
4. **Missing `WORLD_API_KEY` or single-feed price wick (`>300 bps`):** Unset `WORLD_API_KEY` must degrade cleanly to `JupiterPredictionAdapter` with zero HTTP 500s; `>300 bps` divergence across Binance/Coinbase/Jupiter must block new opens with `OracleDivergenceBlocked` (pinned in Task 1 & Task 3).
5. **Sanctioned wallet entry or Solana v1 (`-32015`) tx failures:** Sanctions screening must reject listed pubkeys with HTTP `403`; Solana RPC client must serialize `"maxSupportedTransactionVersion": 1` on every `getTransaction` payload (pinned in Task 1 & Task 2).

---

## File Structure

```text
/Users/user/dev arc/janus/
├── Cargo.toml
├── .env.example
├── README.md
├── CLAIMS.md
├── backend/
│   └── crates/
│       ├── janus-core/          # Compliance screen, fixed buckets, fair-value oracle guard, exit guard, Viewing Key receipt
│       ├── janus-auditor/       # Solana v1 JSON-RPC client, 3-hop BFS unlinkability auditor, Privacy Cash timing meter
│       ├── janus-venues/        # PredictionVenue trait (JupiterPrediction + World), Jupiter Perps PDA/tx builders
│       └── janus-api/           # Axum HTTP server + integration tests via tower::ServiceExt
├── frontend/
│   ├── nuxt.config.ts
│   ├── package.json
│   ├── public/circuits/         # transaction2.wasm (3.2 MB) + transaction2.zkey (16.4 MB)
│   └── app/
│       ├── assets/css/theme.css # Obsidian & Roman Brass tokens
│       ├── composables/         # useSessionKey, usePrivacyCash, useJanusApi, useSolanaWallet
│       ├── workers/             # prover.worker.ts (snarkjs Groth16 proving off main thread)
│       ├── components/          # IncognitoPill, SessionModal, PerpsTicket, PredictionCard, ProofDrawer
│       └── pages/               # index.vue (Perps), predictions.vue (World/Jupiter), proof.vue (3-Hop Auditor)
└── scripts/
    └── verify_proof_pack.sh     # Zero-key negative/refusal + live endpoint verification script
```

---

### Task 0: Day-1 Go/No-Go Spike Gate & Monorepo Scaffold (`H0–H4`)

**Files:**
- Create: `/Users/user/dev arc/janus/Cargo.toml`, `/Users/user/dev arc/janus/.env.example`, `/Users/user/dev arc/janus/frontend/package.json`
- Create: `/Users/user/dev arc/janus/frontend/public/circuits/transaction2.wasm`, `/Users/user/dev arc/janus/frontend/public/circuits/transaction2.zkey`
- Create: `/Users/user/dev arc/janus/scripts/spike_gate.mjs`

**Interfaces:**
- Verifies browser-compatible `Privacy Cash` signature key derivation + Groth16 proof generation + live `api3.privacycash.org` connectivity + live `api.jup.ag/prediction/v1` + Helius/OrbitFlare v1 RPC before writing product UI.

- [ ] **Step 1: Initialize `/Users/user/dev arc/janus` workspace and download Privacy Cash circuit artifacts**
  Create the Cargo workspace (`backend/crates/*`), scaffold Nuxt 3 in `frontend/` via `pnpm dlx nuxi@latest init`, install `@solana/web3.js @solana/spl-token snarkjs @lightprotocol/hasher.rs lightweight-charts vitest`, and fetch `transaction2.wasm` + `transaction2.zkey` from `Privacy-Cash/privacy-cash-sdk` into `frontend/public/circuits/`.

- [ ] **Step 2: Write `scripts/spike_gate.mjs` to test Groth16 proving & live endpoints**
  Verify: (a) deriving a Privacy Cash UTXO key from an Ed25519 signature bytes array succeeds without `node-localstorage`; (b) `snarkjs.groth16.fullProve` runs cleanly against `transaction2.wasm` + `transaction2.zkey` in `<10s`; (c) `GET https://api3.privacycash.org/merkle/root` and `GET https://api.jup.ag/prediction/v1/events?limit=1` return HTTP 200; (d) `getTransaction` with `"maxSupportedTransactionVersion": 1` parses a live `9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD` tx.

- [ ] **Step 3: Run the Spike Gate and evaluate Go / No-Go at H4**
  Run: `node scripts/spike_gate.mjs && cargo check --workspace`
  Expected: `PROVE_MS < 10000`, `PRIVACY_CASH_OK=true`, `JUP_PRED_OK=true`, `V1_RPC_OK=true`.
  **NO-GO Pivot Rule:** If `snarkjs` browser proving or Privacy Cash relayer proof submission fails Gate 1 cleanly, stop immediately at H4 and pivot to `QuorumGate` (Rust `axum` + OrbitFlare WS/LiteSVM + Nuxt Verdict Explorer).

---

### Task 1: `janus-core` — Compliance, Fixed Buckets, Fair-Value Guard & Viewing Keys (`H4–H12`)

**Files:**
- Create: `backend/crates/janus-core/Cargo.toml`
- Create: `backend/crates/janus-core/src/lib.rs`
- Create: `backend/crates/janus-core/src/compliance.rs`
- Create: `backend/crates/janus-core/src/oracle.rs`
- Create: `backend/crates/janus-core/src/receipts.rs`
- Test: `backend/crates/janus-core/tests/core_invariants.rs`

**Interfaces:**
- Produces:
  - `pub fn screen_wallet(pubkey: &str, blocklist: &HashSet<String>) -> ComplianceResult`
  - `pub fn validate_bucket(amount_usdc_micro: u64, allow_custom: bool) -> BucketDecision`
  - `pub fn evaluate_fair_value(quotes: &[VenuePrice], max_spread_bps: u16) -> Result<FairValueVerdict, FairValueError>`
  - `pub fn validate_exit_recipient(root_wallet: &str, recipient: &str) -> Result<(), ExitPolicyError>`
  - `pub fn build_viewing_key_receipt(input: ReceiptInput) -> ViewingKeyReceipt`

- [ ] **Step 1: Write failing unit tests in `core_invariants.rs` covering Review Focus #3, #4, #5**
  Assert: `screen_wallet` blocks a sanctioned test address and passes a clean one; `validate_bucket(137_420_000, false)` returns `NonStandardWarn` while `50_000_000` returns `StandardBucket`; `evaluate_fair_value` with `[55.30, 55.21, 59.80]` (`>300 bps` spread) returns `Err(FairValueError::OracleDivergenceBlocked)`; `validate_exit_recipient(alice, alice)` returns `Err(ExitPolicyError::DirectRootExitForbidden)`.

- [ ] **Step 2: Run tests to verify they fail**
  Run: `cargo test -p janus-core`
  Expected: FAIL (`unresolved module` / missing functions).

- [ ] **Step 3: Implement `compliance.rs`, `oracle.rs`, and `receipts.rs`**
  Keep `evaluate_fair_value` deterministic using median calculation and basis-point max deviation across `>= 2` fresh quotes; `build_viewing_key_receipt` hashes canonical fields (`SHA-256`) and returns an auditor-ready JSON struct with zero private keys.

- [ ] **Step 4: Run tests to verify pass**
  Run: `cargo test -p janus-core`
  Expected: All 6+ tests PASS.

- [ ] **Step 5: Commit**
  `git add backend/crates/janus-core Cargo.toml && git commit -m "feat(core): add compliance screener, bucket policy, fair-value guard, and viewing keys"`

---

### Task 2: `janus-auditor` — Live 3-Hop Solana On-Chain Linkability Auditor (`H12–H22`)

**Files:**
- Create: `backend/crates/janus-auditor/Cargo.toml`
- Create: `backend/crates/janus-auditor/src/lib.rs`
- Create: `backend/crates/janus-auditor/src/rpc.rs`
- Create: `backend/crates/janus-auditor/src/graph.rs`
- Test: `backend/crates/janus-auditor/tests/linkability_bfs.rs`

**Interfaces:**
- Consumes: `janus_core` types.
- Produces:
  - `#[async_trait] pub trait SolanaGraphRpc: Send + Sync { async fn get_signatures(&self, addr: &str, limit: usize) -> Result<Vec<SigInfo>>; async fn get_transaction_v1(&self, sig: &str) -> Result<TxGraphSummary>; }`
  - `pub struct HttpSolanaRpc` (always sends `"maxSupportedTransactionVersion": 1`!)
  - `pub async fn audit_unlinkability(rpc: &dyn SolanaGraphRpc, root: &str, session: &str, max_hops: u8) -> Result<LinkabilityReport>`
  - `pub fn compute_timing_shield(merkle_next_index: u64, seconds_waited: u64, bucket_standard: bool) -> TimingShieldScore`

- [ ] **Step 1: Write failing tests in `linkability_bfs.rs` covering Review Focus #2 & #5**
  Using a mock `SolanaGraphRpc`: (a) direct 1-hop SOL gas funding `Alice -> Ghost` returns `linked: true`, `hop_distance: Some(1)`, and offending signature; (b) 2-hop shared relayer fee-payer exclusion returns `linked: false` when only the known Privacy Cash relayer/pool `9fhQBbum...` touches both; (c) 2-hop indirect transfer `Alice -> Burner -> Ghost` returns `linked: true, hop_distance: Some(2)`; (d) assert `HttpSolanaRpc::build_get_tx_payload(sig)` serializes `"maxSupportedTransactionVersion": 1`.

- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -p janus-auditor`
  Expected: FAIL.

- [ ] **Step 3: Implement `rpc.rs` and `graph.rs`**
  In BFS traversal, ignore known public shared infrastructure programs/relayers (`Privacy Cash` pool/fee recipient, System/SPL Token/ComputeBudget/Jupiter shared programs) as connecting edges, while tracking all direct SOL/SPL balance transfers and shared private fee payers up to `max_hops = 3` (capped at `25` signatures per node for `<2s` response latency).

- [ ] **Step 4: Run tests to verify pass**
  Run: `cargo test -p janus-auditor`
  Expected: All BFS and RPC-payload tests PASS.

- [ ] **Step 5: Commit**
  `git add backend/crates/janus-auditor && git commit -m "feat(auditor): add 3-hop Solana v1 linkability BFS auditor and timing shield"`

---

### Task 3: `janus-venues` — Jupiter Perps + Pluggable `PredictionVenue` (`JupiterPrediction` + `World`) (`H22–H34`)

**Files:**
- Create: `backend/crates/janus-venues/Cargo.toml`
- Create: `backend/crates/janus-venues/src/lib.rs`
- Create: `backend/crates/janus-venues/src/predictions/mod.rs`
- Create: `backend/crates/janus-venues/src/predictions/jupiter.rs`
- Create: `backend/crates/janus-venues/src/predictions/world.rs`
- Create: `backend/crates/janus-venues/src/perps/jupiter_perps.rs`
- Test: `backend/crates/janus-venues/tests/venue_adapters.rs`

**Interfaces:**
- Consumes: `janus_core::oracle::FairValueVerdict`.
- Produces:
  - `#[async_trait] pub trait PredictionVenue: Send + Sync { fn id(&self) -> &'static str; async fn list_events(&self, limit: usize) -> Result<Vec<NormalizedEvent>>; async fn quote_order(&self, req: PredictionOrderReq) -> Result<PredictionQuote>; }`
  - `pub struct JupiterPredictionAdapter` (queries `https://api.jup.ag/prediction/v1/events`)
  - `pub struct WorldAdapter` (reads `WORLD_API_KEY` from env; maps `https://api.world.xyz/api/v1/events`, `https://quote-api.world.xyz`, `https://lander.world.xyz`)
  - `pub struct PredictionRegistry` (serves `World` when `WORLD_API_KEY` is configured + `JupiterPrediction` always)
  - `pub async fn fetch_perps_markets(client: &reqwest::Client) -> Result<Vec<PerpMarketSummary>>` & `pub fn compute_fixed_risk_sizing(risk_usdc: f64, entry: f64, stop: f64, max_leverage: f64) -> Result<SizedPerpTicket>`

- [ ] **Step 1: Write failing tests in `venue_adapters.rs` covering Review Focus #4**
  Assert: `PredictionRegistry::from_env(None)` initializes cleanly with `["jupiter_prediction"]` and zero panic/500; `PredictionRegistry::from_env(Some("test-key"))` activates `world` and injects `x-api-key` header in built requests; `JupiterPredictionAdapter::parse_events_json` parses real `api.jup.ag/prediction/v1/events` fixture cleanly; `compute_fixed_risk_sizing(50.0, 55.0, 50.0, 20.0)` returns exact notional size (`\$550`), implied leverage (`11x`), and `max_loss_usdc == 50.0`.

- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -p janus-venues`
  Expected: FAIL.

- [ ] **Step 3: Implement `predictions/` and `perps/jupiter_perps.rs`**
  Include live multi-venue price aggregator calling Jupiter Price v3, Binance, and Coinbase concurrently (`tokio::join!`) and passing quotes through `janus_core::evaluate_fair_value`.

- [ ] **Step 4: Run tests to verify pass**
  Run: `cargo test -p janus-venues`
  Expected: All venue & sizing tests PASS.

- [ ] **Step 5: Commit**
  `git add backend/crates/janus-venues && git commit -m "feat(venues): add Jupiter Perps sizing and pluggable Jupiter/World prediction adapters"`

---

### Task 4: `janus-api` — Rust `axum` Server & Privacy Telemetry Proxy (`H34–H44`)

**Files:**
- Create: `backend/crates/janus-api/Cargo.toml`
- Create: `backend/crates/janus-api/src/main.rs`
- Create: `backend/crates/janus-api/src/router.rs`
- Test: `backend/crates/janus-api/tests/api_routes.rs`

**Interfaces:**
- Produces HTTP JSON endpoints:
  - `GET /api/health` (reports active RPC, active prediction venues, `world_enabled: bool`)
  - `GET /api/privacy/telemetry` (proxies `api3.privacycash.org/config` + `/merkle/root` + live `TimingShieldScore`)
  - `POST /api/compliance/screen` (`403` on sanctioned pubkey)
  - `POST /api/audit/unlinkability` (runs 3-hop BFS `LinkabilityReport`)
  - `GET /api/perps/markets` & `POST /api/perps/size` (validates fair-value spread + computes fixed-risk Jupiter Perps ticket)
  - `GET /api/predictions/events` & `POST /api/predictions/quote`
  - `POST /api/receipts/viewing-key`

- [ ] **Step 1: Write failing integration tests in `api_routes.rs` using `tower::ServiceExt::oneshot`**
  Assert: `GET /api/health` returns `200` with `world_enabled: false` when `WORLD_API_KEY` is unset; `POST /api/compliance/screen` returns `403` for a seeded blocklisted pubkey; `POST /api/perps/size` returns `409 Conflict` when injected oracle prices diverge `>300 bps`; `POST /api/audit/unlinkability` returns exact JSON `LinkabilityReport`.

- [ ] **Step 2: Run tests to verify failure**
  Run: `cargo test -p janus-api`
  Expected: FAIL.

- [ ] **Step 3: Implement `router.rs` and `main.rs` with CORS & graceful error mapping**
  Ensure zero secrets are logged or persisted to disk; add `.env.example` documenting `SOLANA_RPC_URL`, `WORLD_API_KEY` (optional), and `PORT`.

- [ ] **Step 4: Run full Rust workspace tests**
  Run: `cargo test --workspace`
  Expected: All workspace unit and integration tests PASS.

- [ ] **Step 5: Commit**
  `git add backend/crates/janus-api .env.example && git commit -m "feat(api): add axum backend for privacy telemetry, compliance, linkability audit, and venues"`

---

### Task 5: Nuxt/TS Client-Side Privacy Engine & WebWorker Prover (`H44–H60`)

**Files:**
- Create: `frontend/app/composables/useSessionKey.ts`
- Create: `frontend/app/workers/prover.worker.ts`
- Create: `frontend/app/composables/usePrivacyCash.ts`
- Create: `frontend/app/composables/useJanusApi.ts`
- Test: `frontend/tests/session_privacy.spec.ts`

**Interfaces:**
- Produces:
  - `deriveSessionKeypair(signMessage: (msg: Uint8Array) => Promise<Uint8Array>, index: number): Promise<Keypair>`
  - `validateExitTarget(rootPubkey: string, targetPubkey: string): void` (throws if equal)
  - `usePrivacyCash()` (`shieldBucket(bucketUsdc, solLamports)`, `provisionSession(ghostPubkey, bucketUsdc)`, `reShieldExit(ghostKeypair)`)
  - WebWorker RPC `proveGroth16(witnessInput)` returning `{ proof, publicSignals }`

- [ ] **Step 1: Write failing Vitest specs in `session_privacy.spec.ts` covering Review Focus #1 & #3**
  Assert: `deriveSessionKeypair` with identical deterministic mock signature bytes produces the exact same `PublicKey` across two fresh invocations (`index = 0`), and a distinct `PublicKey` for `index = 1`; `validateExitTarget(alice, alice)` throws `"Direct exit to root wallet forbidden"`; `buildBucketPlan(50)` schedules both USDC and `0.05 SOL` relayer withdrawals.

- [ ] **Step 2: Run Vitest to verify failure**
  Run: `pnpm --dir frontend test`
  Expected: FAIL.

- [ ] **Step 3: Implement `useSessionKey.ts`, `prover.worker.ts`, `usePrivacyCash.ts`, and `useJanusApi.ts`**
  Adapt Privacy Cash's `EncryptionService.deriveEncryptionKeyFromSignature` + `depositSPL`/`withdrawSPL`/`deposit`/`withdraw` to accept Solflare's `signMessage` + `signTransaction` directly in browser memory and offload `snarkjs.groth16.fullProve` into `prover.worker.ts`.

- [ ] **Step 4: Run Vitest & TypeScript check**
  Run: `pnpm --dir frontend test && pnpm --dir frontend nuxi typecheck`
  Expected: All specs PASS, 0 type errors.

- [ ] **Step 5: Commit**
  `git add frontend/ && git commit -m "feat(frontend): add deterministic Solflare session derivation and WebWorker ZK prover"`

---

### Task 6: Nuxt/TS Familiar Trading UI — Obsidian & Roman Brass (`H60–H76`)

**Files:**
- Create: `frontend/app/assets/css/theme.css`
- Create: `frontend/app/components/IncognitoPill.vue`
- Create: `frontend/app/components/SessionModal.vue`
- Create: `frontend/app/components/PerpsTicket.vue`
- Create: `frontend/app/components/PredictionCard.vue`
- Create: `frontend/app/components/ProofDrawer.vue`
- Create: `frontend/app/pages/index.vue`
- Create: `frontend/app/pages/predictions.vue`
- Create: `frontend/app/pages/proof.vue`

**Interfaces:**
- Consumes `useSessionKey`, `usePrivacyCash`, `useJanusApi`.

- [ ] **Step 1: Build `theme.css`, layout shell, and `IncognitoPill.vue` + `SessionModal.vue`**
  Implement exact Obsidian & Roman Brass palette (`#090B0E` / `#10141A` / `#E5A93C` / `#10B981` / `#F43F5E`, `Inter` + `JetBrains Mono` `tabular-nums`), top bar `Incognito Session Pill` (`🟢 Unlinked Session #N · 0 Links`), fixed buckets (`\$25 / \$50 / \$100 / \$500`), live **Privacy Strength & Timing Shield Meter**, `Recover Existing Session` flow, and `Exit Privately` re-shield button.

- [ ] **Step 2: Build Perps view (`index.vue` + `PerpsTicket.vue`) & Predictions view (`predictions.vue` + `PredictionCard.vue`)**
  Perps mirrors Hyperliquid/Variational/Lighter: top ticker bar, `lightweight-charts` candlestick chart, clean 1-quote `Long/Short` ticket (`Risk Amount` + `TP/SL` + upfront Est. Entry/Liq/Fee), and bottom table with **`Verified · 0 Links`** badge. Predictions mirrors Polymarket/Kalshi: category filters, **`Yes 62¢ / No 38¢`** cards, probability chart, and **`Pay \$25 → To Win \$40.32`** incognito ticket (auto-shows World markets as soon as `WORLD_API_KEY` is active).

- [ ] **Step 3: Build `ProofDrawer.vue` & `proof.vue`**
  Let any user or judge run a live 3-hop Solscan/graph check between `Alice.sol` and `Ghost_N` (`0 links` proof), inspect Solscan links, and download a local **Compliance & Tax Viewing Key JSON** receipt.

- [ ] **Step 4: Build & typecheck Nuxt production bundle**
  Run: `pnpm --dir frontend build`
  Expected: Clean Nuxt production build with zero errors.

- [ ] **Step 5: Commit**
  `git add frontend/ && git commit -m "feat(ui): build Hyperliquid/Polymarket-inspired Obsidian & Brass trading UI"`

---

### Task 7: Mainnet Proof Pack, Negative Verification & 90s Demo (`H76–H88`)

**Files:**
- Create: `scripts/verify_proof_pack.sh`, `CLAIMS.md`, `README.md`

- [ ] **Step 1: Write `scripts/verify_proof_pack.sh` (zero-key negative/refusal + live checks)**
  Assert: `cargo test --workspace` passes; `pnpm --dir frontend test` passes; `POST /api/compliance/screen` refuses sanctioned wallet (`403`); `POST /api/perps/size` refuses `>300 bps` oracle wick (`409`); `POST /api/audit/unlinkability` catches a real linked test pair (`linked: true`) and clears the real Privacy Cash mainnet session (`linked: false, link_count: 0`).

- [ ] **Step 2: Execute real mainnet proof sessions (`\$25–\$50` USDC + `0.05 SOL` each)**
  Run at least 2 real end-to-end mainnet sessions on Jupiter Perps and Prediction markets, capture Solscan tx hashes into `CLAIMS.md` with honest disclosures (`0.35%` Privacy Cash withdraw fee, timing-correlation caveat, `WORLD_API_KEY` status), and verify `verify_proof_pack.sh` exits `0`.

- [ ] **Step 3: Freeze code 2h early, record 90s demo video & submit**
  Demo flow: Connect Solflare → shield `\$50` → open live Jupiter Perps SOL long + prediction bet with zero wallet popups → click **`Check My Privacy`** + open Solscan live proving **0 graph links** → download Viewing Key JSON → submit on `hackathons.solana.com/hackathons/perps-and-prediction-markets` before **Tue Dec 8, 2026, 4:00 PM ET**.

- [ ] **Step 4: Final commit**
  `git add README.md CLAIMS.md scripts/verify_proof_pack.sh && git commit -m "docs: add mainnet proof pack, claims verification, and submission README"`

---

## Self-Review Results

1. **Spec Coverage:** Every decision from `hackathon_plan_v2.md` (signer unlinkability via `Privacy Cash`, deterministic `signMessage` session recovery, bundled gas funding, fixed buckets + Timing Shield + re-shielded exits, OFAC + Viewing Key receipts, Rust `axum` + Nuxt/TS stack, Obsidian & Roman Brass UI, Hyperliquid/Lighter/Variational/Polymarket/Kalshi UX, `World` plug-and-play adapter) maps 1:1 to Tasks 0–7.
2. **Step Scan:** Every task has explicit files, exact function/type signatures, runnable commands, and concrete expected outputs with zero placeholders.
3. **Type Consistency:** Names (`screen_wallet`, `validate_bucket`, `evaluate_fair_value`, `validate_exit_recipient`, `build_viewing_key_receipt`, `audit_unlinkability`, `PredictionVenue`, `deriveSessionKeypair`) match consistently across all tasks.
4. **Review Focus Coverage:** All 5 uncovered failure modes (tab crash reload, 1-hop SOL gas leak, direct root exit/non-bucket, missing `WORLD_API_KEY` / oracle wick, sanctioned deposit / v1 `-32015` RPC error) are pinned to explicit tests in Tasks 1, 2, 3, and 5.
5. **Proportion Check:** Plan stays concise (~270 lines) with interfaces and test assertions rather than full implementation transcripts.
