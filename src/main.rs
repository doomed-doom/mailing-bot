use anyhow::Result;
use clap::Parser;
use mailing_bot::{
    Cli, Config, RuntimeConfig, connect_db, import_sessions, load_tdesktops, migrate, run_web_panel,
};

#[tokio::main()]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config = Config::load(cli.config())?;
    let runtime = RuntimeConfig::try_from(config)?;

    let desktops = load_tdesktops(&runtime.config.tdata_folder)?;
    let mut db = connect_db(&runtime.database_url).await?;
    migrate(&mut db).await?;
    let imported = import_sessions(&desktops, &mut db).await?;
    println!("Imported {imported} new Telegram sessions");

    run_web_panel(db, runtime.api_id, cli.listen).await
}
