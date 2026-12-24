#[path = "../../pintura-edit/tests/common/mod.rs"]
mod common;

use std::cell::Cell;
use std::fs::{self, File};
use std::time::{Duration, SystemTime};

use common::DeckFixture;
use pintura_export::PictureCache;

#[test]
fn a_picture_encoded_once_is_read_back_without_encoding_again() {
    let deck = DeckFixture::new();
    let folder = deck.root.join("pictures");
    let encodings = Cell::new(0);
    let encode = |bytes: Option<Vec<u8>>| {
        encodings.set(encodings.get() + 1);
        bytes
    };
    PictureCache::new(&folder).get(&[1, 2, 3], "webp", || encode(Some(vec![9, 8])));

    let again = PictureCache::new(&folder).get(&[1, 2, 3], "webp", || encode(Some(vec![7])));

    assert_eq!(again, Some(vec![9, 8]));
    assert_eq!(encodings.get(), 1);
}

#[test]
fn a_picture_with_no_encoding_is_remembered_as_having_none() {
    let deck = DeckFixture::new();
    let cache = PictureCache::new(deck.root.join("pictures"));
    cache.get(&[1, 2, 3], "webp", || None);

    let again = cache.get(&[1, 2, 3], "webp", || panic!("encoded again"));

    assert_eq!(again, None);
}

#[test]
fn a_changed_picture_encoding_or_build_is_encoded_afresh() {
    let deck = DeckFixture::new();
    let folder = deck.root.join("pictures");
    let cache = PictureCache::for_build(&folder, b"one");
    cache.get(&[1, 2, 3], "webp", || Some(vec![9]));

    let edited = cache.get(&[1, 2, 4], "webp", || Some(vec![8]));
    let narrower = cache.get(&[1, 2, 3], "webp width 700", || Some(vec![7]));
    let rebuilt = PictureCache::for_build(&folder, b"two").get(&[1, 2, 3], "webp", || Some(vec![6]));

    assert_eq!((edited, narrower, rebuilt), (Some(vec![8]), Some(vec![7]), Some(vec![6])));
}

#[test]
fn an_entry_unused_for_a_month_is_deleted() {
    let deck = DeckFixture::new();
    let folder = deck.root.join("pictures");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("recent"), "").unwrap();
    File::create(folder.join("stale"))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60))
        .unwrap();

    PictureCache::new(&folder).get(&[1, 2, 3], "webp", || Some(vec![9]));

    assert!(!folder.join("stale").exists());
    assert!(folder.join("recent").exists());
}
