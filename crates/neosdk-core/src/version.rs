//! SDK version and user-agent helper.

/// Semantic version of the NeoSDK crates.
pub const SDK_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Builds a safe `User-Agent` value for a product.
///
/// # Errors
///
/// Returns [`crate::ConfigError::InvalidValue`] if the product name is empty,
/// too long or contains characters that could split an HTTP header.
pub fn user_agent(product: &str) -> Result<String, crate::ConfigError> {
    if product.is_empty()
        || product.len() > 64
        || !product
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/'))
    {
        return Err(crate::ConfigError::InvalidValue {
            field: "user_agent_product",
            reason: "must be a short token without whitespace or control characters",
        });
    }
    Ok(format!("{product} NeoSDK/{SDK_VERSION}"))
}

#[cfg(test)]
mod tests {
    use super::{SDK_VERSION, user_agent};

    #[test]
    fn user_agent_includes_product_and_version() {
        let value = user_agent("neohub/0.1.0").expect("user agent");
        assert_eq!(value, format!("neohub/0.1.0 NeoSDK/{SDK_VERSION}"));
        assert!(user_agent("bad\r\nheader").is_err());
        assert!(user_agent("").is_err());
    }
}
