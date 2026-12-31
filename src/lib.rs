//! Core library for `pi-skill-installer`.
//!
//! The binary in `src/main.rs` is a thin entry point over this crate. Catalog
//! parsing, selection state, installation planning and the TUI live here so
//! they can be tested as a library.

pub mod catalog;
pub mod install;
pub mod report;
pub mod selection;
pub mod ui;

use std::path::{Path, PathBuf};

use catalog::CatalogSource;
use install::{execute_plan, CommandRunner, PlannedInstall, SystemRunner};
use report::print_summary;

/// Default backup directory relative to the project root.
pub fn backup_base(project_root: &Path) -> PathBuf {
    project_root.join(".pi/.skill-installer-backup")
}

/// Loads the catalog from `source`, asks `selector` for an install plan and
/// executes it. Returns the process exit code (0, 1 or 2) without exiting.
pub fn run_catalog<R, F>(
    source: &CatalogSource,
    project_root: &Path,
    runner: &mut R,
    selector: F,
) -> i32
where
    R: CommandRunner,
    F: FnOnce(&[catalog::SkillEntry], &Path) -> Result<Option<Vec<PlannedInstall>>, String>,
{
    let entries = match source.load() {
        Ok(entries) => entries,
        Err(errors) => {
            eprintln!("Invalid resource catalog:");
            for error in errors {
                eprintln!("  - {error}");
            }
            return 2;
        }
    };

    let plan = match selector(&entries, project_root) {
        Ok(Some(plan)) => plan,
        Ok(None) => return 0,
        Err(error) => {
            eprintln!("Error: {error}");
            return 2;
        }
    };

    if plan.is_empty() {
        return 0;
    }

    let backup_base = backup_base(project_root);
    let reports = execute_plan(plan, runner, &backup_base);
    let has_failures = print_summary(&reports);
    if has_failures {
        1
    } else {
        0
    }
}

/// Convenience wrapper using the system command runner.
pub fn run_catalog_with_system<F>(source: &CatalogSource, project_root: &Path, selector: F) -> i32
where
    F: FnOnce(&[catalog::SkillEntry], &Path) -> Result<Option<Vec<PlannedInstall>>, String>,
{
    let mut runner = SystemRunner;
    run_catalog(source, project_root, &mut runner, selector)
}
