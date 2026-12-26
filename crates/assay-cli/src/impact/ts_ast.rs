//! `tree-sitter-typescript` AST analyzer behind the `ImpactAnalyzer` seam.

use std::collections::BTreeSet;

use assay_core::verify::AntiMaskingViolation;
use tree_sitter::{Node, Parser, TreeCursor};

use crate::impact::{ImpactAnalyzer, ImpactError, SourceSurface};

const INTERACTIVE_TAGS: &[&str] = &[
    "button",
    "input",
    "select",
    "textarea",
    "form",
    "a",
    "Link",
    "Route",
    "Dialog",
    "Modal",
];

const CONTROL_ATTRS: &[&str] = &["data-testid", "id", "name", "aria-label"];

const ROUTE_ATTRS: &[&str] = &["href", "path"];

/// `tree-sitter-typescript` analyzer extracting routes, JSX controls, and AST skip markers.
#[derive(Debug, Default, Clone, Copy)]
pub struct TreeSitterTsAnalyzer;

impl ImpactAnalyzer for TreeSitterTsAnalyzer {
    fn supports_extension(&self, ext: &str) -> bool {
        matches!(ext, "ts" | "tsx" | "js" | "jsx" | "mts" | "cts")
    }

    fn analyze_source(&self, rel_path: &str, source: &str) -> Result<SourceSurface, ImpactError> {
        let mut parser = build_parser(rel_path)?;
        let tree = parser
            .parse(source, None)
            .ok_or_else(|| ImpactError::Ast {
                file: rel_path.to_owned(),
                reason: "tree-sitter returned no parse tree".to_owned(),
            })?;

        let mut routes = BTreeSet::new();
        if let Some(file_route) = derive_file_route(rel_path) {
            routes.insert(file_route);
        }
        let mut controls = BTreeSet::new();
        walk_surface(&mut tree.walk(), source.as_bytes(), &mut routes, &mut controls);

        Ok(SourceSurface {
            routes: routes.into_iter().collect(),
            controls: controls.into_iter().collect(),
        })
    }
}

/// Detects `AST`-level `.skip`, `.fixme`, `xit`, and `xtest` calls in TS/JS test files.
#[must_use]
pub fn detect_ts_ast_skip_markers(rel_path: &str, source: &str) -> Vec<AntiMaskingViolation> {
    let Ok(mut parser) = build_parser(rel_path) else {
        return Vec::new();
    };
    let Some(tree) = parser.parse(source, None) else {
        return Vec::new();
    };

    let mut violations = Vec::new();
    walk_skip_calls(&mut tree.walk(), source.as_bytes(), rel_path, &mut violations);
    violations
}

fn build_parser(rel_path: &str) -> Result<Parser, ImpactError> {
    let mut parser = Parser::new();
    let use_tsx = std::path::Path::new(rel_path).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("tsx")
            || ext.eq_ignore_ascii_case("jsx")
            || ext.eq_ignore_ascii_case("js")
    });
    let language = if use_tsx {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    } else {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    };
    parser
        .set_language(&language)
        .map_err(|err| ImpactError::Ast {
            file: rel_path.to_owned(),
            reason: err.to_string(),
        })?;
    Ok(parser)
}

fn walk_surface(
    cursor: &mut TreeCursor<'_>,
    src: &[u8],
    routes: &mut BTreeSet<String>,
    controls: &mut BTreeSet<String>,
) {
    loop {
        let node = cursor.node();
        match node.kind() {
            "jsx_opening_element" | "jsx_self_closing_element" => {
                extract_jsx_element(node, src, routes, controls);
            }
            "call_expression" => extract_route_call(node, src, routes),
            _ => {}
        }

        if cursor.goto_first_child() {
            walk_surface(cursor, src, routes, controls);
            cursor.goto_parent();
        }
        if !cursor.goto_next_sibling() {
            break;
        }
    }
}

fn extract_jsx_element(
    node: Node<'_>,
    src: &[u8],
    routes: &mut BTreeSet<String>,
    controls: &mut BTreeSet<String>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let tag_name = node_text(name_node, src);
    let is_interactive = INTERACTIVE_TAGS.contains(&tag_name);

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() != "jsx_attribute" {
            continue;
        }
        let Some((attr, val)) = parse_jsx_attribute(child, src) else {
            continue;
        };
        if is_interactive && CONTROL_ATTRS.iter().any(|a| *a == attr) && !val.is_empty() {
            controls.insert(val.clone());
        }
        if ROUTE_ATTRS.iter().any(|a| *a == attr) && val.starts_with('/') {
            routes.insert(val);
        }
    }
}

fn parse_jsx_attribute(node: Node<'_>, src: &[u8]) -> Option<(String, String)> {
    let mut cursor = node.walk();
    let mut name: Option<String> = None;
    let mut value: Option<String> = None;
    for child in node.children(&mut cursor) {
        if child.kind() == "property_identifier" && name.is_none() {
            name = Some(node_text(child, src).to_owned());
            continue;
        }
        if child.kind() == "string" {
            let raw = node_text(child, src);
            value = Some(raw.trim_matches(|c| c == '"' || c == '\'').to_owned());
        }
    }
    Some((name?, value?))
}

fn extract_route_call(node: Node<'_>, src: &[u8], routes: &mut BTreeSet<String>) {
    let Some(func) = node.child_by_field_name("function") else {
        return;
    };
    let callee = node_text(func, src);
    if !matches!(callee, "router.push" | "router.replace" | "navigate") {
        return;
    }
    let Some(args) = node.child_by_field_name("arguments") else {
        return;
    };
    let mut cursor = args.walk();
    for arg in args.named_children(&mut cursor) {
        if arg.kind() != "string" {
            continue;
        }
        let lit = node_text(arg, src).trim_matches(|c| c == '"' || c == '\'');
        if lit.starts_with('/') {
            routes.insert(lit.to_owned());
        }
        break;
    }
}

fn walk_skip_calls(
    cursor: &mut TreeCursor<'_>,
    src: &[u8],
    rel_path: &str,
    violations: &mut Vec<AntiMaskingViolation>,
) {
    loop {
        let node = cursor.node();
        if node.kind() == "call_expression"
            && let Some(func) = node.child_by_field_name("function")
        {
            let callee = node_text(func, src);
            let is_skip = callee.rsplit('.').next().is_some_and(|seg| {
                seg != callee && matches!(seg, "skip" | "fixme")
            }) || matches!(callee, "xit" | "xtest");
            if is_skip {
                let line = node.start_position().row + 1;
                violations.push(AntiMaskingViolation {
                    file_path: rel_path.to_owned(),
                    reason: format!("Line {line}: AST detected disabled test call `{callee}`"),
                });
            }
        }

        if cursor.goto_first_child() {
            walk_skip_calls(cursor, src, rel_path, violations);
            cursor.goto_parent();
        }
        if !cursor.goto_next_sibling() {
            break;
        }
    }
}

fn derive_file_route(rel_path: &str) -> Option<String> {
    let normalized = rel_path.replace('\\', "/");
    for prefix in ["src/app/", "app/"] {
        if let Some(rest) = normalized.strip_prefix(prefix)
            && let Some(route_part) = rest.strip_suffix("/page.tsx")
                .or_else(|| rest.strip_suffix("/page.ts"))
                .or_else(|| rest.strip_suffix("/page.jsx"))
        {
            return Some(format!("/{route_part}"));
        }
        if let Some(rest) = normalized.strip_prefix(prefix)
            && matches!(rest, "page.tsx" | "page.ts" | "page.jsx")
        {
            return Some("/".to_owned());
        }
    }

    for prefix in ["src/pages/", "pages/"] {
        if let Some(rest) = normalized.strip_prefix(prefix) {
            let stripped = rest
                .strip_suffix(".tsx")
                .or_else(|| rest.strip_suffix(".ts"))
                .or_else(|| rest.strip_suffix(".jsx"))?;
            let clean = stripped.strip_suffix("/index").unwrap_or(stripped);
            return Some(if clean == "index" {
                "/".to_owned()
            } else {
                format!("/{clean}")
            });
        }
    }
    None
}

fn node_text<'a>(node: Node<'_>, src: &'a [u8]) -> &'a str {
    node.utf8_text(src).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_nextjs_routes_controls_and_navigation_calls() -> Result<(), ImpactError> {
        let src = r#"
export default function CheckoutPage() {
  return (
    <form name="checkout-form">
      <input data-testid="promo-code" placeholder="Promo" />
      <button data-testid="pay-now" onClick={() => router.push('/receipt')}>Pay</button>
      <a href="/terms">Terms</a>
    </form>
  );
}
"#;
        let analyzer = TreeSitterTsAnalyzer;
        let surface = analyzer.analyze_source("src/app/checkout/page.tsx", src)?;
        assert!(surface.routes.contains(&"/checkout".to_owned()));
        assert!(surface.routes.contains(&"/receipt".to_owned()));
        assert!(surface.routes.contains(&"/terms".to_owned()));
        assert!(surface.controls.contains(&"pay-now".to_owned()));
        assert!(surface.controls.contains(&"promo-code".to_owned()));
        assert!(surface.controls.contains(&"checkout-form".to_owned()));
        Ok(())
    }

    #[test]
    fn ast_detects_skip_and_fixme_calls() {
        let src = "test.skip('a', () => {});\nit.fixme('b', () => {});\nxit('c', () => {});\n";
        let found = detect_ts_ast_skip_markers("tests/regression/pay.spec.ts", src);
        assert_eq!(found.len(), 3);
    }
}
