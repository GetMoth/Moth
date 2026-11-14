//! What a Play answer says in one toast. Pure, so every platform shows the same words.

pub fn message(launched: bool, started: bool, timer: bool, name: &str) -> String {
    if started {
        format!("Starting {name}. Moth records from now.")
    } else if launched && !timer {
        format!("Launching {name}. Moth records once it opens.")
    } else {
        format!("Recording {name}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_outcome_has_its_own_sentence() {
        assert_eq!(message(true, true, false, "Hades"), "Starting Hades. Moth records from now.");
        assert_eq!(message(true, false, false, "Hades"), "Launching Hades. Moth records once it opens.");
        assert_eq!(message(true, false, true, "Hades"), "Recording Hades.");
        assert_eq!(message(false, false, true, "Hades"), "Recording Hades.");
    }
}
