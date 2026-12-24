mod common;

use std::collections::HashMap;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;

use common::{DeckFixture, STYLES, git, git_commit, git_rename, slide_body};
use pintura_loader::load_at_revision;
use pintura_model::files::{GitObjects, Revisions};
use pintura_scene::SceneBuilder;

#[test]
fn a_revision_loads_as_committed_with_origins_named_as_in_the_working_tree() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");

    let committed = load_at_revision(&deck.deck_dir(), "HEAD", Some(&deck.root), None).unwrap();
    let two = committed.slides.iter().find(|s| s.id == "two").unwrap();
    assert_eq!(
        SceneBuilder::title(&committed, two),
        "Results in Results"
    );
    assert_eq!(
        two.title.as_ref().unwrap().origin.file,
        "deck/slides/two.yaml"
    );
    assert_eq!(committed.theme.display, "theme");
}

#[test]
fn a_revision_loads_pictures_from_outside_the_presentation_and_its_theme() {
    let deck = DeckFixture::new();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>";
    deck.write("assets/crest.svg", svg);
    deck.write("assets/logo.svg", svg);
    deck.write(
        "theme/layouts/cover.yaml",
        "name: Cover\nelements:\n  - { id: crest, picture: ../../assets/crest.svg, frame: [880, 480, 40, 40] }",
    );
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: logo, picture: ../../assets/logo.svg, frame: [880, 500, 60, 20] }",
    );
    git_commit(&deck.root, "first", &[]);

    let committed = load_at_revision(&deck.deck_dir(), "HEAD", Some(&deck.root), None).unwrap();
    assert_eq!(committed.slides.len(), 2);
}

#[test]
fn a_revision_reads_a_picture_whose_folder_the_working_tree_has_since_removed() {
    let deck = DeckFixture::new();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>";
    deck.write("assets/old/logo.svg", svg);
    deck.write(
        "deck/slides/two.yaml",
        "layout: content\ntitle: Results\nelements:\n  - { id: logo, picture: ../../assets/old/logo.svg, frame: [880, 500, 60, 20], crop: [1, 1, 1, 1] }",
    );
    git_commit(&deck.root, "first", &[]);
    fs::remove_dir_all(deck.path_to("assets/old")).unwrap();

    let committed = load_at_revision(&deck.deck_dir(), "HEAD", Some(&deck.root), None).unwrap();
    let two = committed.slides.iter().find(|s| s.id == "two").unwrap();
    assert!(two.error.is_none());
    assert_eq!(
        committed
            .files
            .read_all_text(&deck.path_to("assets/old/logo.svg"))
            .unwrap(),
        format!("{svg}\n")
    );
}

#[cfg(unix)]
#[test]
fn a_repository_reached_through_a_symlink_loads_its_revision() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let link = deck.root.with_file_name(format!(
        "{}-link",
        deck.root.file_name().unwrap().to_string_lossy()
    ));
    symlink(&deck.root, &link).unwrap();

    let res = load_at_revision(&link.join("deck"), "HEAD", Some(&link), None);
    GitObjects::close(&link);
    let _ = fs::remove_file(&link);

    let committed = res.unwrap();
    assert_eq!(committed.slides.len(), 2);
    assert_eq!(committed.theme.display, "theme");
}

#[test]
fn outside_a_repository_a_revision_is_refused() {
    let deck = DeckFixture::new();
    let err = load_at_revision(&deck.deck_dir(), "HEAD", Some(&deck.root), None).unwrap_err();
    assert!(err.to_string().contains("not in a git repository"));
}

#[test]
fn an_unknown_revision_is_named() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    let err = load_at_revision(&deck.deck_dir(), "nowhere", Some(&deck.root), None).unwrap_err();
    assert!(err.to_string().contains("no revision 'nowhere'"));
}

#[test]
fn versions_are_the_commits_that_changed_the_presentation_or_its_theme_newest_first() {
    let deck = DeckFixture::new();
    git(&deck.root, &["init", "-q"]);
    git(&deck.root, &["config", "user.email", "test@example.com"]);
    git(&deck.root, &["add", "."]);
    git(&deck.root, &["commit", "-q", "-m", "first"]);
    deck.write("notes.txt", "elsewhere");
    git(&deck.root, &["add", "."]);
    git(&deck.root, &["commit", "-q", "-m", "unrelated"]);
    deck.write(
        "theme/styles.yaml",
        &format!("{STYLES}\ncaption: {{ size: 9 }}"),
    );
    git(&deck.root, &["commit", "-q", "-am", "smaller captions"]);
    git(&deck.root, &["tag", "sent"]);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    git(&deck.root, &["commit", "-q", "-am", "retitled"]);

    let versions = Revisions::versions(&deck.deck_dir(), 50);
    let subjects: Vec<&str> = versions.iter().map(|v| v.subject.as_str()).collect();
    assert_eq!(subjects, vec!["retitled", "smaller captions", "first"]);
    assert_eq!(versions[1].tags, vec!["sent"]);
    assert_eq!(versions[0].author, "Test");
    assert!(versions[0].mine);
    assert_eq!(
        versions[0].commit,
        Revisions::commit(&deck.root, "HEAD").unwrap()
    );
}

#[test]
fn a_commit_changing_only_comments_is_no_version() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: two, at: [0, 0], text: Hi }",
    );
    git(&deck.root, &["add", "."]);
    git(&deck.root, &["commit", "-q", "-m", "reviewed"]);

    let versions = Revisions::versions(&deck.deck_dir(), 50);
    let subjects: Vec<&str> = versions.iter().map(|v| v.subject.as_str()).collect();
    assert_eq!(subjects, vec!["first"]);
}

#[test]
fn outside_a_repository_there_are_no_versions() {
    let deck = DeckFixture::new();
    assert!(Revisions::versions(&deck.deck_dir(), 50).is_empty());
}

#[test]
fn a_slide_renamed_across_versions_is_followed_to_the_name_it_had() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", &slide_body("Results"));
    git_commit(&deck.root, "first", &[]);
    let first = Revisions::commit(&deck.root, "HEAD").unwrap();
    git_rename(&deck, "two", "results", Some("Results, retitled"));
    git_rename(&deck, "results", "outcome", None);

    let since = Revisions::renamed(&deck.deck_dir(), &first, "HEAD").unwrap();
    let back = Revisions::renamed(&deck.deck_dir(), "HEAD", &first).unwrap();

    assert_eq!(
        since,
        HashMap::from([("outcome".to_string(), "two".to_string())])
    );
    assert_eq!(
        back,
        HashMap::from([("two".to_string(), "outcome".to_string())])
    );
}

#[test]
fn a_slide_renamed_and_back_is_not_renamed() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", &slide_body("Results"));
    git_commit(&deck.root, "first", &[]);
    let first = Revisions::commit(&deck.root, "HEAD").unwrap();
    git_rename(&deck, "two", "results", None);
    git_rename(&deck, "results", "two", None);

    let since = Revisions::renamed(&deck.deck_dir(), &first, "HEAD").unwrap();
    assert!(since.is_empty());
}
