//! Hybrid `StateId` normalization, cardinality bucketing, and frontier ranking.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{Affordance, CardinalityBucket, RawAffordance, StateId, StateNode, TransitionEdge};

/// Default per-route distinct state cap to contain state explosion.
pub const DEFAULT_MAX_STATES_PER_ROUTE: usize = 15;

/// Outcome of inserting a normalized `StateNode` into an `StgGraph`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertOutcome {
    Inserted,
    AlreadyPresent,
    RouteCapReached,
}

/// In-memory State Transition Graph (`STG`) tracking capped states per route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StgGraph {
    pub max_states_per_route: usize,
    pub states: BTreeMap<StateId, StateNode>,
    pub route_state_ids: BTreeMap<String, BTreeSet<StateId>>,
    pub edges: Vec<TransitionEdge>,
}

impl Default for StgGraph {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_STATES_PER_ROUTE)
    }
}

impl StgGraph {
    /// Creates an empty graph enforcing `max_states_per_route`.
    #[must_use]
    pub fn new(max_states_per_route: usize) -> Self {
        Self {
            max_states_per_route,
            states: BTreeMap::new(),
            route_state_ids: BTreeMap::new(),
            edges: Vec::new(),
        }
    }

    /// Inserts a state node unless already present or the route cap is reached.
    pub fn insert_state(&mut self, node: StateNode) -> InsertOutcome {
        if self.states.contains_key(&node.id) {
            return InsertOutcome::AlreadyPresent;
        }
        let route_set = self
            .route_state_ids
            .entry(node.normalized_route.clone())
            .or_default();
        if route_set.len() >= self.max_states_per_route {
            return InsertOutcome::RouteCapReached;
        }
        route_set.insert(node.id.clone());
        self.states.insert(node.id.clone(), node);
        InsertOutcome::Inserted
    }
}

/// Strips query strings and fragments and collapses dynamic UUID or numeric segments.
///
/// Time complexity: `O(S)` worst-case time and `O(S)` auxiliary space over route length `S`.
#[must_use]
pub fn normalize_route(raw_route: &str) -> String {
    let without_fragment = raw_route.split('#').next().unwrap_or("");
    let without_query = without_fragment.split('?').next().unwrap_or("");
    let trimmed = without_query.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_owned();
    }

    let mut normalized = Vec::new();
    for segment in trimmed.split('/') {
        if segment.is_empty() {
            continue;
        }
        if is_uuid(segment) || is_numeric_id(segment) {
            normalized.push(":id");
            continue;
        }
        normalized.push(segment);
    }

    if normalized.is_empty() {
        return "/".to_owned();
    }
    let mut out = String::new();
    for seg in normalized {
        out.push('/');
        out.push_str(seg);
    }
    out
}

/// Strips volatile UUIDs, ISO-8601 timestamps, currency literals, and long numeric IDs.
///
/// Time complexity: `O(S)` worst-case time and `O(S)` auxiliary space over input length `S`.
#[must_use]
pub fn strip_transient_tokens(input: &str) -> String {
    let mut out = Vec::new();
    for token in input.split_whitespace() {
        out.push(replace_token(token));
    }
    out.join(" ")
}

/// Normalizes affordances into `Zero | One | Many` cardinality buckets and computes a
/// deterministic `SHA-256` hybrid `StateId`.
///
/// # Complexity
///
/// Worst-case time `O(N log U + D log D)` and auxiliary space `O(U + D)`, where `N` is
/// `raw_affordances.len()`, `U <= N` is the number of distinct normalized control
/// templates, and `D` is `digest.len()`.
#[must_use]
pub fn normalize_and_hash_state(
    raw_route: &str,
    active_overlay: Option<&str>,
    raw_affordances: &[RawAffordance],
    digest: &BTreeMap<String, String>,
) -> StateNode {
    let normalized_route = normalize_route(raw_route);
    let normalized_overlay = active_overlay
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(strip_transient_tokens);

    let mut counts: BTreeMap<AffordanceKey, usize> = BTreeMap::new();
    for raw in raw_affordances {
        let key = AffordanceKey {
            role: raw.role.trim().to_ascii_lowercase(),
            label: strip_transient_tokens(raw.label.trim()),
            enabled: raw.enabled,
            selected_or_checked: raw.selected_or_checked,
            expanded: raw.expanded,
        };
        *counts.entry(key).or_insert(0) += 1;
    }

    let affordances: Vec<Affordance> = counts
        .into_iter()
        .map(|(key, count)| Affordance {
            role: key.role,
            label: key.label,
            enabled: key.enabled,
            selected_or_checked: key.selected_or_checked,
            expanded: key.expanded,
            cardinality: bucket_count(count),
        })
        .collect();

    let id = compute_state_id(
        &normalized_route,
        normalized_overlay.as_deref(),
        &affordances,
        digest,
    );

    StateNode {
        id,
        normalized_route,
        active_overlay: normalized_overlay,
        affordances,
        digest: digest.clone(),
    }
}

/// Ranks candidate frontier edges deterministically by `Novelty * PrImpactWeight`.
///
/// Uses integer basis-point arithmetic to guarantee total ordering without floating-point
/// `NaN` edge cases. Returns at most `limit` edges.
///
/// # Complexity
///
/// Worst-case time `O(E log E)` and auxiliary space `O(E)` over `E = edges.len()`.
#[must_use]
pub fn rank_frontier_edges<'a>(edges: &'a [TransitionEdge], limit: usize) -> Vec<&'a TransitionEdge> {
    if limit == 0 || edges.is_empty() {
        return Vec::new();
    }
    let mut ranked: Vec<(u128, &'a TransitionEdge)> = edges
        .iter()
        .map(|edge| (edge_score(edge), edge))
        .collect();

    ranked.sort_by(|(score_a, edge_a), (score_b, edge_b)| {
        score_b
            .cmp(score_a)
            .then_with(|| edge_a.control_id.cmp(&edge_b.control_id))
            .then_with(|| edge_a.input_class.cmp(&edge_b.input_class))
            .then_with(|| edge_a.from.cmp(&edge_b.from))
    });

    ranked.into_iter().take(limit).map(|(_, edge)| edge).collect()
}

fn edge_score(edge: &TransitionEdge) -> u128 {
    let novelty_bps = 10_000_u128 / (1_u128 + u128::from(edge.visit_count));
    novelty_bps * u128::from(edge.pr_impact_weight_bps)
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct AffordanceKey {
    role: String,
    label: String,
    enabled: bool,
    selected_or_checked: Option<bool>,
    expanded: Option<bool>,
}

const fn bucket_count(count: usize) -> CardinalityBucket {
    match count {
        0 => CardinalityBucket::Zero,
        1 => CardinalityBucket::One,
        _ => CardinalityBucket::Many,
    }
}

fn compute_state_id(
    normalized_route: &str,
    active_overlay: Option<&str>,
    affordances: &[Affordance],
    digest: &BTreeMap<String, String>,
) -> StateId {
    let mut hasher = Sha256::new();
    hasher.update(normalized_route.as_bytes());
    hasher.update(b"\n");
    hasher.update(active_overlay.unwrap_or("").as_bytes());
    hasher.update(b"\n");

    for affordance in affordances {
        let encoded = serde_json::to_vec(affordance).unwrap_or_default();
        hasher.update(encoded);
        hasher.update(b"\n");
    }

    for (key, value) in digest {
        hasher.update(key.as_bytes());
        hasher.update(b"=");
        hasher.update(value.as_bytes());
        hasher.update(b"\n");
    }

    StateId(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn replace_token(token: &str) -> &str {
    let cleaned = token.trim_matches(|c: char| matches!(c, ',' | ';' | ')' | '(' | '[' | ']'));
    if is_uuid(cleaned) {
        return "<UUID>";
    }
    if is_iso_timestamp(cleaned) {
        return "<TIMESTAMP>";
    }
    if is_currency(cleaned) {
        return "<AMOUNT>";
    }
    if is_numeric_id(cleaned) {
        return "<ID>";
    }
    token
}

fn is_uuid(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(idx, &b)| {
        if matches!(idx, 8 | 13 | 18 | 23) {
            return b == b'-';
        }
        b.is_ascii_hexdigit()
    })
}

fn is_iso_timestamp(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 10 {
        return false;
    }
    let valid_date = bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    if !valid_date {
        return false;
    }
    bytes.len() == 10 || bytes[10] == b'T' || bytes[10] == b't'
}

fn is_currency(s: &str) -> bool {
    let stripped = s
        .strip_prefix("R$")
        .or_else(|| s.strip_prefix('$'))
        .or_else(|| s.strip_prefix('€'))
        .or_else(|| s.strip_prefix('£'));
    let Some(rest) = stripped else {
        return false;
    };
    !rest.is_empty()
        && rest.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && rest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
}

fn is_numeric_id(s: &str) -> bool {
    let candidate = s.strip_prefix('#').unwrap_or(s);
    candidate.len() >= 4 && candidate.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn btn(label: &str) -> RawAffordance {
        RawAffordance {
            role: "button".to_owned(),
            label: label.to_owned(),
            enabled: true,
            selected_or_checked: None,
            expanded: None,
        }
    }

    #[test]
    fn transient_tokens_hash_to_same_state_id() {
        let digest = BTreeMap::new();
        let a = normalize_and_hash_state(
            "/orders/550e8400-e29b-41d4-a716-446655440000?tab=details",
            None,
            &[btn("Total $129.99 on 2026-12-25T10:15:00Z #984312")],
            &digest,
        );
        let b = normalize_and_hash_state(
            "/orders/123456?tab=summary",
            None,
            &[btn("Total $45.00 on 2026-01-01T00:00:00Z #112233")],
            &digest,
        );
        assert_eq!(a.normalized_route, "/orders/:id");
        assert_eq!(a.id, b.id);
    }

    #[test]
    fn cardinality_buckets_collapse_repeated_rows_to_many() {
        let digest = BTreeMap::new();
        let two_rows = normalize_and_hash_state(
            "/cart",
            None,
            &[btn("Remove item"), btn("Remove item")],
            &digest,
        );
        let five_rows = normalize_and_hash_state(
            "/cart",
            None,
            &[
                btn("Remove item"),
                btn("Remove item"),
                btn("Remove item"),
                btn("Remove item"),
                btn("Remove item"),
            ],
            &digest,
        );
        assert_eq!(two_rows.affordances.len(), 1);
        assert_eq!(two_rows.affordances[0].cardinality, CardinalityBucket::Many);
        assert_eq!(two_rows.id, five_rows.id);
    }

    #[test]
    fn grey_box_digest_separates_aliased_screens() {
        let mut guest = BTreeMap::new();
        guest.insert("auth_role".to_owned(), "guest".to_owned());
        let mut admin = BTreeMap::new();
        admin.insert("auth_role".to_owned(), "org_admin".to_owned());

        let node_a = normalize_and_hash_state("/dashboard", None, &[btn("Save")], &guest);
        let node_b = normalize_and_hash_state("/dashboard", None, &[btn("Save")], &admin);
        assert_ne!(node_a.id, node_b.id);
    }

    #[test]
    fn graph_enforces_per_route_state_cap() {
        let mut graph = StgGraph::new(2);
        let make = |flag: &str| {
            let mut digest = BTreeMap::new();
            digest.insert("flag".to_owned(), flag.to_owned());
            normalize_and_hash_state("/checkout", None, &[btn("Pay")], &digest)
        };
        let n1 = make("a");
        let n1_dup = make("a");
        let n2 = make("b");
        let n3 = make("c");

        assert_eq!(graph.insert_state(n1), InsertOutcome::Inserted);
        assert_eq!(graph.insert_state(n1_dup), InsertOutcome::AlreadyPresent);
        assert_eq!(graph.insert_state(n2), InsertOutcome::Inserted);
        assert_eq!(graph.insert_state(n3), InsertOutcome::RouteCapReached);
    }

    #[test]
    fn frontier_ranker_prefers_unvisited_high_impact_edges() {
        let from = StateId("s0".to_owned());
        let edges = vec![
            TransitionEdge {
                from: from.clone(),
                to: None,
                control_id: "low_visited".to_owned(),
                input_class: "click".to_owned(),
                guard: None,
                visit_count: 3,
                pr_impact_weight_bps: 5_000,
            },
            TransitionEdge {
                from: from.clone(),
                to: None,
                control_id: "high_novel".to_owned(),
                input_class: "click".to_owned(),
                guard: None,
                visit_count: 0,
                pr_impact_weight_bps: 12_000,
            },
            TransitionEdge {
                from,
                to: None,
                control_id: "medium_novel".to_owned(),
                input_class: "click".to_owned(),
                guard: None,
                visit_count: 1,
                pr_impact_weight_bps: 10_000,
            },
        ];

        let ranked = rank_frontier_edges(&edges, 2);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].control_id, "high_novel");
        assert_eq!(ranked[1].control_id, "medium_novel");
    }
}
