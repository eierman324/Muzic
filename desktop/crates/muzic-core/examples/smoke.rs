//! Quick test against real sources:
//! `cargo run -p muzic-core --example smoke -- <source-url>... -- <search-term>`

use std::sync::Arc;

use muzic_core::{Item, Muzic, Store};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let (urls, rest) = args.split_at(split);
    let query = rest.get(1).cloned().unwrap_or_else(|| "bach".into());

    let m = Muzic::new(Arc::new(Store::open_in_memory().unwrap()));
    for u in urls {
        match m.add(u, None).await {
            Ok(s) => println!(
                "+ {} ({}) features={:?}",
                s.name,
                s.short_name(),
                s.features
            ),
            Err(e) => println!("! {u}: {e}"),
        }
    }

    let res = m.search(&query).await;
    println!(
        "\nSearch “{query}”: {} sources asked, {} errors",
        res.asked,
        res.errors.len()
    );
    for e in &res.errors {
        println!("  Error: {e}");
    }
    let mut first = None;
    for sec in &res.value {
        println!("== {} ({})", sec.title, sec.items.len());
        for it in sec.items.iter().take(5) {
            match it {
                Item::Song(s) => {
                    println!(
                        "  ♪ {} – {} [{}] alts={}",
                        s.title,
                        s.subtitle(),
                        s.duration_text().unwrap_or_default(),
                        s.alts.len()
                    );
                    first.get_or_insert_with(|| s.clone());
                }
                Item::Card(c) => println!("  ▢ {} {} – {}", c.label(), c.title, c.subtitle),
            }
        }
    }

    if let Some(mut song) = first {
        match m.resolve(&mut song, None, &[]).await {
            Ok(s) => println!(
                "\nStream for “{}” from {}: {} ({:?} {:?})",
                song.title, s.src_name, s.url, s.codec, s.bitrate
            ),
            Err(e) => println!("\nStream error: {e}"),
        }
    }
}
