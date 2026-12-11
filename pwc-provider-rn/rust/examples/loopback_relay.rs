//! A loopback relay on a free port, for the tests of the package: prints its URL and serves until its standard
//! input ends.

use pwc_loopback_relay::{LoopbackConfig, LoopbackRelay};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let relay = LoopbackRelay::start(LoopbackConfig {
        port: 0,
        ..LoopbackConfig::default()
    })
    .await?;
    println!("{}", relay.url());
    tokio::task::spawn_blocking(|| std::io::copy(&mut std::io::stdin(), &mut std::io::sink())).await??;
    relay.close().await;
    Ok(())
}
