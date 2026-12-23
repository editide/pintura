#[path = "../../pintura-loader/tests/common/mod.rs"]
mod common;

use std::fs;

use common::TempFolder;
use pintura_export::{Account, AccountPlan};

fn plan(_key: &str) -> Result<AccountPlan, String> {
    Ok(AccountPlan { product: "api".to_string(), tier: "basic".to_string(), slides_used: 12, slides_included: 30 })
}

#[test]
fn signing_out_forgets_the_key() {
    let folder = TempFolder::new();
    let account = Account::new(folder.path_to("account.json"), None);
    account.login("key-1", plan).unwrap();

    account.logout().unwrap();

    assert_eq!(account.key(), None);
    assert!(!folder.path_to("account.json").exists());
}

#[test]
fn the_key_is_kept_where_only_its_owner_can_read_it() {
    let folder = TempFolder::new();
    let file = folder.path_to("pintura/account.json");
    let account = Account::new(file.clone(), None);
    // A file that was there before, open to others, is closed to them.
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{}").unwrap();

    account.login("key-1", plan).unwrap();

    assert_eq!(Account::new(file.clone(), None).key().as_deref(), Some("key-1"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    #[cfg(windows)]
    assert!(!fs::read_to_string(&file).unwrap().contains("key-1"));
}

#[test]
fn a_key_editide_refuses_is_not_kept() {
    let folder = TempFolder::new();
    let account = Account::new(folder.path_to("account.json"), None);

    let refused = account.login("key-1", |_| Err("editide didn't accept the API key".to_string()));

    assert!(refused.is_err());
    assert_eq!(account.key(), None);
    assert!(!folder.path_to("account.json").exists());
}

#[test]
fn a_key_in_the_environment_stands_in_for_the_one_signed_in_with() {
    let folder = TempFolder::new();
    let file = folder.path_to("account.json");
    Account::new(file.clone(), None).login("key-1", plan).unwrap();

    let account = Account::new(file.clone(), Some("key-2".to_string()));

    assert_eq!(account.key().as_deref(), Some("key-2"));
    assert_eq!(account.key_source(), Account::KEY_VARIABLE);
    assert_eq!(Account::new(file, Some(String::new())).key().as_deref(), Some("key-1"));
}

#[test]
fn signing_out_without_having_signed_in_succeeds() {
    let folder = TempFolder::new();
    let account = Account::new(folder.path_to("pintura/account.json"), None);

    account.logout().unwrap();

    assert_eq!(account.key(), None);
}
