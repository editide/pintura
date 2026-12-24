use indexmap::IndexMap;
use pintura_model::{Comment, Reply, Resolution, json};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SamplePayload {
    #[serde(with = "json::f64_or_int")]
    width: f64,
    #[serde(with = "json::f64_or_int")]
    neg_zero: f64,
    #[serde(with = "json::f64_or_int")]
    frac: f64,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "json::opt_f64")]
    absent: Option<f64>,
    #[serde(with = "json::vec_f64")]
    rect: Vec<f64>,
    #[serde(with = "json::map_f64")]
    adjust: IndexMap<String, f64>,
    html_text: String,
}

#[test]
fn formats_whole_number_floats_without_decimal_and_preserves_relaxed_escaping() {
    let mut adjust = IndexMap::new();
    adjust.insert("corner".to_string(), 0.25);
    adjust.insert("full".to_string(), 1.0);
    let sample = SamplePayload {
        width: 960.0,
        neg_zero: -0.0,
        frac: 12.5,
        absent: None,
        rect: vec![0.0, 10.5, 540.0],
        adjust,
        html_text: "a < b & c > d 'e' + f".to_string(),
    };

    let raw = json::to_string(&sample).unwrap();
    assert_eq!(
        raw,
        r#"{"width":960,"negZero":0,"frac":12.5,"rect":[0,10.5,540],"adjust":{"corner":0.25,"full":1},"htmlText":"a < b & c > d 'e' + f"}"#
    );
}

#[test]
fn cleans_dynamic_serde_json_values() {
    let val = serde_json::json!({
        "frame": [40.0, 100.0, 200.5, -0.0],
        "nested": { "count": 3.0 }
    });
    let cleaned = json::to_clean_value(val);
    assert_eq!(
        json::to_string(&cleaned).unwrap(),
        r#"{"frame":[40,100,200.5,0],"nested":{"count":3}}"#
    );
}

#[test]
fn comment_reply_and_resolution_omit_false_uncommitted_and_revert() {
    let comment = Comment {
        id: "c1".to_string(),
        slide: "one".to_string(),
        at: vec![10.0, 20.0],
        text: "Fix".to_string(),
        uncommitted: false,
        replies: Some(vec![Reply {
            text: Some("Again".to_string()),
            uncommitted: false,
            revert: true,
            ..Default::default()
        }]),
        resolved: Some(Resolution {
            uncommitted: false,
            outcome: "accepted".to_string(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let s = json::to_string(&comment).unwrap();
    assert!(!s.contains("uncommitted"));
    assert!(s.contains(r#""revert":true"#));
    assert!(s.contains(r#""at":[10,20]"#));
}
