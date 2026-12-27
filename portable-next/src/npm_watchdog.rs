//! Bounded npm dependency installation. Output silence is not proof of a deadlock.
use std::time::Duration;

const QUIET_LIMIT: Duration = Duration::from_secs(300);
const TOTAL_LIMIT: Duration = Duration::from_secs(1200);

pub(crate) fn timeout_reason(elapsed: Duration, quiet: Option<Duration>) -> Option<&'static str> {
    if elapsed >= TOTAL_LIMIT {
        Some("превышен общий лимит установки")
    } else if quiet.is_some_and(|duration| duration >= QUIET_LIMIT) {
        Some("превышен лимит ожидания вывода")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn secs(n: u64) -> Duration { Duration::from_secs(n) }

    #[test]
    fn slow_but_reporting_install_can_continue() {
        assert_eq!(timeout_reason(secs(421), Some(secs(2))), None);
        assert_eq!(timeout_reason(secs(1199), Some(secs(299))), None);
    }

    #[test]
    fn observed_silent_install_is_bounded() {
        assert_eq!(timeout_reason(secs(299), Some(secs(299))), None);
        assert!(timeout_reason(secs(300), Some(secs(300))).is_some());
        assert!(timeout_reason(secs(421), Some(secs(421))).is_some());
    }

    #[test]
    fn absolute_deadline_survives_continuous_output_or_missing_activity() {
        assert!(timeout_reason(secs(1200), Some(secs(0))).is_some());
        assert!(timeout_reason(secs(1200), None).is_some());
        assert_eq!(timeout_reason(secs(1199), None), None);
    }
}
