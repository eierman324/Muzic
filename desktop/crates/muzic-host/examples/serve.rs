//! Eigene Quelle starten (optional mit Tunnel):
//! `cargo run -p muzic-host --example serve -- <ordner> [--password X] [--tunnel] [--seconds N]`

use muzic_host::{Host, HostConfig, QuickTunnel, Tunnel};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("Ordner fehlt");
    let mut cfg = HostConfig::new(folder.into());
    let (mut tunnel, mut secs) = (false, 60u64);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--password" => cfg.password = args.next(),
            "--tunnel" => tunnel = true,
            "--seconds" => secs = args.next().and_then(|s| s.parse().ok()).unwrap_or(60),
            _ => {}
        }
    }
    let host = Host::start(cfg).await.expect("Start");
    println!("LOCAL {} ({} Songs)", host.local_url(), host.track_count());
    let _t = if tunnel {
        let t = QuickTunnel::start(host.port()).await.expect("Tunnel");
        println!("PUBLIC {}", t.public_url());
        Some(t)
    } else {
        None
    };
    tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
}
