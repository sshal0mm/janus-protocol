# Measured Claims (`CLAIMS.md`)

Every measurement below comes directly from running production endpoints, Solana mainnet transactions/simulations, unit/SBF test suites, or Chromium browser runs on **Dec 5-8, 2026**. Zero projections.

---

## 1. Live Production Deployment (`https://janus.sshal0mm.dev`, Dec 6, 2026)

- **Stack running in isolated Docker on a dedicated host (`janus_api`, `janus_web`, `janus_edge`, `janus_tunnel`):**
  - `GET /api/health` → `HTTP 200` (`service: "janus-api"`, `prediction_venues: ["world"]`, `world_enabled: true`, `ofac_sol_count: 4`).
  - `GET /api/phoenix/markets` → `HTTP 200` (**`115`** live Phoenix perpetual markets served over gzip/brotli + live WS L2 stream).
  - `GET /api/phoenix/sparks?symbols=SOL,BTC` → `HTTP 200` (`24` hourly candles per symbol).
  - `GET /api/exec/context` → `HTTP 200` (warm Solana blockhash refreshed every `2s` + live priority fee `cu_price_micro_lamports`).
  - `GET /api/predictions/feed?section=trending&limit=5` → `HTTP 200` (live World prediction events across `6` categories).
  - Production frontend routes (`/`, `/perps`, `/perps/SOL`, `/predictions`, `/portfolio`, `/proof`) → all **`6 / 6` `HTTP 200`**.
  - `HEAD /circuits/transaction2.wasm` → `HTTP 200` (`3,208,099` bytes served cleanly).

---

## 2. Live Mainnet Simulation Suite (`node scripts/mainnet_sim_e2e.mjs`, Dec 8, 2026)

All live suites below are built by production `https://janus.sshal0mm.dev`, serialized in exact browser `VersionedTransaction` wire format, and executed against live Solana mainnet accounts via Helius `simulateTransaction` (`sigVerify: false`, `replaceRecentBlockhash: true`, `$0.00` spent; exact CU and byte counts vary slightly per run based on dynamically discovered live mainnet stand-in accounts, market orderbooks, and position-slot reallocation):

- **Fresh Shield Registration (`32` positions) + Native Ember Deposit (`$20`) + Instant Withdraw (`$10`):**
  - Unregistered EOA stand-in (`71mU…LJz9`) → `err: null`, **`102,030 CU`**, **`1,147 / 1,232 B`**.
  - Verified logs: `Trader registered successfully with 32 max positions`, capability toggles enabled (`PlaceLimitOrder`, `PlaceMarketOrder`, `RiskReducingTrade`).
- **Phoenix Eternal Isolated Market Long (`ETH`, `0.007 ETH` @ `$1,453`):**
  - Registered retail trader (`96GL…PDEZ`, `$23.95` collateral) → `err: null`, **`225,878 CU`**, **`750 / 1,232 B`**.
  - Verified logs: `RegisterTrader`, `ReallocTrader` (`size: 280 -> 320, capacity: 1 -> 2`).
- **Phoenix Eternal Isolated Market Long + Atomic On-Chain TP & SL:**
  - `0.007 ETH` (`TP $1,670.95`, `SL $1,307.70` with `2%` IOC execution buffer) → `err: null`, **`233,116 CU`**, **`884 / 1,232 B`**.
- **Phoenix Eternal Native Withdraw + Instant Ember Unwrap (`$5.00 USDC`):**
  - Registered retail trader (`96GL…PDEZ`) → `err: null`, **`55,093 CU`**, **`890 / 1,232 B`**.
  - Verified logs: `Withdraw request processed successfully: 5000000`, `Transferring 5000000 tokens from global vault`.
- **Jupiter Prediction YES Buy:**
  - `ok: true, skipped: true` (`Disabled (World-only mode)` when `WORLD_API_KEY` is active; earlier Dec 6 non-US simulation measured `POLY-1339768` at `98,084 CU`, `855 / 1,232 B`).
- **World Prediction YES Buy (`WXUCL-26DEC082000PSAIAVIL-AVIL`, `$2.00`):**
  - → `err: null`, **`369,631 CU`**, **`768 / 1,232 B`**, logs: `Instruction: Swap`, `Initialize the associated token account`.
- **`janus-guard` Protected Shield Exits, Compliance & Live Security Endpoints:**
  - `POST /api/compliance/exit-check`: `HTTP 200` for distinct exit addresses, **`HTTP 403`** refused on direct exit back to source wallet.
  - `0.01 SOL` exit + `janus-guard` `Tag 2` (`AssertExitUnlinkability`) → `err: null`, **`1,272 CU`**, **`436 / 1,232 B`** (`Program JANU…JBwf success`).
  - `$5.00 USDC` exit + idempotent ATA + `janus-guard` `Tag 2` → `err: null`, **`16,262 CU`**, **`604 / 1,232 B`** (`Program JANU…JBwf success`).
  - Illegal self-exit back to root with `Tag 2` → atomically aborts `Custom(24577)` (`0x6001`) at **`861 CU`**, **`404 / 1,232 B`**.
  - `Tag 1` (`AnchorReceipt`) `JANUSVK1` PDA init → `err: null`, **`5,925 CU`**, **`372 / 1,232 B`** (`Program JANU…JBwf success`).
  - Live production API checks: `GET /api/health` (`ofac_sync_history`: `1`), `POST /api/exec/send` index-1 OFAC (`HTTP 403`), `POST /api/privacy/nullifiers/check` on `11111111111111111111111111111111` (`HTTP 200`, `spent: [false]`), `GET /api/wallet/signatures` (`HTTP 200`, `5` sigs), `POST /api/audit/unlinkability` on Demo Root `JAnuSCo5…` / Shield `2yJpvy…` (`HTTP 200`, `Grade A+`, `truncated: false`).

*(Live production runs World-only prediction markets by default because Jupiter Prediction's `POLY-*` flow blocks US server IPs with `unsupported_region`; `JUPITER_PREDICTION_ENABLED=true` re-enables the optional adapter on non-US hosts. All enabled live production flows (Phoenix 4/4, World, and Shield exits) pass `err: null` on `node scripts/mainnet_sim_e2e.mjs`. Live user-signed Privacy Cash V2 + 1-click Gas Swap + Phoenix Eternal Perps + World buy/sell + Shield exit + `janus-guard` deploy/exit/PDA mainnet receipts (`29` core workflow txs across Sections 5A-5D) are recorded in Section 5 below.)*

---

## 3. Pinocchio SBF Guard, Browser ZK Proving & Test Suites

| Measurement | Verified Output | Exact Command |
| :--- | :--- | :--- |
| **Pinocchio SBF Binary (`janus_guard.so`)** | **`5,816` bytes** (`no_std`, `opt-level = "z"`, fat LTO, `strip`, `0.03042412 SOL` measured mainnet deploy rent) | `cargo-build-sbf --manifest-path programs/janus-guard/Cargo.toml` |
| **Pinocchio `LiteSVM 0.18.3` Suite** | `AssertExitUnlinkability` (salted SHA-256 `sol_sha256`, zero plaintext root on-chain): **`848 CU`** (`0x6001` root/ATA revert); `AnchorReceipt`: **`5,623 CU` base**, `+1,500 CU` per PDA bump retry (`5,623-10,123 CU` measured across runs, prefunded or not); **`7 / 7` passing** | `cargo test --manifest-path programs/janus-guard-tests/Cargo.toml -- --nocapture` |
| **Browser Groth16 Proving (`transaction2.wasm`)** | **`2,474 ms`** live inside Chromium WebWorker (`7` bn128 public signals); Node CLI: **`2,770 ms`** prove / **`9 ms`** verify | Browser `Shield` flow & `node scripts/spike_gate.mjs` |
| **Rust Workspace (`5` crates)** | **`36 passed, 0 failed, 1 ignored`** (`janus-api` 14 incl. Ember/Phoenix PDA, Privacy Cash ALT/nullifier routes, `451` region mapping, `phoenix_register_send` static-tx OFAC screen, & canonical `recipientAta` + OFAC withdrawal enforcement; `auditor` 8, `core` 5, `solana` 3 + 1 live `#[ignore]`, `venues` 6) | `cargo test --workspace` |
| **Frontend Test, Typecheck & Bundle** | **`23 / 23` Vitest specs** (compulsory 2FA PIN enforcement + common/sequential PIN rejection + HKDF parity + Privacy Cash V2 browser engine/Borsh/Groth16 serialization + 96-bit MTU-safe UTXO blinding `<= 760 B` payload + unconfirmed note pre-persistence + 600s confirmation-guarded dismiss/reconcile + nullifier spent-note cleanup + encrypted-only multi-note persistence + legacy v2 plaintext scrubbing + `XChaCha20-Poly1305` encrypted split backups & `Ed25519` + `janus-guard` Tag 1 & Tag 2 builders), `nuxt typecheck` **`0` errors**, entry chunk **`264 kB`** (`98 kB` gzip) | `pnpm --dir frontend test && pnpm --dir frontend typecheck && pnpm --dir frontend build` |
| **Refusal & Gate Checks (`:18080`)** | **`9 / 9` PASS** (`/api/health` `200`, removed `/api/audit/history` `404`, OFAC SOL `42RL...yoHi` screen & order `403`, root self-exit `403`, disabled Jupiter Prediction `404`, live `/api/perps/markets`, World events & Privacy telemetry `200`) | `./scripts/verify_proof_pack.sh` |
| **Privacy Cash Mainnet Pools** | SOL tree `nextIndex = 917,630+`, USDC tree `nextIndex = 109,776+`, CORS `OPTIONS 204` / `GET 200` | `GET /api/privacy/telemetry` |

---

## 4. Fees & Trust Boundaries

- **Fee Schedule:**
  - **Phoenix Eternal (`EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih`):** `0.035%` taker / `0.005%` maker, `~0.010 SOL` one-time Shield onboarding measured live on mainnet (`0.008404 SOL` trader PDA register + `0.001518 SOL` Ember `phUSD` ATA), plus `~0.00238 SOL` first isolated position PDA rent; `~0.19%` Ember instant unwrap fee measured live on mainnet (`$2.00 -> $1.996223 USDC`); optional Janus Flight builder fee when configured.
  - **Privacy Cash (`api3.privacycash.org`):** `0%` on deposit; `0.35%` + account rent (`~0.006 SOL` / `~$0.38 USDC`, measured live as `6,035,000` lamports / `381,225` micro-USDC) on relayed withdrawals (minimum `0.01 SOL` or `$2.00 USDC`).
  - **Jupiter Ultra (`api.jup.ag/ultra/v1`):** Powers Janus's 1-click gasless `USDC -> SOL` Shield gas refill (`POST /api/shield/gas-swap/order` & `/execute`, `$0.25` UI minimum, works at `0.000000 SOL` using sponsored/gasless execution; measured live on mainnet at slot `478577256`: `$0.75 USDC -> +0.012008 SOL`, `~0.02%` fee).
  - **World (`world.xyz`):** Primary live prediction venue (`$1.00` UI minimum across Sports, Crypto, Economics, Weather, Finance, and Politics); uses `CASH` settlement via partial-signing and `lander.world.xyz`, with `~0.0016 SOL` buy / `~0.0030 SOL` 2-ATA swap rent on DFlow sells. (Optional `JupiterPredictionAdapter` remains disabled when `WORLD_API_KEY` is active unless `JUPITER_PREDICTION_ENABLED=true` is set on a non-US host.)
- **Cryptographic vs. Operational Boundaries:**
  - **Non-custodial Private Wallet (Compulsory 2FA):** Derived purely in browser WebCrypto from root wallet `signMessage` + compulsory 6+ character Session PIN (`210k`-round `PBKDF2-SHA256` + `HKDF-SHA256`); backend receives zero private keys and pending Privacy Cash notes are stored strictly encrypted (`XChaCha20-Poly1305`, zero plaintext fallback). Requires wallet software `signMessage`.
  - **Privacy Cash Pools:** Groth16 enforces `extDataHash`, nullifiers, and balance conservation on-chain (`9fhQBbum...`); Privacy Cash remains upgradeable via Squads `AWexibG...`. Once inside plaintext venues, order amounts are public at the venue level (isolated margin only is enabled in Janus).
  - **Phoenix & Ember:** Native Rust PDA builders for Ember wrap/unwrap and Phoenix `DepositFunds`/`WithdrawFunds` match `@ellipsis-labs/rise`, while registration and isolated order/TP-SL builders proxy through `janus-api` so user IPs never touch Phoenix endpoints.
  - **OFAC SDN & Execution Screening:** All build, relay, and broadcast routes (including `POST /api/exec/send`, `/api/perps/execute`, `/api/phoenix/register/send`, `/api/predictions/execute`, `/api/privacy/relay/deposit`, `/api/privacy/relay/withdraw` incl. canonical `recipientAta` PDA verification, and `/api/shield/gas-swap/execute`) screen **every static transaction account key** (and withdrawal target/ATA keys) against the embedded Treasury SDN SOL registry + startup/on-demand GitHub mirror sync (`/api/compliance/sync-ofac`).
  - **Forensics & Pinocchio Guard:** `janus-auditor` runs deterministic 6-vector BFS over Solana JSON-RPC v1; `janus-guard` (`5,816 B`) is deployed live on mainnet at [`JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf`](https://solscan.io/account/JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf) (ProgramData `8RqbrgvTLFnER5BhzF8u2stzHjSBRZ3ND43EJmfBv8rp`, `0.03042412 SOL` upgradeable authority `JAnuSCo5...`), enforces salted-hash exit unlinkability in `SessionModal.vue` (`822 CU` on mainnet, `0x6001` self-exit abort, zero plaintext root pubkey on-chain), and exposes `Tag 1: AnchorReceipt` (`JANUSVK1`) in `proof.vue` (Viewing Keys distinguish `realized_pnl_usdc`, `unrealized_pnl_usdc`, and `fees_excluded: true`). Because the Shield is a browser EOA rather than a PDA custody vault, `janus-guard` protects Janus-built exits against UI/builder defects rather than raw off-platform RPC signing; `JAnuSCo5...` holds the deploy/upgrade authority for the demo `JANUsAZb...` deployment.

---

## 5. Broadcasted Mainnet Signatures (Dec 6-8, 2026)

Executed end-to-end across **`https://janus.sshal0mm.dev`** and **`JANUsAZb…JBwf`** with real mainnet funds (`err: null` on all `29` core workflow transactions):

- **Root Wallet:** `JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa`
- **Derived Shield:** `2yJpvykzisFt2FbVPX54KSxwPswwgVytZhmBV6xrqAu1`
- **Fresh Exit Wallet:** `HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX`
- **`janus-guard` Program ID:** [`JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf`](https://solscan.io/account/JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf) (ProgramData [`8RqbrgvT…mfBv8rp`](https://solscan.io/account/8RqbrgvTLFnER5BhzF8u2stzHjSBRZ3ND43EJmfBv8rp))

### 5A. Unified Single-Session Mainnet End-to-End Run (Dec 8, 2026 · 10 txs, 100% via `janus.sshal0mm.dev` & `JANUsAZb…JBwf`)

*(Prior Root pre-fund setup swapped `0.036 SOL -> ~2.12 USDC` on `JAnuSCo5…` via Jupiter Ultra at slot `479067473`, [`3RnQBo93…QDmwYU9n`](https://solscan.io/tx/3RnQBo93R6jLGhuCbjzDoKZ7koHzjyFyHhdhSjdHwvNSyfmEUop1ZkaqGmDDoiBQ7TJRqK9W32amAYuiQDmwYU9n); reused already-registered Shield `2yJpvy…` then executed all `10` steps consecutively through Janus APIs and Janus's V2 Groth16 engine.)*

| # | Flow | Amount / Outcome | Slot | Confirmed Mainnet Signature |
| :---: | :--- | :--- | :---: | :--- |
| 1 | **Privacy Cash V2 Deposit (USDC, Janus engine)** | `2.14 USDC` (`JAnuSCo5…` -> pool, `1,199 B`, `2,217 ms` prove, `257,705 CU`) | `479070789` | [`3kJWydaw…eDYAPcEJa`](https://solscan.io/tx/3kJWydawMXbi7aomQX6HDfXDoLgiCmaTKaFN527uFY3Vn96nwnotNfheT27qeLZzp2xiYMs1DPyXPeCeDYAPcEJa) |
| 2 | **Privacy Cash V2 Withdraw (USDC, Janus engine)** | `1.778577 USDC` net -> Shield (`0.361423` fee, `1,803 ms` prove, `262,005 CU`) | `479070827` | [`4kxmVn3K…mNi4JSKXaR`](https://solscan.io/tx/4kxmVn3KoM2KWUzyM7kCGs5QgHLfHUr2eykVpoQUYzgGxoo1AGvYHDqvSzXqk8LQJ9Ru8itXkZqpdjmNi4JSKXaR) |
| 3 | **1-Click `Get SOL Gas` (`Jupiter Ultra v1`)** | `$0.25 USDC` -> `+0.004226 SOL` (`76,002 CU`) | `479070845` | [`45YR692V…PqL8gXDQuHpR`](https://solscan.io/tx/45YR692VYZ8V9jDcoNFNrTmsFcVwcG5XyA4o9NS8RwYU2k3xKvaq4pgpvCyfv22RCGzMExLWBKBePqL8gXDQuHpR) |
| 4 | **Ember `wrap` + `DepositFunds`** | `$1.40 USDC` -> Phoenix cross-margin (`26,313 CU`) | `479070854` | [`2ad6v7uv…MM3a7wys9A`](https://solscan.io/tx/2ad6v7uvH2hJVoyB9yuMscXG3JPRAyympKEnqCKRSmsT2di4ZvUmf5kbctpsvDp6DnMFEcZL87TeujMM3a7wys9A) |
| 5 | **Phoenix `SOL-PERP` Open** | Isolated `0.17 SOL LONG` (`$59.11`, `$1.38` margin, `200,049 CU`) | `479070883` | [`2taiyAMH…nY4c5pB4x`](https://solscan.io/tx/2taiyAMHS8zRWWsXVmAmmq8bvXeRUzkaA1iN8ymYcDoxdqiwYYseYb1QjKCFCPyQs8LcRnQ5ogwqMCNnY4c5pB4x) |
| 6 | **Phoenix `SOL-PERP` Close** | `reduce_only` market close `0.17 SOL` (`194,091 CU`) | `479070918` | [`2THeLR3P…aLFtdDvShk`](https://solscan.io/tx/2THeLR3PyV6SXM1LoY5CmgSQeGNH95QTr52Hdyj4F12JbWD32VGQ2FKEdqNtjY9n66u4RLmPvNSJsfaLFtdDvShk) |
| 7 | **Ember `Move to Shield`** | `+1.389063 USDC` instant unwrap back to Shield (`48,288 CU`) | `479070946` | [`5fnipi2Q…ciRJ81ng5L4`](https://solscan.io/tx/5fnipi2QwcwxMAQY6upue88QBo7Pz3hhLY2buy3EuapAAtFyoCoWQ97Nq1tRaxXhgfAZjuH6XAMDQciRJ81ng5L4) |
| 8 | **World Prediction Buy** | `$1.10` -> `2.168795` **PSG YES** (`Aston Villa vs PSG`, `365,958 CU`) | `479070974` | [`ifuy5PKb…rwUWpRPs7`](https://solscan.io/tx/ifuy5PKbMwT24dK9XDMsQ7BjJp6osonPJSYseQ8ShrerX1VoLBjeC8NCX1RoYxxwQtiMSLjUqRMPuCrwUWpRPs7) |
| 9 | **World Prediction Sell** | Sold `2.168795` **PSG YES** -> `$1.056610 USDC` (`199,602 CU`) | `479071001` | [`5DLy4KTt…BZCC1oZETq`](https://solscan.io/tx/5DLy4KTtDgTPPpTfvQUJPxHFazJiCSLcka7CaHjL32uiK2Ant7XiDJcvPC2D8rr31WLSdsRk5xnggQBZCC1oZETq) |
| 10 | **Guarded Shield USDC Exit (`Tag 2`)** | `1.474250 USDC` Shield -> Fresh Exit `HpUxbW…` (`2,368 CU` guard, `10,181 CU` total) | `479071009` | [`2dev1GgM…f7XBJ9QdWg`](https://solscan.io/tx/2dev1GgMz5tP1jgetMjZifnUBsRQSYpnwYJQ9nE1wxS4U9CY35q5idfx5ChsG8sK4jtgdatCTZJE7af7XBJ9QdWg) |

### 5B. Prior Phoenix Perpetuals & 1-Click Gas Swap Round-Trip (Dec 7, 2026 · 9 txs)

| # | Flow | Amount / Outcome | Slot | Confirmed Mainnet Signature |
| :---: | :--- | :--- | :---: | :--- |
| 1 | **Privacy Cash Deposit (USDC, SDK)** | `5.10 USDC` (`JAnuSCo5…` → pool) | `478576775` | [`63zNtog5…hhRqs395NH`](https://solscan.io/tx/63zNtog5W6tAQhaFbYDqoJSncUF7xGBNtZDARW7kWCqhm4g8rELDzpcxgjqiumtqz7nJBKjzgdYDSkhhRqs395NH) |
| 2 | **Privacy Cash Withdraw (USDC, SDK)** | `4.707686 USDC` net → Shield (`0.392314` fee) | `478576839` | [`3SmUA4tB…bbLkxmVtauY`](https://solscan.io/tx/3SmUA4tBwynLrRSQM2kArUyrFKXfsTQDzf7X2tQj45yz1DKemeuPUTCHeDpNFHAzK5uPrLNEr7EysbbLkxmVtauY) |
| 3 | **1-Click `Get SOL Gas` (UI)** | `$0.75 USDC` → `+0.012008 SOL` (`Jupiter Ultra v1`, gasless) | `478577256` | [`zBsNnS2K…ukT1L9vNo3`](https://solscan.io/tx/zBsNnS2KQ8Ln3eAT7No2b4S58GbHYpBLB6ePxKM4p2MmWKTgeuE64Ke8HDkDBrKcFsdB5F8Fpe9NKukT1L9vNo3) |
| 4 | **Phoenix `register` (UI)** | `32` positions onboarder co-signed (`-0.008404 SOL`) | `478577287` | [`48AArdaC…GZjknAUco8`](https://solscan.io/tx/48AArdaCQinYU9fyLJStLcaDS28ftj6dUBeaWJtgn69SpjfxBcf9FcvGUTbMLCHCUSCAAMKX7LHCQEGZjknAUco8) |
| 5 | **Ember `wrap` + `DepositFunds` (UI)** | `$2.00 USDC` → Phoenix margin (`-0.001518 SOL`) | `478577294` | [`44STHqS8…KYe1UL66R9d`](https://solscan.io/tx/44STHqS8FVaeVbKmcZYa2kUeG5jtEhVmNhiDxXXjDLWPMtBU73LmhgSVJwNxqErS9rkSjNEn6D9VHKYe1UL66R9d) |
| 6 | **Phoenix `SOL-PERP` Open (UI)** | Isolated `0.16 SOL LONG` (`5x`, `$62.27`, `-0.002381 SOL`) | `478577316` | [`3P3tGWb2…JT9qdK98h3Q`](https://solscan.io/tx/3P3tGWb2rqPhAiajeBDpkV434G1PCEpEe3Yk1L4apTGvgZLznYx1Hx737oxcjorHayKjos5SrZ5ewJT9qdK98h3Q) |
| 7 | **Phoenix `SOL-PERP` Close (UI)** | `reduce_only` market close (`$2.00` margin settled) | `478577363` | [`5vuSVMVD…QK397wUyHh`](https://solscan.io/tx/5vuSVMVDvJmEqEHfxdauuYamLGpwQMB7z42BLdpn8H7b8bpNXF9E2UFk4bKomdacfHdqXGS82dzGVkQK397wUyHh) |
| 8 | **Ember `Move to Shield` (UI)** | `+1.996223 USDC` instant unwrap back to Shield | `478577387` | [`gf1xdDyb…FdtU13PRkP`](https://solscan.io/tx/gf1xdDybj8y1M9C51Tv8TyNrH2gwR8tfjAJCU9ZrbAt23bfXT3J4vovrPS4m19d3K25ZDSU4SQAFsFdtU13PRkP) |
| 9 | **Shield Withdraw USDC (UI)** | `3.953909 USDC` → Fresh Exit Wallet `HpUxbW…` | `478577414` | [`2zh4tHGH…9fcj1Fg7Yx`](https://solscan.io/tx/2zh4tHGHxpemzCHF23rFHS43PMrKF2omffLXa89rfb52GsUreUoaCmp2HudzTnCLgFezV7pbumiSRc9fcj1Fg7Yx) |

### 5C. Prior World Prediction Round-Trip (Dec 6, 2026 · 7 txs)

| # | Flow | Amount / Outcome | Slot | Confirmed Mainnet Signature |
| :---: | :--- | :--- | :---: | :--- |
| 1 | **Privacy Cash Deposit (USDC, SDK)** | `2.20 USDC` (`JAnuSCo5…` → pool) | `478319504` | [`2jxHjFYY…BPjkEidnak`](https://solscan.io/tx/2jxHjFYYgW6JdbYgNqDGm6EHeY5UAJQuo2eW1Ppfc2KWWmbowoqGpmKC6ie43HdrQLGLdLq3aGCqYJBPjkEidnak) |
| 2 | **Privacy Cash Withdraw (USDC, SDK)** | `1.818775 USDC` net → Shield (`0.381225` fee) | `478319571` | [`435RgrtQ…9XV7ejj3c6`](https://solscan.io/tx/435RgrtQMvLZDWZXHj9Q6r558nwgJ7fvH1vk7PNumXJ8cpJ36ADPuTUGizYDP5MhFyXVvkuWZZT6EA9XV7ejj3c6) |
| 3 | **Privacy Cash Deposit (SOL, SDK)** | `0.010000 SOL` (`JAnuSCo5…` → pool) | `478322091` | [`64ehKqGQ…jRoWsFo9a3K`](https://solscan.io/tx/64ehKqGQqsYnWrhtVzi9yYVPHyhWPcPA4V9kgpw8pSvB2eE4BNzGrL1g48Z3dnRHv4XDUL7T4bpyBJRoWsFo9a3K) |
| 4 | **Privacy Cash Withdraw (SOL, SDK)** | `0.003965 SOL` net → Shield (`0.006035` fee) | `478322141` | [`5MMUT2Lj…4eKvrPxGUTJ`](https://solscan.io/tx/5MMUT2LjBw8W3rrS8BaAWdAAEn4oaEFX3WSU45m9bYLd8aRpP95tYLotip3U7wgbG2G8fGGymxLWd4eKvrPxGUTJ) |
| 5 | **World Prediction Buy (UI)** | `$1.50` → `1.539287` **CHI Bears YES** (`WXNFL-26DEC06JACCHI`) | `478324810` | [`5bViNjSx…XF9zUYHYhK`](https://solscan.io/tx/5bViNjSxDPhVwP7Ld8hwaLGKqg5W12PhkLdSeKQXk46b5ARvn3vcc74Jt5ZVyHne4MjGvWHLgMPYsmXF9zUYHYhK) |
| 6 | **World Prediction Sell (UI)** | Sold `1.539287` **CHI Bears YES** → `$1.534583 USDC` (`+$0.035`) | `478331155` | [`9gEFDg72…TFA9NBBiz`](https://solscan.io/tx/9gEFDg72XPviYBtBMSXkXXU7j8nTcDLExLJJQW2mQdchbnpprL2sCWrTefCrP8mE46p77eqtYnC4kHTFA9NBBiz) |
| 7 | **Shield Withdraw USDC (UI)** | `1.853358 USDC` → Fresh Exit Wallet `HpUxbW…` *(self-exit to Root blocked pre-flight)* | `478332361` | [`4Msms5yj…UQLGXVJHf`](https://solscan.io/tx/4Msms5yjwVHphiyHaDyJQdzHoDUVYq2yBWngfv2AqZzDDGKyV9mMsiuaN1s5KRjTH34rFTUXnQfvu3bUQLGXVJHf) |

### 5D. Live Mainnet Pinocchio Guard (`JANUsAZb…JBwf`, Dec 8, 2026 · 3 txs + 1 revert sim)

| # | Flow | Amount / Outcome | Slot | Confirmed Mainnet Signature |
| :---: | :--- | :--- | :---: | :--- |
| 1 | **`janus-guard` Mainnet Deploy** | `5,816 B` SBF at `JANUsAZb…JBwf` (`0.03042412 SOL` rent, upgradeable) | `478775891` | [`3sDBYkKP…p59qvyn2nE`](https://solscan.io/tx/3sDBYkKPQGHkKfPQBX4iZZVemuAo4RnCvw28DtD4WwyzHwsmmT3z8KpT7pLhNgFWjeU2WjrWXMwyaop59qvyn2nE) |
| 2 | **Guarded Shield SOL Exit (`Tag 2`)** | `0.001 SOL` Shield → Fresh Exit `HpUxbW…` (`822 CU` guard, `1,272 CU` total) | `478776234` | [`YEeXzPCb…QBQG3u3Lrn`](https://solscan.io/tx/YEeXzPCbEVm4CWp9DCMzAi3K76eBGeHrLktaGW57P2bctRnfb3PTa1hF3uPxzzzPrzGSVhmQ8qgtjQBQG3u3Lrn) |
| 3 | **Anchor Viewing Key PDA (`Tag 1`)** | `129 B` `JANUSVK1` PDA [`DXgh5Bp8…HnYsPd`](https://solscan.io/account/DXgh5Bp8Q12fniWMQfeuiMaALRtLnMKDX7oeV5HnYsPd) (`7,125 CU` guard, `0.00130556 SOL`) | `478776249` | [`3M2TDtaT…LynHuLYSoK`](https://solscan.io/tx/3M2TDtaTa8yb3ZnpzqdtyTjeZGGyvDJmqjTxS8kW9wiXt6MDU41edJ67JVMVF7sRzwVekc8999ydFbLynHuLYSoK) |

- **Mainnet `simulateTransaction` Self-Exit Refusal (`Tag 2`):** Transfer from Shield `2yJpvy…` to Root `JAnuSCo5…` with `AssertExitUnlinkability` aborted atomically at `711 CU` guard (`861 CU` total) with `Custom(24577)` (`custom program error: 0x6001` `ERR_FORBIDDEN_ROOT_EXIT_LINK`).

### Live Zero-Link Exposure Audits (`POST /api/audit/unlinkability`)
- **Dec 8 (Post-Unified 10-Tx Single-Session Run) Root (`JAnuSCo5…`) ↔ Shield (`2yJpvy…`):** **`Grade A+`**, `linked: false`, `link_count: 0`, `hop_distance: null`, `nodes_scanned: 3`, `txs_inspected: 29`, `truncated: false`, `vectors_triggered: []`.
- **Dec 8 (Post-Unified 10-Tx Single-Session Run) Root (`JAnuSCo5…`) ↔ Fresh Exit (`HpUxbW…`):** **`Grade B (partial)`**, `linked: false`, `link_count: 0`, `hop_distance: null`, `nodes_scanned: 3` (`4` at `max_sigs_per_node=50`), `txs_inspected: 25` (`79` at `50/node`), `truncated: true` (depth-1 Shield now exceeds the 20-tx/node scan cap), `vectors_triggered: []`. (Prior Dec 8 pre-unified check scored `Grade A+`, `20` txs, `truncated: false`.)
