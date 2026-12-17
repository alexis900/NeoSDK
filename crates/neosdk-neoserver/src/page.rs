//! Opaque cursor pagination primitives.

use neosdk_core::{ConfigError, SdkError};
use serde::{Deserialize, Serialize};

/// Requested page for a NeoServer list endpoint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageRequest {
    /// Opaque cursor returned as `next_cursor` by the previous page.
    pub cursor: Option<String>,
    /// Desired page size; must be between 1 and the configured/client maximum.
    pub limit: Option<u32>,
}

impl PageRequest {
    /// Empty first page request.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the opaque cursor from a previous [`CursorPage`].
    #[must_use]
    pub fn with_cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }

    /// Sets the requested page size.
    #[must_use]
    pub fn with_limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Validates the request against the configured maximum page size.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] for a zero/oversized limit or malformed cursor.
    pub fn validate(&self, max_page_size: u32) -> Result<(), SdkError> {
        if let Some(limit) = self.limit
            && (limit == 0 || limit > max_page_size)
        {
            return Err(ConfigError::InvalidValue {
                field: "page.limit",
                reason: "must be between 1 and max_page_size",
            }
            .into());
        }
        if let Some(cursor) = &self.cursor
            && !valid_cursor(cursor)
        {
            return Err(ConfigError::InvalidValue {
                field: "page.cursor",
                reason: "must be an opaque non-empty token of at most 2048 bytes",
            }
            .into());
        }
        Ok(())
    }
}

pub(crate) fn valid_cursor(cursor: &str) -> bool {
    !cursor.is_empty()
        && cursor.len() <= 2048
        && !cursor.bytes().any(|byte| byte.is_ascii_control())
}

/// Cursor page returned by a NeoServer list endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPage<T> {
    /// Items in this page.
    pub items: Vec<T>,
    /// Opaque cursor for the next page, or `None` when the list is complete.
    #[serde(default)]
    pub next_cursor: Option<String>,
}

impl<T> CursorPage<T> {
    /// Whether another page is available.
    #[must_use]
    pub const fn has_next(&self) -> bool {
        self.next_cursor.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{CursorPage, PageRequest};

    #[test]
    fn validates_limits_and_opaque_cursor() {
        let max = 100;
        PageRequest::new().validate(max).expect("empty page");
        PageRequest::new()
            .with_limit(100)
            .with_cursor("opaque-next")
            .validate(max)
            .expect("valid page");
        assert!(PageRequest::new().with_limit(0).validate(max).is_err());
        assert!(PageRequest::new().with_limit(101).validate(max).is_err());
        assert!(
            PageRequest::new()
                .with_cursor("bad\ncursor")
                .validate(max)
                .is_err()
        );
        let page: CursorPage<u8> =
            serde_json::from_str(r#"{"items":[1,2],"next_cursor":null,"extra":true}"#)
                .expect("page");
        assert_eq!(page.items, vec![1, 2]);
        assert!(!page.has_next());
        assert!(!super::valid_cursor(""));
        assert!(!super::valid_cursor(&"x".repeat(2049)));
        assert!(!super::valid_cursor("bad\ncursor"));
        assert!(super::valid_cursor("opaque-next"));
    }
}
