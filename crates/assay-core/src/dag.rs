//! Built-in workflow DAG schemas and Kahn topological readiness resolution.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Built-in v0.1 workflow DAG schemas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkflowName {
    QaSmoke,
    QaPrRegression,
    QaExploratory,
}

impl WorkflowName {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::QaSmoke => "qa-smoke",
            Self::QaPrRegression => "qa-pr-regression",
            Self::QaExploratory => "qa-exploratory",
        }
    }
}

/// Declarative node in a workflow artifact dependency DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactNode {
    pub id: String,
    pub description: String,
    pub requires: Vec<String>,
}

/// Built-in or parsed workflow schema definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSchema {
    pub name: WorkflowName,
    pub artifacts: Vec<ArtifactNode>,
}

/// Resolved execution readiness for a workflow DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DagStatus {
    pub workflow: WorkflowName,
    pub ordered: Vec<String>,
    pub ready: Vec<String>,
    pub completed: Vec<String>,
    pub blocked: Vec<String>,
}

/// Errors emitted while validating or ordering a workflow DAG.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DagError {
    #[error("artifact `{artifact}` requires unknown dependency `{dependency}`")]
    UnknownDependency {
        artifact: String,
        dependency: String,
    },
    #[error("workflow DAG contains a dependency cycle involving: {nodes:?}")]
    CycleDetected { nodes: Vec<String> },
}

/// Returns one of the three built-in v0.1 workflow schemas.
#[must_use]
pub fn builtin_schema(name: WorkflowName) -> WorkflowSchema {
    match name {
        WorkflowName::QaSmoke => WorkflowSchema {
            name,
            artifacts: vec![
                ArtifactNode {
                    id: "stg-walk".to_owned(),
                    description: "Zero-LLM deterministic smoke walk over Tier-0 routes.".to_owned(),
                    requires: Vec::new(),
                },
                ArtifactNode {
                    id: "tier1-report".to_owned(),
                    description: "Tier-1 hard-fault summary from ledger.".to_owned(),
                    requires: vec!["stg-walk".to_owned()],
                },
            ],
        },
        WorkflowName::QaPrRegression => WorkflowSchema {
            name,
            artifacts: vec![
                ArtifactNode {
                    id: "impact".to_owned(),
                    description: "Static diff-to-surface impact map.".to_owned(),
                    requires: Vec::new(),
                },
                ArtifactNode {
                    id: "charter".to_owned(),
                    description: "Grey-box risk charter and Tier-2 predicates.".to_owned(),
                    requires: vec!["impact".to_owned()],
                },
                ArtifactNode {
                    id: "regress".to_owned(),
                    description: "Impacted regressions plus diff-targeted catching checks.".to_owned(),
                    requires: vec!["charter".to_owned()],
                },
                ArtifactNode {
                    id: "verify".to_owned(),
                    description: "Clean-room 3/3 Drone replay on newly caught leads.".to_owned(),
                    requires: vec!["regress".to_owned()],
                },
            ],
        },
        WorkflowName::QaExploratory => WorkflowSchema {
            name,
            artifacts: vec![
                ArtifactNode {
                    id: "impact".to_owned(),
                    description: "Static diff-to-surface impact map.".to_owned(),
                    requires: Vec::new(),
                },
                ArtifactNode {
                    id: "charter".to_owned(),
                    description: "Exploration sub-charters and Tier-A invariants.".to_owned(),
                    requires: vec!["impact".to_owned()],
                },
                ArtifactNode {
                    id: "explore".to_owned(),
                    description: "Bounded STG traversal emitting UNVERIFIED_LEAD records.".to_owned(),
                    requires: vec!["charter".to_owned()],
                },
                ArtifactNode {
                    id: "verify".to_owned(),
                    description: "Clean-room 3/3 Drone verification and path shrinking.".to_owned(),
                    requires: vec!["explore".to_owned()],
                },
                ArtifactNode {
                    id: "graduate".to_owned(),
                    description: "Standalone zero-LLM regression spec graduation.".to_owned(),
                    requires: vec!["verify".to_owned()],
                },
            ],
        },
    }
}

/// Validates and orders `schema` via Kahn's algorithm and partitions artifact readiness.
///
/// # Errors
///
/// Returns `DagError::UnknownDependency` when a `requires` edge names a missing node, or
/// `DagError::CycleDetected` when the dependency graph is not acyclic.
///
/// # Complexity
///
/// Worst-case time `O(V + E)` and auxiliary space `O(V + E)` over `V` artifacts and `E`
/// `requires` edges.
pub fn resolve_ready_artifacts(
    schema: &WorkflowSchema,
    completed: &BTreeSet<String>,
) -> Result<DagStatus, DagError> {
    let node_ids: BTreeSet<&str> = schema.artifacts.iter().map(|a| a.id.as_str()).collect();
    let mut indegree: BTreeMap<&str, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();

    for artifact in &schema.artifacts {
        indegree.entry(artifact.id.as_str()).or_insert(0);
        for dep in &artifact.requires {
            if !node_ids.contains(dep.as_str()) {
                return Err(DagError::UnknownDependency {
                    artifact: artifact.id.clone(),
                    dependency: dep.clone(),
                });
            }
            *indegree.entry(artifact.id.as_str()).or_insert(0) += 1;
            dependents
                .entry(dep.as_str())
                .or_default()
                .push(artifact.id.as_str());
        }
    }

    let ordered = kahn_sort(&indegree, &dependents)?;
    let mut ready = Vec::new();
    let mut done = Vec::new();
    let mut blocked = Vec::new();

    for artifact in &schema.artifacts {
        if completed.contains(&artifact.id) {
            done.push(artifact.id.clone());
            continue;
        }
        let all_deps_done = artifact.requires.iter().all(|dep| completed.contains(dep));
        if all_deps_done {
            ready.push(artifact.id.clone());
            continue;
        }
        blocked.push(artifact.id.clone());
    }

    Ok(DagStatus {
        workflow: schema.name,
        ordered,
        ready,
        completed: done,
        blocked,
    })
}

fn kahn_sort(
    initial_indegree: &BTreeMap<&str, usize>,
    dependents: &BTreeMap<&str, Vec<&str>>,
) -> Result<Vec<String>, DagError> {
    let mut indegree = initial_indegree.clone();
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter_map(|(&id, &deg)| (deg == 0).then_some(id))
        .collect();

    let mut ordered = Vec::with_capacity(indegree.len());
    while let Some(id) = queue.pop_front() {
        ordered.push(id.to_owned());
        let Some(children) = dependents.get(id) else {
            continue;
        };
        for &child in children {
            let Some(deg) = indegree.get_mut(child) else {
                continue;
            };
            *deg -= 1;
            if *deg == 0 {
                queue.push_back(child);
            }
        }
    }

    if ordered.len() != indegree.len() {
        let cycle_nodes: Vec<String> = indegree
            .into_iter()
            .filter_map(|(id, deg)| (deg > 0).then_some(id.to_owned()))
            .collect();
        return Err(DagError::CycleDetected { nodes: cycle_nodes });
    }
    Ok(ordered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_builtin_pr_regression_dag() -> Result<(), DagError> {
        let schema = builtin_schema(WorkflowName::QaPrRegression);
        let mut completed = BTreeSet::new();
        completed.insert("impact".to_owned());

        let status = resolve_ready_artifacts(&schema, &completed)?;
        assert_eq!(status.ordered, vec!["impact", "charter", "regress", "verify"]);
        assert_eq!(status.completed, vec!["impact"]);
        assert_eq!(status.ready, vec!["charter"]);
        assert_eq!(status.blocked, vec!["regress", "verify"]);
        Ok(())
    }

    #[test]
    fn rejects_cycle_and_unknown_dependency() {
        let cyclic = WorkflowSchema {
            name: WorkflowName::QaExploratory,
            artifacts: vec![
                ArtifactNode {
                    id: "a".to_owned(),
                    description: String::new(),
                    requires: vec!["b".to_owned()],
                },
                ArtifactNode {
                    id: "b".to_owned(),
                    description: String::new(),
                    requires: vec!["a".to_owned()],
                },
            ],
        };
        assert!(matches!(
            resolve_ready_artifacts(&cyclic, &BTreeSet::new()),
            Err(DagError::CycleDetected { .. })
        ));

        let missing = WorkflowSchema {
            name: WorkflowName::QaSmoke,
            artifacts: vec![ArtifactNode {
                id: "a".to_owned(),
                description: String::new(),
                requires: vec!["ghost".to_owned()],
            }],
        };
        assert_eq!(
            resolve_ready_artifacts(&missing, &BTreeSet::new()),
            Err(DagError::UnknownDependency {
                artifact: "a".to_owned(),
                dependency: "ghost".to_owned(),
            })
        );
    }
}
