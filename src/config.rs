use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub group_id: Option<i64>,
    pub tdata_folder: PathBuf,
    pub auth_file: Option<String>,
}

impl Config {
    pub fn load(profile: &Path) -> Result<Self> {
        ensure!(
            profile.extension().is_some_and(|ext| ext == "toml"),
            "expected a .toml profile"
        );
        let source = fs::read_to_string(profile)
            .with_context(|| format!("reading {}", profile.display()))?;
        Self::parse(&source)
    }

    fn parse(source: &str) -> Result<Self> {
        let config: Self =
            toml::from_str(source).map_err(|e| anyhow::anyhow!("invalid TOML: {e}"))?;
        ensure!(
            !config.tdata_folder.to_string_lossy().trim().is_empty(),
            "tdata_folder must not be empty"
        );
        // ensure!(
        //     config.group_id.is_none_or(|id| id < 0),
        //     "group_id must be a negative ID from the groups command"
        // );
        Ok(config)
    }
}

pub struct RuntimeConfig {
    pub config: Config,
    pub database_url: String,
    pub api_id: i32,
    pub api_hash: String,
}

impl TryFrom<Config> for RuntimeConfig {
    type Error = anyhow::Error;

    fn try_from(config: Config) -> Result<Self> {
        let api_id = Self::required_env("api_id")?
            .trim()
            .parse::<i32>()
            .context("api_id must be a positive integer")?;
        ensure!(api_id > 0, "api_id must be a positive integer");
        let api_hash = Self::required_env("api_hash")?;
        Ok(Self {
            config,
            database_url: Self::required_env("DATABASE_URL")?,
            api_id,
            api_hash,
        })
    }
}

impl RuntimeConfig {
    pub(crate) fn required_env(key: &str) -> Result<String> {
        let value = match env::var(key) {
            Ok(value) => value,
            Err(env::VarError::NotPresent) => {
                let mut entries = dotenvy::from_path_iter(".env")
                    .with_context(|| format!("reading .env for {key}"))?;
                entries
                    .find_map(|entry| match entry {
                        Ok((name, value)) if name == key => Some(Ok(value)),
                        Ok(_) => None,
                        Err(_) => Some(Err(anyhow::anyhow!("invalid .env entry"))),
                    })
                    .transpose()?
                    .with_context(|| format!("set {key} in the environment or .env"))?
            }
            Err(err) => return Err(err).with_context(|| format!("reading {key}")),
        };
        ensure!(!value.trim().is_empty(), "{key} must not be empty");
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_are_not_part_of_the_toml_profile() {
        for field in ["api_id = 123", "api_hash = 'test'"] {
            assert!(Config::parse(&format!("tdata_folder = 'tdata/'\n{field}")).is_err());
        }
    }

    #[test]
    fn requires_nonempty_tdata_folder() {
        let config = Config::parse("tdata_folder = 'tdata/'").unwrap();
        assert_eq!(config.tdata_folder, Path::new("tdata/"));
        for field in [
            "",
            "tdata_folder = ''",
            "tdata_folder = '  '",
            "tdata_folder = 42",
        ] {
            assert!(Config::parse(field).is_err());
        }
    }
}
