//! What a Play answer says in one toast. Pure, so every platform shows the same words.

pub fn message(lang: crate::i18n::Lang, launched: bool, started: bool, timer: bool, name: &str) -> String {
    use crate::i18n::tr_with;
    if started {
        tr_with(lang, "Starting {}. Moth records from now.", &[name])
    } else if launched && !timer {
        tr_with(lang, "Launching {}. Moth records once it opens.", &[name])
    } else {
        tr_with(lang, "Recording {}.", &[name])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_outcome_has_its_own_sentence() {
        assert_eq!(message(crate::i18n::Lang::English, true, true, false, "Hades"), "Starting Hades. Moth records from now.");
        assert_eq!(message(crate::i18n::Lang::English, true, false, false, "Hades"), "Launching Hades. Moth records once it opens.");
        assert_eq!(message(crate::i18n::Lang::English, true, false, true, "Hades"), "Recording Hades.");
        assert_eq!(message(crate::i18n::Lang::English, false, false, true, "Hades"), "Recording Hades.");
    }
}
