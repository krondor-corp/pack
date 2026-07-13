//! `pack login` — device-authorization flow (RFC 8628). Requests a device
//! code, opens the browser for approval (reusing your Google session on the
//! server), polls until approved, and saves the minted API key to config.

use std::thread::sleep;
use std::time::{Duration, Instant};

use clap::Args;
use serde_json::json;

use crate::cli::config::{self, Config};
use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{NoOutput, Op};
use crate::cli::ui;

#[derive(Args)]
pub struct Login {
    /// Don't try to open a browser automatically
    #[arg(long)]
    pub no_browser: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error(transparent)]
    Rpc(#[from] RpcError),
    #[error(transparent)]
    Config(#[from] config::ConfigError),
    #[error("unexpected response from the device endpoint")]
    BadResponse,
    #[error("device code expired before approval — run `pack login` again")]
    Expired,
}

impl Op for Login {
    type Output = NoOutput;
    type Error = LoginError;

    fn run(&self, ctx: &Ctx) -> Result<NoOutput, LoginError> {
        // 1. Request a device code.
        let init = ctx.post_json("/auth/device/code", json!({}))?;
        let device_code = init["device_code"]
            .as_str()
            .ok_or(LoginError::BadResponse)?;
        let user_code = init["user_code"].as_str().unwrap_or("");
        let verify = init["verification_uri_complete"].as_str().unwrap_or("");
        let interval = init["interval"].as_u64().unwrap_or(3).max(1);
        let expires_in = init["expires_in"].as_u64().unwrap_or(600);

        // 2. Point the user at the approval page.
        ui::progress(&format!(
            "To authorize, visit:\n    {}\n  and confirm the code: {}",
            ui::highlight(verify),
            ui::highlight(user_code),
        ));
        if !self.no_browser {
            let _ = open_browser(verify);
        }
        ui::progress("waiting for approval…");

        // 3. Poll until approved or expired.
        let deadline = Instant::now() + Duration::from_secs(expires_in);
        loop {
            if Instant::now() >= deadline {
                return Err(LoginError::Expired);
            }
            sleep(Duration::from_secs(interval));

            let poll =
                ctx.post_json("/auth/device/token", json!({ "device_code": device_code }))?;
            match poll["status"].as_str() {
                Some("authorization_pending") => continue,
                Some("approved") => {
                    let token = poll["api_key"]
                        .as_str()
                        .ok_or(LoginError::BadResponse)?
                        .to_string();
                    let path = config::save(&Config {
                        endpoint: Some(ctx.endpoint.clone()),
                        api_key: Some(token),
                    })?;
                    ui::success(&format!("logged in — saved to {}", path.display()));
                    return Ok(NoOutput);
                }
                _ => return Err(LoginError::Expired),
            }
        }
    }
}

fn open_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = "xdg-open";
    #[cfg(windows)]
    let program = "explorer";

    std::process::Command::new(program)
        .arg(url)
        .spawn()
        .map(|_| ())
}
