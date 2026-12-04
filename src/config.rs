use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    pub(super) api_id: i32,
    pub(super) group_id: Option<i64>,
}

impl Config {
    pub(super) fn load(profile: &Path) -> Result<Self> {
        ensure!(
            profile.extension().is_some_and(|ext| ext == "toml"),
            "expected a .toml profile"
        );
        let source = fs::read_to_string(profile)
            .with_context(|| format!("reading {}", profile.display()))?;
        Self::parse(&source)
    }

    fn parse(source: &str) -> Result<Self> {
        let config: Self = toml::from_str(source)
            .map_err(|_| anyhow::anyhow!("invalid TOML: expected api_id and optional group_id"))?;
        ensure!(config.api_id > 0, "api_id must be positive");
        ensure!(
            config.group_id.is_none_or(|id| id < 0),
            "group_id must be a negative ID from the groups command"
        );
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_profile_and_rejects_non_group_ids() {
        let profile = Config::parse("api_id = 123\ngroup_id = -1001234567890").unwrap();
        assert_eq!(profile.group_id, Some(-1001234567890));
        assert!(Config::parse("api_id = 123").unwrap().group_id.is_none());
        assert!(Config::parse("api_id = 0").is_err());
        assert!(Config::parse("api_id = 123\ngroup_id = 123").is_err());
        assert!(Config::parse("api_id = 123\nauth_key = 'unexpected'").is_err());
    }
}
