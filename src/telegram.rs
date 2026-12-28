
use std::{time::Duration};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use rusqlite::Connection;

use crate::{database, price_tracker::{self, CheckStatus}};

pub async fn send_message(message: &str) -> Result<()> {
    let token = std::env::var("FOMO_TELEGRAM_BOT_TOKEN")
        .context("telegram bot token missing")?;

    let chat_id = std::env::var("FOMO_TELEGRAM_CHAT_ID")
        .context("telegram chat id missing")?;

    let url = format!("https://api.telegram.org/bot{token}/sendMessage");

    let response = reqwest::Client::new()
        .post(url)
        .form(&[
            ("chat_id", chat_id.as_str()),
            ("text", message),
        ])
        .send()
        .await
        .context("telegram request failed")?;

    let response = response.error_for_status()?;

    let body: serde_json::Value = response.json().await?;

    if body["ok"] != true {
        anyhow::bail!("telegram couldnt send message: {body}");
    }

    Ok(())
}

pub async fn send_rich_message(message: &str) -> Result<()> {
    let token = std::env::var("FOMO_TELEGRAM_BOT_TOKEN")
        .context("telegram bot token missing")?;

    let chat_id = std::env::var("FOMO_TELEGRAM_CHAT_ID")
        .context("telegram chat id missing")?;

    let url = format!("https://api.telegram.org/bot{token}/sendRichMessage");

    let response = reqwest::Client::new()
        .post(url)
        .json(&serde_json::json!({
            "chat_id": chat_id,
            "rich_message": {
                "markdown": message
            }
        }))
        .send()
        .await
        .context("telegram request failed")?;

    let response = response.error_for_status()?;

    let body: serde_json::Value = response.json().await?;

    if body["ok"] != true {
        anyhow::bail!("telegram couldnt send message: {body}");
    }

    Ok(())
}

pub async fn get_updates(offset: i64) -> Result<serde_json::Value> {
    let token = std::env::var("FOMO_TELEGRAM_BOT_TOKEN")
        .context("telegram bot token missing")?;

    let url = format!("https://api.telegram.org/bot{token}/getUpdates");

    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(35))
        .build()
        .context("could not build client")?
        .get(url)
        .query(&[("offset", offset), ("timeout", 30)])
        .send()
        .await
        .context("telegram updates could not execute")?;

    let response = response.error_for_status()?;
    let body: serde_json::Value = response.json().await?;

    if body["ok"] != true {
        anyhow::bail!("telegram failed to provide updates: {body}");
    }

    Ok(body)
}

pub async fn run_bot(conn: &mut Connection) -> Result<()> {

    let chat_id: i64 = std::env::var("FOMO_TELEGRAM_CHAT_ID")
        .context("telegram chat id missing")?
        .parse()
        .context("telegram chat id must be a valid integer")?;

    let mut offset = database::get_telegram_offset(&conn)?.unwrap_or(0);

    if let Err(error) = set_bot_commands().await {
        tracing::warn!("Could not register Telegram bot commands: {error:#}");
    }
    
    loop {
        match get_updates(offset).await {
            Ok(result) => {
                if let Some(updates) = result["result"].as_array() {
                    for update in updates {
                        match update["update_id"].as_i64() {
                            Some(update_id) => {
                                if let Some(chat_id_json) = update["message"]["chat"]["id"].as_i64() {
                                    if chat_id == chat_id_json {
                                        if let Some(text) = update["message"]["text"].as_str() {
                                            if let Err(err) = process_telegram_message(conn, text).await {
                                                tracing::error!("Error processing Telegram message: {err:#}");
                                                send_message("Error processing command.").await?;
                                            }
                                        }
                                        offset = update_id + 1;
                                        database::save_telegram_offset(&conn, offset)?;
                                    }
                                    else
                                    {
                                        tracing::warn!("Received Telegram update from unknown chat ID");
                                        offset = update_id + 1;
                                        database::save_telegram_offset(&conn, offset)?;
                                    }
                                }
                                else {
                                    tracing::warn!("Could not read chat ID from Telegram update");
                                }
                            }
                            None => {}
                        }
                    }
                }
            }
            Err(err) => {
                tracing::error!("Failed to retrieve Telegram updates: {err:#}");
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        }
    }
}

async fn set_bot_commands() -> Result<serde_json::Value> {
    let token = std::env::var("FOMO_TELEGRAM_BOT_TOKEN")
        .context("telegram bot token missing")?;

    let url = format!("https://api.telegram.org/bot{token}/setMyCommands");

    let commands = serde_json::json!([
        {
            "command": "add",
            "description": "Add a product with URL and target price"
        },
        {
            "command": "remove",
            "description": "Remove a product by ID"
        },
        {
            "command": "list",
            "description": "Show all tracked products"
        },
        {
            "command": "check",
            "description": "Check current prices"
        },
        {
            "command": "history",
            "description": "Check price history of all products"
        },
        {
            "command": "help",
            "description": "Show available commands"
        }
    ]);

    let response = reqwest::Client::new()
        .post(url)
        .json(&serde_json::json!({
            "commands": commands
        }))
        .send()
        .await
        .context("telegram request failed")?;

    let response = response.error_for_status()?;

    let body: serde_json::Value = response.json().await?;

    if body["ok"] != true {
        anyhow::bail!("telegram couldnt set commands: {body}");
    }

    Ok(body)
}

async fn process_telegram_message(conn: &mut Connection, message: &str) -> Result<()> {
    let message_splits: Vec<&str> = message.split_whitespace().collect();
    
    if message_splits.is_empty() {
        send_message("command not found").await?;
        return Ok(());
    }

    let command = message_splits[0];

    match command {
        "/list" if message_splits.len() == 1 => {
            process_telegram_list(conn).await?;
        },
        "/check" if message_splits.len() == 1 => {
            process_telegram_check(conn).await?;
        },
        "/add" => {
            process_telegram_add(conn, message).await?;
        },
        "/remove" => {
            process_telegram_remove(conn, message).await?;
        },
        "/history" if message_splits.len() == 1 => {
            process_telegram_history(conn).await?;
        },
        "/help" if message_splits.len() == 1 => {
            process_telegram_help().await?;
        },
        _ => {
            send_message("command not found").await?;
        }
    }

    Ok(())
}

async fn process_telegram_list(conn: &Connection) -> Result<()> {
    let products = database::get_products(conn)?;

    if products.is_empty() {
        send_message("Current list is empty.").await?;
        return Ok(());
    }

    let mut message = String::from(
        "| ID | Product | URL | Target Price |\n\
         |---:|---|---|---:|\n"
    );

    for product in products {

        tracing::info!("Product name: {:?}", sanitize_markdown_table_cell(&product.name));

        message.push_str(&format!(
            "| {} | {} | {} | {:.2}€ |\n",
            product.id,
            sanitize_markdown_table_cell(&product.name),
            product.url,
            product.threshold
        ));
    }

    send_rich_message(&message).await?;

    Ok(())
}

async fn process_telegram_add(conn: &Connection, message: &str) -> Result<()> {
    let message_splits: Vec<&str> = message.split_whitespace().collect();

    if message_splits.len() != 3 {
        anyhow::bail!("Invalid command format. Usage: /add URL PRICE")
    }
    else {
        let url = message_splits[1];

        let parsed_url = match validate_url(url) {
            Ok(parsed_url) => parsed_url,
            Err(_) => {
                send_message("Invalid url. Please enter a valid url").await?;
                return Ok(());
            }
        };

        let threshold = match message_splits[2]
            .parse::<f64>() {
                Ok(id) => {
                    if !id.is_finite() || id <= 0.0 {
                        send_message("Invalid threshold. Please enter a finite number greater than 0.").await?;
                        return Ok(());
                    }
                    id
                },
                Err(_) => {
                    send_message("Invalid threshold. Please enter a finite number greater than 0.").await?;
                    return Ok(());
                }
            };

        let result = database::add_product(&conn, None, parsed_url.as_str(), threshold)?;
        if result != 0 {
            send_message("Product successfully added").await?;
        }
        else {
            send_message("Product already exists").await?;
        }
    }

    Ok(())
}

async fn process_telegram_remove(conn: &mut Connection, message: &str) -> Result<()> {
    let message_splits: Vec<&str> = message.split_whitespace().collect();

    if message_splits.len() != 2 {
        anyhow::bail!("Invalid command format. Usage: /remove ID")
    }
    else {
        let id = match message_splits[1].parse::<i32>() {
            Ok(id) => id,
            Err(_) => {
                send_message("Invalid ID. Has to be a number").await?;
                return Ok(());
            }
        };

        let result = database::remove_product(conn, id)?;
        if result != 0 {
            send_message("Product successfully removed").await?;
        }
        else {
            send_message("Product not found").await?;
        }
    }

    Ok(())
}

async fn process_telegram_check(conn: &Connection) -> Result<()> {
    let results = price_tracker::check_products(conn).await?;

    if results.is_empty() {
        send_message("Your product list is empty.").await?;
        return Ok(());
    }

    send_price_alerts(conn, &results).await?;

    let mut message = String::from(
        "| Product | Current Price | Target Price | Status |\n\
         |---|---:|---:|---|\n"
    );

    for result in results {
        let status_text = match result.status {
            CheckStatus::Buy => "BUY",
            CheckStatus::Wait => "WAIT",
            CheckStatus::Error => "ERROR",
        };

        let current_price = match result.current_price {
                Some(price) => format!("{price:.2}"),
                None => "-".to_string(),
            };

        let product_name = if result.product_name.chars().count() > 25 {
            format!("{}...", result.product_name.chars().take(22).collect::<String>())
        } else {
            result.product_name.clone()
        };

        message.push_str(&format!(
            "| {} | {}€ | {:.2}€ | {} |\n",
            sanitize_markdown_table_cell(&product_name),
            current_price,
            result.target_price,
            status_text
        ));
    }

    send_rich_message(&message).await?;

    Ok(())
}

async fn process_telegram_history(conn: &Connection) -> Result<()> {
    let products = database::get_products(conn)?;

    if products.is_empty() {
        send_message("Your product list is empty.").await?;
        return Ok(());
    }

    for product in products {

        let price_history = database::get_price_history(conn, product.id)?;

        if price_history.is_empty() {
            continue;
        }

        let mut message = format!("**{}**\n\n", sanitize_markdown_table_cell(&product.name));
        
        message.push_str(
            "| Price | Date |\n\
            |---:|---:|\n"
        );

        for price_entry in price_history {
            message.push_str(&format!(
                "| {:.2}€ | {} |\n",
                (price_entry.0 as f64 / 100.0),
                chrono::DateTime::from_timestamp_millis(price_entry.1).unwrap().with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M")
            ));
        }

        if let Some(extremes) = database::get_price_extremes(conn, product.id)? {
            message.push_str(&format!("Highest: **{:.2}€** at {}\n\nLowest: **{:.2}€** at {}\n", 
                (extremes.2 as f64) / 100.0, 
                chrono::DateTime::from_timestamp_millis(extremes.3).unwrap().with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M"), 
                (extremes.0 as f64) / 100.0, 
                chrono::DateTime::from_timestamp_millis(extremes.1).unwrap().with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M")));
        }

        send_rich_message(&message).await?;
    }

    Ok(())
}

pub async fn send_price_alerts(
    conn: &Connection,
    results: &[price_tracker::CheckResult],
) -> Result<()> {
    for result in results {
        let should_send_alert = result.alert_due
            && matches!(&result.status, CheckStatus::Buy);

        if should_send_alert {
            if let Some(price) = result.current_price {
                let alert_message = format!(
                    "Price alert!\n{}\nCurrent price: {:.2}€\nTarget price: {:.2}€\nProduct URL: {}",
                    result.product_name,
                    price,
                    result.target_price,
                    result.product_url
                );

                send_message(&alert_message).await?;

                database::add_alert_log(
                    conn,
                    result.product_id,
                    (price * 100.0) as i64,
                    get_current_time_in_ms(),
                )?;
            }
        }
    }

    Ok(())
}

async fn process_telegram_help() -> Result<()> {
    let message = "Available commands:\n\n\
        /add URL THRESHOLD - Add a product\n\
        /remove ID - Remove a product\n\
        /list - Show all products\n\
        /check - Check current prices\n\
        /history - Show price history of all products";

    send_message(message).await?;

    Ok(())
}

// TODO: add check for our valid urls
fn validate_url(url: &str) -> anyhow::Result<url::Url> {
    let normalized_url = if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        if url.contains("://") {
            anyhow::bail!("Only http and https URLs are supported");
        }
        format!("https://{}", url)
    };

    let parsed_url = url::Url::parse(&normalized_url)?;
    
    Ok(parsed_url)
}

fn sanitize_markdown_table_cell(input: &str) -> String {
    String::from(
        input
            .replace("\\", "\\\\")
            .replace("|", "\\|")
            .replace("\n", "")
            .replace("\r", "")
    )
}

// Source - https://stackoverflow.com/a/44378174
// Posted by Shepmaster, modified by community. See post 'Timeline' for change history
// Retrieved 2026-10-10, License - CC BY-SA 4.0
fn get_current_time_in_ms() -> i64 {
    let start = SystemTime::now();
    let since_the_epoch = start
        .duration_since(UNIX_EPOCH)
        .expect("time should go forward");

    let in_ms = since_the_epoch.as_secs() * 1000 +
    since_the_epoch.subsec_nanos() as u64 / 1_000_000;

    in_ms as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_telegram_validate_url_https() {
        assert!(validate_url("https://example.com").is_ok());
    }

    #[test]
    fn test_telegram_validate_url_http() {
        assert!(validate_url("http://example.com/product").is_ok());
    }

    #[test]
    fn test_telegram_validate_url_without_prefix() {
        let result = validate_url("amazon.it/product").unwrap();

        assert_eq!(result.scheme(), "https");
        assert_eq!(result.host_str(), Some("amazon.it"));
    }

    #[test]
    fn test_telegram_validate_url_ftp() {
        assert!(validate_url("ftp://example.com").is_err());
    }

    #[test]
    fn test_telegram_validate_url_empty() {
        assert!(validate_url("https://").is_err());
    }
}