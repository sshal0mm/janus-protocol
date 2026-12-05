# Janus

**Wallet-unlinkable trading terminal for Solana perpetuals and prediction markets.**

Trade **Jupiter Perps** and **Jupiter Prediction** (+ plug-and-play **World**) at full Solana mainnet speed in legacy SPL USDC without exposing your primary wallet or strategy history on-chain.

---

## Why Janus Exists

Amount-hiding hacks (`Token-2022` Confidential Transfers, MPC delays) cannot margin directly into **Jupiter Perps**, **Jupiter Prediction**, or **World**, which require plaintext SPL settlement. Janus takes the opposite, mainnet-native design: **keep trade execution 100% plaintext inside audited protocols, and sever the cryptographic and forensic graph link back to your root wallet.**

```mermaid
flowchart LR
    W["Browser Wallet + 2FA Session PIN"] -->|"1. PBKDF2 + HKDF (Zero Backend Secrets)"| V["Recoverable Ephemeral Janus Vault"]
    W -->|"2. WebWorker Groth16 (2,474 ms) -> Privacy Cash"| P["Privacy Cash SOL (917k) & USDC (109k) Pools"]
    P -->|"3. Relayed Fixed Bucket + 0.05 SOL Gas"| V
    V -->|"4a. Oracle-Guarded Perps"| JP["Jupiter Perps (JLP Pool)"]
    V -->|"4b. Micro-USD Aggregator ($5 min)"| JPR["Jupiter Prediction"]
    V -->|"4c. Partial-Sign + Lander"| WD["World (when WORLD_API_KEY set)"]
    RB["Rust Backend (axum + WS + SQLite)"] -->|"6-Vector Forensic BFS + OFAC Screen + Attested Viewing Keys"| V
    JG["Pinocchio janus-guard (15.9 KB SBF)"] -.->|"558 CU Sysvar Exit Guard + 3,096 CU Receipt PDA"| V
```

---

## Repository Architecture

| Component | Stack / Key Crates | Responsibility |
| :--- | :--- | :--- |
| [janus-core](file:///Users/user/dev%20arc/janus/backend/crates/janus-core) | Rust (`hkdf`, `chacha20poly1305`, `ed25519-dalek`, `x25519-dalek`) | Fixed-point Jupiter Perps liquidation & stop-loss sizing math, multi-venue staleness/outlier-trimming oracle guard, live OFAC SDN SOL screening (`4` real Treasury entries + `0xB10C` JSON sync), fixed privacy buckets, and `XChaCha20-Poly1305` + `X25519` Viewing Keys |
| [janus-solana](file:///Users/user/dev%20arc/janus/backend/crates/janus-solana) | Rust (`borsh`, `reqwest`, `ed25519-dalek`) | Multi-endpoint Solana v1 RPC pool (`maxSupportedTransactionVersion: 1` + rate-limit failover + SOL/USDC balance queries), full `ParsedTransactionV1` forensics parser, pure-Rust PDA derivation, and live Borsh account decoders for Jupiter Perps (`Pool`, `Custody`, `Position`, `PositionRequest`) |
| [janus-auditor](file:///Users/user/dev%20arc/janus/backend/crates/janus-auditor) | Rust (`tokio`, `janus-solana`) | 6-vector forensic BFS linkability auditor (Direct SOL, Shared Private Fee Payer, same-mint SPL ATA `.owner`, `CreateATA` rent funding, `CloseAccount` rent sweeps, writable v0/v1 ALT `loadedAddresses`) with depth-0 pagination + per-asset SOL/USDC post-deposit $\Delta N$ Timing Shield |
| [janus-venues](file:///Users/user/dev%20arc/janus/backend/crates/janus-venues) | Rust (`reqwest`, `chrono`) | Concurrent multi-venue fair-value oracle aggregator (`Jupiter Price v3`, `Binance`, `Coinbase`), Jupiter `datapi.jup.ag/v2/charts` OHLCV proxy (with Binance fallback), `JupiterPerpsClient` (`v2`/`v1`), `JupiterPredictionAdapter` (with live orderbook & `/trades`), and `WorldAdapter` (partial-sign + `lander.world.xyz`) |
| [janus-api](file:///Users/user/dev%20arc/janus/backend/crates/janus-api) | Rust (`axum`, WebSockets, `rusqlite`) | REST + shared-cache `/api/ws/prices` stream, redacted-root SHA-256 audit history, stateless Privacy Cash relayer proxy, CORS allowlist, and Viewing Key Ed25519 attestation verifier |
| [programs/janus-guard](file:///Users/user/dev%20arc/janus/programs/janus-guard) | `no_std` Rust **Pinocchio** (`0.12.0`) | Zero-custody SBF program (`15,928` bytes): prefund-resilient `AnchorReceipt` commitment PDA (`3,096` CU nominal / `5,388` CU prefunded) & non-CPI `AssertExitUnlinkability` Instructions Sysvar + forbidden ATA guard (`558` CU), verified with `7` `LiteSVM` tests (`programs/janus-guard-tests`) |
| [frontend](file:///Users/user/dev%20arc/janus/frontend) | **Nuxt 3 + Vue 3 + TypeScript** | Solana Hackathon Black/Green/Purple terminal (`#060607` / `#16FF93` / `#A63EFF`), monochrome gradient cards, 2FA **Janus Engine** vault manager, `snarkjs` WebWorker Groth16 prover, TradingView `lightweight-charts` fed by Jupiter OHLCV with live Entry/TP/SL/Liq lines, Prediction Market desk, and client-side `XChaCha20-Poly1305` Viewing Key exporter |

---

## One-Command Verification

Judges and developers can run the full zero-key verification harness (Rust workspace tests, Pinocchio `LiteSVM` SBF suite, Vitest specs, Nuxt typecheck & build, plus live refusal and endpoint gates):

```bash
./scripts/verify_proof_pack.sh
```

See [CLAIMS.md](file:///Users/user/dev%20arc/janus/CLAIMS.md) for all directly measured benchmarks, fee disclosures, and checked vs. trusted boundaries.

---

## Local Setup & Run

1. Copy `.env.example` to `.env` and set `SOLANA_RPC_URL` (mainnet RPC supporting v1 transactions). `JUPITER_API_KEY` and `WORLD_API_KEY` are optional (`World` activates automatically when `WORLD_API_KEY` is provided).
2. Fetch Privacy Cash Groth16 circuits if missing:
   ```bash
   ./scripts/fetch_circuits.sh
   ```
3. Start the Rust API backend (`127.0.0.1:8080`):
   ```bash
   cargo run --bin janus-api
   ```
4. Install frontend dependencies and launch Nuxt (`127.0.0.1:3000`):
   ```bash
   pnpm --dir frontend install
   pnpm --dir frontend dev
   ```

---

## Attributions

- **Pinocchio (`anza-xyz/pinocchio`)** for zero-dependency `no_std` Solana SBF primitives.
- **Privacy Cash (`9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD`)** for mainnet BN254 Groth16 shielded pools.
- **Jupiter Perps & Jupiter Prediction**, **World (`world.xyz`)**, and **`0xB10C/ofac-sanctioned-digital-currency-addresses`** for live protocol rails and Treasury SDN sync data.
