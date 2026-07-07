//! In-memory store of pending device-login grants.
//!
//! Grants are short-lived (10 min) and ephemeral: a CLI requests a code, the
//! user approves it in the browser (minting an API key), and the CLI polls to
//! collect the key. Single-instance only — a multi-instance deploy would back
//! this with Postgres/Redis instead.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rand::RngCore;

/// How long a device code is valid before it must be re-requested.
pub const TTL_SECS: u64 = 600;
/// Polling cadence advertised to the CLI.
pub const POLL_INTERVAL_SECS: u64 = 3;

/// Unambiguous alphabet for the human-entered user code (no 0/O/1/I).
const USER_CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Clone, Default)]
pub struct DeviceStore {
    grants: Arc<Mutex<HashMap<String, Grant>>>,
}

struct Grant {
    user_code: String,
    status: Status,
    expires_at: Instant,
}

enum Status {
    Pending,
    Approved(String),
}

/// Result of a CLI poll for a device code.
pub enum PollResult {
    Pending,
    Approved(String),
    /// Unknown or expired device code.
    Expired,
}

impl DeviceStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a pending grant; returns `(device_code, user_code)`.
    pub fn create(&self) -> (String, String) {
        let device_code = random_hex(16);
        let user_code = random_user_code();
        let mut grants = self.grants.lock().unwrap();
        sweep(&mut grants);
        grants.insert(
            device_code.clone(),
            Grant {
                user_code: user_code.clone(),
                status: Status::Pending,
                expires_at: Instant::now() + Duration::from_secs(TTL_SECS),
            },
        );
        (device_code, user_code)
    }

    /// Approve the grant matching `user_code`, attaching the minted API key.
    /// Returns `false` if no live grant matches. Case-insensitive; dashes and
    /// spaces are ignored so users can type loosely.
    pub fn approve(&self, user_code: &str, api_key: String) -> bool {
        let wanted = normalize(user_code);
        let mut grants = self.grants.lock().unwrap();
        sweep(&mut grants);
        for grant in grants.values_mut() {
            if normalize(&grant.user_code) == wanted {
                grant.status = Status::Approved(api_key);
                return true;
            }
        }
        false
    }

    /// Poll by device code. Consumes the grant once approved (one-time).
    pub fn poll(&self, device_code: &str) -> PollResult {
        let mut grants = self.grants.lock().unwrap();
        sweep(&mut grants);
        match grants.get(device_code) {
            None => PollResult::Expired,
            Some(g) => match &g.status {
                Status::Pending => PollResult::Pending,
                Status::Approved(_) => {
                    // Remove + return the token exactly once.
                    if let Some(Grant {
                        status: Status::Approved(token),
                        ..
                    }) = grants.remove(device_code)
                    {
                        PollResult::Approved(token)
                    } else {
                        PollResult::Expired
                    }
                }
            },
        }
    }
}

fn sweep(grants: &mut HashMap<String, Grant>) {
    let now = Instant::now();
    grants.retain(|_, g| g.expires_at > now);
}

fn normalize(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_user_code() -> String {
    let mut buf = [0u8; 8];
    rand::rng().fill_bytes(&mut buf);
    let chars: String = buf
        .iter()
        .map(|b| USER_CODE_ALPHABET[(*b as usize) % USER_CODE_ALPHABET.len()] as char)
        .collect();
    format!("{}-{}", &chars[..4], &chars[4..])
}
