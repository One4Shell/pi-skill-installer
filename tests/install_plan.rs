use std::collections::VecDeque;
use std::fs;

use pi_skill_installer::catalog::{CatalogSource, InstallKind, SkillEntry};
use pi_skill_installer::install::{
    execute_plan, CommandRunner, CommandSpec, InstallStatus, PlannedInstall, RunResult,
};
use pi_skill_installer::run_catalog;
use tempfile::TempDir;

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

fn pi_entry() -> SkillEntry {
    SkillEntry {
        name: "pi-subagents".to_string(),
        description: "Subagents".to_string(),
        category: "subagents".to_string(),
        install: InstallKind::PiSkill {
            source: "npm:pi-subagents".to_string(),
        },
    }
}

struct FakeRunner {
    outcomes: VecDeque<Result<RunResult, String>>,
    seen: Vec<CommandSpec>,
}

impl FakeRunner {
    fn new(outcomes: Vec<Result<RunResult, String>>) -> Self {
        Self {
            outcomes: outcomes.into(),
            seen: Vec::new(),
        }
    }
}

impl CommandRunner for FakeRunner {
    fn run(&mut self, spec: &CommandSpec) -> Result<RunResult, String> {
        self.seen.push(spec.clone());
        self.outcomes.pop_front().unwrap_or(Ok(RunResult {
            success: true,
            detail: None,
        }))
    }
}

fn success() -> Result<RunResult, String> {
    Ok(RunResult {
        success: true,
        detail: None,
    })
}

fn failure(detail: &str) -> Result<RunResult, String> {
    Ok(RunResult {
        success: false,
        detail: Some(detail.to_string()),
    })
}

#[test]
fn plan_skips_continue_and_failures_are_reported() {
    let project = TempDir::new().unwrap();
    let backup = project.path().join(".pi/.skill-installer-backup");
    let mut runner = FakeRunner::new(vec![failure("exit code 1"), success()]);

    let reports = execute_plan(
        vec![
            PlannedInstall::Skip {
                entry: npx_entry(),
                reason: "conflict".to_string(),
            },
            PlannedInstall::Run {
                entry: npx_entry(),
                overwrite_paths: Vec::new(),
            },
            PlannedInstall::Run {
                entry: pi_entry(),
                overwrite_paths: Vec::new(),
            },
        ],
        &mut runner,
        &backup,
    );

    assert!(matches!(reports[0].status, InstallStatus::Skipped { .. }));
    assert!(matches!(reports[1].status, InstallStatus::Failed { .. }));
    assert!(matches!(
        reports[2].status,
        InstallStatus::Success { warning: None }
    ));
    assert_eq!(runner.seen.len(), 2);
}

#[test]
fn overwrite_failure_restores_backup() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    let target = root.join(".agents/skills/pdf-tools");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("old.txt"), "old").unwrap();
    let backup = root.join(".pi/.skill-installer-backup");

    let mut runner = FakeRunner::new(vec![failure("exit code 1")]);
    let reports = execute_plan(
        vec![PlannedInstall::Run {
            entry: npx_entry(),
            overwrite_paths: vec![target.clone()],
        }],
        &mut runner,
        &backup,
    );

    assert!(matches!(reports[0].status, InstallStatus::Failed { .. }));
    assert_eq!(fs::read_to_string(target.join("old.txt")).unwrap(), "old");
    assert!(!backup.exists());
}

#[test]
fn run_catalog_returns_documented_exit_codes() {
    let project = TempDir::new().unwrap();

    let mut runner = FakeRunner::new(vec![]);
    let code = run_catalog(
        &CatalogSource::Embedded,
        project.path(),
        &mut runner,
        |_, _| Ok(None),
    );
    assert_eq!(code, 0);

    let code = run_catalog(
        &CatalogSource::Embedded,
        project.path(),
        &mut runner,
        |_, _| Err("not a terminal".to_string()),
    );
    assert_eq!(code, 2);

    let invalid_dir = TempDir::new().unwrap();
    let invalid = invalid_dir.path().join("bad.toml");
    fs::write(&invalid, "[[entries]\nname = \"x\"").unwrap();
    let code = run_catalog(
        &CatalogSource::File(invalid),
        project.path(),
        &mut runner,
        |_, _| Ok(None),
    );
    assert_eq!(code, 2);

    let mut runner = FakeRunner::new(vec![failure("exit code 1")]);
    let code = run_catalog(
        &CatalogSource::Embedded,
        project.path(),
        &mut runner,
        |entries, _| {
            Ok(Some(vec![PlannedInstall::Run {
                entry: entries[0].clone(),
                overwrite_paths: Vec::new(),
            }]))
        },
    );
    assert_eq!(code, 1);
    assert_eq!(runner.seen.len(), 1);
}
