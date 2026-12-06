//! Startet alle Repo-Quellen und prüft `/muzic.json`, eine Suche und den ersten Stream.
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
    let http = reqwest::Client::builder().user_agent("Muzic/0.1 (repo example)").build().unwrap();
    let mut running = Vec::new();
    for k in kinds {
        let t = std::time::Instant::now();
        match RepoSource::start(k, RepoOptions::default(), &rt).await {
            Ok(s) => {
                let m: serde_json::Value = http.get(format!("{}muzic.json", s.local_url())).send().await.unwrap().json().await.unwrap();
                let r: serde_json::Value = http.get(format!("{}search?q=bach", s.local_url())).send().await.unwrap().json().await.unwrap();
                let mut audio = String::from("-");
                if let Some(id) = r["tracks"][0]["id"].as_str() {
                    let st: serde_json::Value = http.post(format!("{}stream/{id}", s.local_url())).send().await.unwrap().json().await.unwrap();
                    audio = match st["url"].as_str() {
                        Some(u) => http.get(u).header("range", "bytes=0-1").send().await.map_or_else(|e| e.to_string(), |a| a.status().to_string()),
                        None => st.to_string(),
                    };
                }
                println!(
                    "{:<14} {} in {:?}: {} · {} Treffer · Audio {audio}",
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
