use std::env;
use std::path::PathBuf;
use std::process;

use pi_skill_installer::catalog::CatalogSource;
use pi_skill_installer::run_catalog_with_system;
use pi_skill_installer::ui::run_tui;

const USAGE: &str = "\
Usage: pi-skill-installer [OPTIONS]

Options:
  --catalog <PATH>   Use the catalog file at PATH instead of the embedded one
  --check-catalog    Validate the selected catalog and exit without opening the TUI
  -h, --help         Show this help

Environment:
  PI_SKILL_CATALOG   Catalog file path used when --catalog is not given";

struct Args {
    catalog: Option<PathBuf>,
    check_catalog: bool,
    help: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        catalog: None,
        check_catalog: false,
        help: false,
    };
    let mut iter = env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--catalog" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--catalog requires a path".to_string())?;
                args.catalog = Some(PathBuf::from(value));
            }
            "--check-catalog" => args.check_catalog = true,
            "-h" | "--help" => args.help = true,
            other => return Err(format!("unknown argument `{other}`\n\n{USAGE}")),
        }
    }
    Ok(args)
}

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
    let args = parse_args()?;
    if args.help {
        println!("{USAGE}");
        return Ok(0);
    }

    let env_catalog = env::var_os("PI_SKILL_CATALOG");
    let source = CatalogSource::resolve(args.catalog.as_deref(), env_catalog.as_deref());

    if args.check_catalog {
        return Ok(match source.load() {
            Ok(entries) => {
                println!("Catalog is valid ({} entries).", entries.len());
                0
            }
            Err(errors) => {
                eprintln!("Invalid resource catalog:");
                for error in errors {
                    eprintln!("  - {error}");
                }
                2
            }
        });
    }

    let project_root = env::current_dir()
        .map_err(|error| format!("unable to determine current directory: {error}"))?;

    Ok(run_catalog_with_system(&source, &project_root, run_tui))
}
