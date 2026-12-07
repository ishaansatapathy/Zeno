use anyhow::{bail, Context};
use sqlx::{Connection, PgConnection};
use zeno_core::{config::required, keyvault::KeyVault};
use zeno_worker::rotation;

const USAGE: &str = "Usage: key-rotation status | verify | rewrap [batch-size] | retire <version>";

enum Command {
    Status,
    /// Opens every stored key with the configured keyring; exits non-zero if any cannot be.
    Verify,
    Rewrap(u32),
    Retire(u8),
}

fn command() -> anyhow::Result<Command> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [action] if action == "status" => Ok(Command::Status),
        [action] if action == "verify" => Ok(Command::Verify),
        [action] if action == "rewrap" => Ok(Command::Rewrap(250)),
        [action, size] if action == "rewrap" => Ok(Command::Rewrap(
            size.parse().context("batch size must be an integer")?,
        )),
        [action, version] if action == "retire" => Ok(Command::Retire(
            version
                .parse()
                .context("version must be an integer from 1 to 255")?,
        )),
        _ => bail!("{USAGE}"),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let action = command()?;
    let _ = dotenvy::dotenv();
    let vault = KeyVault::from_env().context("invalid content key configuration")?;
    let mut db = PgConnection::connect(&required("DATABASE_URL")?)
        .await
        .context("could not connect to the rotation database")?;
    println!("Active wrapping version: {}", vault.active_version());
    match action {
        Command::Status => {
            for row in rotation::status(&mut db).await? {
                println!(
                    "Version {}: {} wrapped keys, retired={}",
                    row.version, row.remaining, row.retired
                );
            }
        }
        Command::Verify => {
            let report = rotation::verify(&mut db, &vault).await?;
            println!("Checked {} wrapped keys", report.checked);
            for (version, count) in &report.by_version {
                println!("  version {version}: {count}");
            }
            if report.unopenable > 0 {
                for video in &report.examples {
                    println!("  cannot open the key of video {video}");
                }
                bail!(
                    "{} of {} keys cannot be opened with this keyring",
                    report.unopenable,
                    report.checked
                );
            }
            if report.checked == 0 {
                println!("There are no wrapped keys, so this proves nothing about the keyring");
            } else {
                println!("Every key opens with this keyring");
            }
        }
        Command::Rewrap(batch) => {
            let count = rotation::rewrap(&mut db, &vault, batch, |progress| {
                println!(
                    "Rewrapped {} keys so far (latest batch {} → {})",
                    progress.total_rewrapped, progress.source, progress.active
                );
            })
            .await?;
            println!("Rewrapped {count} keys");
        }
        Command::Retire(version) => {
            rotation::retire(&mut db, &vault, version).await?;
            println!("Version {version} retired in the database");
        }
    }
    db.close().await?;
    Ok(())
}
