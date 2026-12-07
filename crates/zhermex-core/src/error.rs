use thiserror::Error;

pub type Result<T> = std::result::Result<T, ZhermexError>;

#[derive(Debug, Error)]
pub enum ZhermexError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("invalid input: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("unauthorized: {0}")]
    Unauthorized(String),

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("storage error: {0}")]
    Storage(String),

    #[error("provider error: {0}")]
    Provider(String),

    #[error("tool error: {0}")]
    Tool(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

impl ZhermexError {
    /// Low-cardinality classification string suitable for structured logs and metrics.
    pub fn error_class(&self) -> &'static str {
        match self {
            Self::Config(_) => "config",
            Self::Validation(_) => "validation",
            Self::NotFound(_) => "not_found",
            Self::Unauthorized(_) => "unauthorized",
            Self::Forbidden(_) => "forbidden",
            Self::Conflict(_) => "conflict",
            Self::Storage(_) => "storage",
            Self::Provider(_) => "provider",
            Self::Tool(_) => "tool",
            Self::Io(_) => "io",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_class_covers_all_variants() {
        assert_eq!(ZhermexError::Config("x".into()).error_class(), "config");
        assert_eq!(
            ZhermexError::Validation("x".into()).error_class(),
            "validation"
        );
        assert_eq!(
            ZhermexError::NotFound("x".into()).error_class(),
            "not_found"
        );
        assert_eq!(
            ZhermexError::Unauthorized("x".into()).error_class(),
            "unauthorized"
        );
        assert_eq!(
            ZhermexError::Forbidden("x".into()).error_class(),
            "forbidden"
        );
        assert_eq!(ZhermexError::Conflict("x".into()).error_class(), "conflict");
        assert_eq!(ZhermexError::Storage("x".into()).error_class(), "storage");
        assert_eq!(ZhermexError::Provider("x".into()).error_class(), "provider");
        assert_eq!(ZhermexError::Tool("x".into()).error_class(), "tool");
        assert_eq!(
            ZhermexError::Io(std::io::Error::other("x")).error_class(),
            "io"
        );
    }
}
