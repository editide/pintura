mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::DeckFixture;
use pintura_cli::{Checks, Starter};
use pintura_loader::load_presentation;

fn files(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .unwrap()
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() { files(&path) } else { vec![path] }
        })
        .collect()
}

#[test]
fn a_new_presentation_carries_the_default_theme_and_checks_clean() {
    let fixture = DeckFixture::new();
    let created = fixture.folder.path_to("new/deck");

    Starter::create(&created).unwrap();

    let presentation = load_presentation(&created, None, None, None).unwrap();
    assert!(presentation.slides.iter().all(|slide| slide.error.is_none()));
    assert!(Checks::structure(&presentation).is_empty());
    let theme = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../themes/default");
    let shipped = files(&theme);
    assert_eq!(files(&created.join("theme")).len(), shipped.len());
    for file in shipped {
        let copied = created.join("theme").join(file.strip_prefix(&theme).unwrap());
        assert_eq!(fs::read(copied).unwrap(), fs::read(&file).unwrap(), "{}", file.display());
    }
}

#[test]
fn a_new_presentation_refuses_a_folder_holding_something() {
    let fixture = DeckFixture::new();
    let folder = fixture.folder.path_to("full");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notes.md"), "mine\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_pintura")).arg("--new").arg(&folder).output().unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("isn't empty; pick an empty folder"));
    assert_eq!(files(&folder), [folder.join("notes.md")]);
    assert_eq!(fs::read_to_string(folder.join("notes.md")).unwrap(), "mine\n");
}
