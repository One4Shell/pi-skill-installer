use crate::install::{InstallStatus, ReportEntry};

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
