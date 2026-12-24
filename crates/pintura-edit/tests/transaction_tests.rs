mod common;

use std::fs;

use common::DeckFixture;
use pintura_edit::FileTransaction;

#[test]
fn a_transaction_refuses_to_overwrite_a_file_changed_since_it_was_read() {
    let folder = DeckFixture::new();
    let path = folder.path_to("slides/one.yaml");
    folder.write("slides/one.yaml", "title: Before");
    let mut transaction = FileTransaction::new();
    assert_eq!(transaction.read(&path).unwrap().as_deref(), Some("title: Before\n"));
    fs::write(&path, "title: Agent\n").unwrap();

    let error = transaction.write(&path, Some("title: Mouse\n"), "the edit").unwrap_err();

    assert!(error.conflict);
    assert_eq!(folder.read("slides/one.yaml"), "title: Agent\n");
}

#[test]
fn rolling_back_a_transaction_puts_back_its_files_without_erasing_an_external_save() {
    let folder = DeckFixture::new();
    let first = folder.path_to("slides/one.yaml");
    let second = folder.path_to("slides/two.yaml");
    let added = folder.path_to("slides/three.yaml");
    folder.write("slides/one.yaml", "title: One");
    folder.write("slides/two.yaml", "title: Two");
    let mut transaction = FileTransaction::new();
    transaction.write(&first, Some("title: One edited\n"), "the edit").unwrap();
    transaction.write(&second, Some("title: Two edited\n"), "the edit").unwrap();
    transaction.write(&added, Some("title: Three\n"), "the edit").unwrap();
    fs::write(&second, "title: Agent save\n").unwrap();

    transaction.restore();

    assert_eq!(folder.read("slides/one.yaml"), "title: One\n");
    assert_eq!(folder.read("slides/two.yaml"), "title: Agent save\n");
    assert!(!added.exists());
}

#[test]
fn rolling_back_after_a_write_conflict_leaves_the_external_edit_intact() {
    let folder = DeckFixture::new();
    let first = folder.path_to("slides/one.yaml");
    let second = folder.path_to("slides/two.yaml");
    folder.write("slides/one.yaml", "title: One");
    folder.write("slides/two.yaml", "title: Two");
    let mut transaction = FileTransaction::new();
    transaction.write(&first, Some("title: One edited\n"), "the edit").unwrap();
    assert_eq!(transaction.read(&second).unwrap().as_deref(), Some("title: Two\n"));
    fs::write(&second, "title: Agent save\n").unwrap();

    let error = transaction.write(&second, Some("title: Mouse\n"), "the edit").unwrap_err();
    transaction.restore();

    assert!(error.conflict);
    assert_eq!(folder.read("slides/one.yaml"), "title: One\n");
    assert_eq!(folder.read("slides/two.yaml"), "title: Agent save\n");
}
