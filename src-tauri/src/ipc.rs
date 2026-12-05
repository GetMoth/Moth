use moth_core::ipc_error::{classify, classify_in, Classified, ErrorCode};
use serde::Serialize;

/// What every command answers with when it fails (A24). The page gets `code` and `message`; the raw text
/// stays here, in the developer log. A message that is still an English catalogue key when it leaves is put in
/// the reader's language (`set_reader_language`), so an error classified on its English text reads translated.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct IpcError {
    pub code: ErrorCode,
    pub message: String,
    #[cfg_attr(test, ts(skip))]
    pub detail: Option<String>,
}

pub type IpcResult<T> = Result<T, IpcError>;

static READER: std::sync::Mutex<Option<moth_core::i18n::Lang>> = std::sync::Mutex::new(None);

/// The language the page was loaded in; set when it asks for its copy (`settings::ui_copy`), which it does at
/// every start and after the language changes.
pub fn set_reader_language(lang: moth_core::i18n::Lang) {
    *READER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(lang);
}

fn shown_message(reader: Option<moth_core::i18n::Lang>, message: &str) -> String {
    reader.map_or_else(|| message.to_string(), |lang| moth_core::i18n::tr(lang, message))
}

impl Serialize for IpcError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let reader = *READER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let message = shown_message(reader, &self.message);
        let mut out = serializer.serialize_struct("IpcError", 2)?;
        out.serialize_field("code", &self.code)?;
        out.serialize_field("message", &message)?;
        out.end()
    }
}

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

impl IpcError {
    /// An English error for a reader of `lang`: classified on the English text, then the message translated.
    pub fn localized(lang: moth_core::i18n::Lang, english: impl AsRef<str>) -> IpcError {
        IpcError::from(classify_in(lang, english.as_ref()))
    }

    /// An error already classified on its English text, with the message then put in `lang`.
    pub fn translated(self, lang: moth_core::i18n::Lang) -> IpcError {
        IpcError { message: moth_core::i18n::tr(lang, &self.message), ..self }
    }
}

impl From<Classified> for IpcError {
    fn from(c: Classified) -> IpcError {
        IpcError { code: c.code, message: c.message, detail: c.detail }.logged()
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
    fn a_translated_network_error_keeps_its_code() {
        use moth_core::i18n::{tr, Lang};
        let e = IpcError::localized(Lang::German, "error sending request for url (https://x.example/y)");
        assert_eq!((e.code, e.message.as_str()), (ErrorCode::Network, tr(Lang::German, moth_core::ipc_error::COULDNT_REACH).as_str()));
        let named = IpcError::from(moth_core::ipc_error::unreachable(Lang::Arabic, "getmoth.app"));
        assert_eq!(named.code, ErrorCode::Network);
        assert!(named.message.contains("getmoth.app") && !named.message.contains("Couldn't"), "{}", named.message);
        let gone = IpcError::from(moth_core::cover_view::error_text(Lang::French, moth_core::cover_view::PICTURE_GONE));
        assert_eq!(gone.code, ErrorCode::PictureGone);
        assert_eq!(serde_json::to_value(&gone).unwrap()["code"], "picture_gone");
        assert_ne!(gone.message, moth_core::cover_view::PICTURE_GONE);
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

    #[test]
    fn an_english_key_leaves_in_the_readers_language_and_other_text_as_it_is() {
        let busy = moth_core::background::Refusal::Stopping.message();
        assert_eq!(shown_message(None, busy), busy);
        assert_ne!(shown_message(Some(moth_core::i18n::Lang::German), busy), busy);
        assert_eq!(shown_message(Some(moth_core::i18n::Lang::German), "Hades.exe: 42"), "Hades.exe: 42");
    }
}
