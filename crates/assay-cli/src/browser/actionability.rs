//! Bounded 4-stage pure-Rust `CDP` actionability guard.
//!
//! Replaces Playwright's embedded Node.js driver auto-waiting with deterministic checks:
//! 1. Node resolution (`found && connected`).
//! 2. Computed visibility, non-zero bounding box, enabled state, and `pointer-events`.
//! 3. Two-frame bounding-box stability.
//! 4. Center `document.elementFromPoint(cx, cy)` hit-test verification.

use std::time::{Duration, Instant};

use chromiumoxide::Page;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum per-axis bounding-box drift (pixels) allowed across two animation frames.
pub const MAX_STABILITY_DELTA_PX: f64 = 1.0;

/// Timing configuration for the 4-stage actionability polling loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionabilityConfig {
    pub timeout_ms: u64,
    pub poll_interval_ms: u64,
}

impl Default for ActionabilityConfig {
    fn default() -> Self {
        Self {
            timeout_ms: 3_000,
            poll_interval_ms: 50,
        }
    }
}

/// Element bounding box reported by `getBoundingClientRect()`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Snapshot of all 4 actionability stages collected inside the target page.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProbeSnapshot {
    pub found: bool,
    pub connected: bool,
    pub visible: bool,
    pub enabled: bool,
    pub pointer_events_enabled: bool,
    pub box1: BoundingBox,
    pub box2: BoundingBox,
    pub hit_test_matches: bool,
    pub center_x: f64,
    pub center_y: f64,
}

/// Deterministic failure stage emitted when an element cannot be interacted with safely.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ActionabilityFailure {
    #[error("stage 1 failed: node `{selector}` not found or detached from DOM")]
    NodeNotFound { selector: String },
    #[error("stage 2 failed: node `{selector}` is hidden, zero-sized, disabled, or pointer-events: none")]
    NotInteractable { selector: String },
    #[error("stage 3 failed: node `{selector}` bounding box did not stabilize across 2 frames")]
    UnstableBoundingBox { selector: String },
    #[error("stage 4 failed: node `{selector}` center hit-test was obscured by another element")]
    ObscuredByHitTest { selector: String },
    #[error("CDP evaluation error while checking `{selector}`: {message}")]
    EvalError { selector: String, message: String },
}

/// Returns `true` when both bounding boxes have positive area and match within `1.0 px`.
#[must_use]
pub fn is_bbox_stable(a: &BoundingBox, b: &BoundingBox) -> bool {
    if a.width <= 0.0 || a.height <= 0.0 || b.width <= 0.0 || b.height <= 0.0 {
        return false;
    }
    (a.x - b.x).abs() <= MAX_STABILITY_DELTA_PX
        && (a.y - b.y).abs() <= MAX_STABILITY_DELTA_PX
        && (a.width - b.width).abs() <= MAX_STABILITY_DELTA_PX
        && (a.height - b.height).abs() <= MAX_STABILITY_DELTA_PX
}

/// Pure 4-stage decision function evaluated over a `ProbeSnapshot`.
///
/// # Errors
///
/// Returns the first failing `ActionabilityFailure` stage in order (`1..=4`).
pub fn evaluate_probe(selector: &str, probe: &ProbeSnapshot) -> Result<(f64, f64), ActionabilityFailure> {
    if !probe.found || !probe.connected {
        return Err(ActionabilityFailure::NodeNotFound {
            selector: selector.to_owned(),
        });
    }
    let has_area = probe.box1.width > 0.0 && probe.box1.height > 0.0;
    if !probe.visible || !probe.enabled || !probe.pointer_events_enabled || !has_area {
        return Err(ActionabilityFailure::NotInteractable {
            selector: selector.to_owned(),
        });
    }
    if !is_bbox_stable(&probe.box1, &probe.box2) {
        return Err(ActionabilityFailure::UnstableBoundingBox {
            selector: selector.to_owned(),
        });
    }
    if !probe.hit_test_matches {
        return Err(ActionabilityFailure::ObscuredByHitTest {
            selector: selector.to_owned(),
        });
    }
    Ok((probe.center_x, probe.center_y))
}

/// Polls `selector` in `page` until all 4 actionability stages succeed or `timeout_ms` expires.
///
/// # Errors
///
/// Returns the last `ActionabilityFailure` observed before timing out.
pub async fn wait_until_actionable(
    page: &Page,
    selector: &str,
    config: &ActionabilityConfig,
) -> Result<(f64, f64), ActionabilityFailure> {
    let deadline = Instant::now() + Duration::from_millis(config.timeout_ms);
    let poll = Duration::from_millis(config.poll_interval_ms);
    let js = build_probe_js(selector);

    loop {
        let probe = eval_probe(page, selector, &js).await?;
        let outcome = evaluate_probe(selector, &probe);
        if let Ok(coords) = outcome {
            return Ok(coords);
        }
        if Instant::now() >= deadline {
            return outcome;
        }
        tokio::time::sleep(poll).await;
    }
}

async fn eval_probe(
    page: &Page,
    selector: &str,
    js: &str,
) -> Result<ProbeSnapshot, ActionabilityFailure> {
    let evaluated = page
        .evaluate(js)
        .await
        .map_err(|err| ActionabilityFailure::EvalError {
            selector: selector.to_owned(),
            message: err.to_string(),
        })?;
    let value: serde_json::Value =
        evaluated
            .into_value()
            .map_err(|err| ActionabilityFailure::EvalError {
                selector: selector.to_owned(),
                message: err.to_string(),
            })?;
    serde_json::from_value(value).map_err(|err| ActionabilityFailure::EvalError {
        selector: selector.to_owned(),
        message: err.to_string(),
    })
}

fn build_probe_js(selector: &str) -> String {
    let encoded_selector = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        r"(async () => {{
  const el = document.querySelector({encoded_selector});
  const emptyBox = {{ x: 0, y: 0, width: 0, height: 0 }};
  if (!el || !el.isConnected) {{
    return {{ found: false, connected: false, visible: false, enabled: false, pointer_events_enabled: false, box1: emptyBox, box2: emptyBox, hit_test_matches: false, center_x: 0, center_y: 0 }};
  }}
  el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
  const readBox = () => {{ const r = el.getBoundingClientRect(); return {{ x: r.x, y: r.y, width: r.width, height: r.height }}; }};
  const style = window.getComputedStyle(el);
  const visible = style.display !== 'none' && style.visibility !== 'hidden' && Number(style.opacity) > 0;
  const enabled = !el.disabled && el.getAttribute('aria-disabled') !== 'true';
  const pointerEvents = style.pointerEvents !== 'none';
  const box1 = readBox();
  await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  const box2 = readBox();
  const cx = box2.x + box2.width / 2;
  const cy = box2.y + box2.height / 2;
  const hit = document.elementFromPoint(cx, cy);
  const hitMatches = !!hit && (hit === el || el.contains(hit));
  return {{ found: true, connected: el.isConnected, visible, enabled, pointer_events_enabled: pointerEvents, box1, box2, hit_test_matches: hitMatches, center_x: cx, center_y: cy }};
}})()"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stable_probe() -> ProbeSnapshot {
        let box_rect = BoundingBox {
            x: 100.0,
            y: 200.0,
            width: 120.0,
            height: 40.0,
        };
        ProbeSnapshot {
            found: true,
            connected: true,
            visible: true,
            enabled: true,
            pointer_events_enabled: true,
            box1: box_rect,
            box2: box_rect,
            hit_test_matches: true,
            center_x: 160.0,
            center_y: 220.0,
        }
    }

    #[test]
    fn evaluates_all_four_actionability_stages() {
        assert_eq!(evaluate_probe("#ok", &stable_probe()), Ok((160.0, 220.0)));

        let mut missing = stable_probe();
        missing.connected = false;
        assert!(matches!(
            evaluate_probe("#missing", &missing),
            Err(ActionabilityFailure::NodeNotFound { .. })
        ));

        let mut disabled = stable_probe();
        disabled.enabled = false;
        assert!(matches!(
            evaluate_probe("#disabled", &disabled),
            Err(ActionabilityFailure::NotInteractable { .. })
        ));

        let mut moving = stable_probe();
        moving.box2.x += 12.0;
        assert!(matches!(
            evaluate_probe("#moving", &moving),
            Err(ActionabilityFailure::UnstableBoundingBox { .. })
        ));

        let mut obscured = stable_probe();
        obscured.hit_test_matches = false;
        assert!(matches!(
            evaluate_probe("#obscured", &obscured),
            Err(ActionabilityFailure::ObscuredByHitTest { .. })
        ));
    }
}
