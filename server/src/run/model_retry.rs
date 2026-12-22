//! Classifies a failed model attempt and decides how the Run retries it.

use std::time::Duration;

use super::{ModelCycleFailure, ProviderFailure, RunFailure};

pub(super) const MAX_MODEL_RETRIES: u32 = 8;
pub(super) const MODEL_RETRY_DELAY: Duration = Duration::from_secs(5);
pub(super) const RECOVERY_RETRY_INITIAL_DELAY: Duration = Duration::from_secs(5);
pub(super) const RECOVERY_RETRY_MAX_DELAY: Duration = Duration::from_secs(60);
/// A provider `Retry-After` cannot hold a Run for longer than this.
pub(super) const RETRY_AFTER_CAP: Duration = Duration::from_secs(300);
/// How long a Run keeps waiting for a recoverable provider condition before it
/// gives up and reports the last error. Resets after the provider answers.
pub(super) const RECOVERY_RETRY_BUDGET: Duration = Duration::from_secs(30 * 60);

/// What the Run does after a failed model attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryClass {
    /// The same request would fail again: bad auth, invalid request, unknown
    /// model, a prompt that is still too long after compaction...
    Terminal,
    /// Probably a transient provider response shape issue. Retry a few times
    /// quickly, then surface the error.
    Bounded,
    /// The provider is waiting on an external condition that can clear on its
    /// own: quota or balance, rate limit, outage, timeout, a dropped stream.
    /// Keep the Run alive and retry with backoff until it succeeds or the user
    /// cancels; the session continues from the same checkpoint by itself.
    WaitForRecovery,
}

pub(super) fn classify(failure: &RunFailure) -> RetryClass {
    match failure {
        RunFailure::Protocol(_) => RetryClass::Bounded,
        RunFailure::Provider(provider) => classify_provider(provider),
        RunFailure::Store(_) | RunFailure::Client(_) => RetryClass::Terminal,
    }
}

fn classify_provider(provider: &ProviderFailure) -> RetryClass {
    // Context overflow is a rejected 4xx but the engine handles it before
    // asking for a retry class: it compacts once, then treats a second
    // overflow as terminal.
    if super::compaction::is_context_overflow(&provider.message) {
        return RetryClass::Terminal;
    }
    let status = provider
        .status
        .or_else(|| status_from_message(&provider.message));
    match status {
        Some(402 | 408 | 425 | 429) | Some(500..=599) => RetryClass::WaitForRecovery,
        Some(400..=499) if quota_message(&provider.message) => RetryClass::WaitForRecovery,
        Some(400..=499) => RetryClass::Terminal,
        Some(_) => RetryClass::Bounded,
        None if quota_message(&provider.message) || transient_message(&provider.message) => {
            RetryClass::WaitForRecovery
        }
        None if permanent_message(&provider.message) => RetryClass::Terminal,
        None => RetryClass::Bounded,
    }
}

/// The HTTP status is normally carried structurally. This fallback keeps
/// hand-built provider failures (tests, plugins) on the same policy.
fn status_from_message(message: &str) -> Option<u16> {
    let head = message.split_once(": ").map_or(message, |(head, _)| head);
    head.split_whitespace()
        .find(|token| token.len() == 3 && token.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|token| token.parse().ok())
}

/// Quota and rate limit wording. Providers spell this differently: HTTP 402,
/// OpenAI `insufficient_quota`, Anthropic credit balance, Chinese upstreams.
fn quota_message(message: &str) -> bool {
    let lowercase = message.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "insufficient_balance",
        "insufficient balance",
        "insufficient_quota",
        "insufficient quota",
        "quota exceeded",
        "quota_exceeded",
        "exceeded your current quota",
        "usage limit",
        "credit balance",
        "balance is too low",
        "rate limit",
        "rate_limit",
        "额度",
        "余额不足",
        "配额",
    ];
    MARKERS.iter().any(|marker| lowercase.contains(marker))
}

/// Transport/outage wording for failures that never got an HTTP status.
fn transient_message(message: &str) -> bool {
    let lowercase = message.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "timed out",
        "timeout",
        "overloaded",
        "temporarily unavailable",
        "connection refused",
        "connection reset",
        "connection closed",
        "connection aborted",
        "connection error",
        "error sending request",
        "error decoding response body",
        "stream disconnected",
        "stream ended",
        "stream reached eof",
        "eof before done",
        "transport failed",
    ];
    MARKERS.iter().any(|marker| lowercase.contains(marker))
}

/// Permanent provider failures that carry no HTTP status.
fn permanent_message(message: &str) -> bool {
    let lowercase = message.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "unknown model",
        "model not found",
        "unsupported model",
        "invalid api key",
        "invalid_api_key",
    ];
    MARKERS.iter().any(|marker| lowercase.contains(marker))
}

/// How long the Run waits before retrying this failure, or `None` when the
/// failure is terminal.
pub(super) fn retry_delay(failure: &ModelCycleFailure, retries: u32) -> Option<Duration> {
    match failure.retry {
        RetryClass::Terminal => None,
        RetryClass::Bounded => (retries < MAX_MODEL_RETRIES).then_some(MODEL_RETRY_DELAY),
        RetryClass::WaitForRecovery => Some(recovery_retry_delay(failure, retries)),
    }
}

fn recovery_retry_delay(failure: &ModelCycleFailure, retries: u32) -> Duration {
    let exponent = retries.min(4);
    let backoff = RECOVERY_RETRY_INITIAL_DELAY
        .saturating_mul(1 << exponent)
        .min(RECOVERY_RETRY_MAX_DELAY);
    let hint = match &failure.failure {
        RunFailure::Provider(provider) => provider.retry_after_seconds,
        _ => None,
    }
    .map(Duration::from_secs)
    .map(|hint| hint.min(RETRY_AFTER_CAP))
    .unwrap_or_default();
    backoff.max(hint)
}

/// Whether waiting one more delay still fits in the recovery budget.
pub(super) fn recovery_budget_allows(waited: Duration, delay: Duration) -> bool {
    waited.saturating_add(delay) <= RECOVERY_RETRY_BUDGET
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::ModelCycleFailure;

    fn provider(message: &str) -> ModelCycleFailure {
        let failure = RunFailure::Provider(ProviderFailure::new(message));
        let retry = classify(&failure);
        ModelCycleFailure {
            failure,
            partial_text: String::new(),
            partial_reasoning: String::new(),
            usage: None,
            retry,
        }
    }

    fn provider_http(status: u16, message: &str) -> ModelCycleFailure {
        let failure = RunFailure::Provider(ProviderFailure {
            message: message.into(),
            status: Some(status),
            retry_after_seconds: None,
        });
        let retry = classify(&failure);
        ModelCycleFailure {
            failure,
            partial_text: String::new(),
            partial_reasoning: String::new(),
            usage: None,
            retry,
        }
    }

    #[test]
    fn bounded_retries_are_capped() {
        let failure = provider("Anthropic event is missing content_block_delta");
        assert_eq!(failure.retry, RetryClass::Bounded);
        for retries in 0..MAX_MODEL_RETRIES {
            assert_eq!(retry_delay(&failure, retries), Some(MODEL_RETRY_DELAY));
        }
        assert_eq!(retry_delay(&failure, MAX_MODEL_RETRIES), None);
    }

    #[test]
    fn terminal_failures_never_retry() {
        for failure in [
            provider_http(401, "OpenAI Chat 401 Unauthorized: invalid api key"),
            provider("unknown model: missing"),
            provider(
                "Anthropic 400 Bad Request: {\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"prompt is too long: 1002148 tokens > 1000000 maximum\"}}",
            ),
            provider("Anthropic 400 Bad Request: invalid request"),
        ] {
            assert_eq!(failure.retry, RetryClass::Terminal);
            assert_eq!(retry_delay(&failure, 0), None);
        }
    }

    #[test]
    fn recoverable_failures_wait_with_growing_backoff() {
        let quota = provider(
            "OpenAI Responses 402 Payment Required: {\"error\":{\"message\":\"Insufficient Balance\"}}",
        );
        assert_eq!(quota.retry, RetryClass::WaitForRecovery);
        assert_eq!(retry_delay(&quota, 0), Some(RECOVERY_RETRY_INITIAL_DELAY));
        assert_eq!(
            retry_delay(&quota, 1),
            Some(RECOVERY_RETRY_INITIAL_DELAY * 2)
        );
        assert_eq!(retry_delay(&quota, 32), Some(RECOVERY_RETRY_MAX_DELAY));
    }

    #[test]
    fn transient_http_failures_wait_instead_of_failing_after_eight_retries() {
        for failure in [
            provider("Anthropic 502 Bad Gateway"),
            provider("Anthropic 408 Request Timeout"),
            provider_http(429, "OpenAI Chat 429 Too Many Requests: slow down"),
            provider("provider stream reached EOF before Done"),
            provider("provider request timed out after 3600 seconds (60 minutes)"),
        ] {
            assert_eq!(failure.retry, RetryClass::WaitForRecovery);
            assert!(retry_delay(&failure, MAX_MODEL_RETRIES + 100).is_some());
        }
    }

    #[test]
    fn status_comes_from_the_structured_status_before_the_message_body() {
        // A status-looking number inside the body is not a status code.
        let body_number = provider("Anthropic 502 Bad Gateway: upstream returned 400");
        assert_eq!(body_number.retry, RetryClass::WaitForRecovery);
        // The structured status still classifies a message that lacks the number.
        let unauthorized = provider_http(401, "OpenAI Chat: invalid api key");
        assert_eq!(unauthorized.retry, RetryClass::Terminal);
        let limited = provider_http(429, "OpenAI Chat: slow down");
        assert_eq!(limited.retry, RetryClass::WaitForRecovery);
    }

    #[test]
    fn retry_after_is_honored_and_capped() {
        let failure = RunFailure::Provider(ProviderFailure {
            message: "OpenAI Chat 429 Too Many Requests".into(),
            status: Some(429),
            retry_after_seconds: Some(120),
        });
        let retry = classify(&failure);
        let failure = ModelCycleFailure {
            failure,
            partial_text: String::new(),
            partial_reasoning: String::new(),
            usage: None,
            retry,
        };
        assert_eq!(retry_delay(&failure, 0), Some(Duration::from_secs(120)));
        let long = RunFailure::Provider(ProviderFailure {
            message: "OpenAI Chat 429 Too Many Requests".into(),
            status: Some(429),
            retry_after_seconds: Some(86_400),
        });
        let retry = classify(&long);
        let failure = ModelCycleFailure {
            failure: long,
            partial_text: String::new(),
            partial_reasoning: String::new(),
            usage: None,
            retry,
        };
        assert_eq!(retry_delay(&failure, 0), Some(RETRY_AFTER_CAP));
    }

    #[test]
    fn recovery_wait_is_bounded_by_a_total_budget() {
        let quota = provider("OpenAI Chat 429: rate_limit_exceeded");
        assert_eq!(quota.retry, RetryClass::WaitForRecovery);
        assert!(recovery_budget_allows(
            RECOVERY_RETRY_BUDGET - RECOVERY_RETRY_MAX_DELAY,
            RECOVERY_RETRY_MAX_DELAY
        ));
        assert!(!recovery_budget_allows(
            RECOVERY_RETRY_BUDGET - Duration::from_secs(1),
            RECOVERY_RETRY_MAX_DELAY
        ));
    }
}
