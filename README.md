<div align="center">

# Janus

**Trade real Solana liquidity. Leave zero link to your main wallet.**

Fund a non-custodial browser Shield through Privacy Cash, trade regular USDC across `115` Phoenix perpetual markets and World prediction markets with IP isolation and zero per-trade pop-ups, and withdraw with unlinkability enforced atomically on-chain by Janus's own `5,816 B` Pinocchio guard.

[**Live app**](https://janus.sshal0mm.dev) · [**Mainnet guard (`JANUsAZb…JBwf`)**](https://solscan.io/account/JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf) · [**Measured evidence**](CLAIMS.md)

</div>

<table>
  <tr>
    <td align="center" width="33%">
      <a href="docs/screenshots/phoenix-perps-live.png"><img src="docs/screenshots/phoenix-perps-live.png" alt="Live Phoenix SOL-PERP isolated position on Janus" /></a>
      <br /><sub><b>115 Phoenix Perp Markets</b> · Isolated margin &amp; TP/SL</sub>
    </td>
    <td align="center" width="33%">
      <a href="docs/screenshots/shield-gasless-swap.png"><img src="docs/screenshots/shield-gasless-swap.png" alt="1-click gasless USDC to SOL Shield swap via Jupiter Ultra" /></a>
      <br /><sub><b>0 SOL Cold Start</b> · 1-click gasless USDC to SOL</sub>
    </td>
    <td align="center" width="33%">
      <a href="docs/screenshots/privacy-proof-grade-a.png"><img src="docs/screenshots/privacy-proof-grade-a.png" alt="Live mainnet 6-vector forensic privacy audit" /></a>
      <br /><sub><b>6-Vector Privacy Proof</b> · Live mainnet Grade A+</sub>
    </td>
  </tr>
</table>

---

## The problem

1. **Public wallets leak every strategy and stop.** Trading Phoenix perps or World prediction markets from your main wallet exposes your PnL, sizing, entries, and liquidation levels to copy-traders and trackers.
2. **Encrypted-token pools have no real liquidity.** Phoenix Eternal and World only settle regular SPL USDC (`CASH` on World), so privacy wrappers trap traders inside empty custom markets.
3. **DIY burner wallets still get clustered.** Funding a fresh key directly leaves a 1-hop transfer on Solscan; reusing SOL fee payers, creating ATAs, closing token accounts, or hitting venue APIs from the same browser leaks the link anyway.

## Try it in 60 seconds (no wallet, $0)

1. Open [janus.sshal0mm.dev](https://janus.sshal0mm.dev), click **Start Trading**, and pick **Try Instant Demo ($0 · No Wallet)**. Janus derives a real browser Private Wallet (compulsory 2FA `PBKDF2` + `HKDF`) and seeds `$250.00` simulated USDC and `0.05` SOL.
2. Visit [`/perps/SOL`](https://janus.sshal0mm.dev/perps/SOL) (or any of `115` live Phoenix markets) and open an isolated long or short with on-chain TP/SL.
3. Visit [`/predictions`](https://janus.sshal0mm.dev/predictions), inspect live World orderbooks, and place a simulated YES/NO fill.
4. Open [`/portfolio`](https://janus.sshal0mm.dev/portfolio) to manage positions and pull Phoenix collateral back to your Shield (`Move to Shield`).
5. Open [`/proof`](https://janus.sshal0mm.dev/proof) and click **Try Live Mainnet Audit (No Wallet)** to run our 6-vector forensic BFS live against our confirmed mainnet transactions (`Grade A+`, `0` links, `Complete` scan).

## How it works

```mermaid
flowchart LR
    W["Root Wallet + PIN"] -->|"1. Browser PBKDF2 + HKDF"| S["Client-Side Shield"]
    W -->|"2. WebWorker Groth16 (2,474 ms)"| P["Privacy Cash ZK Pool"]
    P -->|"3. Relayed USDC (0 Direct Links)"| S
    S -->|"3b. 1-Click Gasless Swap (0 SOL)"| JU["Jupiter Ultra v1"]
    S -->|"4a. Register + Ember + Isolated TP/SL"| PX["Phoenix Eternal (115)"]
    S -->|"4b. Partial-Sign + Lander"| WD["World Prediction"]
    API["janus-api (Rust / Axum)"] -->|"IP Proxy · OFAC · 6-Vector BFS · Viewing Keys"| S
    JG["Pinocchio Guard (5,816 B Live Mainnet)"] -->|"Enforces Non-Root Exit + Receipt PDA"| S
```

1. **Derive a non-custodial Private Wallet with compulsory 2FA PIN.** One root wallet signature + a compulsory 6+ character Session PIN runs `210,000`-round `PBKDF2-SHA256` and `HKDF-SHA256` inside browser WebCrypto, domain-bound to `janus.sshal0mm.dev`. A phished wallet signature alone can never derive or drain your funds. Clear browser storage or switch machines, and the same signature + PIN recovers the exact wallet offline. Our server never receives a private key.
2. **Fund privately and beat the 0-SOL cold start.** On the **Add Funds** tab, Privacy Cash V2 (`2,474 ms` Chromium WebWorker Groth16, `96`-bit MTU-safe output blindings keeping deposits `<= 1,199 B`) moves USDC into the pool with either **Deliver right away** or **Hold in Pool** (backed by $\Delta N$ Timing Shield velocity checks, live timing/amount correlation warnings, real V2 UTXO range decryption + batched `/api/privacy/nullifiers/check` RPC verification across the last 250 outputs, pre-persisted `XChaCha20-Poly1305` `unconfirmed` notes with 600s confirmation-guarded dismiss/reconcile + zero plaintext fallback, and encrypted JSON backup export). If your wallet holds `$USDC` and `0.0000 SOL`, **Get SOL Gas** executes a 1-click gasless `USDC -> SOL` swap via Jupiter Ultra v1 (`$0.25` min, `$0.25 -> +0.004226 SOL` and `$0.75 -> +0.012008 SOL` verified on mainnet).
3. **Trade real venues behind an IP proxy.** `janus-api` derives Ember wrap/unwrap and Phoenix deposit/withdraw PDAs natively in Rust, proxies Phoenix registration, isolated order/TP-SL builders, and World traffic so upstream venues never observe your IP alongside your Shield, serves `115` markets over gzip/WebSocket, and caches `2s` Solana blockhashes. Unsigned V0 transactions return to your browser to compile and sign locally with zero wallet pop-ups.
4. **Cash out cleanly with forensic checks and encrypted audit trails.** Bring Phoenix collateral back to your wallet (`~0.19%` instant fee), then cash out either via **Private Cash Out** (through Privacy Cash with standard buckets, Hold-in-Pool $\Delta N$ timing separation, and canonical `recipientAta` verification) or **Send to Fresh Wallet** (screened against US Treasury OFAC SDN with `HTTP 403` across static transaction keys + `recipientAta`, blocked if returning to your root wallet, and guarded atomically on-chain). Export `XChaCha20-Poly1305` + `Ed25519` attested Viewing Keys (distinguishing `realized_pnl_usdc`, `unrealized_pnl_usdc`, and `fees_excluded`) anytime for compliance verification.

### Repository map

| Layer | Directory | Stack | Responsibility |
| :--- | :--- | :--- | :--- |
| **Terminal UI** | [`frontend/`](frontend/) | Nuxt 3 · TypeScript · `@solana/web3.js` | `115` Phoenix markets, World prediction books, `/portfolio`, `/proof`, lazy-loaded ZK WebWorker |
| **API & IP Proxy** | [`backend/crates/janus-api/`](backend/crates/janus-api/) | Rust · `axum` · WebSockets | Phoenix WS/REST proxy, native Ember/Phoenix builders, Jupiter Ultra gasless swap, warm blockhashes |
| **Chain & Forensics** | [`janus-solana`](backend/crates/janus-solana/) · [`janus-auditor`](backend/crates/janus-auditor/) | Rust · Reqwest · Borsh | Solana v1 parser, 6-vector BFS (`Direct SOL`, `Private Fee Payer`, SPL `.owner`, `CreateATA`, `CloseAccount`, writable ALTs) |
| **Venues & Compliance** | [`janus-venues`](backend/crates/janus-venues/) · [`janus-core`](backend/crates/janus-core/) | Rust | `WorldAdapter` (plus optional `JupiterPredictionAdapter` flag), oracle quorum guard, OFAC SDN screen, Viewing Keys |
| **On-chain Guard** | [`programs/janus-guard/`](programs/janus-guard/) | `no_std` Rust **Pinocchio** (`5,816 B`) | Mainnet-live [`JANUsAZb…JBwf`](https://solscan.io/account/JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf) salted-hash exit guard + immutable Viewing Key PDA |

## What the on-chain guard enforces

Software exit warnings alone can be defeated by a buggy UI or tampered transaction builder. **`janus-guard`** (`5,816` bytes compiled `no_std` Pinocchio SBF using `lazy_program_entrypoint!`, live on Solana mainnet at [`JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf`](https://solscan.io/account/JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf), upgrade authority `JAnuSCo5…`) enforces both exit separation and viewing-key anchoring natively on Solana:

- **`Tag 2: AssertExitUnlinkability` (`822 CU` SOL / `2,368 CU` USDC live mainnet):** Prepended automatically to direct Shield SOL and USDC exits inside [`SessionModal.vue`](frontend/app/components/SessionModal.vue). The browser sends a fresh random 32-byte salt plus `SHA256(salt || rootPubkey)` and `SHA256(salt || rootUsdcAta)` (`98` bytes total, zero plaintext root bytes on-chain). `janus-guard` introspects `Sysvar1nstructions`, rejects CPI calls (`0x6004`), hashes every account key in sibling instructions via `sol_sha256`, and aborts atomically with `Custom(24577)` (`0x6001`) if any account matches your main wallet or its USDC ATA.
- **`Tag 1: AnchorReceipt` (`7,125 CU` live mainnet):** Wired into [`proof.vue`](frontend/app/pages/proof.vue) (`Save Proof On-Chain (JANUSVK1)`), initializing an immutable `129`-byte (`JANUSVK1`) PDA recording a Viewing Key commitment hash, Privacy Cash association-set root, venue ID, slot, and timestamp with prefund-DoS protection (`Transfer + Allocate + Assign`).

## Live mainnet proof (`10 / 10` single-session E2E, Grade `A+`)

On **Dec 8, 2026**, one continuous mainnet session reused derived Shield `2yJpvy…qAu1` end-to-end across `https://janus.sshal0mm.dev` and `JANUsAZb…JBwf` (using Janus's own V2 Groth16 Privacy Cash engine rather than an external SDK):

| # | Single-Session Mainnet Step | Measured Output / CU | Slot | Solscan Proof |
| :---: | :--- | :--- | :---: | :--- |
| 1 | **Privacy Cash V2 USDC deposit** (`JAnuSCo5…` -> pool) | `2.14 USDC`, `1,199 B`, `2,217 ms` prove (`257,705 CU`) | `479070789` | [`3kJWydaw…eDYAPcEJa`](https://solscan.io/tx/3kJWydawMXbi7aomQX6HDfXDoLgiCmaTKaFN527uFY3Vn96nwnotNfheT27qeLZzp2xiYMs1DPyXPeCeDYAPcEJa) |
| 2 | **Privacy Cash V2 USDC withdraw** (pool -> Shield `2yJpvy…`) | `1.778577 USDC` net, `1,803 ms` prove (`262,005 CU`) | `479070827` | [`4kxmVn3K…mNi4JSKXaR`](https://solscan.io/tx/4kxmVn3KoM2KWUzyM7kCGs5QgHLfHUr2eykVpoQUYzgGxoo1AGvYHDqvSzXqk8LQJ9Ru8itXkZqpdjmNi4JSKXaR) |
| 3 | **1-click gasless `Get SOL Gas`** (`Jupiter Ultra v1`) | `$0.25 USDC -> +0.004226 SOL` (`76,002 CU`) | `479070845` | [`45YR692V…PqL8gXDQuHpR`](https://solscan.io/tx/45YR692VYZ8V9jDcoNFNrTmsFcVwcG5XyA4o9NS8RwYU2k3xKvaq4pgpvCyfv22RCGzMExLWBKBePqL8gXDQuHpR) |
| 4 | **Phoenix Ember `wrap` + `DepositFunds`** | `$1.40 USDC` -> Phoenix cross-margin (`26,313 CU`) | `479070854` | [`2ad6v7uv…MM3a7wys9A`](https://solscan.io/tx/2ad6v7uvH2hJVoyB9yuMscXG3JPRAyympKEnqCKRSmsT2di4ZvUmf5kbctpsvDp6DnMFEcZL87TeujMM3a7wys9A) |
| 5 | **Phoenix `SOL-PERP` isolated `LONG` open** | `0.17 SOL` @ `$59.11` (`$1.38` margin, `200,049 CU`) | `479070883` | [`2taiyAMH…nY4c5pB4x`](https://solscan.io/tx/2taiyAMHS8zRWWsXVmAmmq8bvXeRUzkaA1iN8ymYcDoxdqiwYYseYb1QjKCFCPyQs8LcRnQ5ogwqMCNnY4c5pB4x) |
| 6 | **Phoenix `SOL-PERP` `reduce_only` close** | Settled `0.17 SOL` (`194,091 CU`) | `479070918` | [`2THeLR3P…aLFtdDvShk`](https://solscan.io/tx/2THeLR3PyV6SXM1LoY5CmgSQeGNH95QTr52Hdyj4F12JbWD32VGQ2FKEdqNtjY9n66u4RLmPvNSJsfaLFtdDvShk) |
| 7 | **Ember instant unwrap (`Move to Shield`)** | `+1.389063 USDC` -> Shield (`48,288 CU`) | `479070946` | [`5fnipi2Q…ciRJ81ng5L4`](https://solscan.io/tx/5fnipi2QwcwxMAQY6upue88QBo7Pz3hhLY2buy3EuapAAtFyoCoWQ97Nq1tRaxXhgfAZjuH6XAMDQciRJ81ng5L4) |
| 8 | **World prediction buy** (`Aston Villa vs PSG`) | `$1.10 USDC` -> `2.168795` PSG YES (`365,958 CU`) | `479070974` | [`ifuy5PKb…rwUWpRPs7`](https://solscan.io/tx/ifuy5PKbMwT24dK9XDMsQ7BjJp6osonPJSYseQ8ShrerX1VoLBjeC8NCX1RoYxxwQtiMSLjUqRMPuCrwUWpRPs7) |
| 9 | **World prediction sell** (`WXUCL-26DEC082000PSAIAVIL-PSAI`) | `2.168795` PSG YES -> `$1.056610 USDC` (`199,602 CU`) | `479071001` | [`5DLy4KTt…BZCC1oZETq`](https://solscan.io/tx/5DLy4KTtDgTPPpTfvQUJPxHFazJiCSLcka7CaHjL32uiK2Ant7XiDJcvPC2D8rr31WLSdsRk5xnggQBZCC1oZETq) |
| 10 | **`janus-guard` `Tag 2` guarded USDC exit** (`-> HpUxbW…`) | `1.474250 USDC` out (`2,368 CU` guard / `10,181 CU` total) | `479071009` | [`2dev1GgM…f7XBJ9QdWg`](https://solscan.io/tx/2dev1GgMz5tP1jgetMjZifnUBsRQSYpnwYJQ9nE1wxS4U9CY35q5idfx5ChsG8sK4jtgdatCTZJE7af7XBJ9QdWg) |

- **Post-run forensic unlinkability (`POST /api/audit/unlinkability`, Dec 8):** `Root <-> Shield` scored **`Grade A+`** (`linked: false`, `link_count: 0`, `nodes_scanned: 3`, `txs_inspected: 29`, `truncated: false`, `vectors_triggered: []`). `Root <-> Fresh Exit` likewise found `0` links (`linked: false`, `vectors_triggered: []`) and graded `B (partial)` (`truncated: true`, `25` txs at the default `20/node` cap / `79` txs at `50/node`) because depth-1 Shield now exceeds the 20-tx/node scan cap.
- **On-chain guard & Viewing Key PDA:** `JANUsAZb…JBwf` live deploy (`5,816 B`, slot `478775891`), `Tag 1` `JANUSVK1` Viewing Key PDA [`DXgh5Bp8…HnYsPd`](https://solscan.io/account/DXgh5Bp8Q12fniWMQfeuiMaALRtLnMKDX7oeV5HnYsPd) (`7,125 CU`, slot `478776249`), and `Tag 2` self-exit abort verified via mainnet `simulateTransaction` (`Custom(24577)` / `0x6001` at `711 CU`).

<details>
<summary><strong>Prior Dec 6-8 verification runs &amp; full Solscan ledger (<code>29 / 29</code> total confirmed)</strong></summary>

### A. Initial Shield Setup, Register & Phoenix Perps Run (Dec 7, 2026 · 9 txs)

| # | Step | Amount / Outcome | Slot | Solscan (`err: null`) |
| :---: | :--- | :--- | :---: | :--- |
| 1 | Privacy Cash USDC deposit (`JAnuSCo5…` -> pool) | `5.10 USDC` | `478576775` | [`63zNtog5…hhRqs395NH`](https://solscan.io/tx/63zNtog5W6tAQhaFbYDqoJSncUF7xGBNtZDARW7kWCqhm4g8rELDzpcxgjqiumtqz7nJBKjzgdYDSkhhRqs395NH) |
| 2 | Privacy Cash USDC withdraw (pool -> Shield) | `4.707686 USDC` net | `478576839` | [`3SmUA4tB…bbLkxmVtauY`](https://solscan.io/tx/3SmUA4tBwynLrRSQM2kArUyrFKXfsTQDzf7X2tQj45yz1DKemeuPUTCHeDpNFHAzK5uPrLNEr7EysbbLkxmVtauY) |
| 3 | 1-click `Get SOL Gas` (`Jupiter Ultra v1`, gasless) | `$0.75 -> +0.012008 SOL` | `478577256` | [`zBsNnS2K…ukT1L9vNo3`](https://solscan.io/tx/zBsNnS2KQ8Ln3eAT7No2b4S58GbHYpBLB6ePxKM4p2MmWKTgeuE64Ke8HDkDBrKcFsdB5F8Fpe9NKukT1L9vNo3) |
| 4 | Phoenix Eternal `register` (`32` positions) | `-0.008404 SOL` setup | `478577287` | [`48AArdaC…GZjknAUco8`](https://solscan.io/tx/48AArdaCQinYU9fyLJStLcaDS28ftj6dUBeaWJtgn69SpjfxBcf9FcvGUTbMLCHCUSCAAMKX7LHCQEGZjknAUco8) |
| 5 | Ember `wrap` + `DepositFunds` | `$2.00 USDC` -> Phoenix | `478577294` | [`44STHqS8…KYe1UL66R9d`](https://solscan.io/tx/44STHqS8FVaeVbKmcZYa2kUeG5jtEhVmNhiDxXXjDLWPMtBU73LmhgSVJwNxqErS9rkSjNEn6D9VHKYe1UL66R9d) |
| 6 | Phoenix `SOL-PERP` isolated `LONG` open (`5x`) | `0.16 SOL` @ `$62.27` | `478577316` | [`3P3tGWb2…JT9qdK98h3Q`](https://solscan.io/tx/3P3tGWb2rqPhAiajeBDpkV434G1PCEpEe3Yk1L4apTGvgZLznYx1Hx737oxcjorHayKjos5SrZ5ewJT9qdK98h3Q) |
| 7 | Phoenix `SOL-PERP` `reduce_only` close | Settled `$2.00` margin | `478577363` | [`5vuSVMVD…QK397wUyHh`](https://solscan.io/tx/5vuSVMVDvJmEqEHfxdauuYamLGpwQMB7z42BLdpn8H7b8bpNXF9E2UFk4bKomdacfHdqXGS82dzGVkQK397wUyHh) |
| 8 | Ember instant unwrap (`Move to Shield`) | `+1.996223 USDC` -> Shield | `478577387` | [`gf1xdDyb…FdtU13PRkP`](https://solscan.io/tx/gf1xdDybj8y1M9C51Tv8TyNrH2gwR8tfjAJCU9ZrbAt23bfXT3J4vovrPS4m19d3K25ZDSU4SQAFsFdtU13PRkP) |
| 9 | Shield USDC withdraw -> Fresh Exit `HpUxbW…` | `3.953909 USDC` out | `478577414` | [`2zh4tHGH…9fcj1Fg7Yx`](https://solscan.io/tx/2zh4tHGHxpemzCHF23rFHS43PMrKF2omffLXa89rfb52GsUreUoaCmp2HudzTnCLgFezV7pbumiSRc9fcj1Fg7Yx) |

### B. World Prediction Profitable Fill Run (Dec 6, 2026 · 7 txs)

| # | Step | Amount / Outcome | Slot | Solscan (`err: null`) |
| :---: | :--- | :--- | :---: | :--- |
| 1 | Privacy Cash USDC deposit (`JAnuSCo5…` -> pool) | `2.20 USDC` | `478319504` | [`2jxHjFYY…BPjkEidnak`](https://solscan.io/tx/2jxHjFYYgW6JdbYgNqDGm6EHeY5UAJQuo2eW1Ppfc2KWWmbowoqGpmKC6ie43HdrQLGLdLq3aGCqYJBPjkEidnak) |
| 2 | Privacy Cash USDC withdraw (pool -> Shield) | `1.818775 USDC` net | `478319571` | [`435RgrtQ…9XV7ejj3c6`](https://solscan.io/tx/435RgrtQMvLZDWZXHj9Q6r558nwgJ7fvH1vk7PNumXJ8cpJ36ADPuTUGizYDP5MhFyXVvkuWZZT6EA9XV7ejj3c6) |
| 3 | Privacy Cash SOL deposit (`JAnuSCo5…` -> pool) | `0.010000 SOL` | `478322091` | [`64ehKqGQ…jRoWsFo9a3K`](https://solscan.io/tx/64ehKqGQqsYnWrhtVzi9yYVPHyhWPcPA4V9kgpw8pSvB2eE4BNzGrL1g48Z3dnRHv4XDUL7T4bpyBJRoWsFo9a3K) |
| 4 | Privacy Cash SOL withdraw (pool -> Shield) | `0.003965 SOL` net | `478322141` | [`5MMUT2Lj…4eKvrPxGUTJ`](https://solscan.io/tx/5MMUT2LjBw8W3rrS8BaAWdAAEn4oaEFX3WSU45m9bYLd8aRpP95tYLotip3U7wgbG2G8fGGymxLWd4eKvrPxGUTJ) |
| 5 | World buy (`CHI Bears YES`, `WXNFL-26DEC06JACCHI`) | `$1.50` -> `1.539287` shares | `478324810` | [`5bViNjSx…XF9zUYHYhK`](https://solscan.io/tx/5bViNjSxDPhVwP7Ld8hwaLGKqg5W12PhkLdSeKQXk46b5ARvn3vcc74Jt5ZVyHne4MjGvWHLgMPYsmXF9zUYHYhK) |
| 6 | World sell (`CHI Bears YES`) | `1.539287` sh -> `$1.534583 USDC` | `478331155` | [`9gEFDg72…TFA9NBBiz`](https://solscan.io/tx/9gEFDg72XPviYBtBMSXkXXU7j8nTcDLExLJJQW2mQdchbnpprL2sCWrTefCrP8mE46p77eqtYnC4kHTFA9NBBiz) |
| 7 | Shield USDC withdraw -> Fresh Exit `HpUxbW…` | `1.853358 USDC` out | `478332361` | [`4Msms5yj…UQLGXVJHf`](https://solscan.io/tx/4Msms5yjwVHphiyHaDyJQdzHoDUVYq2yBWngfv2AqZzDDGKyV9mMsiuaN1s5KRjTH34rFTUXnQfvu3bUQLGXVJHf) |

### C. Pinocchio Guard Deploy, SOL Exit, Tag 1 PDA & Live Simulation Suite (`JANUsAZb…JBwf`, Dec 8, 2026)

| # | Step / Simulation | Outcome | Compute Units | Solscan / Proof |
| :---: | :--- | :--- | :---: | :--- |
| 1 | `janus-guard` deploy (`5,816 B`, upgradeable) | Slot `478775891`, `0.03042 SOL` | `-` | [`3sDBYkKP…p59qvyn2nE`](https://solscan.io/tx/3sDBYkKPQGHkKfPQBX4iZZVemuAo4RnCvw28DtD4WwyzHwsmmT3z8KpT7pLhNgFWjeU2WjrWXMwyaop59qvyn2nE) |
| 2 | Guarded Shield SOL exit (`Tag 2`, `0.001 SOL` -> `HpUxbW…`) | Slot `478776234`, `err: null` | `822` guard (`1,272` total) | [`YEeXzPCb…QBQG3u3Lrn`](https://solscan.io/tx/YEeXzPCbEVm4CWp9DCMzAi3K76eBGeHrLktaGW57P2bctRnfb3PTa1hF3uPxzzzPrzGSVhmQ8qgtjQBQG3u3Lrn) |
| 3 | Viewing Key `AnchorReceipt` PDA (`Tag 1`, `129 B` `JANUSVK1`) | Slot `478776249`, `err: null` | `7,125` guard (`7,425` total) | [`3M2TDtaT…LynHuLYSoK`](https://solscan.io/tx/3M2TDtaTa8yb3ZnpzqdtyTjeZGGyvDJmqjTxS8kW9wiXt6MDU41edJ67JVMVF7sRzwVekc8999ydFbLynHuLYSoK) |
| - | `simulateTransaction` illegal root self-exit (`Tag 2`) | Aborts atomically | `711` guard (`861` total) | `Custom(24577)` (`0x6001`) |
| - | `API_BASE=https://janus.sshal0mm.dev node scripts/mainnet_sim_e2e.mjs` (World-only mode) | All enabled flows PASS (`Phoenix 4/4`, `World`, Guarded exits, `Tag 1/2`, live security probes; `0` exit) | `861` - `369,631` CU | Live Helius `simulateTransaction` |

Full tx breakdown, compute-unit benchmarks, and fee schedules are documented in [`CLAIMS.md`](CLAIMS.md).

</details>

## Honest limits & trust boundaries

| Verified property | Explicit boundary |
| :--- | :--- |
| **ZK-broken funding & exits (`0` links verified)** | Once collateral enters Phoenix Eternal or World, order amounts execute in regular USDC and are visible at the venue level (isolated margin only is enabled in Janus). |
| **Client-side non-custodial Shield derivation** | Recovery relies on root wallet `signMessage` + Session PIN. Hardware wallets that block arbitrary `signMessage` cannot derive or recover a Shield. A phished signature alone cannot open a Shield, but an attacker who has one can still try to guess the PIN offline (each guess costs `210k` PBKDF2 rounds), so Janus rejects common, repeated and sequential PINs (`123456`, `121212`, `abcdef`…) when one is first chosen. |
| **Venue IP isolation via `janus-api`** | Phoenix and World APIs never receive user client IPs, while Solana RPC and Privacy Cash relayer requests still transit the `janus-api` host. |
| **On-chain `janus-guard` exit enforcement** | Direct Shield SOL/USDC withdrawals in `SessionModal.vue` prepend `AssertExitUnlinkability` (`JANUsAZb…JBwf`) and `/proof` exposes `AnchorReceipt`. Because the Shield is a browser EOA keypair (not a PDA custody vault), `janus-guard` protects Janus-built transactions against buggy UIs or builder tampering rather than blocking a user who exports their Shield key and signs raw transfers outside Janus. |
| **World-only predictions in production** | Live prediction markets run **World (`world.xyz`)** solely across Sports, Crypto, Economics, Weather, Finance, and Politics; the optional `JupiterPredictionAdapter` is disabled by default (`JUPITER_PREDICTION_ENABLED=true` re-enables it for non-US hosts). |
| **Correlation & rapid test timing** | Rapid Dec 8 E2E verification deposited `2.14 USDC` and withdrew `1.778577 USDC` `38` slots (`~15s`) apart for test speed (same as the earlier `64`-slot Dec 7 run). Real traders should use **Hold in Pool** (default on both **Add Funds** and **Private Cash Out**) with standard denomination buckets and $\Delta N$ Timing Shield across incoming pool volume. |

### What still links you

1. **Amount & timing correlation:** Depositing and withdrawing back-to-back (or using an unusual exact dollar amount) through Privacy Cash can still be paired heuristically on-chain, even when the 6-vector BFS audit scores `Grade A+`. Keep **Hold in Pool** enabled (wait ≥15 min across incoming pool deposits) and pick round buckets (`$5`, `$10`, `$25`, `$50`, `$100`).
2. **Public venue activity:** Once funds enter Phoenix Eternal or World, your Private Wallet's order sizes, leverage, liquidation levels, and bets are public on-chain under that Private Wallet pubkey (isolated margin only prevents cross-position clustering, not trade visibility).
3. **Proxy & relayer metadata:** `janus-api` isolates your client IP from Phoenix and World, while `janus-api` and Privacy Cash's relayer still observe request/IP metadata and Merkle proof queries.
4. **Off-app key export, 2-hop links & upgrade authority:** Because the Private Wallet is a browser EOA, exporting the key to sign outside Janus or routing a direct exit through a 2-hop intermediary back to your main wallet is not blocked by `janus-guard`. Additionally, `JANUsAZb…JBwf` is currently upgradeable by the demo authority `JAnuSCo5…`.

## Run it yourself

```bash
# 1. Configure .env (SOLANA_RPC_URL required; JUPITER_API_KEY / WORLD_API_KEY for World-only mode)
cp .env.example .env

# 2. Install frontend deps & fetch Privacy Cash Groth16 circuits
pnpm --dir frontend install
./scripts/fetch_circuits.sh

# 3. Run the full local + live-API verification suite (Rust, Pinocchio LiteSVM, Vitest, 9 HTTP gates)
./scripts/verify_proof_pack.sh

# 4. Run Rust API (:8080) and Nuxt UI (:3000) in separate terminals, then run the $0 mainnet simulator
cargo run --bin janus-api
pnpm --dir frontend dev
node scripts/mainnet_sim_e2e.mjs
```

`./scripts/verify_proof_pack.sh` verifies all layers locally: Rust workspace (`36 passed, 0 failed, 1 ignored`), Pinocchio `LiteSVM` (`7/7` tests at `848 CU` exit / `5,623 CU` base PDA, `+1,500 CU` per bump retry), Vitest (`23/23` specs), `nuxt typecheck` (`0` errors), production Nuxt build (`264.50 kB` / `97.79 kB` gzip entry chunk), and `9/9` HTTP refusal/live gates (OFAC SDN `403`, root self-exit `403`, disabled Jupiter route `404`, removed `/api/audit/history` `404`).

### Attributions

- **Phoenix Eternal** & **Ember** for `115` perpetual markets, isolated subaccounts, on-chain TP/SL, and `phUSD` liquidity.
- **Privacy Cash (`9fhQBbum…`)** for mainnet BN254 Groth16 pools (`917k+` SOL / `109k+` USDC notes).
- **World (`world.xyz`)** & **Jupiter Ultra (`api.jup.ag/ultra/v1`)** for live prediction markets and gasless `0 SOL` `USDC -> SOL` gas swaps.
- **Pinocchio (`anza-xyz/pinocchio`)** & **`0xB10C/ofac-sanctioned-digital-currency-addresses`** for zero-dependency `no_std` SBF primitives and live Treasury SDN screening.
- **Helius RPC** & **Orbflare** for Solana mainnet RPC reads, simulations, forensic graph scanning, and transaction submission.

## What comes next

- **Face ID, Touch ID & device keychain unlock:** Add a passkey (WebAuthn PRF) or OS keychain secret as the second factor next to the wallet signature, so users unlock with Face ID or Touch ID instead of typing a PIN and a phished signature is useless without the user's device.
- **Private position sizes, not just private wallets:** Today Janus hides *who* is trading, while sizes and leverage stay public under the Shield on Phoenix and World. Next, route orders through a confidential execution layer (for example a TEE rollup) so position sizes stay hidden too, without leaving the venues that hold the real liquidity.
- **Janus MCP & `janus` CLI for agents:** Expose Shield balances, `Grade A+` unlinkability checks, and isolated perp/prediction execution to chat connectors and terminal agents while keeping Shield signing strictly local.
- **Multi-Shield rotation & order splitting:** Enable Shield `#0, #1, #2…` rotation and multi-relayer / Jito (`jitodontfront`) routing so strategies and large clips avoid size or timing clustering.
- **Universal co-signed `janus-guard` coverage:** Extend `JANUsAZb…JBwf` verification across co-signed Phoenix and World builders plus optional encrypted local conditional stops.
