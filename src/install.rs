use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::catalog::{InstallKind, SkillEntry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: &'static str,
    pub args: Vec<String>,
}

impl CommandSpec {
    pub fn new(program: &'static str, args: &[&str]) -> Self {
        Self {
            program,
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
        }
    }

    pub fn display(&self) -> String {
        let mut parts = Vec::with_capacity(self.args.len() + 1);
        parts.push(quote_arg(self.program));
        parts.extend(self.args.iter().map(|arg| quote_arg(arg)));
        parts.join(" ")
    }
}

fn quote_arg(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_./:@=+,".contains(&byte))
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

pub fn command_for(entry: &SkillEntry) -> CommandSpec {
    match &entry.install {
        InstallKind::NpxSkill { repo, skill } => CommandSpec::new(
            "npx",
            &[
                "skills", "add", repo, "--skill", skill, "--agent", "pi", "-y",
            ],
        ),
        InstallKind::PiSkill { source } | InstallKind::Extension { source } => {
            CommandSpec::new("pi", &["install", "--local", source])
        }
    }
}

/// Project paths where Pi may find an already installed skill.
pub fn conflict_paths(project_root: &Path, skill: &str) -> [PathBuf; 2] {
    [
        project_root.join(".pi").join("skills").join(skill),
        project_root.join(".agents").join("skills").join(skill),
    ]
}

pub fn find_conflicts(project_root: &Path, skill: &str) -> Vec<PathBuf> {
    conflict_paths(project_root, skill)
        .into_iter()
        .filter(|path| fs::symlink_metadata(path).is_ok())
        .collect()
}

#[derive(Debug, Clone)]
pub enum PlannedInstall {
    Run {
        entry: SkillEntry,
        overwrite_paths: Vec<PathBuf>,
    },
    Skip {
        entry: SkillEntry,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallStatus {
    Success { warning: Option<String> },
    Skipped { reason: String },
    Failed { detail: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportEntry {
    pub name: String,
    pub status: InstallStatus,
}

pub struct RunResult {
    pub success: bool,
    pub detail: Option<String>,
}

pub trait CommandRunner {
    fn run(&mut self, spec: &CommandSpec) -> Result<RunResult, String>;
}

pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&mut self, spec: &CommandSpec) -> Result<RunResult, String> {
        let status = Command::new(spec.program)
            .args(&spec.args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .map_err(|error| format!("unable to start `{}`: {error}", spec.program))?;

        if status.success() {
            Ok(RunResult {
                success: true,
                detail: None,
            })
        } else {
            let detail = match status.code() {
                Some(code) => format!("exit code {code}"),
                None => "process terminated by a signal".to_string(),
            };
            Ok(RunResult {
                success: false,
                detail: Some(detail),
            })
        }
    }
}

struct BackupSet {
    root: PathBuf,
    base: PathBuf,
    moved: Vec<(PathBuf, PathBuf)>,
}

impl BackupSet {
    fn create(paths: &[PathBuf], base: &Path) -> Result<Self, String> {
        fs::create_dir_all(base)
            .map_err(|error| format!("failed to create backup directory: {error}"))?;

        let mut last_error = None;
        let mut root = None;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        for attempt in 0..100 {
            let candidate = base.join(format!("run-{}-{nanos}-{attempt}", std::process::id()));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    root = Some(candidate);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    last_error = Some(error);
                }
                Err(error) => {
                    last_error = Some(error);
                    break;
                }
            }
        }
        let root = match root {
            Some(root) => root,
            None => {
                let detail = last_error
                    .map(|error| error.to_string())
                    .unwrap_or_else(|| "backup name unavailable".to_string());
                return Err(format!("failed to create backup directory: {detail}"));
            }
        };

        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (index, path) in paths.iter().enumerate() {
            match fs::symlink_metadata(path) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    let rollback = rollback_moved(&moved);
                    let _ = fs::remove_dir(&root);
                    return Err(format!(
                        "failed to read {}: {error}{}",
                        path.display(),
                        rollback_suffix(rollback)
                    ));
                }
            }

            let backup_path = root.join(index.to_string());
            if let Err(error) = fs::rename(path, &backup_path) {
                let rollback = rollback_moved(&moved);
                let _ = fs::remove_dir(&root);
                return Err(format!(
                    "failed to back up {}: {error}{}",
                    path.display(),
                    rollback_suffix(rollback)
                ));
            }
            moved.push((path.clone(), backup_path));
        }

        Ok(Self {
            root,
            base: base.to_path_buf(),
            moved,
        })
    }

    fn commit(self) -> Result<(), String> {
        fs::remove_dir_all(&self.root)
            .map_err(|error| format!("failed to remove backup {}: {error}", self.root.display()))?;
        cleanup_empty_base(&self.base);
        Ok(())
    }

    fn restore(self) -> Result<(), String> {
        let mut errors = Vec::new();
        for (target, backup) in &self.moved {
            if let Err(error) = remove_any(target) {
                errors.push(format!("failed to remove {}: {error}", target.display()));
            }
            if let Err(error) = fs::rename(backup, target) {
                errors.push(format!("failed to restore {}: {error}", target.display()));
            }
        }

        if errors.is_empty() {
            if let Err(error) = fs::remove_dir(&self.root) {
                if error.kind() != io::ErrorKind::NotFound {
                    errors.push(format!(
                        "failed to clean up backup {}: {error}",
                        self.root.display()
                    ));
                }
            }
            cleanup_empty_base(&self.base);
            Ok(())
        } else {
            Err(format!(
                "{}; backup kept in {}",
                errors.join("; "),
                self.root.display()
            ))
        }
    }
}

fn rollback_moved(moved: &[(PathBuf, PathBuf)]) -> Vec<String> {
    let mut errors = Vec::new();
    for (target, backup) in moved.iter().rev() {
        if let Err(error) = fs::rename(backup, target) {
            errors.push(format!("failed to restore {}: {error}", target.display()));
        }
    }
    errors
}

fn rollback_suffix(errors: Vec<String>) -> String {
    if errors.is_empty() {
        String::new()
    } else {
        format!("; incomplete rollback: {}", errors.join("; "))
    }
}

fn cleanup_empty_base(base: &Path) {
    let _ = fs::remove_dir(base);
}

fn remove_any(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(metadata) => {
            let file_type = metadata.file_type();
            if file_type.is_dir() && !file_type.is_symlink() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            }
        }
    }
}

impl fmt::Display for CommandSpec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display())
    }
}

/// Executes the plan in the given order. A failure does not stop the following entries.
pub fn execute_plan<R: CommandRunner>(
    plan: Vec<PlannedInstall>,
    runner: &mut R,
    backup_base: &Path,
) -> Vec<ReportEntry> {
    let mut reports = Vec::with_capacity(plan.len());
    for item in plan {
        reports.push(execute_one(item, runner, backup_base));
    }
    reports
}

fn execute_one<R: CommandRunner>(
    item: PlannedInstall,
    runner: &mut R,
    backup_base: &Path,
) -> ReportEntry {
    match item {
        PlannedInstall::Skip { entry, reason } => {
            println!("\n==> {} (skipped)", entry.name);
            println!("   {reason}");
            ReportEntry {
                name: entry.name,
                status: InstallStatus::Skipped { reason },
            }
        }
        PlannedInstall::Run {
            entry,
            overwrite_paths,
        } => {
            println!("\n==> {}", entry.name);
            let spec = command_for(&entry);

            let backup = if overwrite_paths.is_empty() {
                None
            } else {
                println!("   Overwriting with backup of existing copies...");
                match BackupSet::create(&overwrite_paths, backup_base) {
                    Ok(backup) => Some(backup),
                    Err(error) => {
                        println!("   ERROR: {error}");
                        return ReportEntry {
                            name: entry.name,
                            status: InstallStatus::Failed { detail: error },
                        };
                    }
                }
            };

            println!("$ {}", spec.display());
            match runner.run(&spec) {
                Ok(result) if result.success => {
                    let warning = backup.and_then(|backup| backup.commit().err());
                    ReportEntry {
                        name: entry.name,
                        status: InstallStatus::Success { warning },
                    }
                }
                Ok(result) => {
                    let detail = result
                        .detail
                        .unwrap_or_else(|| "command exited unsuccessfully".to_string());
                    let detail = match backup.map(BackupSet::restore) {
                        Some(Err(restore_error)) => {
                            format!("{detail}; {restore_error}")
                        }
                        _ => detail,
                    };
                    println!("   ERROR: {detail}");
                    ReportEntry {
                        name: entry.name,
                        status: InstallStatus::Failed { detail },
                    }
                }
                Err(error) => {
                    let detail = match backup.map(BackupSet::restore) {
                        Some(Err(restore_error)) => {
                            format!("{error}; {restore_error}")
                        }
                        _ => error,
                    };
                    println!("   ERROR: {detail}");
                    ReportEntry {
                        name: entry.name,
                        status: InstallStatus::Failed { detail },
                    }
                }
            }
        }
    }
}

pub const PROJECT_AGENTS_RULE: &str = "In qualsiasi cartella/progetto tu stia lavorando, tutto ciò che installi, crei o modifichi per Pi deve restare nella cartella del progetto corrente (`.pi/` locale), mai nello scope utente `/home/$USER/.pi/`.\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentsOutcome {
    Created,
    AlreadyExists,
}

/// Creates `./.pi/AGENTS.md` with the project-local Pi rule when missing.
pub fn ensure_project_agents(project_root: &Path) -> Result<AgentsOutcome, String> {
    let pi_dir = project_root.join(".pi");
    let agents_path = pi_dir.join("AGENTS.md");
    fs::create_dir_all(&pi_dir)
        .map_err(|error| format!("failed to create {}: {error}", pi_dir.display()))?;

    // On Windows, opening an existing directory with create_new returns
    // AccessDenied instead of AlreadyExists, so check for any existing entry
    // (including files, directories, and symlinks) first.
    if fs::symlink_metadata(&agents_path).is_ok() {
        return Ok(AgentsOutcome::AlreadyExists);
    }

    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&agents_path)
    {
        Ok(mut file) => {
            if let Err(error) = file.write_all(PROJECT_AGENTS_RULE.as_bytes()) {
                let _ = fs::remove_file(&agents_path);
                return Err(format!(
                    "failed to write {}: {error}",
                    agents_path.display()
                ));
            }
            Ok(AgentsOutcome::Created)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Ok(AgentsOutcome::AlreadyExists)
        }
        Err(_) if fs::symlink_metadata(&agents_path).is_ok() => Ok(AgentsOutcome::AlreadyExists),
        Err(error) => Err(format!(
            "failed to create {}: {error}",
            agents_path.display()
        )),
    }
}

pub fn should_create_project_agents(reports: &[ReportEntry]) -> bool {
    reports
        .iter()
        .any(|report| matches!(report.status, InstallStatus::Success { .. }))
}

/// Prints the summary and returns `true` if at least one entry failed.
pub fn print_summary(reports: &[ReportEntry]) -> bool {
    println!("\nSummary:");
    for report in reports {
        match &report.status {
            InstallStatus::Success { warning: None } => {
                println!("  OK       {}", report.name);
            }
            InstallStatus::Success {
                warning: Some(warning),
            } => {
                println!("  OK       {} (warning: {warning})", report.name);
            }
            InstallStatus::Skipped { reason } => {
                println!("  SKIPPED  {} — {reason}", report.name);
            }
            InstallStatus::Failed { detail } => {
                println!("  FAILED   {} — {detail}", report.name);
            }
        }
    }

    let succeeded = reports
        .iter()
        .filter(|report| matches!(report.status, InstallStatus::Success { .. }))
        .count();
    let skipped = reports
        .iter()
        .filter(|report| matches!(report.status, InstallStatus::Skipped { .. }))
        .count();
    let failed = reports
        .iter()
        .filter(|report| matches!(report.status, InstallStatus::Failed { .. }))
        .count();

    println!("\nInstalled: {succeeded} · Skipped: {skipped} · Failed: {failed}");
    if succeeded + skipped > 0 {
        println!("Run /reload in Pi to load the installed resources.");
    }
    failed > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::fs;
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
    fn extension_entry() -> SkillEntry {
        SkillEntry {
            name: "formatter".to_string(),
            description: "Formats code".to_string(),
            category: "development".to_string(),
            install: InstallKind::Extension {
                source: "npm:pi-formatter".to_string(),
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
    fn builds_exact_npx_arguments() {
        let spec = command_for(&npx_entry());
        assert_eq!(spec.program, "npx");
        assert_eq!(
            spec.args,
            vec![
                "skills",
                "add",
                "owner/repo",
                "--skill",
                "pdf-tools",
                "--agent",
                "pi",
                "-y"
            ]
        );
    }

    #[test]
    fn builds_exact_pi_arguments_with_local_flag() {
        let spec = command_for(&pi_entry());
        assert_eq!(spec.program, "pi");
        assert_eq!(spec.args, vec!["install", "--local", "npm:pi-subagents"]);

        let extension_spec = command_for(&extension_entry());
        assert_eq!(extension_spec.program, "pi");
        assert_eq!(
            extension_spec.args,
            vec!["install", "--local", "npm:pi-formatter"]
        );
    }

    #[test]
    fn finds_conflicts_in_both_pi_locations() {
        let project = TempDir::new().unwrap();
        let root = project.path();
        assert!(find_conflicts(root, "pdf-tools").is_empty());

        fs::create_dir_all(root.join(".agents/skills/pdf-tools")).unwrap();
        assert_eq!(
            find_conflicts(root, "pdf-tools"),
            vec![root.join(".agents/skills/pdf-tools")]
        );

        fs::create_dir_all(root.join(".pi/skills/pdf-tools")).unwrap();
        assert_eq!(
            find_conflicts(root, "pdf-tools"),
            vec![
                root.join(".pi/skills/pdf-tools"),
                root.join(".agents/skills/pdf-tools")
            ]
        );
    }

    #[test]
    fn overwrite_success_commits_backup() {
        let project = TempDir::new().unwrap();
        let root = project.path();
        let target = root.join(".pi/skills/pdf-tools");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("old.txt"), "old").unwrap();
        let backup_base = root.join(".pi/.skill-installer-backup");

        let mut runner = FakeRunner::new(vec![success()]);
        let reports = execute_plan(
            vec![PlannedInstall::Run {
                entry: npx_entry(),
                overwrite_paths: vec![target.clone()],
            }],
            &mut runner,
            &backup_base,
        );

        assert!(matches!(
            reports[0].status,
            InstallStatus::Success { warning: None }
        ));
        assert!(!target.exists());
        assert!(!backup_base.exists());
        assert_eq!(runner.seen.len(), 1);
    }

    #[test]
    fn overwrite_failure_restores_old_copy() {
        let project = TempDir::new().unwrap();
        let root = project.path();
        let target = root.join(".agents/skills/pdf-tools");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("old.txt"), "old").unwrap();
        let backup_base = root.join(".pi/.skill-installer-backup");

        let mut runner = FakeRunner::new(vec![failure("exit code 1")]);
        let reports = execute_plan(
            vec![PlannedInstall::Run {
                entry: npx_entry(),
                overwrite_paths: vec![target.clone()],
            }],
            &mut runner,
            &backup_base,
        );

        assert!(matches!(reports[0].status, InstallStatus::Failed { .. }));
        assert_eq!(fs::read_to_string(target.join("old.txt")).unwrap(), "old");
        assert!(!backup_base.exists());
    }

    #[test]
    fn spawn_failure_restores_backup_and_plan_continues() {
        let project = TempDir::new().unwrap();
        let root = project.path();
        let target = root.join(".pi/skills/pdf-tools");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("old.txt"), "old").unwrap();
        let backup_base = root.join(".pi/.skill-installer-backup");

        let mut runner = FakeRunner::new(vec![Err("program not found".to_string()), success()]);
        let reports = execute_plan(
            vec![
                PlannedInstall::Run {
                    entry: npx_entry(),
                    overwrite_paths: vec![target.clone()],
                },
                PlannedInstall::Run {
                    entry: pi_entry(),
                    overwrite_paths: Vec::new(),
                },
            ],
            &mut runner,
            &backup_base,
        );

        assert!(matches!(reports[0].status, InstallStatus::Failed { .. }));
        assert!(matches!(
            reports[1].status,
            InstallStatus::Success { warning: None }
        ));
        assert_eq!(fs::read_to_string(target.join("old.txt")).unwrap(), "old");
        assert_eq!(runner.seen.len(), 2);
    }

    #[test]
    fn failed_command_without_backup_continues_and_summary_fails() {
        let project = TempDir::new().unwrap();
        let backup_base = project.path().join(".pi/.skill-installer-backup");
        let mut runner = FakeRunner::new(vec![failure("exit code 2"), success()]);
        let reports = execute_plan(
            vec![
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
            &backup_base,
        );

        assert!(matches!(reports[0].status, InstallStatus::Failed { .. }));
        assert!(matches!(
            reports[1].status,
            InstallStatus::Success { warning: None }
        ));
        assert!(print_summary(&reports));
    }

    #[test]
    fn skipped_entries_do_not_run_commands() {
        let project = TempDir::new().unwrap();
        let mut runner = FakeRunner::new(vec![]);
        let reports = execute_plan(
            vec![PlannedInstall::Skip {
                entry: npx_entry(),
                reason: "conflict".to_string(),
            }],
            &mut runner,
            &project.path().join(".pi/.skill-installer-backup"),
        );

        assert!(matches!(reports[0].status, InstallStatus::Skipped { .. }));
        assert!(runner.seen.is_empty());
        assert!(!print_summary(&reports));
    }

    #[test]
    fn creates_project_agents_file_with_rule() {
        let project = TempDir::new().unwrap();
        let root = project.path();

        assert_eq!(ensure_project_agents(root).unwrap(), AgentsOutcome::Created);
        assert_eq!(
            fs::read_to_string(root.join(".pi/AGENTS.md")).unwrap(),
            PROJECT_AGENTS_RULE
        );
    }

    #[test]
    fn preserves_existing_project_agents_file() {
        let project = TempDir::new().unwrap();
        let root = project.path();
        fs::create_dir_all(root.join(".pi")).unwrap();
        let path = root.join(".pi/AGENTS.md");
        fs::write(&path, "custom rule").unwrap();

        assert_eq!(
            ensure_project_agents(root).unwrap(),
            AgentsOutcome::AlreadyExists
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "custom rule");
    }

    #[test]
    fn preserves_existing_project_agents_directory() {
        let project = TempDir::new().unwrap();
        let root = project.path();
        fs::create_dir_all(root.join(".pi/AGENTS.md")).unwrap();

        assert_eq!(
            ensure_project_agents(root).unwrap(),
            AgentsOutcome::AlreadyExists
        );
        assert!(root.join(".pi/AGENTS.md").is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn preserves_existing_project_agents_symlink() {
        use std::os::unix::fs::symlink;

        let project = TempDir::new().unwrap();
        let root = project.path();
        fs::create_dir_all(root.join(".pi")).unwrap();
        let target = root.join("target.md");
        fs::write(&target, "target").unwrap();
        symlink(&target, root.join(".pi/AGENTS.md")).unwrap();

        assert_eq!(
            ensure_project_agents(root).unwrap(),
            AgentsOutcome::AlreadyExists
        );
        assert!(fs::symlink_metadata(root.join(".pi/AGENTS.md"))
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    fn creates_agents_only_when_a_report_succeeded() {
        let failed = ReportEntry {
            name: "failed".to_string(),
            status: InstallStatus::Failed {
                detail: "exit code 1".to_string(),
            },
        };
        let skipped = ReportEntry {
            name: "skipped".to_string(),
            status: InstallStatus::Skipped {
                reason: "conflict".to_string(),
            },
        };
        let success = ReportEntry {
            name: "success".to_string(),
            status: InstallStatus::Success { warning: None },
        };

        assert!(!should_create_project_agents(&[]));
        assert!(!should_create_project_agents(&[failed, skipped]));
        assert!(should_create_project_agents(&[success]));
    }
}
