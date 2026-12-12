//! X11 publication privacy indications.
//!
//! These targets communicate history exclusion, not
//! access control or authenticated publication identity.

pub const NATIVE_HINT: &[u8] = b"_JARRI_CATCOPY_PRIVATE";
pub const KDE_HINT: &[u8] = b"application/x-kde-passwordManagerHint";

pub fn is_hint(name: &[u8]) -> bool {
    name == NATIVE_HINT || name == KDE_HINT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognized_privacy_indications() {
        assert!(is_hint(NATIVE_HINT));
        assert!(is_hint(KDE_HINT));
        assert!(!is_hint(b"text/plain"));
        assert!(!is_hint(b"application/octet-stream"));
        assert!(!is_hint(b"_JARRI_CATCOPY_PRIVATE_OTHER"));
    }
}
