//! Downloads all repo sources from their releases, starts them and checks `/muzic.json`, a search
//! and the first stream. `cargo run -p muzic-host --example repo [<id from sources/> …]`
//! Source lists to load as well: `MUZIC_SOURCE_LISTS=<url>,<url>`.

use muzic_host::{RepoOptions, RepoSource, SourceDef, sources};

#[tokio::main]
async fn main() {
    let dir = std::env::temp_dir().join("muzic-host-example");
    let lists: Vec<String> = std::env::var("MUZIC_SOURCE_LISTS").unwrap_or_default().split(',').filter(|u| !u.is_empty()).map(str::to_string).collect();
    for s in muzic_host::sources::load(&dir, &lists).await.expect("source list") {
        println!("{} {} ({})", s.id, s.version, s.exe_url.as_deref().unwrap_or("no build for this system"));
    }
    let kinds: Vec<&'static SourceDef> = {
        let args: Vec<String> = std::env::args().skip(1).collect();
        // Folder sources need a folder, the others run without settings
        sources().iter().filter(|s| if args.is_empty() { !s.folder } else { args.contains(&s.id) }).collect()
    };
    let http = reqwest::Client::builder().user_agent("MuzicStream/0.1 (repo example)").build().unwrap();
    let mut running = Vec::new();
    for k in kinds {
        let t = std::time::Instant::now();
        match RepoSource::start(k, RepoOptions::default()).await {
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
                    "{:<14} {} in {:?}: {} · {} hits · audio {audio}",
                    k.name,
                    s.local_url(),
                    t.elapsed(),
                    m["name"],
                    r["tracks"].as_array().map_or(0, |a| a.len())
                );
                running.push(s);
            }
            Err(e) => println!("{:<14} ERROR: {e}", k.name),
        }
    }
    for s in &mut running {
        println!("{} still running: {}", s.def().name, s.is_running());
    }
}
