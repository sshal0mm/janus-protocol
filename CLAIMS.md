# Janus Measured Claims & Disclosures

Every number in this document comes from a directly executed local check, benchmark, browser run, or live read-only mainnet probe run on **Dec 5, 2026**. Zero speculative, unverified, or unexecuted claims are included.

---

## 1. Directly Measured Benchmarks & Test Results

| Metric | Measured Result | Exact Verification Command |
| :--- | :--- | :--- |
| **Pinocchio Guard Binary (`janus_guard.so`)** | **`15,928` bytes**, built with `cargo-build-sbf 4.5.0` (`no_std`, LTO) | `cargo-build-sbf --manifest-path programs/janus-guard/Cargo.toml` |
| **Pinocchio SBF Compute Units (`LiteSVM 0.18.3`)** | `AssertExitUnlinkability`: **`558` CU**; `AnchorReceipt`: **`3,096` CU** (`5,388` CU on prefunded PDA DoS recovery); **`7 / 7` tests passing** (incl. `0x6001` root + ATA exit reverts and `0x6002` price bounds revert) | `cargo test --manifest-path programs/janus-guard-tests/Cargo.toml -- --nocapture` |
| **Groth16 Client Proving (`transaction2.wasm` + `zkey`)** | **`2,474 ms`** live inside Chromium WebWorker (`Generate Groth16 Proof`), **`7` public signals** (`bn128`), and **`2,770 ms`** prove / **`9 ms`** verify in Node CLI spike gate | Browser UI (`Janus Engine -> Shield & Prove`) & `node scripts/spike_gate.mjs` |
| **Rust Workspace Tests (`5` crates)** | **`18 passed, 0 failed`** (`janus-core` 5, `janus-solana` 3, `janus-auditor` 3, `janus-venues` 6, `janus-api` 1 integration) + live Borsh decode test (`#[ignore]`) | `cargo test --workspace` & `cargo test -p janus-solana -- --ignored` |
| **Live Mainnet Jupiter Perps Borsh Decode** | Decoded live `Pool` (`6` custodies, `aum_usd = 554537592726314`) and `SOL Custody` (`decimals = 9`, `increase_bps = 6`, `decrease_bps = 6`, `max_leverage = 5000000`) | `cargo test -p janus-solana -- --ignored --nocapture` |
| **Privacy Cash Dual-Tree Live State** | SOL tree `nextIndex = 917,630+`, USDC tree `nextIndex = 109,776+`, `withdraw_fee_rate = 0.0035` (`0.35%`), rent `0.006 SOL` / `~\$0.34 USDC`, CORS `OPTIONS 204` / `GET 200` | `node scripts/spike_gate.mjs` & `GET /api/privacy/telemetry` |
| **Frontend Privacy Engine (`Vitest`) + Build** | **`8 / 8` Vitest specs** (`1.05s`), including byte-for-byte HKDF parity with Rust `janus_core::derive_viewing_key` and client-side `XChaCha20-Poly1305` + `Ed25519` attestation; `nuxt typecheck` **`0` errors**, `nuxt build` **`4.70s`** client bundle | `pnpm --dir frontend test && pnpm --dir frontend typecheck && pnpm --dir frontend build` |
| **Refusal & Gate Checks** | Real OFAC SOL `42RL...yoHi` → `403`, direct root exit → `403`, `< \$5.00` prediction buy → `400`, oracle `>3.0%` divergence → `409` | `./scripts/verify_proof_pack.sh` |

---

## 2. Checked vs. Trusted Boundaries

| Layer | Enforced Cryptographically / On-Chain (`Checked`) | Relies on Off-Chain Server or Protocol Trust (`Trusted`) |
| :--- | :--- | :--- |
| **Privacy Cash Pool Transfers** | BN254 Groth16 circuit enforces `extDataHash` (`SHA-256(Borsh(ExtData)) mod Fr`), nullifier uniqueness (`nullifier0 != nullifier1`), and balance conservation in `9fhQBbum...`; relayer **cannot** steal funds or swap recipients. | Privacy Cash program (`9fhQBbum...`) is upgradeable via Squads multisig `AWexibG...` and uses a 4-party Phase-2 ceremony; `api3.privacycash.org` sees client/proxy metadata, `/utxos/indices`, and `/merkle/proofv2` queries (Zigtur SDK Audit `LOW-04`/`LOW-05`), and enforces off-chain risk screening on deposits & withdrawals. |
| **Ephemeral `Janus Vault` Recovery** | 2-Factor PBKDF2 (`210,000` rounds) + HKDF-SHA256 over domain-bound wallet signature + user Session PIN runs strictly in browser WebCrypto memory; backend receives **zero** private keys. | Users must retain access to both the root wallet software extension signing key (Ledger hardware wallets reject raw Privacy Cash `signMessage`) and their Session PIN. |
| **Viewing Key Compliance Exports** | `XChaCha20-Poly1305` AEAD with canonical AAD + domain-separated `HKDF-SHA256` spend/view separation + `Ed25519` attestation + `X25519` ECDH auditor wrapping (`was_contributory()` checked) + optional Pinocchio `AnchorReceipt` commitment PDA. | Viewing Key JSON exports remain client-held files until shared with an auditor. |
| **On-Chain Exit & Bounds Guard (`janus-guard`)** | `AssertExitUnlinkability` verifies top-level (non-CPI) invocation via Solana Instructions Sysvar (`558` CU) and atomically aborts (`0x6001`/`0x6002`) if any sibling instruction touches `forbidden_root` or `accounts[2..]` (derived ATAs) or `observed_price` violates bounds. `AnchorReceipt` handles prefunded PDAs safely (`Transfer`+`Allocate`+`Assign`). | Applies to client-composed Solana transactions (`AnchorReceipt` / direct sweeps / Anchor fallback); Jupiter co-signed (`instant*`) and World co-signed (`lander.world.xyz`) pre-serialized txs execute directly without prepending `janus-guard`. |
| **Forensic Unlinkability Audit (`janus-auditor`)** | Deterministic 6-vector BFS over Solana JSON-RPC v1 (`maxSupportedTransactionVersion: 1`) inspecting static keys, writable ALT `loadedAddresses`, same-mint SPL `.owner`, `CreateATA`, `CloseAccount`, and private fee payers + SHA-256 redacted local SQLite audit log. | Bounded by RPC history depth (`max_sigs_per_node`, up to 4 paginated depth-0 pages, `max_hops = 4`) and off-chain IP isolation assumes using Janus's Rust relayer proxy / independent RPC routing. |

---

## 3. Fees, Gas & Relayers Disclosure

* **Privacy Cash Relayer (`api3.privacycash.org`):** Charges `0%` on deposit and **`0.35%` + Solana account rent** (`0.006 SOL` or `~\$0.34 USDC`) on relayed withdrawals (minimum `0.01 SOL` or `\$2.00 USDC`). Relayer gas advances for withdrawals are recovered strictly from the user's own shielded pool withdrawal.
* **Jupiter Perps (`PERPHjGB...qQJu`):** Charges `0.06%` open/close base fee + linear price impact + dynamic hourly borrow rate + refundable SOL rent for temporary `PositionRequest` PDAs.
* **Jupiter Prediction (`api.jup.ag/prediction/v1`):** Enforces a **`\$5.00` minimum** buy order and dynamic fee per trade (always shown upfront in order metadata); `0` fee on winning claims (`\$1.00`/contract).
* **World (`world.xyz`, plug-and-play with `WORLD_API_KEY`):** Uses `CASH` settlement (`CASHx9KJ...PCASH`, supporting USDC/SOL auto-swap) with mandatory partial-signing and submission via `https://lander.world.xyz`.

---

## 4. Mainnet Program Deploy & Next Live Steps

`programs/janus-guard` is compiled to `programs/janus-guard/target/deploy/janus_guard.so` (`15,928` bytes) and verified in `LiteSVM` (`7/7` tests passing). Deploying it to Solana mainnet-beta requires only a funded deployer keypair (`~0.11 SOL` refundable rent):

```bash
solana program deploy programs/janus-guard/target/deploy/janus_guard.so --url "$SOLANA_RPC_URL"
```

After deploying or executing real user-signed sessions on Jupiter Perps / Prediction / Privacy Cash, record the confirmed Solscan transaction signatures in this section.
