use anyhow::{bail, Context, Result};
use std::net::SocketAddr;
use std::{env, fmt, path::PathBuf};

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub soroban_rpc_url: String,
    pub contract_ids: Vec<String>,
    pub api_addr: SocketAddr,
    pub galexie_dir: Option<PathBuf>,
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
            .finish()
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let database_url = env::var("DATABASE_URL")
            .map_err(|_| anyhow::anyhow!("DATABASE_URL environment variable not set"))?;

        let soroban_rpc_url = env::var("SOROBAN_RPC_URL")
            .map_err(|_| anyhow::anyhow!("SOROBAN_RPC_URL environment variable not set"))?;

        let contract_ids_str = env::var("CONTRACT_IDS")
            .map_err(|_| anyhow::anyhow!("CONTRACT_IDS environment variable not set"))?;

        let contract_ids: Vec<String> = contract_ids_str
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        if contract_ids.is_empty() {
            bail!("CONTRACT_IDS must contain at least one contract ID");
        }

        let api_addr = env::var("API_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:3000".to_string())
            .parse()
            .context("API_ADDR must be a valid socket address, e.g. 127.0.0.1:3000")?;
        let galexie_dir = env::var_os("GALEXIE_DIR").map(PathBuf::from);

        Ok(Config {
            database_url,
            soroban_rpc_url,
            contract_ids,
            api_addr,
            galexie_dir,
        })
    }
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

    #[test]
    fn debug_output_redacts_database_url() {
        let cfg = Config {
            database_url: "postgres://user:s3cret@localhost/db".to_string(),
            soroban_rpc_url: "https://example.org".to_string(),
            contract_ids: vec!["CA123".to_string()],
            api_addr: "127.0.0.1:3000".parse().unwrap(),
            galexie_dir: None,
        };
        let out = format!("{cfg:?}");
        assert!(!out.contains("s3cret"));
        assert!(out.contains("<redacted>"));
    }
}
