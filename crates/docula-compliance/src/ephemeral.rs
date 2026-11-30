//! Short-lived storage of page pixels with long-lived, encrypted schema diffs.
//!
//! Raw pictures are kept only for the review window (`[compliance] ephemeral_image_ttl_seconds`). When it
//! ends, [`EphemeralStore::purge_expired`] drops the pixel buffers and keeps what is needed to learn from
//! the correction: the schema diff, encrypted with ChaCha20-Poly1305 under a key the caller owns. Times are
//! passed in as Unix seconds, so retention can be tested without sleeping.

use crate::error::ComplianceError;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

struct Entry {
    id: String,
    stored_at: u64,
    pixels: Option<Vec<u8>>,
    nonce: Vec<u8>,
    encrypted_diff: Vec<u8>,
}

/// Holds pixels for a time-to-live and diffs for as long as the caller keeps the store.
pub struct EphemeralStore {
    cipher: ChaCha20Poly1305,
    ttl_seconds: u64,
    entries: Vec<Entry>,
}

impl EphemeralStore {
    /// A store whose pixels live `ttl_seconds`; diffs are encrypted with the 32-byte `key`.
    #[must_use]
    pub fn new(key: &[u8; 32], ttl_seconds: u64) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(Key::from_slice(key)),
            ttl_seconds,
            entries: Vec::new(),
        }
    }

    /// Stores `pixels` and the encrypted `schema_diff` of item `id` at time `now` (Unix seconds).
    ///
    /// # Errors
    /// Returns [`ComplianceError::Encryption`] if the diff cannot be serialised or encrypted.
    pub fn put(
        &mut self,
        id: &str,
        pixels: Vec<u8>,
        schema_diff: &serde_json::Value,
        now: u64,
    ) -> Result<(), ComplianceError> {
        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
        let plain = serde_json::to_vec(schema_diff)
            .map_err(|e| ComplianceError::Encryption(e.to_string()))?;
        let encrypted_diff = self
            .cipher
            .encrypt(&nonce, plain.as_slice())
            .map_err(|e| ComplianceError::Encryption(e.to_string()))?;
        self.entries.push(Entry {
            id: id.to_string(),
            stored_at: now,
            pixels: Some(pixels),
            nonce: nonce.to_vec(),
            encrypted_diff,
        });
        Ok(())
    }

    /// Drops the pixel buffers that are `ttl_seconds` old or older at time `now`; the encrypted diffs stay.
    /// Returns how many buffers were dropped.
    pub fn purge_expired(&mut self, now: u64) -> usize {
        let ttl = self.ttl_seconds;
        self.entries
            .iter_mut()
            .filter(|e| e.pixels.is_some() && now.saturating_sub(e.stored_at) >= ttl)
            .map(|e| e.pixels = None)
            .count()
    }

    fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The pixels of item `id`, until they are purged.
    #[must_use]
    pub fn pixels(&self, id: &str) -> Option<&[u8]> {
        self.entry(id).and_then(|e| e.pixels.as_deref())
    }

    /// The stored (encrypted) bytes of the diff of item `id`.
    #[must_use]
    pub fn ciphertext(&self, id: &str) -> Option<&[u8]> {
        self.entry(id).map(|e| e.encrypted_diff.as_slice())
    }

    /// Decrypts the schema diff of item `id`.
    ///
    /// # Errors
    /// Returns [`ComplianceError::Encryption`] for an unknown id, or when decryption fails because the
    /// key is wrong or the data was altered.
    pub fn schema_diff(&self, id: &str) -> Result<serde_json::Value, ComplianceError> {
        let entry = self
            .entry(id)
            .ok_or_else(|| ComplianceError::Encryption(format!("unknown item {id}")))?;
        let plain = self
            .cipher
            .decrypt(
                Nonce::from_slice(&entry.nonce),
                entry.encrypted_diff.as_slice(),
            )
            .map_err(|e| ComplianceError::Encryption(e.to_string()))?;
        serde_json::from_slice(&plain).map_err(|e| ComplianceError::Encryption(e.to_string()))
    }
}
