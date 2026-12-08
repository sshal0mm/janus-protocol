use crate::types::{MicroUsd, SignedMicroUsd, SolanaPubkey};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hkdf::Hkdf;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{EphemeralSecret, PublicKey as X25519PublicKey, StaticSecret as X25519StaticSecret};
use zeroize::Zeroizing;

pub const VIEWING_KEY_SCHEMA: &str = "janus.viewing_key.v2.xchacha20poly1305";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewingKeyScope {
    pub cluster: String,
    pub session_index: u32,
    pub scope_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditSessionPayload {
    pub root_wallet: SolanaPubkey,
    pub session_wallet: SolanaPubkey,
    pub exit_recipient: SolanaPubkey,
    pub venue: String,
    pub deposited_usdc: MicroUsd,
    pub realized_pnl_usdc: SignedMicroUsd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unrealized_pnl_usdc: Option<SignedMicroUsd>,
    pub fees_paid_usdc: MicroUsd,
    #[serde(default)]
    pub fees_excluded: bool,
    pub net_exit_usdc: MicroUsd,
    pub association_set_root_hex: String,
    pub tx_signatures: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounting_note: Option<String>,
    pub issued_at_unix: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedViewingEnvelope {
    pub schema: String,
    pub scope: ViewingKeyScope,
    pub session_wallet: SolanaPubkey,
    pub association_set_root_hex: String,
    pub nonce_b64: String,
    pub aad_b64: String,
    pub ciphertext_b64: String,
    pub commitment_hash_hex: String,
    pub attestor_pubkey: SolanaPubkey,
    pub ed25519_signature_b64: String,
    pub issued_at_unix: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditorWrappedKey {
    pub ephemeral_x25519_pub_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum ViewingKeyError {
    #[error("HKDF key derivation failed")]
    KeyDerivationFailed,
    #[error("AEAD encryption or decryption failed (tampered payload or wrong key)")]
    AeadFailed,
    #[error("Malformed base64 or length mismatch: {0}")]
    MalformedEncoding(String),
    #[error("Invalid Ed25519 signature or attestor key")]
    InvalidSignature,
    #[error("JSON serialization failed: {0}")]
    JsonError(String),
}

/// Strictly separates Viewing Keys from Spend Keys via domain-separated HKDF-SHA256.
pub fn derive_viewing_key(
    master_entropy: &[u8],
    scope: &ViewingKeyScope,
) -> Result<Zeroizing<[u8; 32]>, ViewingKeyError> {
    if master_entropy.len() < 16 {
        return Err(ViewingKeyError::KeyDerivationFailed);
    }
    let salt = b"janus-viewing-key-salt-v2";
    let info = format!(
        "janus:v2:viewing-key:{}:{}:{}",
        scope.cluster, scope.session_index, scope.scope_id
    );
    let hk = Hkdf::<Sha256>::new(Some(salt), master_entropy);
    let mut okm = Zeroizing::new([0u8; 32]);
    hk.expand(info.as_bytes(), okm.as_mut())
        .map_err(|_| ViewingKeyError::KeyDerivationFailed)?;
    Ok(okm)
}

fn build_aad(
    scope: &ViewingKeyScope,
    session_wallet: &SolanaPubkey,
    association_set_root_hex: &str,
    issued_at_unix: i64,
) -> Vec<u8> {
    format!(
        "{}|{}|{}|{}|{}|{}|{}",
        VIEWING_KEY_SCHEMA,
        scope.cluster,
        scope.session_index,
        scope.scope_id,
        session_wallet.as_str(),
        association_set_root_hex,
        issued_at_unix
    )
    .into_bytes()
}

fn envelope_digest(aad: &[u8], nonce: &[u8; 24], ciphertext: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(aad);
    hasher.update(b"|");
    hasher.update(nonce);
    hasher.update(b"|");
    hasher.update(ciphertext);
    hasher.finalize().into()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Encrypts `AuditSessionPayload` with XChaCha20-Poly1305 and signs the envelope digest
/// with an Ed25519 attestor key (yielding a zero-PII 32-byte commitment hash for `janus-guard`).
pub fn encrypt_and_attest(
    payload: &AuditSessionPayload,
    scope: ViewingKeyScope,
    viewing_key: &[u8; 32],
    attestor_signing_key: &SigningKey,
) -> Result<EncryptedViewingEnvelope, ViewingKeyError> {
    let plaintext =
        serde_json::to_vec(payload).map_err(|e| ViewingKeyError::JsonError(e.to_string()))?;
    let aad = build_aad(
        &scope,
        &payload.session_wallet,
        &payload.association_set_root_hex,
        payload.issued_at_unix,
    );

    let mut nonce_bytes = [0u8; 24];
    OsRng.fill_bytes(&mut nonce_bytes);

    let cipher = XChaCha20Poly1305::new(viewing_key.into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| ViewingKeyError::AeadFailed)?;

    let commitment = envelope_digest(&aad, &nonce_bytes, &ciphertext);
    let sig: Signature = attestor_signing_key.sign(&commitment);
    let attestor_pub = SolanaPubkey::from_bytes(attestor_signing_key.verifying_key().to_bytes());

    Ok(EncryptedViewingEnvelope {
        schema: VIEWING_KEY_SCHEMA.to_string(),
        scope,
        session_wallet: payload.session_wallet.clone(),
        association_set_root_hex: payload.association_set_root_hex.clone(),
        nonce_b64: B64.encode(nonce_bytes),
        aad_b64: B64.encode(&aad),
        ciphertext_b64: B64.encode(&ciphertext),
        commitment_hash_hex: hex_encode(&commitment),
        attestor_pubkey: attestor_pub,
        ed25519_signature_b64: B64.encode(sig.to_bytes()),
        issued_at_unix: payload.issued_at_unix,
    })
}

/// Cryptographically verifies the canonical AAD, SHA-256 commitment hash, and Ed25519
/// attestation signature on an `EncryptedViewingEnvelope` WITHOUT needing the decryption key.
pub fn verify_envelope_attestation(
    envelope: &EncryptedViewingEnvelope,
    expected_attestor: Option<&SolanaPubkey>,
) -> Result<[u8; 32], ViewingKeyError> {
    if let Some(expected) = expected_attestor {
        if &envelope.attestor_pubkey != expected {
            return Err(ViewingKeyError::InvalidSignature);
        }
    }

    let nonce_vec = B64
        .decode(&envelope.nonce_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;
    let nonce_bytes: [u8; 24] = nonce_vec
        .try_into()
        .map_err(|_| ViewingKeyError::MalformedEncoding("nonce must be 24 bytes".into()))?;

    let aad = B64
        .decode(&envelope.aad_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;
    let expected_aad = build_aad(
        &envelope.scope,
        &envelope.session_wallet,
        &envelope.association_set_root_hex,
        envelope.issued_at_unix,
    );
    if aad != expected_aad {
        return Err(ViewingKeyError::AeadFailed);
    }

    let ciphertext = B64
        .decode(&envelope.ciphertext_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;

    let commitment = envelope_digest(&aad, &nonce_bytes, &ciphertext);
    if hex_encode(&commitment) != envelope.commitment_hash_hex {
        return Err(ViewingKeyError::InvalidSignature);
    }

    let sig_vec = B64
        .decode(&envelope.ed25519_signature_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;
    let sig_bytes: [u8; 64] = sig_vec
        .try_into()
        .map_err(|_| ViewingKeyError::MalformedEncoding("signature must be 64 bytes".into()))?;
    let sig = Signature::from_bytes(&sig_bytes);
    let vk = VerifyingKey::from_bytes(envelope.attestor_pubkey.as_bytes())
        .map_err(|_| ViewingKeyError::InvalidSignature)?;
    vk.verify(&commitment, &sig)
        .map_err(|_| ViewingKeyError::InvalidSignature)?;

    Ok(commitment)
}

/// Verifies the Ed25519 attestation signature and decrypts the AEAD envelope.
pub fn verify_and_decrypt(
    envelope: &EncryptedViewingEnvelope,
    viewing_key: &[u8; 32],
    expected_attestor: Option<&SolanaPubkey>,
) -> Result<AuditSessionPayload, ViewingKeyError> {
    verify_envelope_attestation(envelope, expected_attestor)?;

    let nonce_vec = B64
        .decode(&envelope.nonce_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;
    let nonce_bytes: [u8; 24] = nonce_vec
        .try_into()
        .map_err(|_| ViewingKeyError::MalformedEncoding("nonce must be 24 bytes".into()))?;
    let aad = B64
        .decode(&envelope.aad_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;
    let ciphertext = B64
        .decode(&envelope.ciphertext_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;

    let cipher = XChaCha20Poly1305::new(viewing_key.into());
    let plaintext = cipher
        .decrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| ViewingKeyError::AeadFailed)?;

    serde_json::from_slice(&plaintext).map_err(|e| ViewingKeyError::JsonError(e.to_string()))
}

/// Wraps a 32-byte viewing key specifically for an auditor's X25519 public key (ECDH + XChaCha20-Poly1305).
pub fn wrap_key_for_auditor(
    viewing_key: &[u8; 32],
    auditor_pub_bytes: [u8; 32],
) -> Result<AuditorWrappedKey, ViewingKeyError> {
    let eph_secret = EphemeralSecret::random_from_rng(OsRng);
    let eph_pub = X25519PublicKey::from(&eph_secret);
    let auditor_pub = X25519PublicKey::from(auditor_pub_bytes);
    let shared = eph_secret.diffie_hellman(&auditor_pub);
    if !shared.was_contributory() {
        return Err(ViewingKeyError::KeyDerivationFailed);
    }

    let hk = Hkdf::<Sha256>::new(Some(b"janus-x25519-wrap-v1"), shared.as_bytes());
    let mut kek = Zeroizing::new([0u8; 32]);
    hk.expand(eph_pub.as_bytes(), kek.as_mut())
        .map_err(|_| ViewingKeyError::KeyDerivationFailed)?;

    let mut nonce_bytes = [0u8; 24];
    OsRng.fill_bytes(&mut nonce_bytes);

    let cipher = XChaCha20Poly1305::new(kek.as_ref().into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: viewing_key,
                aad: eph_pub.as_bytes(),
            },
        )
        .map_err(|_| ViewingKeyError::AeadFailed)?;

    Ok(AuditorWrappedKey {
        ephemeral_x25519_pub_b64: B64.encode(eph_pub.as_bytes()),
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ciphertext),
    })
}

/// Unwraps an auditor-scoped viewing key using the auditor's X25519 static secret.
pub fn unwrap_key_as_auditor(
    wrapped: &AuditorWrappedKey,
    auditor_secret: &X25519StaticSecret,
) -> Result<Zeroizing<[u8; 32]>, ViewingKeyError> {
    let eph_vec = B64
        .decode(&wrapped.ephemeral_x25519_pub_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;
    let eph_bytes: [u8; 32] = eph_vec
        .try_into()
        .map_err(|_| ViewingKeyError::MalformedEncoding("x25519 pubkey must be 32 bytes".into()))?;
    let eph_pub = X25519PublicKey::from(eph_bytes);

    let nonce_vec = B64
        .decode(&wrapped.nonce_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;
    let nonce_bytes: [u8; 24] = nonce_vec
        .try_into()
        .map_err(|_| ViewingKeyError::MalformedEncoding("nonce must be 24 bytes".into()))?;
    let ciphertext = B64
        .decode(&wrapped.ciphertext_b64)
        .map_err(|e| ViewingKeyError::MalformedEncoding(e.to_string()))?;

    let shared = auditor_secret.diffie_hellman(&eph_pub);
    if !shared.was_contributory() {
        return Err(ViewingKeyError::KeyDerivationFailed);
    }
    let hk = Hkdf::<Sha256>::new(Some(b"janus-x25519-wrap-v1"), shared.as_bytes());
    let mut kek = Zeroizing::new([0u8; 32]);
    hk.expand(eph_pub.as_bytes(), kek.as_mut())
        .map_err(|_| ViewingKeyError::KeyDerivationFailed)?;

    let cipher = XChaCha20Poly1305::new(kek.as_ref().into());
    let pt = cipher
        .decrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &ciphertext,
                aad: eph_pub.as_bytes(),
            },
        )
        .map_err(|_| ViewingKeyError::AeadFailed)?;
    let arr: [u8; 32] = pt
        .try_into()
        .map_err(|_| ViewingKeyError::MalformedEncoding("unwrapped key must be 32 bytes".into()))?;
    Ok(Zeroizing::new(arr))
}
