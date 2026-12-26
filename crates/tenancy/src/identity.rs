//! Enterprise identity lifecycle:
//!
//! 1. **OIDC JWKS key ring** — multi-`kid` Ed25519 verification keys with zero-downtime rotation.
//!    Rotation demotes the previous internal signing key to `RETIRING` (still verifies until its
//!    grace deadline) and promotes a freshly generated `ACTIVE` key. External IdP public keys can be
//!    registered explicitly (air-gapped banks never fetch remote JWKS URLs).
//! 2. **SCIM 2.0 (RFC 7643/7644) user & group provisioning** — strictly tenant-scoped SQLite tables.
//!    Deactivating (or deleting) a user atomically revokes every API key owned by the principal and
//!    writes a principal-level revocation marker so *all* bearer credentials for that principal
//!    (JWTs, API keys, WS tickets) fail closed, and bumps the revocation epoch so live WebSocket
//!    sessions are terminated by the existing revocation watchdog.

use crate::auth::AuthService;
use crate::context::Role;
use crate::TenancyError;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{SigningKey, VerifyingKey};
use rand::RngCore;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, RwLock};
use traddy_domain::TenantId;
use uuid::Uuid;

/// Lifecycle of a JWKS verification key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JwkStatus {
    Active,
    Retiring,
    Retired,
}

/// Public metadata for one key in the ring (never contains private material).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwkPublicInfo {
    pub kid: String,
    pub status: JwkStatus,
    pub source: String,
    pub created_at_ms: i64,
    pub retire_after_ms: Option<i64>,
    pub x: String,
}

#[derive(Debug, Clone)]
struct JwkEntry {
    kid: String,
    verifying_key: VerifyingKey,
    status: JwkStatus,
    source: &'static str,
    created_at_ms: i64,
    retire_after_ms: Option<i64>,
}

impl JwkEntry {
    fn verifies_at(&self, now_ms: i64) -> bool {
        match self.status {
            JwkStatus::Active => true,
            JwkStatus::Retiring => self.retire_after_ms.is_some_and(|t| now_ms < t),
            JwkStatus::Retired => false,
        }
    }

    fn public_info(&self) -> JwkPublicInfo {
        JwkPublicInfo {
            kid: self.kid.clone(),
            status: self.status,
            source: self.source.to_string(),
            created_at_ms: self.created_at_ms,
            retire_after_ms: self.retire_after_ms,
            x: URL_SAFE_NO_PAD.encode(self.verifying_key.to_bytes()),
        }
    }
}

/// Multi-`kid` Ed25519 key ring backing `GET /.well-known/jwks.json`.
#[derive(Default)]
pub struct JwksKeyRing {
    entries: RwLock<Vec<JwkEntry>>,
    signing: Mutex<Option<(String, SigningKey)>>,
}

/// Bounded ring size: retired keys beyond this are pruned (oldest first).
const MAX_JWKS_ENTRIES: usize = 32;

fn kid_for(vk: &VerifyingKey) -> String {
    let digest = Sha256::digest(vk.to_bytes());
    format!("trd-{}", &hex::encode(digest)[..16])
}

impl JwksKeyRing {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.read().map(|e| e.is_empty()).unwrap_or(true)
    }

    /// Generates a fresh internal Ed25519 signing key, promotes it to `ACTIVE`, and demotes the
    /// previous internal `ACTIVE` key to `RETIRING` until `now_ms + grace_ms`. Returns the new kid.
    pub fn rotate(&self, now_ms: i64, grace_ms: i64) -> Result<String, TenancyError> {
        let mut seed = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut seed);
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key();
        let kid = kid_for(&vk);
        let mut entries = self
            .entries
            .write()
            .map_err(|_| TenancyError::Crypto("jwks key ring lock poisoned".into()))?;
        let grace = grace_ms.clamp(0, 30 * 24 * 3_600_000);
        for e in entries.iter_mut() {
            if e.source == "INTERNAL" && e.status == JwkStatus::Active {
                e.status = JwkStatus::Retiring;
                e.retire_after_ms = Some(now_ms.saturating_add(grace));
            }
        }
        entries.push(JwkEntry {
            kid: kid.clone(),
            verifying_key: vk,
            status: JwkStatus::Active,
            source: "INTERNAL",
            created_at_ms: now_ms,
            retire_after_ms: None,
        });
        Self::sweep_locked(&mut entries, now_ms);
        drop(entries);
        let mut signing = self
            .signing
            .lock()
            .map_err(|_| TenancyError::Crypto("jwks signing lock poisoned".into()))?;
        *signing = Some((kid.clone(), sk));
        Ok(kid)
    }

    /// Registers an external IdP Ed25519 public key (`x` = base64url raw 32-byte key) under `kid`.
    pub fn register_external(&self, kid: &str, x_b64url: &str, now_ms: i64) -> Result<JwkPublicInfo, TenancyError> {
        let kid = kid.trim();
        if kid.is_empty() || kid.len() > 128 || !kid.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c)) {
            return Err(TenancyError::AuthFailed("invalid kid (1..128 chars of [A-Za-z0-9-_.:])".into()));
        }
        let raw = URL_SAFE_NO_PAD
            .decode(x_b64url.trim())
            .map_err(|_| TenancyError::AuthFailed("jwk x is not valid base64url".into()))?;
        let arr: [u8; 32] = raw
            .try_into()
            .map_err(|_| TenancyError::AuthFailed("Ed25519 jwk x must be exactly 32 bytes".into()))?;
        let vk = VerifyingKey::from_bytes(&arr)
            .map_err(|_| TenancyError::AuthFailed("jwk x is not a valid Ed25519 point".into()))?;
        let mut entries = self
            .entries
            .write()
            .map_err(|_| TenancyError::Crypto("jwks key ring lock poisoned".into()))?;
        if entries.iter().any(|e| e.kid == kid) {
            return Err(TenancyError::AuthFailed(format!("kid '{kid}' already registered")));
        }
        let entry = JwkEntry {
            kid: kid.to_string(),
            verifying_key: vk,
            status: JwkStatus::Active,
            source: "EXTERNAL_IDP",
            created_at_ms: now_ms,
            retire_after_ms: None,
        };
        let info = entry.public_info();
        entries.push(entry);
        Self::sweep_locked(&mut entries, now_ms);
        Ok(info)
    }

    /// Immediately retires a key (emergency compromise response). Returns true if found.
    pub fn retire_now(&self, kid: &str, now_ms: i64) -> bool {
        let Ok(mut entries) = self.entries.write() else {
            return false;
        };
        let mut found = false;
        for e in entries.iter_mut().filter(|e| e.kid == kid) {
            e.status = JwkStatus::Retired;
            e.retire_after_ms = Some(now_ms);
            found = true;
        }
        drop(entries);
        if found {
            if let Ok(mut s) = self.signing.lock() {
                if s.as_ref().is_some_and(|(k, _)| k == kid) {
                    *s = None;
                }
            }
        }
        found
    }

    fn sweep_locked(entries: &mut Vec<JwkEntry>, now_ms: i64) {
        for e in entries.iter_mut() {
            if e.status == JwkStatus::Retiring && e.retire_after_ms.is_some_and(|t| now_ms >= t) {
                e.status = JwkStatus::Retired;
            }
        }
        while entries.len() > MAX_JWKS_ENTRIES {
            match entries.iter().position(|e| e.status == JwkStatus::Retired) {
                Some(idx) => {
                    entries.remove(idx);
                }
                None => break,
            }
        }
    }

    /// Returns the verifying key for `kid` if it may verify signatures at `now_ms`.
    pub fn verifier_for(&self, kid: &str, now_ms: i64) -> Option<VerifyingKey> {
        let entries = self.entries.read().ok()?;
        entries
            .iter()
            .find(|e| e.kid == kid && e.verifies_at(now_ms))
            .map(|e| e.verifying_key)
    }

    /// RFC 7517 JWK Set containing every key that may currently verify (ACTIVE + unexpired RETIRING).
    pub fn jwks_document(&self, now_ms: i64) -> serde_json::Value {
        let keys: Vec<serde_json::Value> = self
            .entries
            .read()
            .map(|entries| {
                entries
                    .iter()
                    .filter(|e| e.verifies_at(now_ms))
                    .map(|e| {
                        serde_json::json!({
                            "kty": "OKP",
                            "crv": "Ed25519",
                            "use": "sig",
                            "alg": "EdDSA",
                            "kid": e.kid,
                            "x": URL_SAFE_NO_PAD.encode(e.verifying_key.to_bytes()),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        serde_json::json!({ "keys": keys })
    }

    pub fn summary(&self) -> Vec<JwkPublicInfo> {
        self.entries
            .read()
            .map(|e| e.iter().map(JwkEntry::public_info).collect())
            .unwrap_or_default()
    }

    /// Signs claims with the current ACTIVE internal key, embedding its `kid` in the JWT header.
    pub fn sign_with_active<T: Serialize>(&self, claims: &T) -> Result<String, TenancyError> {
        use ed25519_dalek::Signer;
        let guard = self
            .signing
            .lock()
            .map_err(|_| TenancyError::Crypto("jwks signing lock poisoned".into()))?;
        let (kid, sk) = guard
            .as_ref()
            .ok_or_else(|| TenancyError::Crypto("no ACTIVE internal JWKS signing key; rotate first".into()))?;
        let header = serde_json::json!({ "alg": "EdDSA", "typ": "JWT", "kid": kid });
        let header_b64 = URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(&header).map_err(|e| TenancyError::Crypto(e.to_string()))?);
        let payload_b64 = URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(claims).map_err(|e| TenancyError::Crypto(e.to_string()))?);
        let signing_input = format!("{header_b64}.{payload_b64}");
        let sig = sk.sign(signing_input.as_bytes());
        Ok(format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes())))
    }
}

// ---------------------------------------------------------------------------------------------
// SCIM 2.0
// ---------------------------------------------------------------------------------------------

pub const SCIM_USER_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
pub const SCIM_GROUP_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:Group";
pub const SCIM_LIST_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:ListResponse";
pub const SCIM_PATCH_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:PatchOp";

/// Marker stored in `auth_revoked_tokens.token_id` for a deactivated principal.
pub fn principal_revocation_marker(principal_id: &str) -> String {
    format!("principal:{principal_id}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScimUser {
    pub id: String,
    pub user_name: String,
    pub display_name: String,
    pub email: Option<String>,
    pub external_id: Option<String>,
    pub active: bool,
    pub roles: Vec<Role>,
    pub groups: Vec<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub version: i64,
}

impl ScimUser {
    /// RFC 7643 JSON representation.
    pub fn to_scim_json(&self, base_path: &str) -> serde_json::Value {
        serde_json::json!({
            "schemas": [SCIM_USER_SCHEMA],
            "id": self.id,
            "externalId": self.external_id,
            "userName": self.user_name,
            "displayName": self.display_name,
            "active": self.active,
            "emails": self.email.as_ref().map(|e| vec![serde_json::json!({"value": e, "primary": true})]).unwrap_or_default(),
            "roles": self.roles.iter().map(|r| serde_json::json!({"value": r.as_str()})).collect::<Vec<_>>(),
            "groups": self.groups.iter().map(|g| serde_json::json!({"value": g})).collect::<Vec<_>>(),
            "meta": {
                "resourceType": "User",
                "created": chrono::DateTime::from_timestamp_millis(self.created_at_ms).map(|d| d.to_rfc3339()),
                "lastModified": chrono::DateTime::from_timestamp_millis(self.updated_at_ms).map(|d| d.to_rfc3339()),
                "version": format!("W/\"{}\"", self.version),
                "location": format!("{base_path}/Users/{}", self.id),
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScimGroup {
    pub id: String,
    pub display_name: String,
    pub role: Option<Role>,
    pub members: Vec<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl ScimGroup {
    pub fn to_scim_json(&self, base_path: &str) -> serde_json::Value {
        serde_json::json!({
            "schemas": [SCIM_GROUP_SCHEMA],
            "id": self.id,
            "displayName": self.display_name,
            "members": self.members.iter().map(|m| serde_json::json!({"value": m, "$ref": format!("{base_path}/Users/{m}")})).collect::<Vec<_>>(),
            "traddyRole": self.role.map(Role::as_str),
            "meta": {
                "resourceType": "Group",
                "created": chrono::DateTime::from_timestamp_millis(self.created_at_ms).map(|d| d.to_rfc3339()),
                "lastModified": chrono::DateTime::from_timestamp_millis(self.updated_at_ms).map(|d| d.to_rfc3339()),
                "location": format!("{base_path}/Groups/{}", self.id),
            }
        })
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScimUserInput {
    pub user_name: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub external_id: Option<String>,
    pub active: Option<bool>,
}

/// Outcome of a SCIM deactivation (credentials revoked, new revocation epoch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScimDeactivation {
    pub user: ScimUser,
    pub revoked_api_keys: usize,
    pub revocation_epoch: u64,
}

fn validate_user_name(raw: &str) -> Result<String, TenancyError> {
    let u = raw.trim();
    if u.is_empty() || u.len() > 256 || u.chars().any(|c| c.is_control()) {
        return Err(TenancyError::AuthFailed("SCIM userName must be 1..256 printable chars".into()));
    }
    Ok(u.to_string())
}

fn storage<E: std::fmt::Display>(e: E) -> TenancyError {
    TenancyError::Storage(e.to_string())
}

impl AuthService {
    pub(crate) fn init_identity_schema(conn: &rusqlite::Connection) -> Result<(), TenancyError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS scim_users (
                tenant_id TEXT NOT NULL,
                user_id TEXT NOT NULL,
                user_name TEXT NOT NULL,
                display_name TEXT NOT NULL,
                email TEXT,
                external_id TEXT,
                active INTEGER NOT NULL DEFAULT 1,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                version INTEGER NOT NULL DEFAULT 1,
                PRIMARY KEY (tenant_id, user_id),
                UNIQUE (tenant_id, user_name)
            );
            CREATE TABLE IF NOT EXISTS scim_groups (
                tenant_id TEXT NOT NULL,
                group_id TEXT NOT NULL,
                display_name TEXT NOT NULL,
                role TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                PRIMARY KEY (tenant_id, group_id),
                UNIQUE (tenant_id, display_name)
            );
            CREATE TABLE IF NOT EXISTS scim_group_members (
                tenant_id TEXT NOT NULL,
                group_id TEXT NOT NULL,
                user_id TEXT NOT NULL,
                PRIMARY KEY (tenant_id, group_id, user_id)
            );
            CREATE INDEX IF NOT EXISTS idx_scim_members_user
                ON scim_group_members(tenant_id, user_id);",
        )
        .map_err(|e| TenancyError::Storage(format!("scim schema init failed: {e}")))
    }

    /// Exposes the JWKS key ring (rotation, external IdP registration, JWKS document).
    pub fn jwks(&self) -> &JwksKeyRing {
        &self.jwks
    }

    /// True when `principal_id` in `tenant_id` has been deactivated via SCIM.
    pub fn is_principal_deactivated(&self, tenant_id: &TenantId, principal_id: &str) -> bool {
        self.is_token_revoked(tenant_id, &principal_revocation_marker(principal_id))
    }

    fn scim_load_user(conn: &rusqlite::Connection, tenant_id: &TenantId, user_id: &str) -> Result<Option<ScimUser>, TenancyError> {
        let row = conn
            .query_row(
                "SELECT user_id, user_name, display_name, email, external_id, active, created_at_ms, updated_at_ms, version
                 FROM scim_users WHERE tenant_id = ?1 AND user_id = ?2",
                params![tenant_id.as_str(), user_id],
                |r| {
                    Ok(ScimUser {
                        id: r.get(0)?,
                        user_name: r.get(1)?,
                        display_name: r.get(2)?,
                        email: r.get(3)?,
                        external_id: r.get(4)?,
                        active: r.get::<_, i64>(5)? != 0,
                        roles: Vec::new(),
                        groups: Vec::new(),
                        created_at_ms: r.get(6)?,
                        updated_at_ms: r.get(7)?,
                        version: r.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(storage)?;
        let Some(mut user) = row else {
            return Ok(None);
        };
        let mut stmt = conn
            .prepare(
                "SELECT g.group_id, g.role FROM scim_group_members m
                 JOIN scim_groups g ON g.tenant_id = m.tenant_id AND g.group_id = m.group_id
                 WHERE m.tenant_id = ?1 AND m.user_id = ?2 ORDER BY g.group_id",
            )
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![tenant_id.as_str(), user_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })
            .map_err(storage)?;
        for row in rows {
            let (gid, role) = row.map_err(storage)?;
            user.groups.push(gid);
            if let Some(role) = role.as_deref().and_then(Role::parse_str) {
                if !user.roles.contains(&role) {
                    user.roles.push(role);
                }
            }
        }
        user.roles.sort();
        Ok(Some(user))
    }

    pub fn scim_create_user(&self, tenant_id: &TenantId, input: &ScimUserInput, now_ms: i64) -> Result<ScimUser, TenancyError> {
        let user_name = validate_user_name(&input.user_name)?;
        let user_id = Uuid::new_v4().to_string();
        let display = input
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&user_name)
            .to_string();
        let active = input.active.unwrap_or(true);
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.execute(
            "INSERT INTO scim_users (tenant_id, user_id, user_name, display_name, email, external_id, active, created_at_ms, updated_at_ms, version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, 1)",
            params![
                tenant_id.as_str(),
                user_id,
                user_name,
                display,
                input.email.as_deref().map(str::trim),
                input.external_id.as_deref().map(str::trim),
                i64::from(active),
                now_ms
            ],
        )
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                TenancyError::AuthFailed(format!("SCIM uniqueness: userName '{user_name}' already exists"))
            } else {
                storage(e)
            }
        })?;
        Self::scim_load_user(&conn, tenant_id, &user_id)?
            .ok_or_else(|| TenancyError::Storage("SCIM user vanished after insert".into()))
    }

    pub fn scim_get_user(&self, tenant_id: &TenantId, user_id: &str) -> Result<Option<ScimUser>, TenancyError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        Self::scim_load_user(&conn, tenant_id, user_id)
    }

    /// Lists users (optionally `userName eq "..."`) with RFC 7644 1-based `start_index` pagination.
    pub fn scim_list_users(
        &self,
        tenant_id: &TenantId,
        user_name_eq: Option<&str>,
        start_index: usize,
        count: usize,
    ) -> Result<(usize, Vec<ScimUser>), TenancyError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let filter = user_name_eq.map(|s| s.trim().to_string());
        let total: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM scim_users WHERE tenant_id = ?1 AND (?2 IS NULL OR user_name = ?2)",
                params![tenant_id.as_str(), filter],
                |r| r.get(0),
            )
            .map_err(storage)?;
        let offset = start_index.saturating_sub(1) as i64;
        let limit = count.clamp(0, 500) as i64;
        let ids: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT user_id FROM scim_users WHERE tenant_id = ?1 AND (?2 IS NULL OR user_name = ?2)
                     ORDER BY created_at_ms ASC, user_id ASC LIMIT ?3 OFFSET ?4",
                )
                .map_err(storage)?;
            let rows = stmt
                .query_map(params![tenant_id.as_str(), filter, limit, offset], |r| r.get::<_, String>(0))
                .map_err(storage)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(storage)?
        };
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(u) = Self::scim_load_user(&conn, tenant_id, &id)? {
                out.push(u);
            }
        }
        Ok((usize::try_from(total).unwrap_or(0), out))
    }

    /// Applies display/email/externalId changes and (de)activation. Deactivation revokes every
    /// credential of the principal and bumps the revocation epoch (kicks live WebSockets).
    pub fn scim_update_user(
        &self,
        tenant_id: &TenantId,
        user_id: &str,
        display_name: Option<&str>,
        email: Option<&str>,
        active: Option<bool>,
        now_ms: i64,
    ) -> Result<ScimDeactivation, TenancyError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let existing = Self::scim_load_user(&conn, tenant_id, user_id)?
            .ok_or_else(|| TenancyError::AuthFailed(format!("SCIM user '{user_id}' not found")))?;
        let next_active = active.unwrap_or(existing.active);
        let marker = principal_revocation_marker(&existing.user_name);
        conn.execute_batch("BEGIN IMMEDIATE;").map_err(storage)?;
        let tx = (|| -> Result<usize, TenancyError> {
            conn.execute(
                "UPDATE scim_users SET display_name = COALESCE(?1, display_name), email = COALESCE(?2, email),
                     active = ?3, updated_at_ms = ?4, version = version + 1
                 WHERE tenant_id = ?5 AND user_id = ?6",
                params![
                    display_name.map(str::trim).filter(|s| !s.is_empty()),
                    email.map(str::trim),
                    i64::from(next_active),
                    now_ms,
                    tenant_id.as_str(),
                    user_id
                ],
            )
            .map_err(storage)?;
            let mut revoked = 0usize;
            if !next_active {
                revoked = conn
                    .execute(
                        "UPDATE auth_api_keys SET revoked_at_ms = ?1
                         WHERE tenant_id = ?2 AND principal_id = ?3 AND revoked_at_ms IS NULL",
                        params![now_ms, tenant_id.as_str(), existing.user_name],
                    )
                    .map_err(storage)?;
                conn.execute(
                    "INSERT OR REPLACE INTO auth_revoked_tokens (tenant_id, token_id, revoked_at_ms, expires_at_ms, reason)
                     VALUES (?1, ?2, ?3, ?4, 'SCIM_DEACTIVATED')",
                    params![tenant_id.as_str(), marker, now_ms, i64::MAX],
                )
                .map_err(storage)?;
            } else if !existing.active {
                conn.execute(
                    "DELETE FROM auth_revoked_tokens WHERE tenant_id = ?1 AND token_id = ?2",
                    params![tenant_id.as_str(), marker],
                )
                .map_err(storage)?;
            }
            Ok(revoked)
        })();
        let revoked = match tx {
            Ok(n) => {
                conn.execute_batch("COMMIT;").map_err(storage)?;
                n
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(e);
            }
        };
        let user = Self::scim_load_user(&conn, tenant_id, user_id)?
            .ok_or_else(|| TenancyError::Storage("SCIM user vanished after update".into()))?;
        drop(conn);
        let epoch = if !next_active {
            let principal = existing.user_name.clone();
            self.ws_tickets
                .retain(|_, v| !(v.ctx.tenant_id == *tenant_id && v.ctx.principal_id == principal));
            self.revocation_epoch.fetch_add(1, Ordering::SeqCst) + 1
        } else {
            self.current_revocation_epoch()
        };
        Ok(ScimDeactivation {
            user,
            revoked_api_keys: revoked,
            revocation_epoch: epoch,
        })
    }

    /// RFC 7644 DELETE: deactivates (revoking all credentials) then removes the user record. The
    /// principal revocation marker is retained so previously issued tokens stay rejected.
    pub fn scim_delete_user(&self, tenant_id: &TenantId, user_id: &str, now_ms: i64) -> Result<ScimDeactivation, TenancyError> {
        let out = self.scim_update_user(tenant_id, user_id, None, None, Some(false), now_ms)?;
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.execute(
            "DELETE FROM scim_group_members WHERE tenant_id = ?1 AND user_id = ?2",
            params![tenant_id.as_str(), user_id],
        )
        .map_err(storage)?;
        conn.execute(
            "DELETE FROM scim_users WHERE tenant_id = ?1 AND user_id = ?2",
            params![tenant_id.as_str(), user_id],
        )
        .map_err(storage)?;
        Ok(out)
    }

    fn scim_load_group(conn: &rusqlite::Connection, tenant_id: &TenantId, group_id: &str) -> Result<Option<ScimGroup>, TenancyError> {
        let row = conn
            .query_row(
                "SELECT group_id, display_name, role, created_at_ms, updated_at_ms FROM scim_groups
                 WHERE tenant_id = ?1 AND group_id = ?2",
                params![tenant_id.as_str(), group_id],
                |r| {
                    Ok(ScimGroup {
                        id: r.get(0)?,
                        display_name: r.get(1)?,
                        role: r.get::<_, Option<String>>(2)?.as_deref().and_then(Role::parse_str),
                        members: Vec::new(),
                        created_at_ms: r.get(3)?,
                        updated_at_ms: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(storage)?;
        let Some(mut g) = row else {
            return Ok(None);
        };
        let mut stmt = conn
            .prepare("SELECT user_id FROM scim_group_members WHERE tenant_id = ?1 AND group_id = ?2 ORDER BY user_id")
            .map_err(storage)?;
        let rows = stmt
            .query_map(params![tenant_id.as_str(), group_id], |r| r.get::<_, String>(0))
            .map_err(storage)?;
        g.members = rows.collect::<Result<Vec<_>, _>>().map_err(storage)?;
        Ok(Some(g))
    }

    /// Creates a group. A group whose `displayName` parses as a Traddy role (e.g. `risk_officer`)
    /// maps membership onto that role; SuperAdmin can never be granted via tenant SCIM.
    pub fn scim_create_group(&self, tenant_id: &TenantId, display_name: &str, now_ms: i64) -> Result<ScimGroup, TenancyError> {
        let name = display_name.trim();
        if name.is_empty() || name.len() > 256 || name.chars().any(|c| c.is_control()) {
            return Err(TenancyError::AuthFailed("SCIM displayName must be 1..256 printable chars".into()));
        }
        let role = Role::parse_str(name).filter(|r| *r != Role::SuperAdmin);
        let group_id = Uuid::new_v4().to_string();
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.execute(
            "INSERT INTO scim_groups (tenant_id, group_id, display_name, role, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![tenant_id.as_str(), group_id, name, role.map(Role::as_str), now_ms],
        )
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                TenancyError::AuthFailed(format!("SCIM uniqueness: group '{name}' already exists"))
            } else {
                storage(e)
            }
        })?;
        Self::scim_load_group(&conn, tenant_id, &group_id)?
            .ok_or_else(|| TenancyError::Storage("SCIM group vanished after insert".into()))
    }

    pub fn scim_get_group(&self, tenant_id: &TenantId, group_id: &str) -> Result<Option<ScimGroup>, TenancyError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        Self::scim_load_group(&conn, tenant_id, group_id)
    }

    pub fn scim_list_groups(&self, tenant_id: &TenantId) -> Result<Vec<ScimGroup>, TenancyError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let ids: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT group_id FROM scim_groups WHERE tenant_id = ?1 ORDER BY created_at_ms, group_id LIMIT 500")
                .map_err(storage)?;
            let rows = stmt
                .query_map(params![tenant_id.as_str()], |r| r.get::<_, String>(0))
                .map_err(storage)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(storage)?
        };
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(g) = Self::scim_load_group(&conn, tenant_id, &id)? {
                out.push(g);
            }
        }
        Ok(out)
    }

    /// Adds/removes members. Members must be existing users of the SAME tenant (cross-tenant refs rejected).
    pub fn scim_patch_group_members(
        &self,
        tenant_id: &TenantId,
        group_id: &str,
        add: &[String],
        remove: &[String],
        now_ms: i64,
    ) -> Result<ScimGroup, TenancyError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        if Self::scim_load_group(&conn, tenant_id, group_id)?.is_none() {
            return Err(TenancyError::AuthFailed(format!("SCIM group '{group_id}' not found")));
        }
        for uid in add {
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM scim_users WHERE tenant_id = ?1 AND user_id = ?2",
                    params![tenant_id.as_str(), uid],
                    |r| r.get(0),
                )
                .optional()
                .map_err(storage)?;
            if exists.is_none() {
                return Err(TenancyError::AuthFailed(format!(
                    "SCIM member '{uid}' is not a user of tenant '{tenant_id}'"
                )));
            }
        }
        conn.execute_batch("BEGIN IMMEDIATE;").map_err(storage)?;
        let tx = (|| -> Result<(), TenancyError> {
            for uid in add {
                conn.execute(
                    "INSERT OR IGNORE INTO scim_group_members (tenant_id, group_id, user_id) VALUES (?1, ?2, ?3)",
                    params![tenant_id.as_str(), group_id, uid],
                )
                .map_err(storage)?;
            }
            for uid in remove {
                conn.execute(
                    "DELETE FROM scim_group_members WHERE tenant_id = ?1 AND group_id = ?2 AND user_id = ?3",
                    params![tenant_id.as_str(), group_id, uid],
                )
                .map_err(storage)?;
            }
            conn.execute(
                "UPDATE scim_groups SET updated_at_ms = ?1 WHERE tenant_id = ?2 AND group_id = ?3",
                params![now_ms, tenant_id.as_str(), group_id],
            )
            .map_err(storage)?;
            Ok(())
        })();
        match tx {
            Ok(()) => conn.execute_batch("COMMIT;").map_err(storage)?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(e);
            }
        }
        Self::scim_load_group(&conn, tenant_id, group_id)?
            .ok_or_else(|| TenancyError::Storage("SCIM group vanished after patch".into()))
    }

    pub fn scim_delete_group(&self, tenant_id: &TenantId, group_id: &str) -> Result<bool, TenancyError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.execute(
            "DELETE FROM scim_group_members WHERE tenant_id = ?1 AND group_id = ?2",
            params![tenant_id.as_str(), group_id],
        )
        .map_err(storage)?;
        let n = conn
            .execute(
                "DELETE FROM scim_groups WHERE tenant_id = ?1 AND group_id = ?2",
                params![tenant_id.as_str(), group_id],
            )
            .map_err(storage)?;
        Ok(n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::TenantJwtClaims;

    fn tid(s: &str) -> TenantId {
        TenantId::new(s).expect("valid tenant id")
    }

    fn claims(tenant: &str, sub: &str, now_s: i64) -> TenantJwtClaims {
        TenantJwtClaims {
            iss: "iss".into(),
            aud: "aud".into(),
            sub: sub.into(),
            tid: tenant.into(),
            roles: vec![Role::Trader],
            jti: format!("jti-{sub}"),
            iat: now_s,
            nbf: None,
            exp: now_s + 3600,
        }
    }

    #[test]
    fn jwks_rotation_keeps_retiring_key_valid_until_grace_then_rejects() {
        let auth = AuthService::open_in_memory("iss", "aud", None, None).expect("auth");
        let now = 1_700_000_000_000i64;
        let kid1 = auth.jwks().rotate(now, 60_000).expect("rotate 1");
        let tok1 = auth.jwks().sign_with_active(&claims("bank_a", "alice", now / 1000)).expect("sign 1");
        assert!(auth.authenticate_bearer(&tok1, now + 1, None).is_ok());

        let kid2 = auth.jwks().rotate(now + 10, 60_000).expect("rotate 2");
        assert_ne!(kid1, kid2);
        let doc = auth.jwks().jwks_document(now + 20);
        assert_eq!(doc["keys"].as_array().map(Vec::len), Some(2));
        // Old token still verifies during grace window; new token verifies with new kid.
        assert!(auth.authenticate_bearer(&tok1, now + 30_000, None).is_ok());
        let tok2 = auth.jwks().sign_with_active(&claims("bank_a", "bob", now / 1000)).expect("sign 2");
        assert!(auth.authenticate_bearer(&tok2, now + 30_000, None).is_ok());
        // After grace: retiring key no longer verifies and is dropped from the JWKS document.
        assert!(auth.authenticate_bearer(&tok1, now + 70_011, None).is_err());
        assert_eq!(auth.jwks().jwks_document(now + 70_011)["keys"].as_array().map(Vec::len), Some(1));
        // Emergency retirement immediately invalidates the active key.
        assert!(auth.jwks().retire_now(&kid2, now + 80_000));
        assert!(auth.authenticate_bearer(&tok2, now + 80_001, None).is_err());
    }

    #[test]
    fn jwks_unknown_kid_and_tampered_signature_fail_closed() {
        let auth = AuthService::open_in_memory("iss", "aud", None, None).expect("auth");
        let now = 1_700_000_000_000i64;
        auth.jwks().rotate(now, 0).expect("rotate");
        let tok = auth.jwks().sign_with_active(&claims("bank_a", "alice", now / 1000)).expect("sign");
        let mut parts: Vec<String> = tok.split('.').map(str::to_string).collect();
        let forged_header = URL_SAFE_NO_PAD.encode(br#"{"alg":"EdDSA","typ":"JWT","kid":"trd-unknown"}"#);
        parts[0] = forged_header;
        assert!(auth.authenticate_bearer(&parts.join("."), now + 1, None).is_err());
        let mut sig_tampered = tok.clone();
        sig_tampered.pop();
        sig_tampered.push(if tok.ends_with('A') { 'B' } else { 'A' });
        assert!(auth.authenticate_bearer(&sig_tampered, now + 1, None).is_err());
        // External IdP keys must be valid 32-byte Ed25519 points.
        assert!(auth.jwks().register_external("idp-1", "not_base64!!", now).is_err());
        assert!(auth.jwks().register_external("idp-1", &URL_SAFE_NO_PAD.encode([1u8; 16]), now).is_err());
    }

    #[test]
    fn scim_deactivation_revokes_api_keys_jwts_and_is_tenant_scoped() {
        let auth = AuthService::open_in_memory("iss", "aud", None, None).expect("auth");
        let now = 1_700_000_000_000i64;
        let a = tid("bank_a");
        let b = tid("bank_b");
        auth.jwks().rotate(now, 0).expect("rotate");
        let user = auth
            .scim_create_user(&a, &ScimUserInput { user_name: "alice".into(), ..Default::default() }, now)
            .expect("create");
        assert!(auth
            .scim_create_user(&a, &ScimUserInput { user_name: "alice".into(), ..Default::default() }, now)
            .is_err());
        // Same userName in another tenant is an independent identity.
        auth.scim_create_user(&b, &ScimUserInput { user_name: "alice".into(), ..Default::default() }, now)
            .expect("create in b");
        let (raw_key, _) = auth
            .create_api_key(&a, "alice", "laptop", vec![Role::Trader], now, None)
            .expect("api key");
        let jwt = auth.jwks().sign_with_active(&claims("bank_a", "alice", now / 1000)).expect("jwt");
        let jwt_b = auth.jwks().sign_with_active(&claims("bank_b", "alice", now / 1000)).expect("jwt b");
        assert!(auth.authenticate_bearer(&raw_key, now + 1, None).is_ok());
        assert!(auth.authenticate_bearer(&jwt, now + 1, None).is_ok());

        let epoch_before = auth.current_revocation_epoch();
        let out = auth
            .scim_update_user(&a, &user.id, None, None, Some(false), now + 2)
            .expect("deactivate");
        assert!(!out.user.active);
        assert_eq!(out.revoked_api_keys, 1);
        assert!(out.revocation_epoch > epoch_before);
        assert!(auth.authenticate_bearer(&raw_key, now + 3, None).is_err());
        assert!(auth.authenticate_bearer(&jwt, now + 3, None).is_err());
        // bank_b's alice is unaffected.
        assert!(auth.authenticate_bearer(&jwt_b, now + 3, None).is_ok());
        // Cross-tenant reads return nothing.
        assert!(auth.scim_get_user(&b, &user.id).expect("get").is_none());

        // Reactivation restores JWT access (API key stays revoked: re-issue required).
        auth.scim_update_user(&a, &user.id, None, None, Some(true), now + 4).expect("reactivate");
        assert!(auth.authenticate_bearer(&jwt, now + 5, None).is_ok());
        assert!(auth.authenticate_bearer(&raw_key, now + 5, None).is_err());

        // Groups map displayName → role, never SuperAdmin, and reject cross-tenant members.
        let g = auth.scim_create_group(&a, "risk_officer", now).expect("group");
        assert_eq!(g.role, Some(Role::RiskOfficer));
        let sa = auth.scim_create_group(&a, "super_admin", now).expect("sa group");
        assert_eq!(sa.role, None);
        let g = auth
            .scim_patch_group_members(&a, &g.id, std::slice::from_ref(&user.id), &[], now)
            .expect("add member");
        assert_eq!(g.members, vec![user.id.clone()]);
        let (_, b_users) = auth.scim_list_users(&b, Some("alice"), 1, 10).expect("list b");
        assert!(auth
            .scim_patch_group_members(&a, &g.id, &[b_users[0].id.clone()], &[], now)
            .is_err());
        let reloaded = auth.scim_get_user(&a, &user.id).expect("get").expect("exists");
        assert_eq!(reloaded.roles, vec![Role::RiskOfficer]);

        // DELETE keeps the revocation marker so old tokens stay rejected.
        auth.scim_delete_user(&a, &user.id, now + 6).expect("delete");
        assert!(auth.scim_get_user(&a, &user.id).expect("get").is_none());
        assert!(auth.authenticate_bearer(&jwt, now + 7, None).is_err());
    }
}
