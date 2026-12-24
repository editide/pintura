mod common;

use std::env;

use common::{DeckFixture, git_commit};
use pintura_edit::{PageEdits, Saves};

/// Alone in its file, since it changes the environment of the whole test process.
#[test]
fn saving_without_a_git_identity_commits_as_the_account() {
    let deck = DeckFixture::new();
    git_commit(&deck.root, "first", &[]);
    deck.write("gitconfig", "");
    // SAFETY: no other thread of this process reads or writes the environment.
    unsafe {
        env::set_var("GIT_CONFIG_GLOBAL", deck.path_to("gitconfig"));
        env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        env::set_var("USER", "ana");
        for identity in ["GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL", "EMAIL"] {
            env::remove_var(identity);
        }
    }
    let before = deck.read("deck/slides/two.yaml");
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    PageEdits::wrote(&deck.deck_dir(), &deck.path_to("deck/slides/two.yaml"), Some(&before));

    let saved = Saves::save(&deck.deck_dir(), Some("Retitled"), None, None).unwrap();

    assert_eq!(saved.author, "ana");
    assert_eq!(saved.subject, "Retitled");
}
