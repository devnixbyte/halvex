//! Installs the Halvex niri snippet (same code path as Settings -> Niri).
use halvex_core::{config::Settings, niri};

fn main() -> anyhow::Result<()> {
    let settings = Settings::load();
    niri::install(&settings)?;
    println!("installed: {}", niri::is_installed());
    Ok(())
}
