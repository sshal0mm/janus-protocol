use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

pub const MICRO_USD_PER_USD: u64 = 1_000_000;
pub const LAMPORTS_PER_SOL: u64 = 1_000_000_000;
pub const BPS_SCALE: u16 = 10_000;

/// Validated 32-byte base58 Solana public key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SolanaPubkey {
    raw: String,
    bytes: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Invalid Solana public key '{0}': expected 32-byte base58 string")]
pub struct InvalidPubkeyError(pub String);

impl SolanaPubkey {
    /// Parses and validates a base58-encoded 32-byte Solana public key.
    pub fn parse(input: &str) -> Result<Self, InvalidPubkeyError> {
        let trimmed = input.trim();
        if trimmed.len() < 32 || trimmed.len() > 44 {
            return Err(InvalidPubkeyError(input.to_string()));
        }
        let decoded = bs58::decode(trimmed)
            .into_vec()
            .map_err(|_| InvalidPubkeyError(input.to_string()))?;
        let bytes: [u8; 32] = decoded
            .try_into()
            .map_err(|_| InvalidPubkeyError(input.to_string()))?;
        Ok(Self {
            raw: trimmed.to_string(),
            bytes,
        })
    }

    /// Constructs a `SolanaPubkey` from raw 32 bytes.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self {
            raw: bs58::encode(bytes).into_string(),
            bytes,
        }
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }
}

impl FromStr for SolanaPubkey {
    type Err = InvalidPubkeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for SolanaPubkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl Serialize for SolanaPubkey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.raw)
    }
}

impl<'de> Deserialize<'de> for SolanaPubkey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(de::Error::custom)
    }
}

/// Fixed-point USD amount in micro-USD (`1_000_000 == $1.00`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MicroUsd(pub u64);

impl MicroUsd {
    pub const ZERO: Self = Self(0);

    pub fn from_dollars_f64(dollars: f64) -> Option<Self> {
        if !dollars.is_finite() || dollars < 0.0 {
            return None;
        }
        let scaled = (dollars * MICRO_USD_PER_USD as f64).round();
        if scaled > u64::MAX as f64 {
            return None;
        }
        Some(Self(scaled as u64))
    }

    pub fn to_dollars_f64(self) -> f64 {
        self.0 as f64 / MICRO_USD_PER_USD as f64
    }
}

/// Signed fixed-point USD delta in micro-USD (`1_000_000 == $1.00`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SignedMicroUsd(pub i64);

impl SignedMicroUsd {
    pub fn to_dollars_f64(self) -> f64 {
        self.0 as f64 / MICRO_USD_PER_USD as f64
    }
}

/// Basis points (`10_000 == 100.00%`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bps(pub u16);

impl Bps {
    pub fn as_u128(self) -> u128 {
        self.0 as u128
    }
}

/// Solana lamports (`1_000_000_000 == 1 SOL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Lamports(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Long,
    Short,
}

impl Side {
    /// Discriminant used in Jupiter Perps `Position` PDA seeds (`Long = 1`, `Short = 2`).
    pub fn perps_seed_byte(self) -> u8 {
        match self {
            Self::Long => 1,
            Self::Short => 2,
        }
    }
}
