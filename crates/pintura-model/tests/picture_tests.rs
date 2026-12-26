use pintura_model::{pictures, svg_paint};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_file(ext: &str, bytes: &[u8]) -> std::path::PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "pintura_model_pic_test_{}_{}",
        std::process::id(),
        seq
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("sample.{ext}"));
    std::fs::write(&file, bytes).unwrap();
    file
}

const STROKED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M4 4h16"/><circle r="2" fill="#123456" style="stroke: red; opacity: 0.5"/></svg>"##;

#[test]
fn recoloring_an_svg_paints_each_fill_and_stroke_but_none_in_the_color() {
    let painted = svg_paint::recolor(STROKED, "#4472C4").unwrap();
    assert!(painted.contains(r#"fill="none""#), "got {painted}");
    assert!(painted.contains(r##"stroke="#4472C4""##), "got {painted}");
    assert!(painted.contains(r##"fill="#4472C4""##), "got {painted}");
    assert!(
        painted.contains(r##"style="stroke: #4472C4; opacity: 0.5""##),
        "got {painted}"
    );
    assert!(!painted.contains("currentColor"));
    assert!(!painted.contains("#123456"));
    assert!(!painted.contains("red"));
}

#[test]
fn recoloring_an_svg_paints_what_it_leaves_black_by_default_and_what_its_stylesheet_paints() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>.a { fill: #FF0000; stroke: none }</style><path d="M4 4h16"/><path class="a" d="M4 8h16"/><linearGradient><stop stop-color="#00FF00"/></linearGradient></svg>"##;
    let painted = svg_paint::recolor(svg, "#4472C4").unwrap();
    assert!(
        painted.contains(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#4472C4""##),
        "got {painted}"
    );
    assert!(
        painted.contains(".a { fill: #4472C4; stroke: none }"),
        "got {painted}"
    );
    assert!(painted.contains(r##"stop-color="#4472C4""##), "got {painted}");
}

#[test]
fn an_svg_counts_each_distinct_paint_but_none() {
    let icon = r#"<svg xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor"><path/></svg>"#;
    let plain = r#"<svg xmlns="http://www.w3.org/2000/svg"><path/></svg>"#;
    let counts = [
        svg_paint::paints(STROKED).unwrap(),
        svg_paint::paints(icon).unwrap(),
        svg_paint::paints(plain).unwrap(),
    ];
    assert_eq!(counts, [3, 1, 0]);
}

#[test]
fn svg_paints_ignores_animate_fill_and_url_and_detects_malformed() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><path fill="url(#grad)"/><animate attributeName="opacity" fill="freeze"/></svg>"#;
    assert_eq!(svg_paint::paints(svg).unwrap(), 0);
    assert!(svg_paint::malformed(svg).is_none());
    assert!(svg_paint::malformed("<svg><path></svg>").is_some());
    assert!(svg_paint::malformed("not xml").is_some());
    assert!(svg_paint::is_hex("#4472C4"));
    assert!(!svg_paint::is_hex("#4472C"));
}

#[test]
fn svg_style_cdata_is_counted_and_recolored() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><style><![CDATA[.a { fill: #FF0000; stroke: #00FF00 }]]></style><path class="a"/></svg>"##;
    assert_eq!(svg_paint::paints(svg).unwrap(), 2);
    let recolored = svg_paint::recolor(svg, "#4472C4").unwrap();
    assert!(
        recolored.contains(".a { fill: #4472C4; stroke: #4472C4 }"),
        "got {recolored}"
    );
    assert!(!recolored.contains("#FF0000"));
    assert!(!recolored.contains("#00FF00"));
}

#[test]
fn content_types_and_intrinsic_sizes_read_headers() {
    assert_eq!(pictures::content_type(Path::new("A.PNG")), Some("image/png"));
    assert_eq!(pictures::content_type(Path::new("a.jpg")), Some("image/jpeg"));
    assert_eq!(pictures::content_type(Path::new("a.JPEG")), Some("image/jpeg"));
    assert_eq!(pictures::content_type(Path::new("a.gif")), Some("image/gif"));
    assert_eq!(pictures::content_type(Path::new("a.svg")), Some("image/svg+xml"));
    assert_eq!(pictures::content_type(Path::new("a.webp")), Some("image/webp"));
    assert_eq!(pictures::content_type(Path::new("a.txt")), None);

    // PNG 200x100
    let mut png = vec![0u8; 24];
    png[0..4].copy_from_slice(&0x8950_4E47u32.to_be_bytes());
    png[16..20].copy_from_slice(&200u32.to_be_bytes());
    png[20..24].copy_from_slice(&100u32.to_be_bytes());
    let png_path = temp_file("png", &png);
    assert_eq!(pictures::intrinsic(&png_path, None), Some([200.0, 100.0]));
    let _ = std::fs::remove_dir_all(png_path.parent().unwrap());

    // GIF 320x240
    let mut gif = vec![0u8; 10];
    gif[0..6].copy_from_slice(b"GIF89a");
    gif[6..8].copy_from_slice(&320u16.to_le_bytes());
    gif[8..10].copy_from_slice(&240u16.to_le_bytes());
    let gif_path = temp_file("gif", &gif);
    assert_eq!(pictures::intrinsic(&gif_path, None), Some([320.0, 240.0]));
    let _ = std::fs::remove_dir_all(gif_path.parent().unwrap());

    // SVG viewBox and width/height
    let svg_path = temp_file("svg", br#"<svg viewBox="0 0 24 48"></svg>"#);
    assert_eq!(pictures::intrinsic(&svg_path, None), Some([24.0, 48.0]));
    let _ = std::fs::remove_dir_all(svg_path.parent().unwrap());

    let svg_wh = temp_file("svg", br#"<svg width="64" height="32"></svg>"#);
    assert_eq!(pictures::intrinsic(&svg_wh, None), Some([64.0, 32.0]));
    let _ = std::fs::remove_dir_all(svg_wh.parent().unwrap());

    // JPEG SOF0 skipping DHT (0xC4)
    let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xC4, 0x00, 0x04, 0x00, 0x00];
    jpg.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
    jpg.extend_from_slice(&480u16.to_be_bytes());
    jpg.extend_from_slice(&640u16.to_be_bytes());
    let jpg_path = temp_file("jpg", &jpg);
    assert_eq!(pictures::intrinsic(&jpg_path, None), Some([640.0, 480.0]));
    let _ = std::fs::remove_dir_all(jpg_path.parent().unwrap());

    // WebP VP8X (120x90 -> encoded as 119, 89)
    let mut webp = vec![0u8; 30];
    webp[0..4].copy_from_slice(b"RIFF");
    webp[8..12].copy_from_slice(b"WEBP");
    webp[12..16].copy_from_slice(b"VP8X");
    webp[24] = 119;
    webp[27] = 89;
    let webp_path = temp_file("webp", &webp);
    assert_eq!(pictures::intrinsic(&webp_path, None), Some([120.0, 90.0]));
    let _ = std::fs::remove_dir_all(webp_path.parent().unwrap());
}

#[test]
fn a_stylesheet_split_by_references_is_read_as_one() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><style>.a { fill: &#35;ff0000; font-family: &quot;A&quot;; stroke: #00&#102;f00 }</style><text>a &amp; b</text></svg>"#;

    assert_eq!(svg_paint::paints(svg), Ok(2));
    let recolored = svg_paint::recolor(svg, "#123456").unwrap();
    assert!(recolored.contains("fill: #123456; font-family: &quot;A&quot;; stroke: #123456 }</style>"), "{recolored}");
    assert!(recolored.contains("<text>a &amp; b</text>"), "{recolored}");
}
