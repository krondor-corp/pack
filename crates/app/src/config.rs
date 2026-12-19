use std::net::SocketAddr;

#[derive(Debug)]
pub struct Config {
    pub listen_address: SocketAddr,
    pub database_url: String,
    pub log_level: tracing::Level,
    pub host_name: String,
    pub auth: AuthConfig,
    pub service_secret: String,
    pub voyage_api_key: String,
    pub voyage_embedding_model: String,
    /// Public URL of the docs (served by the web service under /docs) —
    /// linked from the login page when set.
    pub docs_url: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("invalid listen address: {0}")]
    InvalidAddress(#[from] std::net::AddrParseError),
    #[error("missing required env var: {0}")]
    MissingEnv(String),
    #[error("PACK_AUTH: {0}")]
    Auth(String),
}

/// The login providers this instance offers. `PACK_AUTH` is a
/// comma-separated list; unset means `google`.
///
/// - `google` — Google OAuth asserts the email. Needs
///   `GOOGLE_O_AUTH_CLIENT_ID` / `GOOGLE_O_AUTH_CLIENT_SECRET`.
/// - `dev-trust` — whoever is at the keyboard types an email and gets an
///   admin session. Exists only in `--features dev-login` builds, and is
///   refused unless `HOST_NAME` is loopback or a `.local` name.
///
/// With several on (`PACK_AUTH=dev-trust,google`) the sign-in page offers a
/// choice.
#[derive(Debug, Clone)]
pub struct AuthConfig {
    /// In `PACK_AUTH` order, which is the order the sign-in page lists them.
    /// Never empty.
    providers: Vec<AuthProvider>,
}

/// A way to assert a signing-in user's email.
#[derive(Debug, Clone)]
pub enum AuthProvider {
    Google(GoogleOAuth),
    #[cfg(feature = "dev-login")]
    DevTrust,
}

#[derive(Debug, Clone)]
pub struct GoogleOAuth {
    pub client_id: String,
    pub client_secret: String,
}

impl AuthProvider {
    fn as_google(&self) -> Option<&GoogleOAuth> {
        match self {
            AuthProvider::Google(google) => Some(google),
            #[cfg(feature = "dev-login")]
            AuthProvider::DevTrust => None,
        }
    }

    /// Where this provider's sign-in starts.
    pub fn login_path(&self) -> &'static str {
        match self {
            AuthProvider::Google(_) => "/auth/google/login",
            #[cfg(feature = "dev-login")]
            AuthProvider::DevTrust => "/auth/dev/login",
        }
    }
}

impl AuthConfig {
    fn from_env(host_name: &str) -> Result<Self, ConfigError> {
        Self::parse(
            std::env::var("PACK_AUTH").ok().as_deref(),
            host_name,
            |key| std::env::var(key).ok().filter(|v| !v.is_empty()),
        )
    }

    /// `list` is `PACK_AUTH`; `env` reads the variables a provider needs.
    fn parse(
        list: Option<&str>,
        host_name: &str,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        let mut providers: Vec<AuthProvider> = Vec::new();
        let names = list.unwrap_or("google").split(',').map(str::trim);
        for name in names.filter(|n| !n.is_empty()) {
            let provider = match name {
                "google" => {
                    let var = |key: &str| env(key).ok_or(ConfigError::MissingEnv(key.into()));
                    AuthProvider::Google(GoogleOAuth {
                        client_id: var("GOOGLE_O_AUTH_CLIENT_ID")?,
                        client_secret: var("GOOGLE_O_AUTH_CLIENT_SECRET")?,
                    })
                }
                "dev-trust" => Self::dev_trust(host_name)?,
                other => {
                    return Err(ConfigError::Auth(format!(
                        "unknown provider `{other}` (known: google, dev-trust)"
                    )))
                }
            };
            let listed = |p: &AuthProvider| p.login_path() == provider.login_path();
            if !providers.iter().any(listed) {
                providers.push(provider);
            }
        }
        if providers.is_empty() {
            return Err(ConfigError::Auth("no providers listed".into()));
        }
        Ok(Self { providers })
    }

    #[cfg(feature = "dev-login")]
    fn dev_trust(host_name: &str) -> Result<AuthProvider, ConfigError> {
        if !is_local(host_name) {
            return Err(ConfigError::Auth(format!(
                "dev-trust signs in anyone as an admin, so it only runs where HOST_NAME is \
                 loopback or a .local name; HOST_NAME is {host_name}"
            )));
        }
        Ok(AuthProvider::DevTrust)
    }

    #[cfg(not(feature = "dev-login"))]
    fn dev_trust(_host_name: &str) -> Result<AuthProvider, ConfigError> {
        Err(ConfigError::Auth(
            "dev-trust is not in this build (it needs `--features dev-login`, for local \
             development only)"
                .into(),
        ))
    }

    pub fn providers(&self) -> &[AuthProvider] {
        &self.providers
    }

    /// The Google provider's credentials, when Google is on.
    pub fn google(&self) -> Option<&GoogleOAuth> {
        self.providers.iter().find_map(AuthProvider::as_google)
    }

    /// Whether the dev-trust provider is on. Always false in a build without
    /// the `dev-login` feature.
    pub fn dev_trust_enabled(&self) -> bool {
        #[cfg(feature = "dev-login")]
        let on = self
            .providers
            .iter()
            .any(|p| matches!(p, AuthProvider::DevTrust));
        #[cfg(not(feature = "dev-login"))]
        let on = false;
        on
    }

    /// Where a browser with no session is sent: straight to the provider
    /// when there is one, to the chooser at `/login` when there are several.
    pub fn login_path(&self) -> &'static str {
        match self.providers.as_slice() {
            [only] => only.login_path(),
            _ => "/login",
        }
    }
}

/// True when `host_name` (a URL) is this machine or the local network: a
/// loopback address, `localhost`, or a `.local` (mDNS) name.
#[cfg(feature = "dev-login")]
fn is_local(host_name: &str) -> bool {
    let Ok(url) = url::Url::parse(host_name) else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".local"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let listen_address: SocketAddr = std::env::var("LISTEN_ADDRESS")
            .unwrap_or_else(|_| "127.0.0.1:9000".to_string())
            .parse()?;

        let database_url = std::env::var("DATABASE_URL")
            .map_err(|_| ConfigError::MissingEnv("DATABASE_URL".into()))?;

        let log_level = std::env::var("LOG_LEVEL")
            .unwrap_or_else(|_| "info".to_string())
            .parse()
            .unwrap_or(tracing::Level::INFO);

        let host_name =
            std::env::var("HOST_NAME").unwrap_or_else(|_| format!("http://{listen_address}"));

        let auth = AuthConfig::from_env(&host_name)?;

        let voyage_api_key = std::env::var("VOYAGE_API_KEY")
            .map_err(|_| ConfigError::MissingEnv("VOYAGE_API_KEY".into()))?;

        let voyage_embedding_model = std::env::var("VOYAGE_EMBEDDING_MODEL")
            .unwrap_or_else(|_| "voyage-context-3".to_string());

        let docs_url = std::env::var("DOCS_URL").ok().filter(|s| !s.is_empty());

        let service_secret = std::env::var("SERVICE_SECRET").unwrap_or_else(|_| {
            use rand::Rng;
            let secret: String = rand::rng()
                .sample_iter(&rand::distr::Alphanumeric)
                .take(64)
                .map(char::from)
                .collect();
            tracing::info!("No SERVICE_SECRET set, generated random secret");
            secret
        });

        Ok(Self {
            listen_address,
            database_url,
            log_level,
            host_name,
            auth,
            service_secret,
            voyage_api_key,
            voyage_embedding_model,
            docs_url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn google_env(key: &str) -> Option<String> {
        key.starts_with("GOOGLE_O_AUTH_").then(|| "x".to_string())
    }

    #[test]
    fn google_is_the_default_and_needs_its_credentials() {
        let auth = AuthConfig::parse(None, "https://pack.example.com", google_env).unwrap();
        assert!(auth.google().is_some());
        assert!(!auth.dev_trust_enabled());
        // One provider: no chooser.
        assert_eq!(auth.login_path(), "/auth/google/login");

        let missing = AuthConfig::parse(None, "https://pack.example.com", |_| None);
        assert!(matches!(missing, Err(ConfigError::MissingEnv(_))));
    }

    #[test]
    fn unknown_and_empty_lists_are_refused() {
        for list in ["github", "google,nope", "", " , "] {
            let parsed = AuthConfig::parse(Some(list), "http://localhost:1", google_env);
            assert!(matches!(parsed, Err(ConfigError::Auth(_))), "{list:?}");
        }
    }

    #[cfg(not(feature = "dev-login"))]
    #[test]
    fn dev_trust_is_refused_without_the_feature() {
        let parsed = AuthConfig::parse(Some("dev-trust"), "http://localhost:1", |_| None);
        assert!(matches!(parsed, Err(ConfigError::Auth(_))));
    }

    #[cfg(feature = "dev-login")]
    #[test]
    fn dev_trust_needs_no_credentials_but_a_local_host_name() {
        let auth = AuthConfig::parse(Some("dev-trust"), "http://localhost:43050", |_| None)
            .expect("local dev-trust");
        assert!(auth.dev_trust_enabled());
        assert!(auth.google().is_none());
        assert_eq!(auth.login_path(), "/auth/dev/login");

        for remote in [
            "https://app.pack.krondor.org",
            "http://10.0.0.4:3000",
            "nonsense",
        ] {
            let parsed = AuthConfig::parse(Some("dev-trust"), remote, |_| None);
            assert!(matches!(parsed, Err(ConfigError::Auth(_))), "{remote}");
        }
    }

    #[cfg(feature = "dev-login")]
    #[test]
    fn several_providers_get_the_chooser() {
        let auth = AuthConfig::parse(
            Some("dev-trust, google,dev-trust"),
            "http://127.0.0.1:43050",
            google_env,
        )
        .unwrap();
        assert_eq!(auth.providers().len(), 2);
        assert_eq!(auth.login_path(), "/login");
    }

    #[cfg(feature = "dev-login")]
    #[test]
    fn local_means_loopback_or_dot_local() {
        for local in [
            "http://localhost:43050",
            "http://127.0.0.1:43050",
            "http://[::1]:43050",
            "http://studio.local:43050",
        ] {
            assert!(is_local(local), "{local}");
        }
        for remote in [
            "https://app.pack.krondor.org",
            "http://192.168.1.5",
            "http://localhost.evil.com",
        ] {
            assert!(!is_local(remote), "{remote}");
        }
    }
}
