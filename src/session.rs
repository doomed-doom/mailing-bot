use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

pub(super) fn session_path(profile: &Path, login: bool) -> Result<PathBuf> {
    let dir = profile.with_added_extension("session");
    if login {
        match DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => (),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
            Err(err) => return Err(err).with_context(|| format!("creating {}", dir.display())),
        }
    }
    let meta = fs::symlink_metadata(&dir)
        .with_context(|| format!("opening {} (run login first)", dir.display()))?;
    ensure!(
        meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
        "{} must be a private directory (chmod 700), not a symlink",
        dir.display()
    );

    let database = dir.join("telegram.sqlite3");
    match fs::symlink_metadata(&database) {
        Ok(meta) => ensure!(meta.is_file(), "session database must be a regular file"),
        Err(err) if login && err.kind() == io::ErrorKind::NotFound => (),
        Err(err) => return Err(err).context("opening session database (run login first)"),
    }
    Ok(database)
}
