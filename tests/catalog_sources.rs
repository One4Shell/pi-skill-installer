use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use pi_skill_installer::catalog::CatalogSource;
use tempfile::TempDir;

const VALID_CATALOG: &str = r#"
[[entries]]
name = "formatter"
description = "Formats code"
category = "development"
kind = "extension"
source = "npm:pi-formatter"
"#;

#[test]
fn resolve_precedence_is_cli_then_env_then_embedded() {
    let cli = Path::new("cli.toml");
    let env = OsStr::new("env.toml");

    assert_eq!(
        CatalogSource::resolve(Some(cli), Some(env)),
        CatalogSource::File(cli.to_path_buf())
    );
    assert_eq!(
        CatalogSource::resolve(None, Some(env)),
        CatalogSource::File("env.toml".into())
    );
    assert_eq!(
        CatalogSource::resolve(None, Some(OsStr::new(""))),
        CatalogSource::Embedded
    );
    assert_eq!(CatalogSource::resolve(None, None), CatalogSource::Embedded);
}

#[test]
fn embedded_source_loads_the_embedded_catalog() {
    let entries = CatalogSource::Embedded.load().unwrap();
    assert!(!entries.is_empty());
}

#[test]
fn file_source_loads_and_validates() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("catalog.toml");
    fs::write(&path, VALID_CATALOG).unwrap();

    let entries = CatalogSource::File(path).load().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "formatter");
}

#[test]
fn missing_and_invalid_files_return_errors() {
    let dir = TempDir::new().unwrap();

    let missing = dir.path().join("missing.toml");
    let errors = CatalogSource::File(missing).load().unwrap_err();
    assert!(errors.join("\n").contains("unable to read catalog"));

    let invalid = dir.path().join("invalid.toml");
    fs::write(&invalid, "[[entries]\nname = \"x\"").unwrap();
    let errors = CatalogSource::File(invalid).load().unwrap_err();
    assert!(errors.join("\n").contains("Invalid TOML"));
}
