async fn save_all(items: &[Item]) {
    for item in items {
        let bytes = item.json();
        tokio::fs::write("out.json", bytes).await;
    }
}
