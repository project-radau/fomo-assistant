use std::fmt;
use crate::currency::Currency;

pub struct Product {
    name: String,
    value: f64,
    original_price: String,
    currency: Currency
}

impl std::fmt::Display for Product {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Product Name: {}\nCurrent Price: {}", self.name, self.value)
    }
}

impl Product {
    pub fn new(name: String, value: f64, original_price: String, currency: Currency) -> Self {
        Self {
            name,
            value,
            original_price,
            currency
        }
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn original_price(&self) -> &str {
        &self.original_price
    }

    pub fn currency(&self) -> &Currency {
        &self.currency
    }
}