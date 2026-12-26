//! Canonical `.agents/skills/` installer with POSIX symlink and Windows copy fallback.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Marker file written inside managed fallback copies so `assay update` only touches
/// directories owned by `assay`.
pub const MANAGED_MARKER_FILE: &str = ".assay-managed.json";

/// Built-in canonical skill asset bundled directly into the `assay` binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinSkill {
    pub name: &'static str,
    pub content: &'static str,
}

/// Core profile embedded skills (5 workflows plus router).
pub const BUILTIN_SKILLS: &[BuiltinSkill] = &[
    BuiltinSkill {
        name: "assay",
        content: include_str!("../../../../skills/assay/SKILL.md"),
    },
    BuiltinSkill {
        name: "assay-charter",
        content: include_str!("../../../../skills/assay-charter/SKILL.md"),
    },
    BuiltinSkill {
        name: "assay-smoke",
        content: include_str!("../../../../skills/assay-smoke/SKILL.md"),
    },
    BuiltinSkill {
        name: "assay-regress",
        content: include_str!("../../../../skills/assay-regress/SKILL.md"),
    },
    BuiltinSkill {
        name: "assay-explore",
        content: include_str!("../../../../skills/assay-explore/SKILL.md"),
    },
    BuiltinSkill {
        name: "assay-verify",
        content: include_str!("../../../../skills/assay-verify/SKILL.md"),
    },
];

/// Default declarative `assay/config.yaml` written on initial `assay init`.
pub const DEFAULT_CONFIG_YAML: &str = "\
schema: qa-pr-regression
graduation:
  format: playwright-ts
  outputDir: tests/generated
sandbox:
  baseUrl: http://127.0.0.1:3000
  resetCommand: echo configure-sandbox-reset
  healthUrl: http://127.0.0.1:3000/health
  resetTimeoutMs: 5000
";

/// Installation scope matching `OpenSpec` 2.x conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallScope {
    Project,
    Global,
}

/// Supported coding-agent skill discovery targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetTool {
    Claude,
    Codex,
    Opencode,
    Cursor,
    Gemini,
    GithubCopilot,
    Agents,
}

impl TargetTool {
    /// Parses a comma-separated `--tools` value into unique `TargetTool` values.
    ///
    /// # Errors
    ///
    /// Returns `InstallError::UnknownTool` if any token is unrecognized.
    pub fn parse_list(csv: &str) -> Result<Vec<Self>, InstallError> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for raw in csv.split(',') {
            let token = raw.trim().to_ascii_lowercase();
            if token.is_empty() {
                continue;
            }
            let tool = match token.as_str() {
                "claude" => Self::Claude,
                "codex" => Self::Codex,
                "opencode" => Self::Opencode,
                "cursor" => Self::Cursor,
                "gemini" => Self::Gemini,
                "github-copilot" => Self::GithubCopilot,
                "agents" => Self::Agents,
                other => return Err(InstallError::UnknownTool(other.to_owned())),
            };
            if seen.insert(tool) {
                out.push(tool);
            }
        }
        Ok(out)
    }

    /// Relative skills directory for tools needing links from `.agents/skills/`.
    ///
    /// Returns `None` for `Codex` and `Agents`, which read `.agents/skills/` natively.
    #[must_use]
    pub const fn skills_dir(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some(".claude/skills"),
            Self::Opencode => Some(".opencode/skills"),
            Self::Cursor => Some(".cursor/skills"),
            Self::Gemini => Some(".gemini/skills"),
            Self::GithubCopilot => Some(".github/skills"),
            Self::Codex | Self::Agents => None,
        }
    }
}

/// Mechanism used to expose a canonical skill directory to a tool discovery path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkMode {
    NativeDirect,
    Symlink,
    ManagedCopyFallback,
}

/// Errors produced by `SkillLinker` implementations.
#[derive(Debug, Error)]
pub enum LinkError {
    #[cfg_attr(unix, allow(dead_code))]
    #[error("symlink creation unsupported on this platform or target")]
    SymlinkUnsupported,
    #[error("permission denied creating symlink: {0}")]
    PermissionDenied(String),
    #[error("filesystem I/O error: {0}")]
    Io(#[from] io::Error),
}

/// Strategy abstraction separating symlink creation from managed-copy fallback.
pub trait SkillLinker {
    /// Exposes `canonical_dir` at `target_dir` and reports the mechanism used.
    ///
    /// # Errors
    ///
    /// Returns `LinkError` when linking fails without an applicable fallback.
    fn link_skill_dir(&self, canonical_dir: &Path, target_dir: &Path) -> Result<LinkMode, LinkError>;
}

/// Primary linker that creates directory symlinks on Unix platforms.
#[derive(Debug, Default, Clone, Copy)]
pub struct PosixSymlinkLinker;

impl SkillLinker for PosixSymlinkLinker {
    fn link_skill_dir(&self, canonical_dir: &Path, target_dir: &Path) -> Result<LinkMode, LinkError> {
        #[cfg(unix)]
        {
            if let Some(parent) = target_dir.parent() {
                fs::create_dir_all(parent)?;
            }
            remove_existing_target(target_dir)?;
            let relative = relative_path_from(target_dir.parent().unwrap_or(target_dir), canonical_dir);
            match std::os::unix::fs::symlink(&relative, target_dir) {
                Ok(()) => Ok(LinkMode::Symlink),
                Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                    Err(LinkError::PermissionDenied(err.to_string()))
                }
                Err(err) => Err(LinkError::Io(err)),
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (canonical_dir, target_dir);
            Err(LinkError::SymlinkUnsupported)
        }
    }
}

/// Fallback linker replicating Windows managed copies when symlink privileges are absent.
#[derive(Debug, Default, Clone, Copy)]
pub struct ManagedCopyLinker;

#[derive(Debug, Serialize, Deserialize)]
struct ManagedMarker {
    managed_by: String,
    version: String,
}

impl SkillLinker for ManagedCopyLinker {
    fn link_skill_dir(&self, canonical_dir: &Path, target_dir: &Path) -> Result<LinkMode, LinkError> {
        remove_existing_target(target_dir)?;
        fs::create_dir_all(target_dir)?;
        copy_dir_files(canonical_dir, target_dir)?;
        let marker = ManagedMarker {
            managed_by: "assay".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        };
        let encoded = serde_json::to_vec_pretty(&marker)
            .map_err(|err| LinkError::Io(io::Error::other(err.to_string())))?;
        fs::write(target_dir.join(MANAGED_MARKER_FILE), encoded)?;
        Ok(LinkMode::ManagedCopyFallback)
    }
}

/// Composite linker that attempts `primary` and falls back to `fallback` when symlinks
/// are unsupported or denied.
#[derive(Debug, Clone)]
pub struct FallbackSkillLinker<P, F> {
    pub primary: P,
    pub fallback: F,
}

impl<P: SkillLinker, F: SkillLinker> SkillLinker for FallbackSkillLinker<P, F> {
    fn link_skill_dir(&self, canonical_dir: &Path, target_dir: &Path) -> Result<LinkMode, LinkError> {
        match self.primary.link_skill_dir(canonical_dir, target_dir) {
            Ok(mode) => Ok(mode),
            Err(LinkError::PermissionDenied(_) | LinkError::SymlinkUnsupported) => {
                self.fallback.link_skill_dir(canonical_dir, target_dir)
            }
            Err(other) => Err(other),
        }
    }
}

/// Returns the default platform-aware linker (`PosixSymlinkLinker` + `ManagedCopyLinker`).
#[must_use]
pub const fn default_linker() -> FallbackSkillLinker<PosixSymlinkLinker, ManagedCopyLinker> {
    FallbackSkillLinker {
        primary: PosixSymlinkLinker,
        fallback: ManagedCopyLinker,
    }
}

/// Compact JSON summary returned by `assay init --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InitReport {
    pub scope: InstallScope,
    pub skills_installed: usize,
    pub config_created: bool,
    pub link_modes: Vec<String>,
}

/// Compact JSON summary returned by `assay update [--dry-run] --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateReport {
    pub dry_run: bool,
    pub updated: usize,
    pub unchanged: usize,
    pub removed_stale: usize,
    pub preserved_custom: usize,
}

/// Errors emitted by workspace initialization or skill refresh.
#[derive(Debug, Error)]
pub enum InstallError {
    #[error("unknown tool id `{0}`")]
    UnknownTool(String),
    #[error("link error: {0}")]
    Link(#[from] LinkError),
    #[error("filesystem I/O error: {0}")]
    Io(#[from] io::Error),
}

/// Initializes canonical `.agents/skills/assay*/SKILL.md`, tool links, and `assay/config.yaml`.
///
/// # Errors
///
/// Returns `InstallError` if writing skills, config, or tool links fails.
pub fn init_workspace<L: SkillLinker>(
    root: &Path,
    scope: InstallScope,
    tools: &[TargetTool],
    linker: &L,
) -> Result<InitReport, InstallError> {
    let canonical_root = root.join(".agents").join("skills");
    fs::create_dir_all(&canonical_root)?;

    for skill in BUILTIN_SKILLS {
        let dir = canonical_root.join(skill.name);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("SKILL.md"), skill.content)?;
    }

    let mut link_modes = Vec::new();
    for &tool in tools {
        let mode = link_tool_skills(root, &canonical_root, tool, linker)?;
        link_modes.push(format!("{tool:?}:{mode:?}"));
    }

    let config_created = write_default_config_if_absent(root, scope)?;
    Ok(InitReport {
        scope,
        skills_installed: BUILTIN_SKILLS.len(),
        config_created,
        link_modes,
    })
}

/// Atomically refreshes built-in `assay*` skills while preserving `assay/config.yaml`
/// and any custom non-`assay` skill directories.
///
/// # Errors
///
/// Returns `InstallError` if reading or updating managed skill directories fails.
pub fn update_workspace(root: &Path, dry_run: bool) -> Result<UpdateReport, InstallError> {
    let canonical_root = root.join(".agents").join("skills");
    let builtin_names: BTreeSet<&str> = BUILTIN_SKILLS.iter().map(|s| s.name).collect();
    let mut updated = 0usize;
    let mut unchanged = 0usize;

    for skill in BUILTIN_SKILLS {
        let skill_dir = canonical_root.join(skill.name);
        let skill_file = skill_dir.join("SKILL.md");
        let existing = fs::read_to_string(&skill_file).ok();
        if existing.as_deref() == Some(skill.content) {
            unchanged += 1;
            continue;
        }
        updated += 1;
        if !dry_run {
            fs::create_dir_all(&skill_dir)?;
            fs::write(&skill_file, skill.content)?;
        }
    }

    let (removed_stale, preserved_custom) =
        reconcile_canonical_dir(&canonical_root, &builtin_names, dry_run)?;
    if !dry_run {
        refresh_managed_copies(root)?;
    }

    Ok(UpdateReport {
        dry_run,
        updated,
        unchanged,
        removed_stale,
        preserved_custom,
    })
}

fn link_tool_skills<L: SkillLinker>(
    root: &Path,
    canonical_root: &Path,
    tool: TargetTool,
    linker: &L,
) -> Result<LinkMode, InstallError> {
    let Some(rel_dir) = tool.skills_dir() else {
        return Ok(LinkMode::NativeDirect);
    };
    let tool_skills_root = root.join(rel_dir);
    let mut last_mode = LinkMode::NativeDirect;
    for skill in BUILTIN_SKILLS {
        let src = canonical_root.join(skill.name);
        let dst = tool_skills_root.join(skill.name);
        last_mode = linker.link_skill_dir(&src, &dst)?;
    }
    Ok(last_mode)
}

fn write_default_config_if_absent(root: &Path, scope: InstallScope) -> Result<bool, InstallError> {
    if scope != InstallScope::Project {
        return Ok(false);
    }
    let config_path = root.join("assay").join("config.yaml");
    if config_path.exists() {
        return Ok(false);
    }
    if let Some(parent) = config_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(config_path, DEFAULT_CONFIG_YAML)?;
    Ok(true)
}

fn reconcile_canonical_dir(
    canonical_root: &Path,
    builtin_names: &BTreeSet<&str>,
    dry_run: bool,
) -> Result<(usize, usize), InstallError> {
    if !canonical_root.exists() {
        return Ok((0, 0));
    }
    let mut removed_stale = 0usize;
    let mut preserved_custom = 0usize;
    for entry in fs::read_dir(canonical_root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if builtin_names.contains(name.as_str()) {
            continue;
        }
        if name.starts_with("assay-") {
            removed_stale += 1;
            if !dry_run {
                remove_existing_target(&entry.path())?;
            }
            continue;
        }
        preserved_custom += 1;
    }
    Ok((removed_stale, preserved_custom))
}

fn refresh_managed_copies(root: &Path) -> Result<(), InstallError> {
    let canonical_root = root.join(".agents").join("skills");
    let copy_linker = ManagedCopyLinker;
    for tool in [
        TargetTool::Claude,
        TargetTool::Opencode,
        TargetTool::Cursor,
        TargetTool::Gemini,
        TargetTool::GithubCopilot,
    ] {
        let Some(rel_dir) = tool.skills_dir() else {
            continue;
        };
        let tool_root = root.join(rel_dir);
        for skill in BUILTIN_SKILLS {
            let target = tool_root.join(skill.name);
            if target.join(MANAGED_MARKER_FILE).exists() {
                copy_linker.link_skill_dir(&canonical_root.join(skill.name), &target)?;
            }
        }
    }
    Ok(())
}

fn remove_existing_target(path: &Path) -> Result<(), io::Error> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() || meta.is_file() {
        return fs::remove_file(path);
    }
    fs::remove_dir_all(path)
}

fn copy_dir_files(src: &Path, dst: &Path) -> Result<(), io::Error> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if !file_type.is_file() {
            continue;
        }
        fs::copy(entry.path(), dst.join(entry.file_name()))?;
    }
    Ok(())
}

#[cfg(unix)]
fn relative_path_from(from_dir: &Path, to_path: &Path) -> PathBuf {
    let from_parts: Vec<_> = from_dir.components().collect();
    let to_parts: Vec<_> = to_path.components().collect();
    let common = from_parts
        .iter()
        .zip(to_parts.iter())
        .take_while(|(a, b)| a == b)
        .count();

    let mut rel = PathBuf::new();
    for _ in common..from_parts.len() {
        rel.push("..");
    }
    for part in &to_parts[common..] {
        rel.push(part.as_os_str());
    }
    rel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::serialize_bounded_json;

    struct DeniedSymlinkLinker;

    impl SkillLinker for DeniedSymlinkLinker {
        fn link_skill_dir(
            &self,
            _canonical_dir: &Path,
            _target_dir: &Path,
        ) -> Result<LinkMode, LinkError> {
            Err(LinkError::PermissionDenied("simulated Windows privilege error".to_owned()))
        }
    }

    #[test]
    fn init_creates_canonical_skills_symlinks_and_config() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let tools = TargetTool::parse_list("claude,codex,opencode")?;
        let report = init_workspace(dir.path(), InstallScope::Project, &tools, &default_linker())?;

        assert_eq!(report.skills_installed, BUILTIN_SKILLS.len());
        assert!(report.config_created);
        assert!(dir.path().join(".agents/skills/assay/SKILL.md").exists());
        assert!(dir.path().join("assay/config.yaml").exists());

        #[cfg(unix)]
        {
            let claude_meta = fs::symlink_metadata(dir.path().join(".claude/skills/assay"))?;
            assert!(claude_meta.file_type().is_symlink());
            let opencode_meta = fs::symlink_metadata(dir.path().join(".opencode/skills/assay"))?;
            assert!(opencode_meta.file_type().is_symlink());
        }

        let json = serialize_bounded_json(&report)?;
        assert!(json.contains("skills_installed"));
        Ok(())
    }

    #[test]
    fn simulated_windows_denied_symlink_falls_back_to_managed_copy()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let fallback_linker = FallbackSkillLinker {
            primary: DeniedSymlinkLinker,
            fallback: ManagedCopyLinker,
        };
        let tools = TargetTool::parse_list("claude")?;
        let report = init_workspace(dir.path(), InstallScope::Project, &tools, &fallback_linker)?;

        assert_eq!(report.link_modes, vec!["Claude:ManagedCopyFallback"]);
        let copied_dir = dir.path().join(".claude/skills/assay");
        let meta = fs::symlink_metadata(&copied_dir)?;
        assert!(!meta.file_type().is_symlink());
        assert!(copied_dir.join("SKILL.md").exists());
        assert!(copied_dir.join(MANAGED_MARKER_FILE).exists());

        // Mutate canonical copy and verify update refreshes managed fallback copy.
        fs::write(dir.path().join(".agents/skills/assay/SKILL.md"), "outdated")?;
        let dry = update_workspace(dir.path(), true)?;
        assert_eq!(dry.updated, 1);
        assert_eq!(
            fs::read_to_string(dir.path().join(".agents/skills/assay/SKILL.md"))?,
            "outdated"
        );
        let live = update_workspace(dir.path(), false)?;
        assert_eq!(live.updated, 1);
        assert_eq!(
            fs::read_to_string(copied_dir.join("SKILL.md"))?,
            BUILTIN_SKILLS[0].content
        );
        Ok(())
    }

    #[test]
    fn update_preserves_custom_skills_and_config_while_cleaning_stale_builtin()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let tools = TargetTool::parse_list("agents")?;
        init_workspace(dir.path(), InstallScope::Project, &tools, &default_linker())?;

        let custom_config = "schema: qa-smoke\n";
        fs::write(dir.path().join("assay/config.yaml"), custom_config)?;

        let custom_skill_file = dir
            .path()
            .join(".agents/skills/team-billing-audit/SKILL.md");
        if let Some(parent) = custom_skill_file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&custom_skill_file, "custom team skill")?;

        let stale_dir = dir.path().join(".agents/skills/assay-removed-old");
        fs::create_dir_all(&stale_dir)?;
        fs::write(stale_dir.join("SKILL.md"), "stale")?;

        let dry = update_workspace(dir.path(), true)?;
        assert!(dry.dry_run);
        assert_eq!(dry.removed_stale, 1);
        assert_eq!(dry.preserved_custom, 1);
        assert!(stale_dir.exists());

        let live = update_workspace(dir.path(), false)?;
        assert!(!live.dry_run);
        assert_eq!(live.removed_stale, 1);
        assert_eq!(live.preserved_custom, 1);
        assert!(!stale_dir.exists());
        assert_eq!(fs::read_to_string(&custom_skill_file)?, "custom team skill");
        assert_eq!(
            fs::read_to_string(dir.path().join("assay/config.yaml"))?,
            custom_config
        );
        Ok(())
    }
}
