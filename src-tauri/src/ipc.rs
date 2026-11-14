use moth_core::ipc_error::{classify, ErrorCode};
use serde::Serialize;

/// What every command answers with when it fails (A24). The page gets `code` and `message`; the raw text
/// stays here, in the developer log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct IpcError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip)]
    #[cfg_attr(test, ts(skip))]
    pub detail: Option<String>,
}

pub type IpcResult<T> = Result<T, IpcError>;

impl IpcError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> IpcError {
        IpcError { code, message: message.into(), detail: None }
    }

    pub fn invalid(message: impl Into<String>) -> IpcError {
        IpcError::new(ErrorCode::Invalid, message)
    }

    pub fn not_found(message: impl Into<String>) -> IpcError {
        IpcError::new(ErrorCode::NotFound, message)
    }

    /// A written sentence that is safe to show, with the raw error kept as the detail. Skips `classify`, so a
    /// path in the sentence is not mistaken for a technical dump.
    pub fn with_detail(code: ErrorCode, message: impl Into<String>, detail: impl Into<String>) -> IpcError {
        IpcError { code, message: message.into(), detail: Some(moth_core::ipc_error::without_url_queries(&detail.into())) }.logged()
    }

    fn logged(self) -> IpcError {
        if let Some(detail) = &self.detail {
            log::info!("command failed {}", moth_core::diag_log::fields(&[("code", self.code.token()), ("detail", detail)]));
        }
        self
    }
}

impl From<String> for IpcError {
    fn from(text: String) -> IpcError {
        let c = classify(&text);
        IpcError { code: c.code, message: c.message, detail: c.detail }.logged()
    }
}

impl From<&str> for IpcError {
    fn from(text: &str) -> IpcError {
        IpcError::from(text.to_string())
    }
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::ipc_error::SOMETHING_WENT_WRONG;

    #[test]
    fn a_plain_sentence_crosses_unchanged_with_its_code() {
        let e = IpcError::from("That game isn't in your Library.");
        assert_eq!((e.code, e.message.as_str(), e.detail), (ErrorCode::NotFound, "That game isn't in your Library.", None));
    }

    #[test]
    fn raw_error_text_is_replaced_and_kept_as_the_detail() {
        let e = IpcError::from("no such file or directory (os error 2)".to_string());
        assert_eq!(e.message, SOMETHING_WENT_WRONG);
        assert_eq!(e.detail.as_deref(), Some("no such file or directory (os error 2)"));
    }

    #[test]
    fn what_the_page_receives_is_the_code_and_the_message_only() {
        let e = IpcError::from("sqlite: database is locked (os error 5)");
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json.as_object().unwrap().keys().collect::<Vec<_>>(), ["code", "message"]);
        assert!(!json.to_string().contains("os error"));
    }

    #[test]
    fn question_mark_converts_a_string_error_at_the_command_boundary() {
        fn body() -> Result<(), String> {
            Err("Moth is busy.".to_string())
        }
        fn command() -> IpcResult<()> {
            Ok(body()?)
        }
        let e = command().unwrap_err();
        assert_eq!(e.to_string(), e.message);
    }
}
