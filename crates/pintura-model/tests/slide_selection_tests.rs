use pintura_model::SlideSelection;
use std::collections::HashSet;

const IDS: [&str; 5] = ["cover", "summary", "growth", "cash", "debt"];

#[test]
fn ids_numbers_and_ranges_pick_slides_in_the_decks_order() {
    let selection = SlideSelection::parse("debt,1,2-3").unwrap();
    let picked = selection.pick(&IDS, |id| Some(*id)).unwrap();
    let owned: Vec<&str> = picked.into_iter().copied().collect();
    assert_eq!(owned, vec!["cover", "summary", "growth", "debt"]);
}

#[test]
fn a_slide_the_deck_lacks_is_refused() {
    let cases = [
        ("6", "no slide 6; the deck has 5"),
        ("3-9", "no slide 9; the deck has 5"),
        (
            "ending",
            "no slide 'ending'. Available: cover, summary, growth, cash, debt",
        ),
    ];
    for (list, message) in cases {
        let selection = SlideSelection::parse(list).unwrap();
        let err = selection.pick(&IDS, |id| Some(*id)).unwrap_err();
        assert_eq!(err.to_string(), message);
    }
}

#[test]
fn a_deck_without_ids_is_picked_by_number() {
    let selection = SlideSelection::parse("cover").unwrap();
    let err = selection.pick(&IDS, |_| None).unwrap_err();
    assert_eq!(
        err.to_string(),
        "no slide 'cover': this deck's slides are picked by number"
    );
}

#[test]
fn a_malformed_list_is_refused() {
    for list in ["", "1,,2", "3-1", "0"] {
        assert!(SlideSelection::parse(list).is_err(), "expected error for {list}");
    }
}

#[test]
fn split_separates_extra_ids_and_keeps_ranges() {
    let selection = SlideSelection::parse("1-2,cover,deleted").unwrap();
    let extra: HashSet<String> = ["deleted".to_string()].into_iter().collect();
    let (in_deck, matched) = selection.split(|id| IDS.contains(&id), &extra);
    assert_eq!(in_deck.ids(), &["cover".to_string()]);
    assert_eq!(in_deck.ranges(), &[(1, 2)]);
    assert_eq!(matched, extra);
}
