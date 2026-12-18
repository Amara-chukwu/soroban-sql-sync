use anyhow::{bail, Context, Result};
use axum::http::HeaderValue;
use std::net::SocketAddr;
use std::{env, ffi::OsString, fmt, path::PathBuf};

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub soroban_rpc_url: String,
    pub contract_ids: Vec<String>,
    pub api_addr: SocketAddr,
    pub galexie_dir: Option<PathBuf>,
    /// Browser origins allowed to read the API. Empty means no CORS headers.
    pub cors_allowed_origins: Vec<HeaderValue>,
}

// Hand-written so `{:?}` never prints the database URL (it holds the password).
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("soroban_rpc_url", &self.soroban_rpc_url)
            .field("contract_ids", &self.contract_ids)
            .field("api_addr", &self.api_addr)
            .field("galexie_dir", &self.galexie_dir)
            .field("cors_allowed_origins", &self.cors_allowed_origins)
            .finish()
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|key| env::var_os(key))
    }

    /// Builds the config from any source of variables, so tests need not touch the
    /// process environment (which tests running in parallel share).
    fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Result<Self> {
        // A value that is not valid Unicode counts as unset, as with `env::var`.
        let var = |name: &str| lookup(name).and_then(|value| value.into_string().ok());

        let database_url = var("DATABASE_URL")
            .ok_or_else(|| anyhow::anyhow!("DATABASE_URL environment variable not set"))?;

        let soroban_rpc_url = var("SOROBAN_RPC_URL")
            .ok_or_else(|| anyhow::anyhow!("SOROBAN_RPC_URL environment variable not set"))?;

        let contract_ids_str = var("CONTRACT_IDS")
            .ok_or_else(|| anyhow::anyhow!("CONTRACT_IDS environment variable not set"))?;

        let contract_ids: Vec<String> = contract_ids_str
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        if contract_ids.is_empty() {
            bail!("CONTRACT_IDS must contain at least one contract ID");
        }

        let api_addr = var("API_ADDR")
            .unwrap_or_else(|| "127.0.0.1:3000".to_string())
            .parse()
            .context("API_ADDR must be a valid socket address, e.g. 127.0.0.1:3000")?;
        let galexie_dir = lookup("GALEXIE_DIR").map(PathBuf::from);
        let cors_allowed_origins =
            parse_cors_origins(&var("CORS_ALLOWED_ORIGINS").unwrap_or_default())?;

        Ok(Config {
            database_url,
            soroban_rpc_url,
            contract_ids,
            api_addr,
            galexie_dir,
            cors_allowed_origins,
        })
    }
}

/// Parses a comma-separated list of origins. Browsers send an origin as exactly
/// `scheme://host[:port]`, so anything else could never match and is rejected
/// at start-up rather than silently blocking the client.
fn parse_cors_origins(list: &str) -> Result<Vec<HeaderValue>> {
    list.split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(|origin| {
            let origin = origin.to_ascii_lowercase();
            let host = origin
                .strip_prefix("https://")
                .or_else(|| origin.strip_prefix("http://"))
                .unwrap_or_default();
            if host.is_empty() || host.contains(|c: char| c.is_whitespace() || "/?#@*".contains(c))
            {
                bail!(
                    "CORS_ALLOWED_ORIGINS: {origin:?} is not an origin; use scheme://host[:port] \
                     without a path, trailing slash or wildcard, e.g. http://localhost:5173"
                );
            }
            HeaderValue::from_str(&origin)
                .with_context(|| format!("CORS_ALLOWED_ORIGINS: {origin:?} is not valid"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_from_env() {
        env::remove_var("API_ADDR");
        // Keep a real DATABASE_URL: the env is process-wide, and the database
        // tests (`#[sqlx::test]`) running in parallel read it to connect.
        if env::var("DATABASE_URL").is_err() {
            env::set_var("DATABASE_URL", "postgres://localhost/test");
        }
        env::set_var("SOROBAN_RPC_URL", "https://soroban-rpc.stellar.org");
        env::set_var("CONTRACT_IDS", "CA123,CA456");

        let config = Config::from_env();
        assert!(config.is_ok());

        let cfg = config.unwrap();
        assert_eq!(cfg.contract_ids.len(), 2);
        assert_eq!(cfg.api_addr.to_string(), "127.0.0.1:3000");
    }

    /// A lookup over fixed pairs, so these tests never read or write the real environment.
    fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(*value))
        }
    }

    const REQUIRED: [(&str, &str); 3] = [
        ("DATABASE_URL", "postgres://localhost/test"),
        ("SOROBAN_RPC_URL", "https://rpc.example.org"),
        ("CONTRACT_IDS", "CA123"),
    ];

    fn without(missing: &str) -> Vec<(&'static str, &'static str)> {
        REQUIRED
            .iter()
            .copied()
            .filter(|(key, _)| *key != missing)
            .collect()
    }

    #[test]
    fn each_required_variable_is_reported_by_name_when_unset() {
        for name in ["DATABASE_URL", "SOROBAN_RPC_URL", "CONTRACT_IDS"] {
            let pairs = without(name);
            let err = Config::from_lookup(lookup(&pairs)).unwrap_err().to_string();
            assert_eq!(err, format!("{name} environment variable not set"));
        }
    }

    #[test]
    fn contract_ids_that_are_empty_after_trimming_are_rejected() {
        for ids in ["", " , ", ",,"] {
            let pairs = [
                ("DATABASE_URL", "postgres://localhost/test"),
                ("SOROBAN_RPC_URL", "https://rpc.example.org"),
                ("CONTRACT_IDS", ids),
            ];
            let err = Config::from_lookup(lookup(&pairs)).unwrap_err().to_string();
            assert_eq!(
                err, "CONTRACT_IDS must contain at least one contract ID",
                "{ids:?}"
            );
        }
    }

    #[test]
    fn contract_ids_are_trimmed_and_blank_entries_dropped() {
        let pairs = [
            ("DATABASE_URL", "postgres://localhost/test"),
            ("SOROBAN_RPC_URL", "https://rpc.example.org"),
            ("CONTRACT_IDS", " CA1 , ,CA2,"),
        ];
        let cfg = Config::from_lookup(lookup(&pairs)).unwrap();
        assert_eq!(cfg.contract_ids, ["CA1", "CA2"]);
    }

    #[test]
    fn an_api_addr_that_is_not_a_socket_address_is_rejected() {
        for bad in ["localhost", "3000", "127.0.0.1", "not an address", ""] {
            let mut pairs = REQUIRED.to_vec();
            pairs.push(("API_ADDR", bad));
            let err = Config::from_lookup(lookup(&pairs)).unwrap_err().to_string();
            assert_eq!(
                err, "API_ADDR must be a valid socket address, e.g. 127.0.0.1:3000",
                "{bad:?}"
            );
        }
    }

    #[test]
    fn api_addr_defaults_to_localhost_3000_and_can_be_set() {
        let cfg = Config::from_lookup(lookup(&REQUIRED)).unwrap();
        assert_eq!(cfg.api_addr.to_string(), "127.0.0.1:3000");

        let mut pairs = REQUIRED.to_vec();
        pairs.push(("API_ADDR", "0.0.0.0:8080"));
        let cfg = Config::from_lookup(lookup(&pairs)).unwrap();
        assert_eq!(cfg.api_addr.to_string(), "0.0.0.0:8080");
    }

    #[test]
    fn debug_output_redacts_database_url() {
        let cfg = Config {
            database_url: "postgres://user:s3cret@localhost/db".to_string(),
            soroban_rpc_url: "https://example.org".to_string(),
            contract_ids: vec!["CA123".to_string()],
            api_addr: "127.0.0.1:3000".parse().unwrap(),
            galexie_dir: None,
            cors_allowed_origins: vec![],
        };
        let out = format!("{cfg:?}");
        assert!(!out.contains("s3cret"));
        assert!(out.contains("<redacted>"));
    }

    #[test]
    fn cors_origins_are_trimmed_and_default_to_none() {
        assert!(parse_cors_origins("").unwrap().is_empty());
        assert_eq!(
            parse_cors_origins(" http://localhost:5173, ,https://App.example.com").unwrap(),
            ["http://localhost:5173", "https://app.example.com"]
        );
    }

    #[test]
    fn cors_origins_that_could_never_match_are_rejected() {
        for bad in [
            "*",
            "https://*.example.com",
            "localhost:5173",
            "https://",
            "https://example.com/",
            "https://example.com/app",
        ] {
            let err = parse_cors_origins(bad).unwrap_err().to_string();
            assert!(err.contains("CORS_ALLOWED_ORIGINS"), "{bad}: {err}");
        }
    }
}
