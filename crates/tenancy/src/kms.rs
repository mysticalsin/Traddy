//! 2-Tier KEK / Per-Tenant DEK Envelope Encryption with Audited AES-256-GCM, Argon2id, HKDF-SHA256,
//! `zeroize`, GDPR Crypto-Shredding (TenantData DEK) vs SEC 17a-4 Audit Retention (RegulatoryAudit DEK).

use crate::{configure_sqlite_connection, TenancyError};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use hkdf::Hkdf;
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::sync::Mutex;
use traddy_domain::TenantId;
use zeroize::Zeroizing;

/// Separates GDPR-erasable tenant business data keys from SEC 17a-4 statutory audit keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DekClass {
    TenantData,
    RegulatoryAudit,
}

impl DekClass {
    pub fn as_str(self) -> &'static str {
        match self {
            DekClass::TenantData => "TENANT_DATA",
            DekClass::RegulatoryAudit => "REGULATORY_AUDIT",
        }
    }
}

/// Self-describing AEAD envelope binding `tenant_id || dek_class || dek_version || nonce` in AAD.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedEnvelope {
    pub schema_version: u8,
    pub tenant_id: TenantId,
    pub dek_class: DekClass,
    pub dek_version: u32,
    pub algorithm: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

/// Production external KMS/HSM adapter configuration descriptors.
/// Note: External cloud KMS / PKCS#11 HSM endpoints require live enterprise credentials/HSM slot at deploy time;
/// `LocalEnvelopeKms` executes full audited AES-256-GCM + HKDF + Argon2id envelope cryptography locally.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum ExternalKmsAdapterConfig {
    LocalEnvelope {
        key_id: String,
    },
    AwsKms {
        region: String,
        cmk_arn: String,
        role_arn: Option<String>,
    },
    VaultTransit {
        addr: String,
        mount_path: String,
        key_name: String,
        namespace: Option<String>,
    },
    Pkcs11Hsm {
        module_path: String,
        slot_id: u64,
        key_label: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantKeyStatus {
    pub tenant_id: TenantId,
    pub dek_class: DekClass,
    pub active_version: u32,
    pub shredded: bool,
    pub created_at_ms: i64,
    pub rotated_at_ms: Option<i64>,
    pub shredded_at_ms: Option<i64>,
}

/// Abstract enterprise Key Management Service interface.
pub trait KmsProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn encrypt_for_tenant(
        &self,
        tenant_id: &TenantId,
        dek_class: DekClass,
        plaintext: &[u8],
        now_ms: i64,
    ) -> Result<EncryptedEnvelope, TenancyError>;
    fn decrypt_for_tenant(
        &self,
        tenant_id: &TenantId,
        envelope: &EncryptedEnvelope,
    ) -> Result<Vec<u8>, TenancyError>;
    fn rotate_tenant_dek(
        &self,
        tenant_id: &TenantId,
        dek_class: DekClass,
        now_ms: i64,
    ) -> Result<u32, TenancyError>;
    /// GDPR Art. 17 crypto-shredding: destroys ONLY `DekClass::TenantData` keys while preserving `RegulatoryAudit` keys.
    fn crypto_shred_tenant_data(
        &self,
        tenant_id: &TenantId,
        now_ms: i64,
    ) -> Result<usize, TenancyError>;
    fn key_status(&self, tenant_id: &TenantId) -> Result<Vec<TenantKeyStatus>, TenancyError>;
}

/// Real audited 2-tier KEK -> per-tenant DEK envelope KMS backed by SQLite WAL.
pub struct LocalEnvelopeKms {
    conn: Mutex<Connection>,
    master_kek: Zeroizing<[u8; 32]>,
}

impl LocalEnvelopeKms {
    /// Derives a 256-bit Master KEK from an operator passphrase using Argon2id (m=19MiB, t=2, p=1) + salt.
    pub fn derive_master_kek_argon2id(
        passphrase: &str,
        salt: &[u8; 16],
    ) -> Result<Zeroizing<[u8; 32]>, TenancyError> {
        if passphrase.len() < 12 {
            return Err(TenancyError::Crypto(
                "KMS master passphrase must be at least 12 characters".into(),
            ));
        }
        let params = Params::new(19_456, 2, 1, Some(32))
            .map_err(|e| TenancyError::Crypto(format!("argon2 params failed: {e}")))?;
        let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let mut out = Zeroizing::new([0u8; 32]);
        argon
            .hash_password_into(passphrase.as_bytes(), salt, out.as_mut())
            .map_err(|e| TenancyError::Crypto(format!("argon2id derivation failed: {e}")))?;
        Ok(out)
    }

    /// Derives a 256-bit Master KEK from high-entropy key material (e.g., 32+ byte secret env/HSM wrap) via HKDF-SHA256.
    pub fn derive_master_kek_hkdf(raw_key_material: &[u8]) -> Result<Zeroizing<[u8; 32]>, TenancyError> {
        if raw_key_material.len() < 16 {
            return Err(TenancyError::Crypto(
                "KMS master key material must be at least 16 bytes".into(),
            ));
        }
        let hk = Hkdf::<Sha256>::new(Some(b"TRADDY_ENTERPRISE_KEK_SALT_V2"), raw_key_material);
        let mut okm = Zeroizing::new([0u8; 32]);
        hk.expand(b"traddy-kek-aes256gcm-v2", okm.as_mut())
            .map_err(|_| TenancyError::Crypto("HKDF expand failed".into()))?;
        Ok(okm)
    }

    pub fn open_in_memory(master_kek: Zeroizing<[u8; 32]>) -> Result<Self, TenancyError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| TenancyError::Storage(format!("kms db open failed: {e}")))?;
        Self::init(conn, master_kek)
    }

    pub fn open_sqlite_wal(path: &str, master_kek: Zeroizing<[u8; 32]>) -> Result<Self, TenancyError> {
        let conn = Connection::open(path)
            .map_err(|e| TenancyError::Storage(format!("kms db open failed: {e}")))?;
        Self::init(conn, master_kek)
    }

    fn init(conn: Connection, master_kek: Zeroizing<[u8; 32]>) -> Result<Self, TenancyError> {
        configure_sqlite_connection(&conn)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kms_tenant_deks (
                tenant_id TEXT NOT NULL,
                dek_class TEXT NOT NULL,
                dek_version INTEGER NOT NULL,
                wrapped_nonce BLOB NOT NULL,
                wrapped_dek BLOB NOT NULL,
                is_active INTEGER NOT NULL DEFAULT 1,
                shredded INTEGER NOT NULL DEFAULT 0,
                created_at_ms INTEGER NOT NULL,
                rotated_at_ms INTEGER,
                shredded_at_ms INTEGER,
                PRIMARY KEY (tenant_id, dek_class, dek_version)
            );
            CREATE INDEX IF NOT EXISTS idx_kms_tenant_class_active
                ON kms_tenant_deks(tenant_id, dek_class, is_active, shredded);",
        )
        .map_err(|e| TenancyError::Storage(format!("kms schema init failed: {e}")))?;

        Ok(Self {
            conn: Mutex::new(conn),
            master_kek,
        })
    }

    fn wrap_aad(tenant_id: &TenantId, dek_class: DekClass, dek_version: u32) -> Vec<u8> {
        let mut aad = Vec::new();
        aad.extend_from_slice(b"TRADDY_DEK_WRAP_V2\0");
        aad.extend_from_slice(&(tenant_id.as_str().len() as u32).to_be_bytes());
        aad.extend_from_slice(tenant_id.as_str().as_bytes());
        aad.extend_from_slice(dek_class.as_str().as_bytes());
        aad.extend_from_slice(&dek_version.to_be_bytes());
        aad
    }

    fn payload_aad(
        tenant_id: &TenantId,
        dek_class: DekClass,
        dek_version: u32,
        nonce: &[u8; 12],
    ) -> Vec<u8> {
        let mut aad = Vec::new();
        aad.extend_from_slice(b"TRADDY_ENV_V2\0");
        aad.extend_from_slice(&(tenant_id.as_str().len() as u32).to_be_bytes());
        aad.extend_from_slice(tenant_id.as_str().as_bytes());
        aad.extend_from_slice(dek_class.as_str().as_bytes());
        aad.extend_from_slice(&dek_version.to_be_bytes());
        aad.extend_from_slice(nonce);
        aad
    }

    fn wrap_dek(
        &self,
        tenant_id: &TenantId,
        dek_class: DekClass,
        dek_version: u32,
        raw_dek: &[u8; 32],
    ) -> Result<([u8; 12], Vec<u8>), TenancyError> {
        let mut wrap_nonce = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut wrap_nonce);
        let cipher = Aes256Gcm::new_from_slice(self.master_kek.as_ref())
            .map_err(|e| TenancyError::Crypto(format!("KEK init failed: {e}")))?;
        let aad = Self::wrap_aad(tenant_id, dek_class, dek_version);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&wrap_nonce),
                Payload {
                    msg: raw_dek,
                    aad: &aad,
                },
            )
            .map_err(|_| TenancyError::Crypto("DEK wrap failed".into()))?;
        Ok((wrap_nonce, ct))
    }

    fn unwrap_dek(
        &self,
        tenant_id: &TenantId,
        dek_class: DekClass,
        dek_version: u32,
        wrap_nonce: &[u8],
        wrapped_dek: &[u8],
    ) -> Result<Zeroizing<[u8; 32]>, TenancyError> {
        if wrap_nonce.len() != 12 {
            return Err(TenancyError::Crypto("corrupt DEK wrap nonce length".into()));
        }
        let cipher = Aes256Gcm::new_from_slice(self.master_kek.as_ref())
            .map_err(|e| TenancyError::Crypto(format!("KEK init failed: {e}")))?;
        let aad = Self::wrap_aad(tenant_id, dek_class, dek_version);
        let pt = cipher
            .decrypt(
                Nonce::from_slice(wrap_nonce),
                Payload {
                    msg: wrapped_dek,
                    aad: &aad,
                },
            )
            .map_err(|_| TenancyError::Crypto("DEK unwrap authentication failed".into()))?;
        let arr: [u8; 32] = pt
            .try_into()
            .map_err(|_| TenancyError::Crypto("unwrapped DEK wrong size".into()))?;
        Ok(Zeroizing::new(arr))
    }

    fn get_or_create_active_dek(
        &self,
        conn: &Connection,
        tenant_id: &TenantId,
        dek_class: DekClass,
        now_ms: i64,
    ) -> Result<(u32, Zeroizing<[u8; 32]>), TenancyError> {
        let existing: Option<(u32, Vec<u8>, Vec<u8>, i64)> = conn
            .query_row(
                "SELECT dek_version, wrapped_nonce, wrapped_dek, shredded
                 FROM kms_tenant_deks
                 WHERE tenant_id = ?1 AND dek_class = ?2 AND is_active = 1
                 ORDER BY dek_version DESC LIMIT 1",
                params![tenant_id.as_str(), dek_class.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| TenancyError::Storage(e.to_string()))?;

        if let Some((version, nonce, wrapped, shredded)) = existing {
            if shredded != 0 {
                return Err(TenancyError::Crypto(format!(
                    "tenant '{}' {} DEK has been crypto-shredded",
                    tenant_id,
                    dek_class.as_str()
                )));
            }
            let dek = self.unwrap_dek(tenant_id, dek_class, version, &nonce, &wrapped)?;
            return Ok((version, dek));
        }

        // Check if tenant was previously crypto-shredded for this class
        let any_shredded: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM kms_tenant_deks WHERE tenant_id = ?1 AND dek_class = ?2 AND shredded = 1 LIMIT 1",
                params![tenant_id.as_str(), dek_class.as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        if any_shredded.is_some() {
            return Err(TenancyError::Crypto(format!(
                "tenant '{}' {} DEK was crypto-shredded and cannot be recreated",
                tenant_id,
                dek_class.as_str()
            )));
        }

        let mut raw_dek = Zeroizing::new([0u8; 32]);
        rand::rngs::OsRng.fill_bytes(raw_dek.as_mut());
        let (wrap_nonce, wrapped_ct) = self.wrap_dek(tenant_id, dek_class, 1, &raw_dek)?;
        conn.execute(
            "INSERT INTO kms_tenant_deks
             (tenant_id, dek_class, dek_version, wrapped_nonce, wrapped_dek, is_active, shredded, created_at_ms)
             VALUES (?1, ?2, 1, ?3, ?4, 1, 0, ?5)",
            params![
                tenant_id.as_str(),
                dek_class.as_str(),
                &wrap_nonce[..],
                wrapped_ct,
                now_ms
            ],
        )
        .map_err(|e| TenancyError::Storage(e.to_string()))?;
        Ok((1, raw_dek))
    }
}

impl KmsProvider for LocalEnvelopeKms {
    fn provider_name(&self) -> &'static str {
        "local-envelope-aes256gcm-v2"
    }

    fn encrypt_for_tenant(
        &self,
        tenant_id: &TenantId,
        dek_class: DekClass,
        plaintext: &[u8],
        now_ms: i64,
    ) -> Result<EncryptedEnvelope, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let (dek_version, dek) =
            self.get_or_create_active_dek(&guard, tenant_id, dek_class, now_ms)?;
        drop(guard);

        let mut nonce = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let aad = Self::payload_aad(tenant_id, dek_class, dek_version, &nonce);
        let cipher = Aes256Gcm::new_from_slice(dek.as_ref())
            .map_err(|e| TenancyError::Crypto(format!("DEK cipher init failed: {e}")))?;
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| TenancyError::Crypto("envelope encryption failed".into()))?;

        Ok(EncryptedEnvelope {
            schema_version: 2,
            tenant_id: tenant_id.clone(),
            dek_class,
            dek_version,
            algorithm: "AES-256-GCM".into(),
            nonce_b64: STANDARD.encode(nonce),
            ciphertext_b64: STANDARD.encode(ct),
        })
    }

    fn decrypt_for_tenant(
        &self,
        tenant_id: &TenantId,
        envelope: &EncryptedEnvelope,
    ) -> Result<Vec<u8>, TenancyError> {
        if envelope.tenant_id != *tenant_id {
            return Err(TenancyError::CrossTenantDenied {
                actor_tenant: tenant_id.to_string(),
                target_tenant: envelope.tenant_id.to_string(),
            });
        }
        let nonce_vec = STANDARD
            .decode(&envelope.nonce_b64)
            .map_err(|_| TenancyError::Crypto("invalid envelope nonce base64".into()))?;
        let nonce: [u8; 12] = nonce_vec
            .try_into()
            .map_err(|_| TenancyError::Crypto("invalid envelope nonce length".into()))?;
        let ct = STANDARD
            .decode(&envelope.ciphertext_b64)
            .map_err(|_| TenancyError::Crypto("invalid envelope ciphertext base64".into()))?;

        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let row: Option<(Vec<u8>, Vec<u8>, i64)> = guard
            .query_row(
                "SELECT wrapped_nonce, wrapped_dek, shredded
                 FROM kms_tenant_deks
                 WHERE tenant_id = ?1 AND dek_class = ?2 AND dek_version = ?3",
                params![
                    tenant_id.as_str(),
                    envelope.dek_class.as_str(),
                    envelope.dek_version
                ],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        drop(guard);

        let Some((wrap_nonce, wrapped_dek, shredded)) = row else {
            return Err(TenancyError::Crypto(
                "envelope DEK version not found for tenant".into(),
            ));
        };
        if shredded != 0 || wrapped_dek.is_empty() {
            return Err(TenancyError::Crypto(
                "envelope DEK has been crypto-shredded (GDPR Art. 17)".into(),
            ));
        }

        let dek = self.unwrap_dek(
            tenant_id,
            envelope.dek_class,
            envelope.dek_version,
            &wrap_nonce,
            &wrapped_dek,
        )?;
        let aad = Self::payload_aad(tenant_id, envelope.dek_class, envelope.dek_version, &nonce);
        let cipher = Aes256Gcm::new_from_slice(dek.as_ref())
            .map_err(|e| TenancyError::Crypto(format!("DEK cipher init failed: {e}")))?;
        cipher
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload { msg: &ct, aad: &aad },
            )
            .map_err(|_| TenancyError::Crypto("envelope AEAD authentication tag mismatch".into()))
    }

    fn rotate_tenant_dek(
        &self,
        tenant_id: &TenantId,
        dek_class: DekClass,
        now_ms: i64,
    ) -> Result<u32, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| TenancyError::Storage(e.to_string()))?;

        let tx_res = (|| -> Result<u32, TenancyError> {
            let max_ver: i64 = guard
                .query_row(
                    "SELECT COALESCE(MAX(dek_version), 0) FROM kms_tenant_deks WHERE tenant_id = ?1 AND dek_class = ?2",
                    params![tenant_id.as_str(), dek_class.as_str()],
                    |r| r.get(0),
                )
                .map_err(|e| TenancyError::Storage(e.to_string()))?;
            let next_ver = (max_ver as u32) + 1;
            guard
                .execute(
                    "UPDATE kms_tenant_deks SET is_active = 0, rotated_at_ms = ?1
                     WHERE tenant_id = ?2 AND dek_class = ?3 AND is_active = 1",
                    params![now_ms, tenant_id.as_str(), dek_class.as_str()],
                )
                .map_err(|e| TenancyError::Storage(e.to_string()))?;

            let mut raw_dek = Zeroizing::new([0u8; 32]);
            rand::rngs::OsRng.fill_bytes(raw_dek.as_mut());
            let (wrap_nonce, wrapped_ct) =
                self.wrap_dek(tenant_id, dek_class, next_ver, &raw_dek)?;
            guard
                .execute(
                    "INSERT INTO kms_tenant_deks
                     (tenant_id, dek_class, dek_version, wrapped_nonce, wrapped_dek, is_active, shredded, created_at_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1, 0, ?6)",
                    params![
                        tenant_id.as_str(),
                        dek_class.as_str(),
                        next_ver,
                        &wrap_nonce[..],
                        wrapped_ct,
                        now_ms
                    ],
                )
                .map_err(|e| TenancyError::Storage(e.to_string()))?;
            Ok(next_ver)
        })();

        match tx_res {
            Ok(ver) => {
                guard
                    .execute_batch("COMMIT;")
                    .map_err(|e| TenancyError::Storage(e.to_string()))?;
                Ok(ver)
            }
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    fn crypto_shred_tenant_data(
        &self,
        tenant_id: &TenantId,
        now_ms: i64,
    ) -> Result<usize, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let affected = guard
            .execute(
                "UPDATE kms_tenant_deks
                 SET wrapped_nonce = X'', wrapped_dek = X'', is_active = 0, shredded = 1, shredded_at_ms = ?1
                 WHERE tenant_id = ?2 AND dek_class = ?3",
                params![now_ms, tenant_id.as_str(), DekClass::TenantData.as_str()],
            )
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        Ok(affected)
    }

    fn key_status(&self, tenant_id: &TenantId) -> Result<Vec<TenantKeyStatus>, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let mut stmt = guard
            .prepare(
                "SELECT dek_class, MAX(dek_version), MAX(shredded), MIN(created_at_ms), MAX(rotated_at_ms), MAX(shredded_at_ms)
                 FROM kms_tenant_deks
                 WHERE tenant_id = ?1
                 GROUP BY dek_class",
            )
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![tenant_id.as_str()], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            })
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            let (cls_str, ver, shredded, created, rotated, shredded_at) =
                row.map_err(|e| TenancyError::Storage(e.to_string()))?;
            let dek_class = if cls_str == DekClass::RegulatoryAudit.as_str() {
                DekClass::RegulatoryAudit
            } else {
                DekClass::TenantData
            };
            out.push(TenantKeyStatus {
                tenant_id: tenant_id.clone(),
                dek_class,
                active_version: ver,
                shredded: shredded != 0,
                created_at_ms: created,
                rotated_at_ms: rotated,
                shredded_at_ms: shredded_at,
            });
        }
        Ok(out)
    }
}
