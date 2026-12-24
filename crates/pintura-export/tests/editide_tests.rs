#[path = "../../pintura-loader/tests/common/mod.rs"]
mod common;
#[path = "common/fake_editide.rs"]
mod fake_editide;

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use common::TempFolder;
use fake_editide::FakeEditide;
use pintura_export::node::Object;
use pintura_export::tools::object;
use pintura_export::{AccountPlan, EditideTools, ToolHost};
use serde_json::{Value, json};

const WHOAMI: &str = "GET /api/auth/whoami";
const LIMITED: &str = r#"{ "error": "Rate limit exceeded" }"#;
const PLAN: &str = r#"{ "authenticated": true, "product": "api", "tier": "max" }"#;

type Waits = Rc<RefCell<Vec<Duration>>>;

fn tools(editide: &FakeEditide) -> (EditideTools, Waits) {
    let waits = Waits::default();
    let heard = Rc::clone(&waits);
    let tools = EditideTools::new(&editide.url, "key-1", Box::new(move |wait| heard.borrow_mut().push(wait))).unwrap();
    (tools, waits)
}

fn uploaded() -> FakeEditide {
    FakeEditide::new().answer("GET /version", 200, r#"{ "version": "1.0.7" }"#).answer(
        "POST /api/presentations",
        200,
        r#"{ "file_id": "deck-1", "filename": "deck.pptx" }"#,
    )
}

/// Opens a deck and calls `tool` on it.
fn call(editide: &FakeEditide, tool: &str, input: Object) -> (Result<Value, String>, Vec<Duration>) {
    let folder = TempFolder::new();
    let deck = folder.path_to("deck.pptx");
    fs::write(&deck, "pptx").unwrap();
    let (tools, waits) = tools(editide);
    let answer = tools.open(&deck).and_then(|session| session.call(tool, input));
    let waits = waits.borrow().clone();
    (answer, waits)
}

#[test]
fn a_tool_call_names_the_deck_sends_the_key_and_answers_the_tools_data() {
    let editide = uploaded().answer(
        "POST /api/tools/list_slides",
        200,
        r#"{ "success": true, "message": "", "data": "[{\"index\":1}]" }"#,
    );

    let (answer, _) = call(&editide, "list_slides", object(json!({ "mode": "brief" })));

    assert_eq!(answer.unwrap(), json!([{ "index": 1 }]));
    let last = editide.seen().pop().unwrap();
    assert_eq!(last.route, "POST /api/tools/list_slides");
    assert_eq!(last.headers["x-api-key"], "key-1");
    let body: Value = serde_json::from_slice(&last.body).unwrap();
    assert_eq!(body, json!({ "mode": "brief", "presentation_id": "deck-1" }));
}

#[test]
fn a_tool_that_answers_only_a_message_answers_its_text() {
    let editide =
        uploaded().answer("POST /api/tools/edit_slide", 200, r#"{ "success": true, "message": "Slide 1 updated" }"#);

    assert_eq!(call(&editide, "edit_slide", Object::new()).0.unwrap(), "Slide 1 updated");
}

#[test]
fn a_throttled_call_is_retried_until_it_goes_through() {
    let route = "POST /api/tools/add_slide";
    let editide = uploaded().answer(route, 429, LIMITED).answer(route, 429, LIMITED).answer(
        route,
        200,
        r#"{ "success": true, "data": { "index": 2 } }"#,
    );

    let (answer, _) = call(&editide, "add_slide", Object::new());

    assert_eq!(answer.unwrap()["index"], 2);
    assert_eq!(editide.count(route), 3);
}

#[test]
fn a_throttled_call_waits_as_long_as_retry_after_asks() {
    let editide =
        FakeEditide::new().answer_with(WHOAMI, 429, LIMITED, &[("Retry-After", "30")]).answer(WHOAMI, 200, PLAN);
    let (tools, waits) = tools(&editide);

    tools.plan().unwrap();

    assert_eq!(*waits.borrow(), [Duration::from_secs(30)]);
}

#[test]
fn retry_after_can_name_a_date() {
    let until = (chrono::Utc::now() + Duration::from_secs(60)).format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let editide =
        FakeEditide::new().answer_with(WHOAMI, 429, LIMITED, &[("Retry-After", &until)]).answer(WHOAMI, 200, PLAN);
    let (tools, waits) = tools(&editide);

    tools.plan().unwrap();

    let waited = waits.borrow()[0].as_secs();
    assert!((50..=60).contains(&waited), "{waited}");
}

#[test]
fn a_throttled_call_whose_retry_after_outlasts_five_minutes_fails_without_waiting() {
    let editide = FakeEditide::new().answer_with(WHOAMI, 429, LIMITED, &[("Retry-After", "600")]);
    let (tools, waits) = tools(&editide);

    let failure = tools.plan().unwrap_err();

    assert!(failure.contains("still throttling after 5 minutes"), "{failure}");
    assert!(waits.borrow().is_empty());
    assert_eq!(editide.seen().len(), 1);
}

#[test]
fn a_failed_tool_says_which_tool_and_why() {
    let editide = uploaded().answer(
        "POST /api/tools/edit_slide",
        400,
        r#"{ "success": false, "message": "Element 'title' not found on slide 3" }"#,
    );

    let failure = call(&editide, "edit_slide", Object::new()).0.unwrap_err();

    assert_eq!(failure, "edit_slide failed: Element 'title' not found on slide 3");
}

#[test]
fn a_rejected_key_says_how_to_sign_in_again() {
    let editide = FakeEditide::new().answer("GET /version", 200, r#"{ "version": "1.0.7" }"#).answer(
        "POST /api/presentations",
        401,
        r#"{ "error": "Invalid API key" }"#,
    );

    let failure = call(&editide, "list_slides", Object::new()).0.unwrap_err();

    assert!(failure.contains("pintura --login") && failure.contains("EDITIDE_API_KEY"), "{failure}");
}

#[test]
fn a_keys_plan_is_read_from_whoami() {
    let editide = FakeEditide::new().answer(
        WHOAMI,
        200,
        r#"{ "authenticated": true, "product": "api", "tier": "max", "slides_delivered_this_period": 112,
             "tier_definition": { "monthly_slides_included": 750 } }"#,
    );

    let plan = tools(&editide).0.plan().unwrap();

    let expected =
        AccountPlan { product: "api".to_string(), tier: "max".to_string(), slides_used: 112, slides_included: 750 };
    assert_eq!(plan, expected);
    let seen = editide.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].headers["x-api-key"], "key-1");
    assert!(seen[0].headers["user-agent"].starts_with("Pintura/"));
}

#[test]
fn an_html_error_page_is_named_by_its_status_rather_than_printed() {
    let page = "<html>\n<head><title>403 Forbidden</title></head>\n</html>\n";
    let editide = FakeEditide::new().answer(WHOAMI, 403, page);

    let failure = tools(&editide).0.plan().unwrap_err();

    assert_eq!(failure, "checking your plan failed: editide answered 403 (Forbidden)");
}

#[test]
fn a_redirect_is_refused_rather_than_followed_with_the_key() {
    let elsewhere = FakeEditide::new().answer(WHOAMI, 200, PLAN);
    let location = format!("{}/api/auth/whoami", elsewhere.url);
    let editide = FakeEditide::new().answer_with(WHOAMI, 302, "", &[("Location", &location)]);

    let failure = tools(&editide).0.plan().unwrap_err();

    assert!(failure.contains("editide answered 302"), "{failure}");
    assert!(elsewhere.seen().is_empty());
}

#[test]
fn an_unreachable_api_says_so_once_its_retries_run_out() {
    let editide = FakeEditide::new().hang_up(WHOAMI);
    let (tools, waits) = tools(&editide);

    let failure = tools.plan().unwrap_err();

    assert!(failure.contains("checking your plan failed: couldn't reach editide at http://127.0.0.1:"), "{failure}");
    assert_eq!(*waits.borrow(), [1, 2, 4].map(Duration::from_secs));
}

#[test]
fn a_spent_plan_passes_on_what_editide_says_to_do() {
    let folder = TempFolder::new();
    let deck = folder.path_to("deck.pptx");
    fs::write(&deck, "pptx").unwrap();
    let editide = uploaded().answer(
        "GET /api/presentations/deck-1",
        402,
        r#"{ "error": "Monthly slide limit reached. Upgrade your plan to continue.", "code": "slide_quota_exceeded" }"#,
    );
    let (tools, _) = tools(&editide);

    let failure = tools.open(&deck).unwrap().save(&folder.path_to("out.pptx")).unwrap_err();

    assert!(failure.contains("Monthly slide limit reached. Upgrade your plan to continue."), "{failure}");
    assert!(!folder.path_to("out.pptx").exists());
}

#[test]
fn an_older_api_is_refused_before_anything_is_uploaded() {
    for (version, taken) in [("1.0.5", false), ("", false), ("1.0.7-rc1", true), ("1.0.10", true), ("2.0", true)] {
        let editide = FakeEditide::new()
            .answer("GET /version", 200, json!({ "version": version }).to_string())
            .answer("POST /api/presentations", 200, r#"{ "file_id": "deck-1" }"#)
            .answer("POST /api/tools/list_slides", 200, r#"{ "success": true, "data": [] }"#);

        let (answer, _) = call(&editide, "list_slides", Object::new());

        assert_eq!(answer.is_ok(), taken, "{version}: {answer:?}");
        assert_eq!(editide.count("POST /api/presentations"), usize::from(taken), "{version}");
        if let Err(failure) = answer {
            assert!(failure.contains(&format!("runs version {version}, older than the 1.0.7")), "{failure}");
        }
    }
}

#[test]
fn a_picture_is_attached_to_the_deck_and_named_by_its_attachment_id() {
    let folder = TempFolder::new();
    let (deck, picture) = (folder.path_to("deck.pptx"), folder.path_to("logo.png"));
    fs::write(&deck, "pptx").unwrap();
    fs::write(&picture, b"\x89png\r\n\0").unwrap();
    let editide = uploaded().answer(
        "POST /api/presentations/deck-1/attachments",
        200,
        r#"{ "attachment_id": "att-7", "filename": "logo.png" }"#,
    );
    let (tools, _) = tools(&editide);

    let uri = tools.open(&deck).unwrap().attach(&picture).unwrap();

    assert_eq!(uri, "att-7");
    let last = editide.seen().pop().unwrap();
    assert!(last.text().contains("name=\"file\"; filename=\"logo.png\""));
    assert!(last.body.windows(7).any(|bytes| bytes == b"\x89png\r\n\0"));
}

#[test]
fn saving_downloads_the_deck_as_the_tools_left_it_however_large() {
    let folder = TempFolder::new();
    let (deck, output) = (folder.path_to("deck.pptx"), folder.path_to("out.pptx"));
    fs::write(&deck, "pptx").unwrap();
    // Past the 10 MB the HTTP client reads by default.
    let edited = vec![7; 11 * 1024 * 1024];
    let editide = uploaded().answer("GET /api/presentations/deck-1", 200, &edited);
    let (tools, _) = tools(&editide);

    tools.open(&deck).unwrap().save(&output).unwrap();

    assert!(fs::read(&output).unwrap() == edited);
}

#[test]
fn the_key_goes_only_to_an_https_address_or_to_this_machine() {
    let cases = [
        ("https://cloud.editide.com", Some("https://cloud.editide.com/")),
        ("http://localhost:5000", Some("http://localhost:5000/")),
        ("http://127.0.0.1:8080", Some("http://127.0.0.1:8080/")),
        ("http://cloud.editide.com", None),
        ("http://localhost.example.com", None),
        ("http://localhost@example.com", None),
        ("ftp://cloud.editide.com", None),
        ("cloud.editide.com", None),
        ("", None),
    ];
    for (url, taken) in cases {
        match (EditideTools::address(url), taken) {
            (Ok(address), Some(expected)) => assert_eq!(address, expected),
            (Err(failure), None) => assert!(failure.contains("isn't an https address"), "{failure}"),
            (address, _) => panic!("{url}: {address:?}"),
        }
    }
}

#[test]
fn idempotent_reads_and_safe_calls_retry_on_5xx_and_network_errors() {
    let route = "POST /api/tools/read_slide";
    let editide = uploaded().answer(route, 503, r#"{ "error": "Busy" }"#).hang_up(route).answer(
        route,
        200,
        r#"{ "success": true, "data": { "ok": true } }"#,
    );

    let (answer, waits) = call(&editide, "read_slide", object(json!({ "slide_index": 1 })));

    assert_eq!(answer.unwrap(), json!({ "ok": true }));
    assert_eq!(editide.count(route), 3);
    assert_eq!(waits, [1, 2].map(Duration::from_secs));
}

#[test]
fn non_idempotent_mutations_do_not_retry_on_5xx_or_network_errors() {
    let route = "POST /api/tools/add_slide";
    let done = r#"{ "success": true, "data": { "index": 2 } }"#;
    for editide in [uploaded().answer(route, 500, r#"{ "error": "Boom" }"#), uploaded().hang_up(route)] {
        let editide = editide.answer(route, 200, done);

        let (answer, waits) = call(&editide, "add_slide", Object::new());

        assert!(answer.is_err());
        assert_eq!(editide.count(route), 1);
        assert!(waits.is_empty());
    }
}
