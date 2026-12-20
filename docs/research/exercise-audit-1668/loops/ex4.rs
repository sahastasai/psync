async fn sizes(store: &Store, keys: &[String]) -> u64 {
    let mut total = 0;
    let mut last = 0;
    for key in keys {
        let meta = store.head(key, last).await;
        last = meta.size;
        total += meta.size;
    }
    total
}
