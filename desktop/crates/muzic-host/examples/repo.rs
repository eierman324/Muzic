//! Startet alle Repo-Quellen und prüft `/muzic.json` und eine Suche.
//! `cargo run -p muzic-host --example repo [commons|musopen|audius|youtube-music …]`

use muzic_host::{RepoKind, RepoOptions, RepoSource, Runtime};

#[tokio::main]
async fn main() {
    let rt = Runtime::locate().expect("Laufzeit");
    println!("{rt:#?}");
    let kinds: Vec<RepoKind> = {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.is_empty() { RepoKind::ALL.to_vec() } else { args.iter().filter_map(|a| RepoKind::from_id(a)).collect() }
    };
    let http = reqwest::Client::new();
    let mut running = Vec::new();
    for k in kinds {
        let t = std::time::Instant::now();
        match RepoSource::start(k, RepoOptions::default(), &rt).await {
            Ok(s) => {
                let m: serde_json::Value = http.get(format!("{}muzic.json", s.local_url())).send().await.unwrap().json().await.unwrap();
                let r: serde_json::Value = http.get(format!("{}search?q=bach", s.local_url())).send().await.unwrap().json().await.unwrap();
                println!(
                    "{:<14} {} in {:?}: {} · {} Treffer",
                    k.name(),
                    s.local_url(),
                    t.elapsed(),
                    m["name"],
                    r["tracks"].as_array().map_or(0, |a| a.len())
                );
                running.push(s);
            }
            Err(e) => println!("{:<14} FEHLER: {e}", k.name()),
        }
    }
    for s in &mut running {
        println!("{} läuft noch: {}", s.kind().name(), s.is_running());
    }
}
