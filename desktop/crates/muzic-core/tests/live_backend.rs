//! Against a running backend: `MUZIC_TEST_BACKEND=http://localhost:8790/ cargo test -p muzic-core --test live_backend -- --ignored`
use std::sync::Arc;

use muzic_core::Store;
use muzic_core::backend::Backend;

#[tokio::test]
#[ignore]
async fn import_match_lyrics() {
    let url = std::env::var("MUZIC_TEST_BACKEND").expect("MUZIC_TEST_BACKEND");
    let backend = Backend::new(reqwest::Client::new(), Arc::new(Store::open_in_memory().unwrap()));
    backend.set_url(&url).unwrap();
    let list = backend.import_list("https://www.deezer.com/album/302127").await.unwrap();
    assert!(list.items.len() >= 10, "{} items", list.items.len());
    let songs = backend.match_items(&list.items[..3]).await.unwrap();
    let song = songs.into_iter().flatten().next().expect("a match");
    let lyrics = backend.lyrics(&song, 0).await.unwrap().expect("lyrics");
    assert!(!lyrics.lines.is_empty());
    println!("{} → {} lines via {}", song.title, lyrics.lines.len(), lyrics.provider);
}
