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
        let url = match token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            Some(tok) => format!("{}/merkle/root?token={tok}", self.base_url),
            None => format!("{}/merkle/root", self.base_url),
        };
        let resp = self
            .client
            .get(url)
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
        let mut url = format!("{}/utxos/range?start={start}&end={end}", self.base_url);
        if let Some(tok) = token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            url.push_str(&format!("&token={tok}"));
        }
        let resp = self
            .client
            .get(url)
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
            body["token"] = serde_json::json!(tok);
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
        let mut url = format!("{}/merkle/proofv2/?commitments={commitments_csv}", self.base_url);
        if let Some(tok) = token.filter(|t| !t.trim().is_empty() && t.trim() != "sol") {
            url.push_str(&format!("&token={tok}"));
        }
        let resp = self
            .client
            .get(url)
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
            .json(body)
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }

    pub async fn relay_withdraw(&self, is_spl: bool, body: &Value) -> Result<Value, PrivacyProxyError> {
        let path = if is_spl { "/withdraw/spl" } else { "/withdraw" };
        let resp = self
            .client
            .post(format!("{}{}", self.base_url, path))
            .json(body)
            .send()
            .await
            .map_err(|e| PrivacyProxyError::Http(e.to_string()))?;
        Self::read_json(resp).await
    }
}
