//! Catalog of installable resources, embedded from `catalog.toml` by default.
//!
//! Edit `catalog.toml` in the project root and rebuild the binary, or point
//! the binary at an external file with `--catalog` / `PI_SKILL_CATALOG`.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const CATALOG_TOML: &str = include_str!("../catalog.toml");

/// Where the catalog is loaded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogSource {
    Embedded,
    File(PathBuf),
}

impl CatalogSource {
    /// Resolves the catalog source. Precedence: CLI flag > environment > embedded.
    pub fn resolve(cli: Option<&Path>, env: Option<&OsStr>) -> Self {
        if let Some(path) = cli {
            return Self::File(path.to_path_buf());
        }
        if let Some(value) = env {
            if !value.is_empty() {
                return Self::File(PathBuf::from(value));
            }
        }
        Self::Embedded
    }

    /// Loads and validates the selected catalog.
    pub fn load(&self) -> Result<Vec<SkillEntry>, Vec<String>> {
        match self {
            Self::Embedded => load_catalog(CATALOG_TOML),
            Self::File(path) => match fs::read_to_string(path) {
                Ok(source) => load_catalog(&source),
                Err(error) => Err(vec![format!(
                    "unable to read catalog {}: {error}",
                    path.display()
                )]),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillEntry {
    /// Name shown in the TUI and used for conflict checks.
    pub name: String,
    /// Short description shown below the name.
    pub description: String,
    /// Category shown as a tab in the TUI.
    pub category: String,
    pub install: InstallKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// Runs `npx skills add <repo> --skill <skill> --agent pi -y`.
    NpxSkill { repo: String, skill: String },
    /// Skill installed as a package with `pi install --local <source>`.
    PiSkill { source: String },
    /// Extension installed as a package with `pi install --local <source>`.
    Extension { source: String },
}

impl InstallKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::NpxSkill { .. } => "skill",
            Self::PiSkill { .. } => "pi skill",
            Self::Extension { .. } => "extension",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogFile {
    #[serde(default)]
    entries: Vec<RawEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    name: String,
    description: String,
    kind: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    repo: Option<String>,
    #[serde(default)]
    skill: Option<String>,
    #[serde(default)]
    source: Option<String>,
}

fn parse_entries(source: &str) -> Result<Vec<SkillEntry>, String> {
    let catalog: CatalogFile =
        toml::from_str(source).map_err(|error| format!("Invalid TOML: {error}"))?;
    let mut errors = Vec::new();
    let mut entries = Vec::with_capacity(catalog.entries.len());

    for (index, raw) in catalog.entries.into_iter().enumerate() {
        let label = format!("entries[{index}] ({})", raw.name);
        let category = require_field(&mut errors, &label, "category", raw.category);
        let install = match raw.kind.as_str() {
            "npx-skill" => {
                if raw.source.is_some() {
                    errors.push(format!(
                        "{label}: field `source` is not applicable to npx-skill"
                    ));
                }
                let repo = require_field(&mut errors, &label, "repo", raw.repo);
                let skill = require_field(&mut errors, &label, "skill", raw.skill);
                match (repo, skill) {
                    (Some(repo), Some(skill)) => Some(InstallKind::NpxSkill { repo, skill }),
                    _ => None,
                }
            }
            "pi-skill" => {
                if raw.repo.is_some() {
                    errors.push(format!(
                        "{label}: field `repo` is not applicable to pi-skill"
                    ));
                }
                if raw.skill.is_some() {
                    errors.push(format!(
                        "{label}: field `skill` is not applicable to pi-skill"
                    ));
                }
                let source = require_field(&mut errors, &label, "source", raw.source);
                source.map(|source| InstallKind::PiSkill { source })
            }
            "extension" => {
                if raw.repo.is_some() {
                    errors.push(format!(
                        "{label}: field `repo` is not applicable to extension"
                    ));
                }
                if raw.skill.is_some() {
                    errors.push(format!(
                        "{label}: field `skill` is not applicable to extension"
                    ));
                }
                let source = require_field(&mut errors, &label, "source", raw.source);
                source.map(|source| InstallKind::Extension { source })
            }
            other => {
                errors.push(format!(
                    "{label}: invalid kind `{other}`; use npx-skill, pi-skill or extension"
                ));
                None
            }
        };

        if let (Some(category), Some(install)) = (category, install) {
            entries.push(SkillEntry {
                name: raw.name,
                description: raw.description,
                category,
                install,
            });
        }
    }

    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(errors.join("\n"))
    }
}

fn require_field(
    errors: &mut Vec<String>,
    label: &str,
    field: &str,
    value: Option<String>,
) -> Option<String> {
    match value {
        Some(value) => Some(value),
        None => {
            errors.push(format!("{label}: missing field `{field}`"));
            None
        }
    }
}

/// Loads and validates the embedded catalog.
pub fn load_catalog(source: &str) -> Result<Vec<SkillEntry>, Vec<String>> {
    let entries = parse_entries(source)
        .map_err(|error| error.lines().map(str::to_string).collect::<Vec<_>>())?;
    validate_catalog(&entries)?;
    Ok(entries)
}

fn validate_category(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= 64
        && !value.chars().any(char::is_control)
}

fn validate_skill_name(value: &str) -> bool {
    if value.is_empty() || value.len() > 64 {
        return false;
    }
    if value.starts_with('-') || value.ends_with('-') || value.contains("--") {
        return false;
    }
    value
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn validate_argument(value: &str) -> bool {
    !value.trim().is_empty() && !value.starts_with('-') && !value.chars().any(char::is_control)
}

/// Validates the entire catalog and returns all issues found.
pub fn validate_catalog(entries: &[SkillEntry]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (index, entry) in entries.iter().enumerate() {
        let label = format!("entries[{index}] ({})", entry.name);

        if !validate_skill_name(&entry.name) {
            errors.push(format!(
                "{label}: invalid name; use [a-z0-9-], without leading/trailing or double '-' "
            ));
        }
        if !seen.insert(entry.name.as_str()) {
            errors.push(format!("{label}: duplicate name"));
        }
        if entry.description.trim().is_empty() {
            errors.push(format!("{label}: empty description"));
        } else if entry.description.len() > 1024 {
            errors.push(format!("{label}: description exceeds 1024 characters"));
        }
        if !validate_category(&entry.category) {
            errors.push(format!(
                "{label}: invalid category; use non-empty text without leading/trailing spaces or control characters (max 64 characters)"
            ));
        }

        match &entry.install {
            InstallKind::NpxSkill { repo, skill } => {
                if !validate_argument(repo) {
                    errors.push(format!(
                        "{label}: repo is empty, contains control characters, or starts with '-'"
                    ));
                }
                if !validate_skill_name(skill) {
                    errors.push(format!("{label}: invalid npx skill name"));
                }
            }
            InstallKind::PiSkill { source } | InstallKind::Extension { source } => {
                if !validate_argument(source) {
                    errors.push(format!(
                        "{label}: source is empty, contains control characters, or starts with '-'"
                    ));
                }
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn npx_entry() -> SkillEntry {
        SkillEntry {
            name: "pdf-tools".to_string(),
            description: "PDF tools".to_string(),
            category: "documents".to_string(),
            install: InstallKind::NpxSkill {
                repo: "owner/repo".to_string(),
                skill: "pdf-tools".to_string(),
            },
        }
    }

    #[test]
    fn accepts_empty_catalog_and_all_entry_kinds() {
        assert_eq!(load_catalog("").unwrap(), vec![]);
        assert_eq!(load_catalog("# comments only\n").unwrap(), vec![]);

        let source = r#"
[[entries]]
name = "pdf-tools"
description = "PDF tools"
category = "documents"
kind = "npx-skill"
repo = "owner/repo"
skill = "pdf-tools"

[[entries]]
name = "pi-subagents"
description = "Subagents"
category = "subagents"
kind = "pi-skill"
source = "npm:pi-subagents"

[[entries]]
name = "formatter"
description = "Formats code"
category = "development"
kind = "extension"
source = "npm:pi-formatter"
"#;
        let entries = load_catalog(source).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].category, "documents");
        assert_eq!(entries[2].category, "development");
        assert!(matches!(entries[0].install, InstallKind::NpxSkill { .. }));
        assert!(matches!(entries[1].install, InstallKind::PiSkill { .. }));
        assert!(matches!(entries[2].install, InstallKind::Extension { .. }));
    }

    #[test]
    fn rejects_malformed_toml_unknown_kind_and_missing_fields() {
        assert!(load_catalog("[[entries]\nname = \"x\"")
            .unwrap_err()
            .join("\n")
            .contains("Invalid TOML"));

        let unknown_kind = r#"
[[entries]]
name = "foo"
description = "desc"
category = "test"
kind = "wat"
"#;
        assert!(load_catalog(unknown_kind)
            .unwrap_err()
            .join("\n")
            .contains("invalid kind"));

        let missing = r#"
[[entries]]
name = "foo"
description = "desc"
category = "test"
kind = "npx-skill"
repo = "owner/repo"
"#;
        let errors = load_catalog(missing).unwrap_err().join("\n");
        assert!(errors.contains("missing field `skill`"));

        let missing_category = r#"
[[entries]]
name = "foo"
description = "desc"
kind = "extension"
source = "npm:foo"
"#;
        let errors = load_catalog(missing_category).unwrap_err().join("\n");
        assert!(errors.contains("missing field `category`"));
    }

    #[test]
    fn rejects_unknown_and_non_pertinent_fields() {
        let unknown = r#"
[[entries]]
name = "foo"
description = "desc"
category = "test"
kind = "extension"
source = "npm:foo"
bogus = "x"
"#;
        assert!(load_catalog(unknown).is_err());

        let non_pertinent = r#"
[[entries]]
name = "foo"
description = "desc"
category = "test"
kind = "extension"
source = "npm:foo"
repo = "owner/repo"
"#;
        assert!(load_catalog(non_pertinent)
            .unwrap_err()
            .join("\n")
            .contains("not applicable"));
    }

    #[test]
    fn rejects_invalid_names_duplicates_and_empty_fields() {
        let entries = vec![
            SkillEntry {
                name: "Bad_Name".to_string(),
                description: String::new(),
                category: String::new(),
                install: InstallKind::NpxSkill {
                    repo: String::new(),
                    skill: "-bad".to_string(),
                },
            },
            SkillEntry {
                name: "Bad_Name".to_string(),
                description: "ok".to_string(),
                category: "test".to_string(),
                install: InstallKind::PiSkill {
                    source: "--flag".to_string(),
                },
            },
        ];
        let errors = validate_catalog(&entries).unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.contains("invalid category")));
        assert!(errors.iter().any(|error| error.contains("invalid name")));
        assert!(errors.iter().any(|error| error.contains("duplicate name")));
        assert!(errors
            .iter()
            .any(|error| error.contains("empty description")));
        assert!(errors.iter().any(|error| error.contains("repo is empty")));
        assert!(errors.iter().any(|error| error.contains("npx skill name")));
        assert!(errors.iter().any(|error| error.contains("source is empty")));
    }

    #[test]
    fn rejects_names_with_leading_trailing_or_double_hyphen() {
        for name in ["-lead", "trail-", "double--dash", ""] {
            let entry = SkillEntry {
                name: name.to_string(),
                description: "ok".to_string(),
                category: "test".to_string(),
                install: InstallKind::Extension {
                    source: "npm:x".to_string(),
                },
            };
            assert!(
                validate_catalog(&[entry]).is_err(),
                "name accepted: {name:?}"
            );
        }
    }

    #[test]
    fn npx_fixture_entry_is_valid() {
        assert!(validate_catalog(&[npx_entry()]).is_ok());
    }

    #[test]
    fn rejects_invalid_categories() {
        for category in [
            "",
            "  ",
            " lead",
            "trail ",
            "bad\ncat",
            "x".repeat(65).as_str(),
        ] {
            let mut entry = npx_entry();
            entry.category = category.to_string();
            let errors = validate_catalog(&[entry]).unwrap_err();
            assert!(
                errors
                    .iter()
                    .any(|error| error.contains("invalid category")),
                "category accepted: {category:?}"
            );
        }
    }
}
