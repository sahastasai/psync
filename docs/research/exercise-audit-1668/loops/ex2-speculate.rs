#[psync::graph(bound = 8)]
async fn sizes(store: &Store, keys: &[String]) -> Result<u64, Error> {
    let mut total = 0;
    #[psync::speculate]
    for key in keys {
        let meta = store.head(key).await?;
        store.touch(key).await?;
        total += meta.size;
    }
    Ok(total)
}
