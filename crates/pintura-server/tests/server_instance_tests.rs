mod common;

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::DeckFixture;
use pintura_server::{Browser, HeadlessServer, InstanceRegistry, ServerInstance, Viewers};

#[test]
fn a_server_is_found_by_its_process_in_the_registry() {
    let fixture = DeckFixture::new();
    let registry = InstanceRegistry::new(fixture.path_to("servers"));
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let port = listener.local_addr().unwrap().port();
    let pid = std::process::id();
    let instance = ServerInstance::new(
        pid,
        fixture.root.to_string_lossy().into_owned(),
        port,
        true,
        Some(ServerInstance::current_build()),
        None,
    );
    registry.register(&instance).unwrap();

    let found = registry.find_by_pid(pid);
    let other = registry.find_by_pid(pid + 1);
    drop(listener);

    let found = found.expect("registered live instance should be found");
    assert_eq!(found.url(), format!("http://127.0.0.1:{port}"));
    assert!(other.is_none());
}

#[test]
fn a_preview_instance_uses_localhost_and_a_headless_one_uses_loopback_ip() {
    let preview = ServerInstance::new(1, "/deck", 5000, false, None, None);
    let headless = ServerInstance::new(2, "/deck", 5001, true, None, None);

    assert_eq!(preview.url(), "http://localhost:5000");
    assert_eq!(headless.url(), "http://127.0.0.1:5001");
}

#[test]
fn stale_records_with_dead_pid_or_unanswered_port_are_pruned_by_find() {
    let fixture = DeckFixture::new();
    let registry = InstanceRegistry::new(fixture.path_to("servers"));
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let open_port = listener.local_addr().unwrap().port();

    let dead_pid = ServerInstance::new(
        999_999_999,
        fixture.root.to_string_lossy().into_owned(),
        open_port,
        false,
        None,
        None,
    );
    registry.register(&dead_pid).unwrap();
    assert!(registry.find(&fixture.root, false).is_none());
    assert!(!registry.folder().join("999999999.json").exists());

    // Closed port on our own live PID is also treated as stale and pruned.
    // It is a reserved one, since a test running in parallel could be given a port freed here.
    let closed_port = ServerInstance::new(
        std::process::id(),
        fixture.root.to_string_lossy().into_owned(),
        1,
        false,
        None,
        None,
    );
    registry.register(&closed_port).unwrap();
    assert!(registry.find(Path::new(&fixture.root), false).is_none());
    assert!(!registry.folder().join(format!("{}.json", std::process::id())).exists());
}

#[test]
fn viewers_retire_waits_for_active_requests_then_stops_immediately() {
    let stopped = Arc::new(AtomicUsize::new(0));
    let stopped_clone = Arc::clone(&stopped);
    let viewers = Viewers::new(Duration::from_secs(300), move || {
        stopped_clone.fetch_add(1, Ordering::SeqCst);
    });
    let active = viewers.connect();

    viewers.retire();
    let while_active = stopped.load(Ordering::SeqCst);
    drop(active);

    assert_eq!(while_active, 0);
    assert_eq!(stopped.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn viewers_stops_after_grace_when_expected_page_never_connects() {
    let viewers = Viewers::with_grace(Duration::from_millis(40));

    viewers.expect();

    tokio::time::timeout(Duration::from_secs(5), viewers.stopped())
        .await
        .expect("viewers should stop after grace period");
}

#[tokio::test]
async fn viewers_stops_after_last_viewer_leaves_and_reconnect_cancels_the_countdown() {
    let viewers = Viewers::with_grace(Duration::from_millis(80));
    let first = viewers.connect();

    drop(first);
    let second = viewers.connect();
    tokio::time::sleep(Duration::from_millis(120)).await;
    let stopped_while_connected = viewers.is_stopped();
    drop(second);

    assert!(!stopped_while_connected);
    tokio::time::timeout(Duration::from_secs(5), viewers.stopped())
        .await
        .expect("viewers should stop after last viewer disconnects");
}

#[test]
fn browser_picks_the_right_opener_for_each_platform() {
    assert_eq!(Browser::openers(true, false, None), vec!["explorer.exe"]);
    assert_eq!(Browser::openers(false, true, None), vec!["open"]);
    assert_eq!(
        Browser::openers(false, false, Some("Ubuntu")),
        vec!["wslview", "explorer.exe"]
    );
    assert_eq!(Browser::openers(false, false, None), vec!["xdg-open"]);
}

#[test]
fn a_headless_server_starts_holding_none_of_the_commands_standard_streams() {
    let fixture = DeckFixture::new();

    let start = HeadlessServer::start_info(&fixture.path_to("deck"), &fixture.root).unwrap();

    assert!(!start.redirect_stdin);
    assert!(!start.redirect_stdout);
    assert!(!start.redirect_stderr);
    if cfg!(windows) {
        assert!(start.use_shell_execute);
    } else {
        assert_eq!(start.program, "/bin/sh");
        assert!(
            start.args[1].contains("</dev/null"),
            "args[1] was {}",
            start.args[1]
        );
    }
}

#[tokio::test]
async fn a_preview_running_another_build_isnt_borrowed_to_draw() {
    let fixture = DeckFixture::new();
    let registry = InstanceRegistry::new(fixture.path_to("servers"));
    let preview = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let headless = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let preview_port = preview.local_addr().unwrap().port();
    let headless_port = headless.local_addr().unwrap().port();
    let root_str = fixture.root.to_string_lossy().into_owned();

    // The registry trusts only a live process; git waits on its open input on every system.
    let mut server = Command::new("git")
        .args(["hash-object", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn git hash-object");

    registry
        .register(&ServerInstance::new(
            std::process::id(),
            root_str.clone(),
            preview_port,
            false,
            Some("older".to_string()),
            None,
        ))
        .unwrap();
    registry
        .register(&ServerInstance::new(
            server.id(),
            root_str,
            headless_port,
            true,
            Some(ServerInstance::current_build()),
            None,
        ))
        .unwrap();

    let url = HeadlessServer::find(&fixture.root, &registry).await.unwrap();

    drop(preview);
    drop(headless);
    drop(server.stdin.take());
    let _ = server.wait();

    assert_eq!(url, format!("http://127.0.0.1:{headless_port}"));
}

#[test]
fn stop_does_not_kill_a_process_whose_start_time_does_not_match() {
    let fixture = DeckFixture::new();
    let registry = InstanceRegistry::new(fixture.path_to("servers"));
    let stale = ServerInstance::new(
        std::process::id(),
        fixture.root.to_string_lossy().into_owned(),
        5555,
        true,
        Some("older".to_string()),
        Some(1),
    );
    registry.register(&stale).unwrap();

    HeadlessServer::stop(&stale, &registry);

    // This process survived and the stale record was removed.
    assert!(registry.find_by_pid(std::process::id()).is_none());
    assert!(
        !registry
            .folder()
            .join(format!("{}.json", std::process::id()))
            .exists()
    );
}

#[tokio::test]
async fn a_headless_server_that_stops_before_registering_names_its_log() {
    let fixture = DeckFixture::new();
    let registry = InstanceRegistry::new(fixture.path_to("servers"));
    let mut process = Command::new(std::env::current_exe().unwrap())
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn short-lived process");
    let log = fixture.path_to("server.log");

    let err = HeadlessServer::wait_for_registration(&mut process, &registry, &log)
        .await
        .expect_err("short-lived process should fail registration");

    let _ = process.wait();
    assert!(
        err.to_string().contains(log.to_string_lossy().as_ref()),
        "error message '{}' did not name log '{}'",
        err,
        log.display()
    );
}

#[tokio::test]
async fn retire_or_stop_falls_back_to_stop_when_endpoint_unreachable() {
    let fixture = DeckFixture::new();
    let registry = InstanceRegistry::new(fixture.path_to("servers"));
    let unused = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let port = unused.local_addr().unwrap().port();
    drop(unused);

    let stale = ServerInstance::new(
        std::process::id(),
        fixture.root.to_string_lossy().into_owned(),
        port,
        true,
        Some("older".to_string()),
        Some(1),
    );
    registry.register(&stale).unwrap();

    HeadlessServer::retire_or_stop(&stale, &registry).await;

    assert!(
        !registry
            .folder()
            .join(format!("{}.json", std::process::id()))
            .exists()
    );
}
