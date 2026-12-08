use reqwest::Client;
use serde_json::Value;

pub const PRIVACY_CASH_RELAYER_URL: &str = "https://api3.privacycash.org";

#[derive(Debug, Clone, thiserror::Error)]
pub enum PrivacyProxyError {
    #[error("HTTP failure reaching Privacy Cash relayer: {0}")]
    Http(String),
    #[error("Relayer returned status {status}: {body}")]
    Upstream { status: u16, body: String },
}

/// Stateless proxy over `https://api3.privacycash.org` providing transport isolation and a
/// compliant `User-Agent` (avoiding Cloudflare 1010 blocks) without persisting any secrets.
#[derive(Debug, Clone)]
pub struct PrivacyCashProxy {
    client: Client,
    base_url: String,
}

impl PrivacyCashProxy {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            base_url: PRIVACY_CASH_RELAYER_URL.into(),
        }
    }

    pub fn with_base_url(client: Client, base_url: impl Into<String>) -> Self {
        Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    async fn read_json(resp: reqwest::Response) -> Result<Value, PrivacyProxyError> {
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        if !status.is_success() {
            return Err(PrivacyProxyError::Upstream {
                status: status.as_u16(),
                body: text,
            });
        }
        serde_json::from_str(&text)
            .map_err(|e| PrivacyProxyError::Http(format!("Invalid JSON: {e}")))
    }

    pub async fn get_config(&self) -> Result<Value, PrivacyProxyError> {
        let resp = self
            .client
            .get(format!("{}/config", self.base_url))
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    pub async fn get_merkle_root(&self, token: Option<&str>) -> Result<Value, PrivacyProxyError> {
        let mut req = self.client.get(format!("{}/merkle/root", self.base_url));
        if let Some(tok) = token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            req = req.query(&[("token", tok.trim())]);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    pub async fn get_utxos_range(
        &self,
        start: u64,
        end: u64,
        token: Option<&str>,
    ) -> Result<Value, PrivacyProxyError> {
        let start_s = start.to_string();
        let end_s = end.to_string();
        let mut params: Vec<(&str, &str)> = vec![("start", &start_s), ("end", &end_s)];
        if let Some(tok) = token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            params.push(("token", tok.trim()));
        }
        let resp = self
            .client
            .get(format!("{}/utxos/range", self.base_url))
            .query(&params)
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    pub async fn post_utxos_indices(
        &self,
        encrypted_outputs: Vec<String>,
        token: Option<&str>,
    ) -> Result<Value, PrivacyProxyError> {
        let mut body = serde_json::json!({ "encrypted_outputs": encrypted_outputs });
        if let Some(tok) = token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            body["token"] = serde_json::json!(tok.trim());
        }
        let resp = self
            .client
            .post(format!("{}/utxos/indices", self.base_url))
            .json(&body)
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    pub async fn get_merkle_proof(
        &self,
        commitments_csv: &str,
        token: Option<&str>,
    ) -> Result<Value, PrivacyProxyError> {
        let mut params: Vec<(&str, &str)> = vec![("commitments", commitments_csv.trim())];
        if let Some(tok) = token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            params.push(("token", tok.trim()));
        }
        let resp = self
            .client
            .get(format!("{}/merkle/proofv2/", self.base_url))
            .query(&params)
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    pub async fn check_utxo_indexed(
        &self,
        encrypted_output_hex: &str,
        token: Option<&str>,
    ) -> Result<Value, PrivacyProxyError> {
        let hex = encrypted_output_hex.trim();
        if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(PrivacyProxyError::Upstream {
                status: 400,
                body: "invalid encrypted output hex".into(),
            });
        }
        let mut req = self
            .client
            .get(format!("{}/utxos/check/{}", self.base_url, hex));
        if let Some(tok) = token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            req = req.query(&[("token", tok.trim())]);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    pub async fn relay_deposit(&self, is_spl: bool, body: &Value) -> Result<Value, PrivacyProxyError> {
        let path = if is_spl { "/deposit/spl" } else { "/deposit" };
        let resp = self
            .client
            .post(format!("{}{}", self.base_url, path))
            .timeout(std::time::Duration::from_secs(75))
            .json(body)
            .send()
            .await
            .map_err(|e| {
                let kind = if e.is_timeout() { " (timeout after 75s)" } else { "" };
                PrivacyProxyError::Http(format!("{e}{kind}"))
            })?;
        Self::read_json(resp).await
    }

    pub async fn relay_withdraw(&self, is_spl: bool, body: &Value) -> Result<Value, PrivacyProxyError> {
        let path = if is_spl { "/withdraw/spl" } else { "/withdraw" };
        let resp = self
            .client
            .post(format!("{}{}", self.base_url, path))
            .timeout(std::time::Duration::from_secs(75))
            .json(body)
            .send()
            .await
            .map_err(|e| {
                let kind = if e.is_timeout() { " (timeout after 75s)" } else { "" };
                PrivacyProxyError::Http(format!("{e}{kind}"))
            })?;
        Self::read_json(resp).await
    }
}
