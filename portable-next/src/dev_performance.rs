use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RevisionQueue {
    pending_sha: Option<String>,
    coalesced_count: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QueueOffer {
    Duplicate,
    Queued,
    Coalesced,
    Rejected,
}

impl RevisionQueue {
    pub(crate) fn offer(&mut self, active_sha: &str, incoming_sha: &str) -> QueueOffer {
        if !valid_sha(active_sha) || !valid_sha(incoming_sha) || active_sha == incoming_sha {
            return QueueOffer::Rejected;
        }
        if self.pending_sha.as_deref() == Some(incoming_sha) {
            return QueueOffer::Duplicate;
        }
        let offer = if self.pending_sha.is_some() {
            QueueOffer::Coalesced
        } else {
            QueueOffer::Queued
        };
        self.pending_sha = Some(incoming_sha.to_string());
        if offer == QueueOffer::Coalesced {
            self.coalesced_count = self.coalesced_count.saturating_add(1);
        }
        offer
    }

    pub(crate) fn take(&mut self) -> Option<String> {
        self.pending_sha.take()
    }

    pub(crate) fn pending_sha(&self) -> Option<&str> {
        self.pending_sha.as_deref()
    }

    pub(crate) fn coalesced_count(&self) -> u64 {
        self.coalesced_count
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FailureGuard {
    failed_sha: Option<String>,
    failure_count: u32,
}

impl FailureGuard {
    pub(crate) fn blocks(&self, sha: &str) -> bool {
        self.failed_sha.as_deref() == Some(sha)
    }

    pub(crate) fn mark(&mut self, sha: &str) {
        if !valid_sha(sha) {
            return;
        }
        if self.failed_sha.as_deref() == Some(sha) {
            self.failure_count = self.failure_count.saturating_add(1);
        } else {
            self.failed_sha = Some(sha.to_string());
            self.failure_count = 1;
        }
    }

    pub(crate) fn allow(&mut self, sha: &str) {
        if self.failed_sha.as_deref() != Some(sha) {
            self.failed_sha = None;
            self.failure_count = 0;
        }
    }

    pub(crate) fn failed_sha(&self) -> Option<&str> {
        self.failed_sha.as_deref()
    }

    pub(crate) fn failure_count(&self) -> u32 {
        self.failure_count
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StageMetric {
    pub(crate) stage: String,
    pub(crate) sha: String,
    pub(crate) status: String,
    pub(crate) duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cache_hit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) network_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) local_ms: Option<u64>,
}

#[derive(Default)]
pub(crate) struct StageRecorder {
    metrics: Vec<StageMetric>,
}

impl StageRecorder {
    pub(crate) fn record(
        &mut self,
        stage: &str,
        sha: &str,
        status: &str,
        started: Instant,
        cache_hit: Option<bool>,
    ) {
        self.record_breakdown(
            stage,
            sha,
            status,
            started.elapsed().as_millis() as u64,
            cache_hit,
            None,
            None,
        );
    }

    pub(crate) fn record_breakdown(
        &mut self,
        stage: &str,
        sha: &str,
        status: &str,
        duration_ms: u64,
        cache_hit: Option<bool>,
        network_ms: Option<u64>,
        local_ms: Option<u64>,
    ) {
        self.metrics.push(StageMetric {
            stage: stage.to_string(),
            sha: sha.to_string(),
            status: status.to_string(),
            duration_ms,
            cache_hit,
            network_ms,
            local_ms,
        });
        if self.metrics.len() > 80 {
            self.metrics.drain(..self.metrics.len() - 80);
        }
    }

    pub(crate) fn metrics(&self) -> Vec<StageMetric> {
        self.metrics.clone()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RestartGate {
    Ready,
    Deferred(String),
    Superseded(String),
}

pub(crate) fn evaluate_restart(
    job_running: bool,
    job_updating: bool,
    launched_app_running: bool,
    candidate_sha: &str,
    queued_sha: Option<&str>,
) -> RestartGate {
    if queued_sha.is_some_and(|sha| sha != candidate_sha) {
        return RestartGate::Superseded(
            "Поступила более новая ревизия; подготовленный кандидат не будет переключен".into(),
        );
    }
    if job_running || job_updating {
        return RestartGate::Deferred("Активная пользовательская сборка или обновление; кандидат готов, переключение отложено".into());
    }
    if launched_app_running {
        return RestartGate::Deferred(
            "Пользовательское приложение ещё запущено; кандидат готов, переключение отложено"
                .into(),
        );
    }
    RestartGate::Ready
}

fn valid_sha(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "cccccccccccccccccccccccccccccccccccccccc";

    #[test]
    fn queue_is_latest_wins_and_deduplicates() {
        let mut queue = RevisionQueue::default();
        assert_eq!(queue.offer(A, A), QueueOffer::Rejected);
        assert_eq!(queue.offer(A, B), QueueOffer::Queued);
        assert_eq!(queue.offer(A, B), QueueOffer::Duplicate);
        assert_eq!(queue.offer(A, C), QueueOffer::Coalesced);
        assert_eq!(queue.pending_sha(), Some(C));
        assert_eq!(queue.coalesced_count(), 1);
        assert_eq!(queue.take().as_deref(), Some(C));
        assert_eq!(queue.pending_sha(), None);
        assert_eq!(queue.coalesced_count(), 1);
    }

    #[test]
    fn failed_revision_is_not_retried_but_a_new_revision_is_allowed() {
        let mut guard = FailureGuard::default();
        assert!(!guard.blocks(A));
        guard.mark(A);
        guard.mark(A);
        assert!(guard.blocks(A));
        assert_eq!(guard.failure_count(), 2);
        assert!(!guard.blocks(B));
        guard.allow(B);
        assert_eq!(guard.failed_sha(), None);
        assert_eq!(guard.failure_count(), 0);
        assert!(!guard.blocks(A));
    }

    #[test]
    fn restart_waits_for_user_work_and_rejects_stale_candidate() {
        assert_eq!(
            evaluate_restart(false, false, false, A, None),
            RestartGate::Ready
        );
        assert!(matches!(
            evaluate_restart(true, false, false, A, None),
            RestartGate::Deferred(_)
        ));
        assert!(matches!(
            evaluate_restart(false, true, false, A, None),
            RestartGate::Deferred(_)
        ));
        assert!(matches!(
            evaluate_restart(false, false, true, A, None),
            RestartGate::Deferred(_)
        ));
        assert_eq!(
            evaluate_restart(false, false, false, A, Some(A)),
            RestartGate::Ready
        );
        assert!(matches!(
            evaluate_restart(false, false, false, A, Some(B)),
            RestartGate::Superseded(_)
        ));
    }

    #[test]
    fn stage_recorder_uses_monotonic_duration_and_bounds_history() {
        let mut recorder = StageRecorder::default();
        for index in 0..90 {
            recorder.record("fixture", A, "ok", Instant::now(), Some(index % 2 == 0));
        }
        let metrics = recorder.metrics();
        assert_eq!(metrics.len(), 80);
        assert!(metrics.iter().all(|metric| metric.stage == "fixture"));
    }

    #[test]
    fn git_breakdown_is_additive_and_old_metrics_still_load() {
        let mut recorder = StageRecorder::default();
        recorder.record_breakdown("git.revision", A, "ok", 20, None, Some(12), Some(8));
        let metric = recorder.metrics().remove(0);
        assert_eq!(metric.network_ms, Some(12));
        assert_eq!(metric.local_ms, Some(8));
        let value = serde_json::to_value(&metric).unwrap();
        assert_eq!(value["networkMs"], 12);
        assert_eq!(value["localMs"], 8);

        let old = serde_json::json!({
            "stage": "git.revision",
            "sha": A,
            "status": "ok",
            "durationMs": 20
        });
        let decoded: StageMetric = serde_json::from_value(old).unwrap();
        assert_eq!(decoded.network_ms, None);
        assert_eq!(decoded.local_ms, None);
    }
}
