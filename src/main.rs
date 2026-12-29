mod catalog;
mod install;
mod selection;
mod ui;

use std::env;
use std::process;

use catalog::load_catalog;
use install::{execute_plan, print_summary, SystemRunner};
use ui::run_tui;

fn main() {
    match run() {
        Ok(code) => process::exit(code),
        Err(error) => {
            eprintln!("Error: {error}");
            process::exit(2);
        }
    }
}

fn run() -> Result<i32, String> {
    let catalog = match load_catalog(catalog::CATALOG_TOML) {
        Ok(entries) => entries,
        Err(errors) => {
            eprintln!("Invalid resource catalog:");
            for error in errors {
                eprintln!("  - {error}");
            }
            return Ok(2);
        }
    };

    let project_root = env::current_dir()
        .map_err(|error| format!("unable to determine current directory: {error}"))?;

    let plan = match run_tui(&catalog, &project_root)? {
        Some(plan) => plan,
        None => return Ok(0),
    };

    if plan.is_empty() {
        return Ok(0);
    }

    let backup_base = project_root.join(".pi/.skill-installer-backup");
    let mut runner = SystemRunner;
    let reports = execute_plan(plan, &mut runner, &backup_base);
    let has_failures = print_summary(&reports);

    Ok(if has_failures { 1 } else { 0 })
}
