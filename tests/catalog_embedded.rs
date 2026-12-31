use pi_skill_installer::catalog::{load_catalog, CATALOG_TOML};

#[test]
fn embedded_catalog_is_valid() {
    let entries = load_catalog(CATALOG_TOML).expect("embedded catalog must be valid");
    assert!(!entries.is_empty());
}

#[test]
fn empty_catalog_is_valid() {
    assert_eq!(load_catalog("").unwrap(), vec![]);
}

#[test]
fn invalid_catalog_is_rejected() {
    let errors = load_catalog("[[entries]\nname = \"x\"").unwrap_err();
    assert!(errors.join("\n").contains("Invalid TOML"));
}
