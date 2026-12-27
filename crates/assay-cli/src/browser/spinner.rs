//! Live spinner-stall duration tracking for Tier-1 `tier1.spinner_timeout`.
//!
//! Normal pages with no visible loading indicator return `0 ms` immediately after
//! a single DOM probe. When a spinner is visible, elapsed duration is polled until
//! it clears or exceeds `threshold_ms` (`> 10_000 ms` by default).

use std::future::Future;
use std::time::{Duration, Instant};

use assay_core::oracle::MAX_SPINNER_MS;
use chromiumoxide::Page;
use tokio::time::sleep;

use crate::browser::daemon::BrowserError;

/// Default poll cadence while a visible loading indicator remains active.
pub const DEFAULT_SPINNER_POLL_MS: u64 = 100;

/// Default Tier-1 spinner stall threshold matching `assay_core::oracle::MAX_SPINNER_MS`.
pub const DEFAULT_SPINNER_THRESHOLD_MS: u64 = MAX_SPINNER_MS;

/// Configuration for spinner visibility polling and stall timeout measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpinnerConfig {
    pub threshold_ms: u64,
    pub poll_interval_ms: u64,
}

impl Default for SpinnerConfig {
    fn default() -> Self {
        Self {
            threshold_ms: DEFAULT_SPINNER_THRESHOLD_MS,
            poll_interval_ms: DEFAULT_SPINNER_POLL_MS,
        }
    }
}

/// JavaScript probe returning `true` when any connected, visible, non-zero-area
/// loading or spinner indicator is currently displayed in the document.
#[must_use]
pub const fn visible_spinner_probe_js() -> &'static str {
    r#"(() => {
  const sel = '[role="progressbar"], [aria-busy="true"], [data-assay-spinner], [data-testid*="spinner" i], [data-testid*="loading" i]';
  const els = document.querySelectorAll(sel);
  for (const el of els) {
    if (!el.isConnected) continue;
    if (el.getAttribute('aria-hidden') === 'true') continue;
    if (el.getAttribute('aria-busy') === 'false') continue;
    if (
      el.getAttribute('role') === 'progressbar' &&
      el.hasAttribute('aria-valuenow') &&
      el.getAttribute('aria-busy') !== 'true'
    ) continue;
    const style = window.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) <= 0) continue;
    const r = el.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) return true;
  }
  return false;
})()"#
}

/// Tracks continuous active spinner duration across snapshots on a single page session.
#[derive(Debug, Default)]
pub struct SpinnerTracker {
    active_since: Option<Instant>,
}

impl SpinnerTracker {
    /// Clears any in-progress spinner timer (called on navigation or page reset).
    pub fn reset(&mut self) {
        self.active_since = None;
    }

    /// Measures how long a spinner remains visible using an injectable async probe.
    ///
    /// Returns `0` immediately when no spinner is visible. Once visible, polls until
    /// either the spinner clears (returning elapsed time clamped to `<= threshold_ms`
    /// so scheduler jitter cannot false-trigger) or elapsed time strictly exceeds
    /// `config.threshold_ms`.
    ///
    /// # Errors
    ///
    /// Propagates any `BrowserError` returned by `is_visible`.
    pub async fn measure_with_probe<F, Fut>(
        &mut self,
        config: SpinnerConfig,
        mut is_visible: F,
    ) -> Result<u64, BrowserError>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<bool, BrowserError>>,
    {
        if !is_visible().await? {
            self.reset();
            return Ok(0);
        }

        let started = *self.active_since.get_or_insert_with(Instant::now);
        let poll = Duration::from_millis(config.poll_interval_ms.max(1));

        loop {
            let elapsed_ms = elapsed_millis(started);
            if elapsed_ms > config.threshold_ms {
                return Ok(elapsed_ms);
            }

            let remaining_plus_one = config
                .threshold_ms
                .saturating_sub(elapsed_ms)
                .saturating_add(1);
            sleep(Duration::from_millis(remaining_plus_one).min(poll)).await;

            if !is_visible().await? {
                let final_ms = elapsed_millis(started).min(config.threshold_ms);
                self.reset();
                return Ok(final_ms);
            }
        }
    }

    /// Measures visible spinner duration directly against a live `chromiumoxide` `Page`.
    ///
    /// # Errors
    ///
    /// Returns `BrowserError::Cdp` if evaluating the DOM probe fails.
    pub async fn measure_page(
        &mut self,
        page: &Page,
        config: SpinnerConfig,
    ) -> Result<u64, BrowserError> {
        let js = visible_spinner_probe_js();
        self.measure_with_probe(config, || async move {
            let evaluated = page
                .evaluate(js)
                .await
                .map_err(|err| BrowserError::Cdp(err.to_string()))?;
            let visible: bool = evaluated
                .into_value()
                .map_err(|err| BrowserError::Cdp(err.to_string()))?;
            Ok(visible)
        })
        .await
    }
}

fn elapsed_millis(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use assay_core::model::{NetworkConsoleSummary, StepAction, StepCapture, TransitionStep};
    use assay_core::oracle::evaluate_tier1;
    use assay_core::stg::normalize_and_hash_state;

    use super::*;

    #[tokio::test]
    async fn no_spinner_returns_zero_immediately() -> Result<(), BrowserError> {
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let mut tracker = SpinnerTracker::default();
        let start = Instant::now();
        let elapsed = tracker
            .measure_with_probe(SpinnerConfig::default(), || {
                let c = Arc::clone(&calls_ref);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok(false)
                }
            })
            .await?;
        assert_eq!(elapsed, 0);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(start.elapsed() < Duration::from_millis(50));
        Ok(())
    }

    #[tokio::test]
    async fn transient_spinner_clears_without_false_trigger() -> Result<(), BrowserError> {
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let mut tracker = SpinnerTracker::default();
        let cfg = SpinnerConfig {
            threshold_ms: 250,
            poll_interval_ms: 20,
        };
        let elapsed = tracker
            .measure_with_probe(cfg, || {
                let c = Arc::clone(&calls_ref);
                async move { Ok(c.fetch_add(1, Ordering::SeqCst) < 2) }
            })
            .await?;
        assert!(elapsed > 0 && elapsed <= 250, "unexpected elapsed={elapsed}");

        let post_state = normalize_and_hash_state("/load", None, &[], &BTreeMap::new());
        let capture = StepCapture {
            step: TransitionStep {
                step_index: 0,
                action: StepAction::Open {
                    url: "/load".to_owned(),
                },
                expected_route: Some("/load".to_owned()),
            },
            post_state,
            telemetry: NetworkConsoleSummary {
                http_statuses: vec![200],
                unexpected_4xx_count: 0,
                uncaught_js_errors: Vec::new(),
                console_errors: Vec::new(),
                dom_changed: true,
                network_changed: false,
                digest_changed: false,
                spinner_elapsed_ms: elapsed,
            },
            facets: BTreeMap::new(),
        };
        assert!(
            evaluate_tier1(&capture)
                .iter()
                .all(|f| f.oracle_id != "tier1.spinner_timeout")
        );
        Ok(())
    }

    #[tokio::test]
    async fn stalling_spinner_exceeds_threshold_and_recheck_is_immediate() -> Result<(), BrowserError>
    {
        let mut tracker = SpinnerTracker::default();
        let cfg = SpinnerConfig {
            threshold_ms: 80,
            poll_interval_ms: 15,
        };
        let first = tracker.measure_with_probe(cfg, || async { Ok(true) }).await?;
        assert!(first > 80, "expected > 80 ms, got {first}");

        let recheck_start = Instant::now();
        let second = tracker.measure_with_probe(cfg, || async { Ok(true) }).await?;
        assert!(second > 80, "expected > 80 ms on recheck, got {second}");
        assert!(recheck_start.elapsed() < Duration::from_millis(40));

        tracker.reset();
        let cleared = tracker.measure_with_probe(cfg, || async { Ok(false) }).await?;
        assert_eq!(cleared, 0);
        Ok(())
    }

    #[test]
    fn probe_js_covers_aria_and_visibility_guards() {
        let js = visible_spinner_probe_js();
        assert!(js.contains("progressbar"));
        assert!(js.contains("aria-busy=\"true\""));
        assert!(js.contains("getBoundingClientRect"));
        assert!(js.contains("aria-hidden"));
        assert!(js.contains("getAttribute('aria-busy') === 'false'"));
    }

    #[test]
    fn probe_js_excludes_determinate_progressbar_without_aria_busy() {
        let js = visible_spinner_probe_js();
        assert!(js.contains("el.getAttribute('role') === 'progressbar'"));
        assert!(js.contains("el.hasAttribute('aria-valuenow')"));
        assert!(js.contains("el.getAttribute('aria-busy') !== 'true'"));
    }
}
