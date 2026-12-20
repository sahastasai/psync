#[psync::graph(bound = 8, effects(read(tags)))]
async fn sizes(store: &Store, keys: &[String]) -> Result<u64, Error> {
    let mut total = 0;
    for key in keys {
        let meta = store.head(key).await?;
        let tags = store.tags(key).await?;
        total += meta.size + tags.len() as u64;
    }
    Ok(total)
}
