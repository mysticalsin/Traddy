use std::fmt;

dto! {
    /// Every failure the interface can show. `code` is stable and machine readable, `message` is a full
    /// sentence for a person, `hint` says what to do next.
    pub struct ApiError {
        pub code: String,
        pub message: String,
        pub hint: Option<String>,
    }
}

impl ApiError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into(), hint: None }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid", message)
    }
    pub fn not_found(what: &str, id: &str) -> Self {
        Self::new("not_found", format!("There is no {what} with the id \"{id}\"."))
    }
    /// The request was understood and refused by a safety rule.
    pub fn refused(message: impl Into<String>) -> Self {
        Self::new("refused", message)
    }
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new("unavailable", message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(h) = &self.hint {
            write!(f, " {h}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ApiError {}

pub type ApiResult<T> = Result<T, ApiError>;
