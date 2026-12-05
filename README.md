# Janus

**Wallet-unlinkable incognito trading terminal for Solana perpetuals and prediction markets.**

Trade **Jupiter Perps** and **Jupiter Prediction** (+ plug-and-play **World**) at full Solana mainnet speed in legacy SPL USDC without exposing your primary wallet or strategy history on-chain.

---

## Why Janus Exists

Amount-hiding hacks (`Token-2022` Confidential Transfers, MPC delays) cannot margin directly into **Jupiter Perps**, **Jupiter Prediction**, or **World**, which require plaintext SPL settlement. Janus takes the opposite, mainnet-native design: **keep trade execution 100% plaintext inside audited protocols, and sever the cryptographic and forensic graph link back to your root wallet.**

```mermaid
flowchart LR
    W["Browser Wallet + 2FA Session PIN"] -->|"1. PBKDF2 + HKDF (Zero Backend Secrets)"| G["Recoverable Ephemeral Ghost_N"]
    W -->|"2. WebWorker Groth16 (2.77s) -> Privacy Cash"| P["Privacy Cash SOL (917k) & USDC (109k) Pools"]
    P -->|"3. Relayed Fixed Bucket + 0.05 SOL Gas"| G
    G -->|"4a. Oracle-Guarded Perps"| JP["Jupiter Perps (JLP Pool)"]
    G -->|"4b. Micro-USD Aggregator ($5 min)"| JPR["Jupiter Prediction"]
    G -->|"4c. Partial-Sign + Lander"| WD["World (when WORLD_API_KEY set)"]
    RB["Rust Backend (axum + WS + SQLite)"] -->|"6-Vector Forensic BFS + OFAC Screen + Attested Viewing Keys"| G
    JG["Pinocchio janus-guard (7.08 KB SBF)"] -.->|"283 CU Sysvar Exit Guard + 3,071 CU Receipt PDA"| G
```

---

## Repository Architecture

| Component | Stack / Key Crates | Responsibility |
| :--- | :--- | :--- |
| [janus-core](file:///Users/user/dev%20arc/janus/backend/crates/janus-core) | Rust (`hkdf`, `chacha20poly1305`, `ed25519-dalek`, `x25519-dalek`) | Fixed-point Jupiter Perps liquidation & stop-loss sizing math, multi-venue staleness/outlier-trimming oracle guard, live OFAC SDN SOL screening (`4` real Treasury entries + `0xB10C` JSON sync), fixed privacy buckets, and `XChaCha20-Poly1305` + `X25519` Viewing Keys |
| [janus-solana](file:///Users/user/dev%20arc/janus/backend/crates/janus-solana) | Rust (`borsh`, `reqwest`, `ed25519-dalek`) | Multi-endpoint Solana v1 RPC pool (`maxSupportedTransactionVersion: 1`), full `ParsedTransactionV1` forensics parser, pure-Rust PDA derivation, and live Borsh account decoders for Jupiter Perps (`Pool`, `Custody`, `Position`, `PositionRequest`) |
| [janus-auditor](file:///Users/user/dev%20arc/janus/backend/crates/janus-auditor) | Rust (`tokio`, `janus-solana`) | 6-vector forensic BFS linkability auditor (Direct SOL, Shared Private Fee Payer, SPL ATA `.owner`, `CreateATA` rent funding, `CloseAccount` rent sweeps, v0/v1 ALT `loadedAddresses`) + per-asset SOL/USDC post-deposit $\Delta N$ Timing Shield |
| [janus-venues](file:///Users/user/dev%20arc/janus/backend/crates/janus-venues) | Rust (`reqwest`, `chrono`) | Concurrent multi-venue fair-value oracle aggregator (`Jupiter Price v3`, `Binance`, `Coinbase`), `JupiterPerpsClient` (`v2`/`v1`), `JupiterPredictionAdapter`, and `WorldAdapter` (partial-sign + `lander.world.xyz`) |
| [janus-api](file:///Users/user/dev%20arc/janus/backend/crates/janus-api) | Rust (`axum`, WebSockets, `rusqlite`) | REST + `/api/ws/prices` stream, SQLite telemetry & audit history, stateless Privacy Cash relayer proxy, and Viewing Key Ed25519 attestation verifier |
| [programs/janus-guard](file:///Users/user/dev%20arc/janus/programs/janus-guard) | `no_std` Rust **Pinocchio** (`0.12.0`) | Zero-custody SBF program (`7,080` bytes): `AnchorReceipt` commitment PDA (`3,071` CU) & `AssertExitUnlinkability` Instructions Sysvar guard (`283` CU), verified in `LiteSVM` (`programs/janus-guard-tests`) |
| [frontend](file:///Users/user/dev%20arc/janus/frontend) | **Nuxt 3 + Vue 3 + TypeScript** | Obsidian & Roman Brass terminal (`#090B0E` / `#E5A93C`), 2FA WebCrypto session engine, `snarkjs` WebWorker prover, `lightweight-charts` Perps desk, Polymarket-style Predictions desk, and live 6-vector Proof center |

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
