//! Grey-box diff-to-surface static impact analysis (`git diff`, `AST`, `OpenAPI`, globs).

pub mod ts_ast;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_PREVIEW_ITEMS: usize = 8;

/// Surface symbols extracted from a single modified source file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSurface {
    pub routes: Vec<String>,
    pub controls: Vec<String>,
}

/// Errors emitted while computing repository diff-to-surface impact.
#[derive(Debug, Error)]
pub enum ImpactError {
    #[error("git command failed: {0}")]
    Git(String),
    #[error("filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("YAML parse error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("AST analysis error in `{file}`: {reason}")]
    Ast { file: String, reason: String },
}

/// Narrow extension seam allowing `tree-sitter-typescript` or pure-Rust `oxc_parser`.
pub trait ImpactAnalyzer {
    /// Returns `true` when this analyzer supports files with extension `ext` (without dot).
    fn supports_extension(&self, ext: &str) -> bool;

    /// Extracts impacted UI routes and interactive controls from `source`.
    ///
    /// # Errors
    ///
    /// Returns `ImpactError::Ast` if parsing `source` fails.
    fn analyze_source(&self, rel_path: &str, source: &str) -> Result<SourceSurface, ImpactError>;
}

/// Declarative backend-to-route mapping rule loaded from `assay/config.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteGlobRule {
    pub pattern: String,
    #[serde(default)]
    pub routes: Vec<String>,
    #[serde(default)]
    pub tests: Vec<String>,
}

/// Optional `impact:` section inside `assay/config.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactConfig {
    #[serde(default)]
    pub route_globs: Vec<RouteGlobRule>,
}

#[derive(Deserialize, Default)]
struct PartialConfig {
    #[serde(default)]
    impact: ImpactConfig,
}

/// Summary of endpoint and schema changes detected across an `OpenAPI` diff.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenApiDiffSummary {
    pub changed_endpoints: Vec<String>,
    pub changed_schemas: Vec<String>,
}

/// Compact impact report kept strictly under the `400`-token stdout budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactReport {
    pub base_ref: String,
    pub changed_files_count: usize,
    pub impacted_routes: Vec<String>,
    pub impacted_controls: Vec<String>,
    pub changed_api_endpoints: Vec<String>,
    pub impacted_tests: Vec<String>,
    pub elapsed_ms: u64,
    pub truncated: bool,
}

/// Matches `path` against a glob `pattern` supporting `*`, `**`, and `?`.
///
/// Time complexity: `O(P * S)` worst-case time and `O(S)` auxiliary space over
/// pattern byte length `P` and path byte length `S`.
#[must_use]
pub fn glob_matches(pattern: &str, path: &str) -> bool {
    let pat: Vec<char> = pattern.replace('\\', "/").chars().collect();
    let txt: Vec<char> = path.replace('\\', "/").chars().collect();
    let mut prev = vec![false; txt.len() + 1];
    prev[0] = true;

    let mut pi = 0usize;
    while pi < pat.len() {
        let mut curr = vec![false; txt.len() + 1];
        if pat[pi] == '*' && pi + 1 < pat.len() && pat[pi + 1] == '*' {
            curr[0] = prev[0];
            for ti in 1..=txt.len() {
                curr[ti] = prev[ti] || curr[ti - 1];
            }
            pi += 2;
            prev = curr;
            continue;
        }
        if pat[pi] == '*' {
            curr[0] = prev[0];
            for ti in 1..=txt.len() {
                curr[ti] = prev[ti] || (curr[ti - 1] && txt[ti - 1] != '/');
            }
            pi += 1;
            prev = curr;
            continue;
        }
        for ti in 1..=txt.len() {
            let matches_char = pat[pi] == '?' && txt[ti - 1] != '/' || pat[pi] == txt[ti - 1];
            curr[ti] = prev[ti - 1] && matches_char;
        }
        pi += 1;
        prev = curr;
    }

    prev[txt.len()]
}

/// Computes changed `OpenAPI` `paths` endpoints and `components.schemas` keys.
#[must_use]
pub fn diff_openapi_specs(base_raw: Option<&str>, head_raw: &str) -> OpenApiDiffSummary {
    let base_val: Option<serde_yaml::Value> = base_raw.and_then(|s| serde_yaml::from_str(s).ok());
    let head_val: Option<serde_yaml::Value> = serde_yaml::from_str(head_raw).ok();

    let changed_endpoints = diff_mapping_keys(
        base_val.as_ref().and_then(|v| v.get("paths")),
        head_val.as_ref().and_then(|v| v.get("paths")),
    );
    let base_schemas = base_val
        .as_ref()
        .and_then(|v| v.get("components"))
        .and_then(|c| c.get("schemas"));
    let head_schemas = head_val
        .as_ref()
        .and_then(|v| v.get("components"))
        .and_then(|c| c.get("schemas"));
    let changed_schemas = diff_mapping_keys(base_schemas, head_schemas);

    OpenApiDiffSummary {
        changed_endpoints,
        changed_schemas,
    }
}

fn diff_mapping_keys(
    base: Option<&serde_yaml::Value>,
    head: Option<&serde_yaml::Value>,
) -> Vec<String> {
    let base_map = base.and_then(serde_yaml::Value::as_mapping);
    let head_map = head.and_then(serde_yaml::Value::as_mapping);
    let mut keys = BTreeSet::new();
    if let Some(m) = base_map {
        for k in m.keys().filter_map(serde_yaml::Value::as_str) {
            keys.insert(k.to_owned());
        }
    }
    if let Some(m) = head_map {
        for k in m.keys().filter_map(serde_yaml::Value::as_str) {
            keys.insert(k.to_owned());
        }
    }

    let mut changed = Vec::new();
    for key in keys {
        let yaml_key = serde_yaml::Value::String(key.clone());
        let b_entry = base_map.and_then(|m| m.get(&yaml_key));
        let h_entry = head_map.and_then(|m| m.get(&yaml_key));
        if b_entry != h_entry {
            changed.push(key);
        }
    }
    changed
}

/// Computes diff-to-surface impact for `root` relative to `base_ref`.
///
/// # Errors
///
/// Returns `ImpactError` when `git diff` fails, reading `assay/config.yaml` fails,
/// or source AST analysis fails.
pub fn analyze_repository_impact(
    root: &Path,
    base_ref: &str,
    analyzer: &dyn ImpactAnalyzer,
) -> Result<ImpactReport, ImpactError> {
    let start = Instant::now();
    let changed_files = collect_changed_files(root, base_ref)?;
    let impact_cfg = load_impact_config(root)?;

    let mut routes = BTreeSet::new();
    let mut controls = BTreeSet::new();
    let mut api_endpoints = BTreeSet::new();
    let mut explicit_tests = BTreeSet::new();
    let mut modified_stems = BTreeSet::new();

    for rel in &changed_files {
        collect_rule_matches(rel, &impact_cfg, &mut routes, &mut explicit_tests);
        if let Some(stem) = file_stem_token(rel) {
            modified_stems.insert(stem);
        }
        analyze_changed_file(
            root,
            base_ref,
            rel,
            analyzer,
            &mut routes,
            &mut controls,
            &mut api_endpoints,
        )?;
    }

    let selected_tests = select_impacted_tests(
        root,
        &changed_files,
        &explicit_tests,
        &routes,
        &controls,
        &api_endpoints,
        &modified_stems,
    )?;

    let (impacted_routes, t1) = cap_set(routes);
    let (impacted_controls, t2) = cap_set(controls);
    let (changed_api_endpoints, t3) = cap_set(api_endpoints);
    let (impacted_tests, t4) = cap_set(selected_tests);
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(ImpactReport {
        base_ref: base_ref.to_owned(),
        changed_files_count: changed_files.len(),
        impacted_routes,
        impacted_controls,
        changed_api_endpoints,
        impacted_tests,
        elapsed_ms,
        truncated: t1 || t2 || t3 || t4,
    })
}

fn collect_changed_files(root: &Path, base_ref: &str) -> Result<Vec<String>, ImpactError> {
    let mut set = BTreeSet::new();
    run_git_lines(root, &["diff", "--name-only", base_ref], &mut set)?;
    run_git_lines(root, &["diff", "--cached", "--name-only"], &mut set)?;
    Ok(set.into_iter().collect())
}

fn run_git_lines(root: &Path, args: &[&str], out: &mut BTreeSet<String>) -> Result<(), ImpactError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|err| ImpactError::Git(err.to_string()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ImpactError::Git(stderr.trim().to_owned()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let normalized = line.trim().replace('\\', "/");
        if !normalized.is_empty() {
            out.insert(normalized);
        }
    }
    Ok(())
}

fn load_impact_config(root: &Path) -> Result<ImpactConfig, ImpactError> {
    let cfg_path = root.join("assay/config.yaml");
    if !cfg_path.exists() {
        return Ok(ImpactConfig::default());
    }
    let raw = fs::read_to_string(cfg_path)?;
    let parsed: PartialConfig = serde_yaml::from_str(&raw)?;
    Ok(parsed.impact)
}

fn collect_rule_matches(
    rel: &str,
    cfg: &ImpactConfig,
    routes: &mut BTreeSet<String>,
    explicit_tests: &mut BTreeSet<String>,
) {
    for rule in &cfg.route_globs {
        if !glob_matches(&rule.pattern, rel) {
            continue;
        }
        for route in &rule.routes {
            routes.insert(route.clone());
        }
        for test in &rule.tests {
            explicit_tests.insert(test.replace('\\', "/"));
        }
    }
}

fn analyze_changed_file(
    root: &Path,
    base_ref: &str,
    rel: &str,
    analyzer: &dyn ImpactAnalyzer,
    routes: &mut BTreeSet<String>,
    controls: &mut BTreeSet<String>,
    api_endpoints: &mut BTreeSet<String>,
) -> Result<(), ImpactError> {
    let full = root.join(rel);
    if !full.is_file() {
        return Ok(());
    }
    let ext = full
        .extension()
        .and_then(|e| e.to_str())
        .map_or_default(str::to_ascii_lowercase);

    if analyzer.supports_extension(&ext) {
        let src = fs::read_to_string(&full)?;
        let surface = analyzer.analyze_source(rel, &src)?;
        routes.extend(surface.routes);
        controls.extend(surface.controls);
    }

    if is_openapi_file(rel) {
        let head_raw = fs::read_to_string(&full)?;
        let base_raw = read_git_file_at(root, base_ref, rel);
        let diff = diff_openapi_specs(base_raw.as_deref(), &head_raw);
        api_endpoints.extend(diff.changed_endpoints);
        api_endpoints.extend(diff.changed_schemas);
    }
    Ok(())
}

fn read_git_file_at(root: &Path, rev: &str, rel_path: &str) -> Option<String> {
    let spec = format!("{rev}:{rel_path}");
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["show", &spec])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn select_impacted_tests(
    root: &Path,
    changed_files: &[String],
    explicit_tests: &BTreeSet<String>,
    routes: &BTreeSet<String>,
    controls: &BTreeSet<String>,
    api_endpoints: &BTreeSet<String>,
    modified_stems: &BTreeSet<String>,
) -> Result<BTreeSet<String>, ImpactError> {
    let mut selected = explicit_tests.clone();
    for changed in changed_files {
        if changed.starts_with("tests/regression/") {
            selected.insert(changed.clone());
        }
    }

    let reg_dir = root.join("tests/regression");
    if !reg_dir.is_dir() {
        return Ok(selected);
    }

    let mut test_files = Vec::new();
    collect_files_recursive(&reg_dir, &mut test_files)?;
    for path in test_files {
        let Ok(rel_path) = path.strip_prefix(root) else {
            continue;
        };
        let rel = rel_path.to_string_lossy().replace('\\', "/");
        if selected.contains(&rel) {
            continue;
        }
        let body = fs::read_to_string(&path)?;
        let hit_route = routes.iter().any(|r| r != "/" && body.contains(r));
        let hit_ctrl = controls.iter().any(|c| body.contains(c));
        let hit_api = api_endpoints.iter().any(|a| body.contains(a));
        let hit_stem = modified_stems.iter().any(|s| s.len() >= 4 && body.contains(s));
        if hit_route || hit_ctrl || hit_api || hit_stem {
            selected.insert(rel);
        }
    }
    Ok(selected)
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), ImpactError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, out)?;
            continue;
        }
        if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn is_openapi_file(rel: &str) -> bool {
    let is_spec_ext = Path::new(rel).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("yaml")
            || ext.eq_ignore_ascii_case("yml")
            || ext.eq_ignore_ascii_case("json")
    });
    let lower = rel.to_ascii_lowercase();
    is_spec_ext && (lower.contains("openapi") || lower.contains("swagger"))
}

fn file_stem_token(rel: &str) -> Option<String> {
    let stem = Path::new(rel).file_stem()?.to_str()?;
    let lower = stem.to_ascii_lowercase();
    if matches!(lower.as_str(), "page" | "index" | "layout" | "route" | "mod" | "main" | "lib") {
        return None;
    }
    Some(lower)
}

fn cap_set(set: BTreeSet<String>) -> (Vec<String>, bool) {
    let truncated = set.len() > MAX_PREVIEW_ITEMS;
    let items: Vec<String> = set.into_iter().take(MAX_PREVIEW_ITEMS).collect();
    (items, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matcher_supports_single_double_and_question_wildcards() {
        assert!(glob_matches("backend/payments/**", "backend/payments/a/charge.rs"));
        assert!(glob_matches("src/*/page.tsx", "src/checkout/page.tsx"));
        assert!(!glob_matches("src/*/page.tsx", "src/a/b/page.tsx"));
        assert!(glob_matches("tests/?.spec.ts", "tests/a.spec.ts"));
        assert!(!glob_matches("backend/payments/**", "backend/profile/user.rs"));
    }

    #[test]
    fn openapi_diff_reports_only_changed_endpoints_and_schemas() {
        let base = "paths:\n  /api/checkout:\n    post:\n      summary: old\n  /api/profile:\n    get:\n      summary: same\ncomponents:\n  schemas:\n    Order:\n      type: object\n";
        let head = "paths:\n  /api/checkout:\n    post:\n      summary: updated\n  /api/profile:\n    get:\n      summary: same\ncomponents:\n  schemas:\n    Order:\n      type: object\n      required: [total]\n";
        let diff = diff_openapi_specs(Some(base), head);
        assert_eq!(diff.changed_endpoints, vec!["/api/checkout"]);
        assert_eq!(diff.changed_schemas, vec!["Order"]);
    }
}
