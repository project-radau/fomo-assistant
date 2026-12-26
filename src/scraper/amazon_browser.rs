
use anyhow::{Context, bail};
use chromiumoxide::browser::{Browser, BrowserConfig};
use futures::StreamExt;
use scraper::{Html, Selector};
use crate::product::Product;
use crate::currency;

pub async fn scrape_product(url: &str) -> anyhow::Result<Product> {
    let mut config = BrowserConfig::builder();

    if let Ok(profile_dir) = std::env::var("FOMO_CHROMIUM_PROFILE") {
        config = config.user_data_dir(profile_dir);
    }

    let (mut browser, mut handler) = Browser::launch(
        config
            .build()
            .map_err(|err| anyhow::anyhow!("Could not configure Chrome: {err}"))?
    ).await
    .context("Could not launch Chrome")?;

    tokio::spawn(async move {
        while handler.next().await.is_some() {}
    });

    let page = browser.new_page(url).await?;

    // Warten, bis die Seite geladen ist.
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;

    let html = page.content().await?;
    let document = Html::parse_document(&html);

    if html.contains("/errors_page/validateCaptcha") {
        bail!("Amazon returned a CAPTCHA page");
    }

    let title_selector = Selector::parse("#productTitle").unwrap();
    let price_selector =
        Selector::parse("#apex-pricetopay-accessibility-label").unwrap();

    let title = document
        .select(&title_selector)
        .next()
        .context("Product title not found")?
        .text()
        .collect::<String>()
        .trim()
        .to_string();

    let price_text = document
        .select(&price_selector)
        .next()
        .context("Product price not found")?
        .text()
        .collect::<String>();

    let currency = currency::detect_currency(&price_text)
        .context("could not identify currency")?;

    let price = price_text
        .replace("CHF", "")
        .replace("€", "")
        .replace(",", ".")
        .trim()
        .parse::<f64>()
        .context("Could not parse price")?;

    browser.close().await?;

    Ok(Product::new(title, price, price_text, currency))
}
