use chrono::{Local, Timelike};
use std::{time::Duration};

use anyhow::{Context};
use crate::database;
use rusqlite::{Connection};

pub enum Currency {
    Euro,
    Chf,
}

impl Currency {
    pub fn code(&self) -> &str {
        match self {
            Currency::Euro => "EUR",
            Currency::Chf => "CHF",
        }
    }
}

pub fn detect_currency(s: &str) -> Option<Currency> {
    if s.contains('€') {
        Some(Currency::Euro)
    }
    else if s.contains("CHF") {
        Some(Currency::Chf)
    }
    else {
        None
    }
}

pub fn convert_to_eur(
    conn: &Connection,
    price: f64,
    currency: &Currency,
) -> anyhow::Result<f64> {
    match currency {
        Currency::Euro => Ok(price),
        _ => {
            match database::get_exchange_rate(conn, currency.code(), "EUR")? {
                Some(exchange_rate) => {
                    Ok(price * exchange_rate)
                }
                None => anyhow::bail!("exchange rate not found for {}", currency.code()),
            }

        }
    }
}

pub async fn run_exchange_rate_scheduler() -> anyhow::Result<()> {
    let conn = database::open_database()?;

    loop {
        let now = Local::now();

        let mut next_update = now
            .with_hour(4)
            .unwrap()
            .with_minute(0)
            .unwrap()
            .with_second(0)
            .unwrap()
            .with_nanosecond(0)
            .unwrap();

        if next_update <= now {
            next_update += chrono::Duration::days(1);
        }

        let wait_duration = (next_update - now).to_std()?;

        tracing::info!(
            "Next currency exchange update scheduled for {}",
            next_update.format("%Y-%m-%d %H:%M:%S")
        );

        tokio::time::sleep(wait_duration).await;

        tracing::info!("Starting scheduled currency exchange update");

        match update_currency_exchange_rates(&conn).await {
            Ok(()) => {
                tracing::info!("Scheduled currency exchange update completed");
            }
            Err(error) => {
                tracing::error!("Scheduled currency exchange update failed: {error:#}");
            }
        }
    }
}

pub async fn update_currency_exchange_rates(conn: &Connection) -> anyhow::Result<()> {
    let currencies = database::get_currency_codes(conn)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(35))
        .build()
        .context("could not build HTTP client")?;

    for from_currency in currencies {
        if from_currency == "EUR" {
            continue;
        }

        let url: String = format!("https://api.frankfurter.app/latest?from={}&to=EUR", from_currency);
    
        let response = client
            .get(url)
            .send()
            .await
            .context("could not fetch exchange rate")?;

        let response = response
            .error_for_status()
            .context("exchange rate API returned an error")?;

        let data: serde_json::Value = response
            .json()
            .await
            .context("could not parse exchange rate response")?;

        let rate = data["rates"]["EUR"]
            .as_f64()
            .context("EUR exchange rate missing from API response")?;

        database::add_exchange_rate(
            conn, 
            &from_currency, 
            "EUR", 
            rate, 
            chrono::Utc::now().timestamp())?;

    }

    Ok(())
}