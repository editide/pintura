#[cfg(unix)]
use std::collections::BTreeSet;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(unix)]
use std::sync::mpsc;

use pintura_model::{
    DiskFiles, FileSystem, Files, GitTree, Temporary, full_path, full_path_from, real_path,
    relative_path, within,
};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir() -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "pintura_model_files_test_{}_{}",
        std::process::id(),
        seq
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn replacing_a_file_writes_it_whole_and_leaves_nothing_beside_it() {
    let dir = temp_dir();
    let slides = dir.join("slides");
    std::fs::create_dir_all(&slides).unwrap();
    let one = slides.join("one.yaml");
    std::fs::write(&one, "title: Before").unwrap();

    Files::replace_text(&one, "title: After\n").unwrap();
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "title: After\n");
    let entries: Vec<_> = std::fs::read_dir(&slides).unwrap().collect();
    assert_eq!(entries.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_replaced_file_keeps_its_permissions() {
    let dir = temp_dir();
    let path = dir.join("comments.yaml");
    std::fs::write(&path, "[]").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

    Files::replace_text(&path, "- id: a1\n").unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_linked_file_stays_a_link_and_the_file_it_links_to_is_replaced() {
    let dir = temp_dir();
    std::fs::create_dir_all(dir.join("shared")).unwrap();
    std::fs::create_dir_all(dir.join("deck/slides")).unwrap();
    let target = dir.join("shared/one.yaml");
    std::fs::write(&target, "title: Before").unwrap();
    let link = dir.join("deck/slides/one.yaml");
    symlink(&target, &link).unwrap();

    Files::replace_text(&link, "title: After\n").unwrap();
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "title: After\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_does_not_exist_yet_is_created() {
    let dir = temp_dir();
    let path = dir.join("comments.yaml");
    Files::replace_text(&path, "- id: a1\n").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "- id: a1\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_read_only_file_is_refused() {
    let dir = temp_dir();
    let path = dir.join("comments.yaml");
    std::fs::write(&path, "[]\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();

    let err = Files::replace_text(&path, "- id: a1\n").unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]\n");

    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn temporary_restrict_sets_owner_only_permissions() {
    let dir = temp_dir();
    let root = dir.join("cache/pintura");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();

    Temporary::restrict(&root).unwrap();
    let mode = std::fs::metadata(&root).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn lexical_full_path_and_relative_path_preserve_symlinks_while_real_path_resolves_them() {
    let dir = temp_dir();
    let real_folder = dir.join("real_deck");
    std::fs::create_dir_all(real_folder.join("slides")).unwrap();
    std::fs::write(real_folder.join("slides/one.yaml"), "title: Hi").unwrap();

    let link_folder = dir.join("link_deck");
    symlink(&real_folder, &link_folder).unwrap();

    let slide_via_link = link_folder.join("slides/./one.yaml");
    let lex_full = full_path(&slide_via_link);
    assert!(lex_full.to_string_lossy().contains("link_deck"));
    assert_eq!(relative_path(&link_folder, &lex_full), "slides/one.yaml");

    let resolved = real_path(&slide_via_link);
    assert!(resolved.to_string_lossy().contains("real_deck"));
    assert!(within(&slide_via_link, &real_folder));
    assert!(!within(&dir.join("real_deck_other/a.png"), &real_folder));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn full_path_from_and_disk_files_work_correctly() {
    let p = full_path_from(Path::new("../theme/theme.yaml"), Path::new("/a/b/deck"));
    assert_eq!(p, PathBuf::from("/a/b/theme/theme.yaml"));
    assert_eq!(
        relative_path(Path::new("/a/b"), Path::new("/a/b/c/d.yaml")),
        "c/d.yaml"
    );
    assert_eq!(
        relative_path(Path::new("/a/b/deck"), Path::new("/a/b/theme")),
        "../theme"
    );
    assert_eq!(relative_path(Path::new("/a/b"), Path::new("/a/b")), ".");

    let dir = temp_dir();
    std::fs::write(dir.join("a.yaml"), "x: 1").unwrap();
    std::fs::write(dir.join("b.txt"), "y").unwrap();
    let disk = DiskFiles;
    let yamls = disk.files(&dir, "*.yaml");
    assert_eq!(yamls.len(), 1);
    assert!(yamls[0].ends_with("a.yaml"));
    assert_ne!(disk.stamp(&dir.join("a.yaml")), "0");
    assert_eq!(disk.stamp(&dir.join("missing.yaml")), "0");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn git_tree_reads_committed_files_and_book_keys() {
    let dir = temp_dir();
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init", "-q"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["config", "user.email", "test@example.com"]);
    std::fs::create_dir_all(dir.join("deck/slides")).unwrap();
    std::fs::create_dir_all(dir.join("book")).unwrap();
    std::fs::write(dir.join("formats.yaml"), "currency: { prefix: $ }\n").unwrap();
    std::fs::write(dir.join("book/model.yaml"), "name: Acme\n").unwrap();
    std::fs::write(dir.join("deck/slides/one.yaml"), "title: Hello\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-q", "-m", "init"]);

    // Modify working tree; GitTree should still read committed version.
    std::fs::write(dir.join("deck/slides/one.yaml"), "title: Modified\n").unwrap();

    let tree = GitTree::open(&dir, "HEAD").unwrap();
    assert!(tree.exists(&dir.join("deck/slides/one.yaml")));
    assert!(tree.directory_exists(&dir.join("deck/slides")));
    assert_eq!(
        tree.read_all_text(&dir.join("deck/slides/one.yaml")).unwrap(),
        "title: Hello\n"
    );
    assert!(tree.book_key(&dir.join("book")).is_some());
    assert!(tree.book_key(&dir.join("missing")).is_none());

    pintura_model::GitObjects::close(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn a_windows_path_keeps_its_drive() {
    use pintura_model::files::{full_path, relative_path};

    assert_eq!(full_path(Path::new(r"C:\decks\.\acme\..\gta")), Path::new(r"C:\decks\gta"));
    assert_eq!(full_path(Path::new("C:/decks/gta")).to_string_lossy(), r"C:\decks\gta");
    assert_eq!(relative_path(Path::new(r"C:\decks\gta"), Path::new(r"C:\decks\theme\a.yaml")), "../theme/a.yaml");
    assert_eq!(relative_path(Path::new(r"C:\decks"), Path::new(r"D:\books")), "D:/books");
}

#[test]
fn a_folder_holds_what_is_under_it_but_not_itself_or_a_longer_name() {
    use pintura_model::files::within;

    let folder = std::env::temp_dir().join("pintura-within");
    assert!(within(&folder.join("a").join("b.yaml"), &folder));
    assert!(!within(&folder, &folder));
    assert!(!within(&std::env::temp_dir().join("pintura-within-more"), &folder));
}

#[test]
fn a_repository_removed_after_it_was_found_is_no_longer_found() {
    use pintura_model::Revisions;
    use std::sync::mpsc;
    use std::time::Duration;

    let dir = temp_dir();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&dir).status().unwrap().success());
    assert!(Revisions::inside(&dir));
    std::fs::remove_dir_all(dir.join(".git")).unwrap();

    let (sender, receiver) = mpsc::channel();
    let root = dir.clone();
    std::thread::spawn(move || sender.send(Revisions::inside(&root)));

    assert_eq!(receiver.recv_timeout(Duration::from_secs(20)), Ok(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_file_being_replaced_reads_as_before_or_after_and_never_cut_short() {
    let dir = temp_dir();
    let path = dir.join("slide.yaml");
    let before = vec![b'a'; 64 * 1024];
    let after = vec![b'b'; 64 * 1024];
    std::fs::write(&path, &before).unwrap();
    let done = AtomicBool::new(false);
    let (reading, started) = mpsc::channel();

    let seen = std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut seen = BTreeSet::new();
            while !done.load(Ordering::Relaxed) {
                seen.insert(std::fs::read(&path).unwrap().len());
                let _ = reading.send(());
            }
            seen
        });
        // A slow machine can finish every write before the reader first runs, leaving it nothing to race.
        started.recv().unwrap();
        for write in 0..200 {
            let written = Files::replace_bytes(&path, if write % 2 == 0 { &after } else { &before });
            if written.is_err() {
                done.store(true, Ordering::Relaxed);
            }
            written.unwrap();
        }
        done.store(true, Ordering::Relaxed);
        reader.join().unwrap()
    });

    assert_eq!(seen, BTreeSet::from([64 * 1024]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_file_in_a_folder_that_takes_no_new_files_is_written_in_place() {
    let dir = temp_dir();
    let slides = dir.join("slides");
    std::fs::create_dir_all(&slides).unwrap();
    let one = slides.join("one.yaml");
    std::fs::write(&one, "title: Before\n").unwrap();
    std::fs::set_permissions(&slides, std::fs::Permissions::from_mode(0o500)).unwrap();

    let replaced = Files::replace_text(&one, "title: After\n");
    std::fs::set_permissions(&slides, std::fs::Permissions::from_mode(0o755)).unwrap();

    replaced.unwrap();
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "title: After\n");
    assert_eq!(std::fs::read_dir(&slides).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn a_file_another_program_holds_open_is_written_in_place() {
    use std::os::windows::fs::OpenOptionsExt;

    const SHARE_READ_AND_WRITE: u32 = 0x1 | 0x2;
    let dir = temp_dir();
    let one = dir.join("one.yaml");
    std::fs::write(&one, "title: Before").unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ_AND_WRITE).open(&one).unwrap();

    let replaced = Files::replace_text(&one, "title: After\n");
    drop(held);

    replaced.unwrap();
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "title: After\n");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn a_read_only_file_is_refused_as_writing_it_would_be() {
    let dir = temp_dir();
    let path = dir.join("comments.yaml");
    std::fs::write(&path, "[]\n").unwrap();
    let writable = std::fs::metadata(&path).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&path, read_only).unwrap();

    let err = Files::replace_text(&path, "- id: a1\n").unwrap_err();

    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]\n");
    std::fs::set_permissions(&path, writable).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Runs itself again under a file size limit, so writing the new contents fails partway as on a full disk.
#[cfg(unix)]
#[test]
fn a_file_whose_new_contents_fail_to_write_is_left_as_it_was() {
    const LIMITED: &str = "PINTURA_TEST_FILE_SIZE_LIMITED";
    if std::env::var_os(LIMITED).is_none() {
        let limited = Command::new("sh")
            .args(["-c", r#"trap '' XFSZ; ulimit -f 1; exec "$0" "$@""#])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "a_file_whose_new_contents_fail_to_write_is_left_as_it_was"])
            .env(LIMITED, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&limited.stdout);
        assert!(limited.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let dir = temp_dir();
    let one = dir.join("one.yaml");
    std::fs::write(&one, "title: Before\n").unwrap();

    Files::replace_bytes(&one, &vec![b'a'; 64 * 1024]).unwrap_err();

    assert_eq!(std::fs::read_to_string(&one).unwrap(), "title: Before\n");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_folder_that_does_not_exist_yet_is_made_for_its_user_alone() {
    let dir = temp_dir();
    let root = dir.join("cache/pintura");

    Temporary::restrict(&root).unwrap();

    assert_eq!(std::fs::metadata(&root).unwrap().permissions().mode() & 0o777, 0o700);
    let _ = std::fs::remove_dir_all(&dir);
}
