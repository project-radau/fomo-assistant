use anyhow::{Context};
use scraper::{Selector};
use crate::product::Product;

pub async fn scrape_product(url: &str) -> anyhow::Result<Product> {
    let client = reqwest::Client::builder()
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
             AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/131.0.0.0 Safari/537.36"
        )
        .build()?;

    let response = client
        .get(url)
        .send()
        .await
        .context("Amazon request failed")?;

    if !response.status().is_success() {
        anyhow::bail!("Amazon returned HTTP status {}", response.status());
    }

    let body = response
        .text()
        .await
        .context("Failed to read Amazon response")?;

    if body.contains("/errors_page/validateCaptcha") {
        anyhow::bail!("Amazon returned a CAPTCHA page");
    }

    let document = scraper::Html::parse_document(&body);

    let selector_product_title =
        Selector::parse("#productTitle").unwrap();

    let selector_price =
        Selector::parse("#apex-pricetopay-accessibility-label").unwrap();

    let product_title: String = document
        .select(&selector_product_title)
        .next()
        .ok_or_else(|| anyhow::anyhow!("Could not find Amazon product title"))?
        .text()
        .collect::<String>()
        .trim()
        .to_string();

    let price_string: String = document
        .select(&selector_price)
        .next()
        .ok_or_else(|| anyhow::anyhow!("Could not find Amazon product price"))?
        .text()
        .collect::<String>()
        .trim()
        .to_string();

    let price = parse_price(&price_string)?;

    Ok(Product::new(product_title, price))
}


fn parse_price(price: &str) -> anyhow::Result<f64> {
    let cleaned = price
        .replace("CHF", "")
        .replace("€", "")
        .replace("EUR", "")
        .replace(",", ".")
        .trim()
        .to_string();

    cleaned
        .parse::<f64>()
        .context("Could not convert Amazon price to number")
}