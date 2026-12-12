//! Conservative graphical history eligibility.
//!
//! Privacy indications are advisory metadata,
//! not payload representations or access controls.

use catcopy_store::HistoryPolicy;

pub const KDE_HINT: &str = "application/x-kde-passwordManagerHint";

pub const NATIVE_HINT: &str = "application/x-jarri-catcopy-private";

pub const OUTGOING_HINTS: [&str; 2] = [KDE_HINT, NATIVE_HINT];

/// Advisory values understood by the corresponding
/// consumers. They are never ordinary payloads.
pub fn hint_value(media: &str) -> Option<&'static [u8]> {
    match media {
        KDE_HINT => Some(b"secret"),
        NATIVE_HINT => Some(b"exclude"),
        _ => None,
    }
}

pub fn is_hint(declaration: &str) -> bool {
    [
        "application/x-kde-passwordManagerHint",
        "application/x-jarri-catcopy-private",
        "_JARRI_CATCOPY_PRIVATE",
    ]
    .iter()
    .any(|hint| declaration.eq_ignore_ascii_case(hint))
}

pub fn history_policy(synchronize: bool, initial: bool, offered: &[String]) -> HistoryPolicy {
    if !synchronize || initial || offered.iter().any(|media| is_hint(media)) {
        HistoryPolicy::Exclude
    } else {
        HistoryPolicy::Configured
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declarations(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn ordinary_live_publication_is_eligible() {
        assert_eq!(
            history_policy(true, false, &declarations(&["text/plain"]),),
            HistoryPolicy::Configured,
        );
    }

    #[test]
    fn startup_is_conservative() {
        assert_eq!(
            history_policy(true, true, &declarations(&["text/plain"]),),
            HistoryPolicy::Exclude,
        );
    }

    #[test]
    fn diagnostic_acquisition_remains_excluded() {
        assert_eq!(
            history_policy(false, false, &declarations(&["text/plain"]),),
            HistoryPolicy::Exclude,
        );
    }

    #[test]
    fn kde_hint_excludes_entire_publication() {
        assert_eq!(
            history_policy(
                true,
                false,
                &declarations(&[
                    "text/plain",
                    "text/html",
                    "application/x-kde-passwordManagerHint",
                ]),
            ),
            HistoryPolicy::Exclude,
        );
    }

    #[test]
    fn jarri_hint_excludes_entire_publication() {
        assert_eq!(
            history_policy(
                true,
                false,
                &declarations(&[
                    "application/octet-stream",
                    "application/x-jarri-catcopy-private",
                ]),
            ),
            HistoryPolicy::Exclude,
        );
    }

    #[test]
    fn legacy_hint_excludes_entire_publication() {
        assert_eq!(
            history_policy(
                true,
                false,
                &declarations(&["_JARRI_CATCOPY_PRIVATE", "text/plain",]),
            ),
            HistoryPolicy::Exclude,
        );
    }

    #[test]
    fn hint_matching_is_case_insensitive() {
        assert!(is_hint("application/x-kde-passwordmanagerhint"));
    }

    #[test]
    fn ordinary_mime_is_not_a_privacy_hint() {
        assert!(!is_hint("text/plain"));
        assert!(!is_hint("application/octet-stream"));
    }

    #[test]
    fn private_state_does_not_contaminate_later_copy() {
        let private = declarations(&["text/plain", "application/x-kde-passwordManagerHint"]);

        let ordinary = declarations(&["text/plain"]);

        assert_eq!(
            history_policy(true, false, &private),
            HistoryPolicy::Exclude,
        );

        assert_eq!(
            history_policy(true, false, &ordinary),
            HistoryPolicy::Configured,
        );
    }
}
