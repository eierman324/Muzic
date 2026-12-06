//! `cargo run -p muzic-player --example play -- <url> [seconds]`

fn main() {
    let url = std::env::args().nth(1).expect("URL missing");
    let secs: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8);
    let player = muzic_player::Player::new(|e| println!("{e:?}")).expect("Player");
    player.set_volume(60.0).unwrap();
    player.load(&url, 0.0, false).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(secs / 2));
    player.seek(30.0).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(secs - secs / 2));
}
