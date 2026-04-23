use anyhow::{Context, Result};
use directories::ProjectDirs;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    SqlitePool,
};
use std::{path::PathBuf, str::FromStr};

pub async fn init() -> Result<(SqlitePool, PathBuf)> {
    let db_path = resolve_db_path()?;
    if let Some(parent) = db_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("create {}", parent.display()))?;
    }

    let url = format!("sqlite://{}", db_path.display());
    let opts = SqliteConnectOptions::from_str(&url)?
        .create_if_missing(true)
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(opts)
        .await
        .context("connect sqlite")?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("run migrations")?;

    tracing::info!(path = %db_path.display(), "sqlite ready");
    Ok((pool, db_path))
}

fn resolve_db_path() -> Result<PathBuf> {
    if let Ok(override_path) = std::env::var("FORTRESS_FLOW_DB") {
        return Ok(PathBuf::from(override_path));
    }
    let dirs = ProjectDirs::from("de", "bruchmann-tec", "fortress-flow")
        .context("resolve project dirs")?;
    Ok(dirs.data_dir().join("data.db"))
}
