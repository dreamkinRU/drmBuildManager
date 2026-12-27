//! Bounded npm dependency installation. Output silence is not proof of a deadlock.
use std::time::Duration;

const QUIET_WARNING: Duration = Duration::from_secs(300);
const TOTAL_LIMIT: Duration = Duration::from_secs(1800);

pub(crate) fn quiet_warning(quiet: Option<Duration>) -> bool {
    quiet.is_some_and(|duration| duration >= QUIET_WARNING)
}

pub(crate) fn timeout_reason(elapsed: Duration) -> Option<&'static str> {
    (elapsed >= TOTAL_LIMIT).then_some("превышен общий лимит установки")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn secs(n: u64) -> Duration { Duration::from_secs(n) }

    #[test]
    fn slow_but_reporting_install_can_continue() {
        assert!(!quiet_warning(Some(secs(2))));
        assert_eq!(timeout_reason(secs(421)), None);
    }

    #[test]
    fn physical_silent_install_warns_but_can_continue() {
        assert!(!quiet_warning(Some(secs(299))));
        assert!(quiet_warning(Some(secs(300))));
        assert!(quiet_warning(Some(secs(421))));
        assert_eq!(timeout_reason(secs(421)), None);
    }

    #[test]
    fn absolute_deadline_and_unknown_activity() {
        assert!(!quiet_warning(None));
        assert_eq!(timeout_reason(secs(1799)), None);
        assert!(timeout_reason(secs(1800)).is_some());
    }
}
