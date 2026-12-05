use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReceiptInput {
    pub root_wallet: String,
    pub session_wallet: String,
    pub exit_recipient: String,
    pub venue: String,
    pub deposited_usdc: f64,
    pub realized_pnl_usdc: f64,
    pub fees_paid_usdc: f64,
    pub tx_signatures: Vec<String>,
    pub issued_at_unix: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewingKeyReceipt {
    pub schema: String,
    pub receipt_hash: String,
    pub root_wallet: String,
    pub session_wallet: String,
    pub exit_recipient: String,
    pub venue: String,
    pub deposited_usdc: f64,
    pub realized_pnl_usdc: f64,
    pub fees_paid_usdc: f64,
    pub net_exit_usdc: f64,
    pub tx_signatures: Vec<String>,
    pub issued_at_unix: i64,
    pub compliance_note: String,
}

pub fn build_viewing_key_receipt(input: ReceiptInput) -> ViewingKeyReceipt {
    let net_exit_usdc = ((input.deposited_usdc + input.realized_pnl_usdc - input.fees_paid_usdc)
        * 1_000_000.0)
        .round()
        / 1_000_000.0;

    let canonical = format!(
        "janus-vk-v1|{}|{}|{}|{}|{:.6}|{:.6}|{:.6}|{:.6}|{}|{}",
        input.root_wallet.trim(),
        input.session_wallet.trim(),
        input.exit_recipient.trim(),
        input.venue.trim(),
        input.deposited_usdc,
        input.realized_pnl_usdc,
        input.fees_paid_usdc,
        net_exit_usdc,
        input.tx_signatures.join(","),
        input.issued_at_unix
    );

    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    let digest = hasher.finalize();
    let receipt_hash = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();

    ViewingKeyReceipt {
        schema: "janus.viewing_key.v1".to_string(),
        receipt_hash,
        root_wallet: input.root_wallet,
        session_wallet: input.session_wallet,
        exit_recipient: input.exit_recipient,
        venue: input.venue,
        deposited_usdc: input.deposited_usdc,
        realized_pnl_usdc: input.realized_pnl_usdc,
        fees_paid_usdc: input.fees_paid_usdc,
        net_exit_usdc,
        tx_signatures: input.tx_signatures,
        issued_at_unix: input.issued_at_unix,
        compliance_note: "Client-side compliance & tax export. Share only with auditors or tax software; contains zero private keys.".to_string(),
    }
}
