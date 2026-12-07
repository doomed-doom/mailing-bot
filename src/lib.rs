mod cli;
mod config;
mod db;
mod delivery_log;
mod group_link;
mod session;
mod telegram;
mod web;
mod worker;

use std::{fs, path::Path};

use anyhow::{Context, Result};
pub use cli::Cli;
pub use config::{Config, RuntimeConfig};
pub use db::{connect_db, migrate};
use hermes_tdata::TDesktop;
pub use session::import_sessions;
pub use telegram::send_test_message;
pub use web::run_web_panel;
// pub use telegram::{connect, login, post_or_list_groups};

pub fn load_tdesktops(root: &Path) -> Result<Vec<TDesktop>> {
    let load = |path: &Path| {
        TDesktop::from_path(path).with_context(|| format!("loading tdata from {}", path.display()))
    };
    let entries = fs::read_dir(root).with_context(|| format!("reading {}", root.display()))?;
    let mut desktops = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let path = entry.path();
            let nested = path.join("tdata");
            desktops.push(load(if nested.is_dir() { &nested } else { &path })?);
        }
    }
    Ok(desktops)
}
