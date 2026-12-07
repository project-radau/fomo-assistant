use crate::product::Product;

pub mod amazon_browser;
pub mod amazon;
pub mod unieuro;

pub async fn scrape_product(url: &str) -> anyhow::Result<Product> {
    if url.contains("amazon.") || url.contains("amzn.eu") {
        amazon_browser::scrape_product(url).await
    } else if url.contains("unieuro.") {
        unieuro::scrape_product(url).await
    } else {
        anyhow::bail!("Unsupported shop URL: {}", url)
    }
}