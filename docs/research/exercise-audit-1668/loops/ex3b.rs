async fn save_all(items: &[Item]) {
    for item in items {
        let bytes = item.json();
        tokio::fs::write(format!("{}.json", item.id), bytes).await;
    }
}
