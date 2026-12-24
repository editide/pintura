mod common;

use std::fs;

use common::{DeckFixture, STYLES, Served, git, git_commit, git_rename, slide_body};
use pintura_edit::PageEdits;
use pintura_model::Revisions;
use serde_json::{Value, json};

fn commit_versions(deck: &DeckFixture, retitles: &[(&str, &str)]) -> Vec<String> {
    git_commit(&deck.root);
    let mut commits = vec![Revisions::commit(&deck.deck_dir(), "HEAD").unwrap()];
    for &(file, title) in retitles {
        let layout = if file.ends_with("one.yaml") {
            "cover"
        } else {
            "content"
        };
        deck.write(file, &format!("layout: {layout}\ntitle: {title}"));
        git(&deck.root, &["commit", "-q", "-am", title]);
        commits.push(Revisions::commit(&deck.deck_dir(), "HEAD").unwrap());
    }
    commits
}

#[tokio::test]
async fn compare_answers_with_the_revision_as_drawn_and_what_changed_since() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    let served = Served::start(&deck).await;

    let answer = served.get_json("/api/compare?base=HEAD").await;

    assert_eq!(answer["before"]["slides"][1]["title"], "Results in Results");
    let slides = answer["diff"]["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 1);
    assert_eq!(slides[0]["id"], "two");
    let items = slides[0]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "title");
}

#[tokio::test]
async fn versions_list_the_presentations_commits_and_a_comparison_describes_the_one_it_is_against() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    git(&deck.root, &["commit", "-q", "-am", "retitled"]);
    let served = Served::start(&deck).await;

    let versions = served.get_json("/api/versions").await;
    let first = versions[1]["commit"].as_str().unwrap();
    let compare = served.get_json(&format!("/api/compare?base={first}")).await;

    assert_eq!(versions.as_array().unwrap().len(), 2);
    assert_eq!(versions[0]["subject"], "retitled");
    assert_eq!(versions[0]["number"], 2);
    assert_eq!(compare["version"]["subject"], "first");
    assert_eq!(compare["version"]["number"], 1);
    assert_eq!(compare["diff"]["slides"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn compare_without_a_revision_shows_the_last_saves_changes_when_nothing_is_unsaved() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    git(&deck.root, &["commit", "-q", "-am", "retitled"]);
    deck.write(
        "deck/comments.yaml",
        "- { id: a1, slide: two, at: [0, 0], text: Shorter }\n",
    );
    let served = Served::start(&deck).await;

    let compare = served.get_json("/api/compare").await;

    assert_eq!(compare["version"]["number"], 1);
    assert_eq!(compare["lastSave"]["subject"], "retitled");
    let slides = compare["diff"]["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 1);
    assert_eq!(slides[0]["id"], "two");
}

#[tokio::test]
async fn compare_without_a_revision_shows_the_unsaved_changes_when_there_are_some() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Changed");
    git(&deck.root, &["commit", "-q", "-am", "retitled"]);
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: Unsaved");
    let served = Served::start(&deck).await;

    let compare = served.get_json("/api/compare").await;

    assert_eq!(compare["version"]["number"], 2);
    assert!(compare.get("lastSave").is_none());
    let slides = compare["diff"]["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 1);
    assert_eq!(slides[0]["id"], "one");
}

#[tokio::test]
async fn compare_without_a_revision_shows_no_changes_on_the_first_version() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    let served = Served::start(&deck).await;

    let compare = served.get_json("/api/compare").await;

    assert_eq!(compare["version"]["number"], 1);
    assert!(compare.get("lastSave").is_none());
    assert_eq!(compare["diff"]["slides"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn compare_between_two_versions_draws_the_later_one_as_the_after_side() {
    let deck = DeckFixture::new();
    let commits = commit_versions(
        &deck,
        &[
            ("deck/slides/two.yaml", "Second"),
            ("deck/slides/one.yaml", "Third"),
        ],
    );
    deck.write("deck/slides/two.yaml", "layout: content\ntitle: Unsaved");
    let served = Served::start(&deck).await;

    let compare = served
        .get_json(&format!(
            "/api/compare?base={}&head={}",
            commits[0], commits[1]
        ))
        .await;

    assert_eq!(compare["version"]["number"], 1);
    assert_eq!(compare["head"]["number"], 2);
    assert_eq!(compare["after"]["slides"][1]["title"], "Second");
    let slides = compare["diff"]["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 1);
    assert_eq!(slides[0]["id"], "two");
}

#[tokio::test]
async fn a_slides_history_steps_through_the_versions_that_changed_how_it_draws() {
    let deck = DeckFixture::new();
    let commits = commit_versions(
        &deck,
        &[
            ("deck/slides/two.yaml", "Second"),
            ("deck/slides/one.yaml", "Third"),
            ("deck/slides/two.yaml", "Fourth"),
        ],
    );
    let served = Served::start(&deck).await;

    let from_latest = served
        .get(&format!("/api/history?slide=two&before={}", commits[2]))
        .await;
    let from_first = served
        .get(&format!("/api/history?slide=two&before={}", commits[0]))
        .await;
    let forward = served
        .get(&format!("/api/history?slide=two&after={}", commits[1]))
        .await;
    let past_newest = served
        .get(&format!("/api/history?slide=two&after={}", commits[3]))
        .await;

    let older = from_latest.json();
    assert_eq!(older["base"]["number"], 1);
    assert_eq!(older["head"]["number"], 2);
    assert_eq!(from_first.status, 404);
    let newer = forward.json();
    assert_eq!(newer["base"]["number"], 3);
    assert_eq!(newer["head"]["number"], 4);
    assert_eq!(past_newest.status, 404);
}

#[tokio::test]
async fn a_version_stepped_to_names_the_slides_it_draws_as_the_working_tree_does() {
    let deck = DeckFixture::new();
    let commits = commit_versions(
        &deck,
        &[
            ("deck/slides/two.yaml", "Second"),
            ("deck/slides/one.yaml", "Third"),
        ],
    );
    let served = Served::start(&deck).await;

    let compare = served
        .get_json(&format!(
            "/api/compare?base={}&head={}",
            commits[0], commits[1]
        ))
        .await;

    let latest: Vec<&str> = compare["latest"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    assert_eq!(latest, vec!["two"]);
}

#[tokio::test]
async fn a_slides_history_counts_a_theme_change_that_restyles_it() {
    let deck = DeckFixture::new();
    commit_versions(&deck, &[("deck/slides/two.yaml", "Second")]);
    deck.write(
        "theme/styles.yaml",
        &STYLES.replace("size: 28", "size: 30"),
    );
    git(&deck.root, &["commit", "-q", "-am", "bigger titles"]);
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: Fourth");
    git(&deck.root, &["commit", "-q", "-am", "retitled one"]);
    let served = Served::start(&deck).await;
    let versions = served.get_json("/api/versions").await;
    let latest_base = versions[1]["commit"].as_str().unwrap();

    let step = served
        .get_json(&format!("/api/history?slide=two&before={latest_base}"))
        .await;

    assert_eq!(step["head"]["subject"], "bigger titles");
}

#[tokio::test]
async fn compare_pairs_a_slide_renamed_since_the_revision_with_the_slide_it_was() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", &slide_body("Results"));
    git_commit(&deck.root);
    let first = Revisions::commit(&deck.deck_dir(), "HEAD").unwrap();
    git_rename(&deck, "two", "results", Some("Retitled"));
    let served = Served::start(&deck).await;

    let compare = served.get_json(&format!("/api/compare?base={first}")).await;
    let diff = &compare["diff"];

    let slides = diff["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 1);
    assert_eq!(slides[0]["id"], "results");
    assert_eq!(slides[0]["status"], "changed");
    assert_eq!(diff["renamed"]["results"], "two");
}

#[tokio::test]
async fn a_slides_history_follows_it_through_its_renames_under_the_name_each_version_has_it_by() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", &slide_body("First"));
    git_commit(&deck.root);
    let mut commits = vec![Revisions::commit(&deck.deck_dir(), "HEAD").unwrap()];

    git_rename(&deck, "two", "results", Some("Second"));
    commits.push(Revisions::commit(&deck.deck_dir(), "HEAD").unwrap());

    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: Third");
    git(&deck.root, &["commit", "-q", "-am", "third"]);
    commits.push(Revisions::commit(&deck.deck_dir(), "HEAD").unwrap());

    deck.write("deck/slides/results.yaml", &slide_body("Fourth"));
    git(&deck.root, &["commit", "-q", "-am", "fourth"]);
    commits.push(Revisions::commit(&deck.deck_dir(), "HEAD").unwrap());

    git_rename(&deck, "results", "outcome", None);
    commits.push(Revisions::commit(&deck.deck_dir(), "HEAD").unwrap());

    let served = Served::start(&deck).await;

    let older = served
        .get_json(&format!("/api/history?slide=outcome&before={}", commits[4]))
        .await;
    let oldest = served
        .get_json(&format!("/api/history?slide=results&before={}", commits[2]))
        .await;
    let newer = served
        .get_json(&format!("/api/history?slide=two&after={}", commits[0]))
        .await;
    let past_newest = served
        .get(&format!("/api/history?slide=results&after={}", commits[3]))
        .await;

    assert_eq!(
        (older["head"]["number"].as_i64(), older["slide"].as_str()),
        (Some(4), Some("results"))
    );
    assert_eq!(
        (oldest["head"]["number"].as_i64(), oldest["slide"].as_str()),
        (Some(2), Some("results"))
    );
    assert_eq!(
        (newer["head"]["number"].as_i64(), newer["slide"].as_str()),
        (Some(2), Some("results"))
    );
    assert_eq!(past_newest.status, 404);
    assert_eq!(past_newest.json()["slide"], "outcome");
}

#[tokio::test]
async fn reverting_a_renamed_slide_writes_it_back_as_the_slide_it_was() {
    let deck = DeckFixture::new();
    deck.write("deck/slides/two.yaml", &slide_body("Results"));
    let committed = deck.read("deck/slides/two.yaml");
    git_commit(&deck.root);
    let first = Revisions::commit(&deck.deck_dir(), "HEAD").unwrap();
    git_rename(&deck, "two", "results", Some("Retitled"));
    let served = Served::start(&deck).await;
    let revert = json!({ "base": first, "slide": "results" });

    let reverted = served.post_json("/api/revert", &revert).await;

    assert_eq!(reverted.status, 200);
    assert_eq!(deck.read("deck/slides/results.yaml"), committed);
}

#[tokio::test]
async fn saving_commits_a_nudge_under_its_draft_and_leaves_an_agents_edit_unsaved() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    let served = Served::start(&deck).await;
    deck.write("deck/slides/one.yaml", "layout: cover\ntitle: An agent's");
    let edit_res = served
        .post_json(
            "/api/edit",
            &json!({
                "slide": "two",
                "edits": [{ "path": "title.frame", "source": null, "numbers": [60.0, 180.0, 840.0, 90.0] }]
            }),
        )
        .await;
    assert_eq!(edit_res.status, 200);
    let unsaved = served.get_json("/api/save").await;
    let draft = served.get_json("/api/save/draft").await;

    let response = served.post_json("/api/save", &json!({})).await;
    assert_eq!(response.status, 200);
    let saved = response.json();
    let after = served.get_json("/api/save").await;

    assert_eq!(unsaved["unsaved"], true);
    assert_eq!(unsaved["next"], 2);
    let slides: Vec<&str> = unsaved["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    assert_eq!(slides, vec!["two"]);
    assert_eq!(unsaved["shared"], false);
    assert_eq!(unsaved["edited"], true);
    assert_eq!(draft["message"], "Rearranged slide 2");
    assert!(draft.get("mixed").is_none());
    assert_eq!(saved["number"], 2);
    assert_eq!(saved["subject"], "Rearranged slide 2");
    assert_eq!(after["unsaved"], true);
    assert_eq!(after["slides"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn saving_the_files_the_box_names_drafts_and_commits_only_their_part() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    let served = Served::start(&deck).await;
    for slide in ["one", "two"] {
        let res = served
            .post_json(
                "/api/edit",
                &json!({
                    "slide": slide,
                    "edits": [{ "path": "title.frame", "source": null, "numbers": [60.0, 180.0, 840.0, 90.0] }]
                }),
            )
            .await;
        assert_eq!(res.status, 200);
    }
    let whole = served.get_json("/api/save/draft").await;
    let chosen = served
        .get_json("/api/save/draft?files=deck/slides/two.yaml")
        .await;

    let response = served
        .post_json(
            "/api/save",
            &json!({ "files": ["deck/slides/two.yaml"] }),
        )
        .await;
    let after = served.get_json("/api/save").await;

    let labels: Vec<&str> = whole["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, vec!["Slide 1", "Slide 2"]);
    assert_eq!(whole["message"], "Rearranged slides 1 and 2");
    assert_eq!(chosen["message"], "Rearranged slide 2");
    assert!(response.is_success());
    let slides: Vec<&str> = after["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    assert_eq!(slides, vec!["one"]);
}

#[tokio::test]
async fn a_broken_last_version_still_drafts_a_save_and_lists_versions() {
    let deck = DeckFixture::new();
    git_commit(&deck.root);
    let conflicting = "- id: abcd\n  variants:\n    - slide: two\n";
    deck.write("deck/picks.yaml", conflicting);
    git(&deck.root, &["add", "deck/picks.yaml"]);
    git(&deck.root, &["commit", "-q", "-m", "broken"]);
    fs::remove_file(deck.path_to("deck/picks.yaml")).unwrap();
    PageEdits::wrote(
        &deck.deck_dir(),
        &deck.path_to("deck/picks.yaml"),
        Some(conflicting),
    );
    let served = Served::start(&deck).await;

    let compare = served.get("/api/compare").await;
    let versions: Value = served.get_json("/api/versions").await;
    let draft_response = served.get("/api/save/draft").await;
    let draft = draft_response.json();
    let save_response = served.post_json("/api/save", &json!({})).await;
    let saved = save_response.json();

    assert_eq!(compare.status, 409);
    assert_eq!(versions.as_array().unwrap().len(), 2);
    assert_eq!(draft_response.status, 200);
    assert_eq!(draft["message"], "Edited the presentation's files");
    assert_eq!(save_response.status, 200);
    assert_eq!(saved["number"], 3);
}
