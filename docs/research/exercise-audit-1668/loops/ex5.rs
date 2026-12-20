#[psync::graph]
async fn first_big(store: &Store, keys: &[String]) -> Option<u64> {
    for key in keys {
        let meta = store.head(key).await;
        if meta.size > 100 {
            return Some(meta.size);
        }
    }
    None
}
