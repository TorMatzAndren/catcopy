//! Track the most recently submitted graphical source.
//!
//! A submitted source is not proof of compositor
//! acceptance or current graphical ownership.
//!
//! Cancellation of an older source must not
//! invalidate its newer replacement.

#[derive(Debug)]
pub struct Ownership<T> {
    submitted: Option<T>,
}

impl<T> Default for Ownership<T> {
    fn default() -> Self {
        Self { submitted: None }
    }
}

impl<T: PartialEq> Ownership<T> {
    pub fn submit(&mut self, source: T) {
        self.submitted = Some(source);
    }

    pub fn cancel(&mut self, source: &T) -> bool {
        if self.submitted.as_ref() == Some(source) {
            self.submitted = None;

            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.submitted = None;
    }

    pub fn has_submitted(&self) -> bool {
        self.submitted.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_state_has_no_source() {
        let ownership = Ownership::<u64>::default();

        assert!(!ownership.has_submitted());
    }

    #[test]
    fn submitted_source_is_tracked() {
        let mut ownership = Ownership::default();

        ownership.submit(1);

        assert!(ownership.has_submitted());
    }

    #[test]
    fn current_source_cancellation_releases_tracking() {
        let mut ownership = Ownership::default();

        ownership.submit(1);

        assert!(ownership.cancel(&1));
        assert!(!ownership.has_submitted());
    }

    #[test]
    fn older_cancellation_preserves_replacement() {
        let mut ownership = Ownership::default();

        ownership.submit(1);
        ownership.submit(2);

        assert!(!ownership.cancel(&1));
        assert!(ownership.has_submitted());

        assert!(ownership.cancel(&2));
        assert!(!ownership.has_submitted());
    }

    #[test]
    fn unrelated_cancellation_is_ignored() {
        let mut ownership = Ownership::default();

        ownership.submit(7);

        assert!(!ownership.cancel(&8));
        assert!(ownership.has_submitted());
    }

    #[test]
    fn explicit_clear_releases_tracking() {
        let mut ownership = Ownership::default();

        ownership.submit(1);
        ownership.clear();

        assert!(!ownership.has_submitted());
        assert!(!ownership.cancel(&1));
    }

    #[test]
    fn delayed_cancellation_after_clear_is_harmless() {
        let mut ownership = Ownership::default();

        ownership.submit(1);
        ownership.clear();
        ownership.submit(2);

        assert!(!ownership.cancel(&1));
        assert!(ownership.cancel(&2));
    }

    #[test]
    fn duplicate_cancellation_is_harmless() {
        let mut ownership = Ownership::default();

        ownership.submit(1);

        assert!(ownership.cancel(&1));
        assert!(!ownership.cancel(&1));
    }

    #[test]
    fn repeated_replacements_preserve_latest_source() {
        let mut ownership = Ownership::default();

        for generation in 1..=128 {
            ownership.submit(generation);

            if generation > 1 {
                assert!(!ownership.cancel(&(generation - 1)));
            }

            assert!(ownership.has_submitted());
        }

        assert!(ownership.cancel(&128));
        assert!(!ownership.has_submitted());
    }
}
