use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pintura_model::csv;
use pintura_model::files::{full_path_from, real_path, relative_path, within, DiskFiles, FileSystem};
use pintura_model::pictures;
use pintura_model::svg_paint;
use pintura_model::theme_fonts;
use pintura_model::yaml::SourceFile;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "pintura_challenger_{label}_{}_{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

// ---------------------------------------------------------------------------
// 1. Security & Symlink Boundaries
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn symlink_loop_and_deep_chain_do_not_hang_or_panic() {
    use std::os::unix::fs::symlink;

    let root = temp_dir("symloop");
    let a = root.join("loop_a.png");
    let b = root.join("loop_b.png");
    symlink(&b, &a).unwrap();
    symlink(&a, &b).unwrap();

    // real_path must terminate via its depth=40 cap without panicking or looping.
    let resolved_loop = real_path(&a);
    assert!(!resolved_loop.as_os_str().is_empty());

    // DiskFiles::exists follows symlinks via stat() and returns false on ELOOP.
    assert!(!DiskFiles.exists(&a));

    // 45-hop symlink chain escaping root: DiskFiles::exists must not report it as an existing file.
    let outside = temp_dir("symloop_outside");
    let target = outside.join("secret.png");
    fs::write(&target, b"PNG").unwrap();
    let hops = root.join("hops");
    fs::create_dir_all(&hops).unwrap();
    symlink(&target, hops.join("h45.png")).unwrap();
    for i in (1..=44).rev() {
        symlink(hops.join(format!("h{}.png", i + 1)), hops.join(format!("h{i}.png"))).unwrap();
    }
    assert!(!DiskFiles.exists(&hops.join("h1.png")));

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&outside);
}

#[cfg(unix)]
#[test]
fn within_rejects_symlink_escape_and_exact_folder_and_lexical_paths_preserve_symlinks() {
    use std::os::unix::fs::symlink;

    let root = temp_dir("within");
    let pres = root.join("deck");
    let outside = root.join("outside");
    fs::create_dir_all(pres.join("slides")).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let secret = outside.join("secret.png");
    fs::write(&secret, b"data").unwrap();
    let escape_link = pres.join("slides/escape.png");
    symlink(&secret, &escape_link).unwrap();

    assert!(!within(&escape_link, &pres));
    assert!(!within(&full_path_from(Path::new("../outside/secret.png"), &pres), &pres));
    assert!(!within(&pres, &pres));

    // Lexical paths preserve symlink directory names for Origin.file / display paths.
    let deck_link = root.join("deck_link");
    symlink(&pres, &deck_link).unwrap();
    let via_link = full_path_from(Path::new("slides/slide1.yaml"), &deck_link);
    assert_eq!(via_link, deck_link.join("slides/slide1.yaml"));
    assert_eq!(
        relative_path(&root, &via_link),
        "deck_link/slides/slide1.yaml"
    );
    assert!(within(&escape_link, &outside));

    let _ = fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// 2. svg_paint XML / DTD / Paint Boundaries
// ---------------------------------------------------------------------------

#[test]
fn svg_paint_handles_malformed_xml_without_panicking() {
    let cases = [
        "",
        "   ",
        "<!-- comment only -->",
        "hello<svg/>",
        "<svg><rect></svg>",
        "<svg/><svg/>",
        "<svg/></svg>",
        "<svg fill=\"red>",
    ];
    for case in cases {
        assert!(svg_paint::malformed(case).is_some(), "expected malformed: {case:?}");
        assert!(svg_paint::recolor(case, "#112233").is_err());
        assert!(svg_paint::paints(case).is_err());
    }
}

#[test]
fn svg_paint_ignores_dtd_without_entity_expansion_and_handles_animate_and_url() {
    // External DOCTYPE without entity references should parse and recolor cleanly.
    let doctype_svg = concat!(
        "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\">",
        "<rect fill=\"#112233\"/><circle stroke=\"#445566\"/>",
        "<animate attributeName=\"opacity\" from=\"0\" to=\"1\" fill=\"freeze\"/>",
        "<path fill=\"url(#grad)\" stroke=\"none\"/>",
        "</svg>"
    );
    assert_eq!(svg_paint::malformed(doctype_svg), None);
    // Only #112233 and #445566 count as paints (animate fill="freeze", url(#grad), none are excluded).
    assert_eq!(svg_paint::paints(doctype_svg).unwrap(), 2);

    let recolored = svg_paint::recolor(doctype_svg, "#AABBCC").unwrap();
    // animate fill="freeze" MUST remain "freeze"!
    assert!(recolored.contains("fill=\"freeze\""));
    assert!(recolored.contains("stroke=\"none\""));
    assert!(!recolored.contains("#112233"));
    assert!(!recolored.contains("#445566"));
}

#[test]
fn svg_paint_rejects_undeclared_entity_references_matching_oracle() {
    // Billion-laughs DTD with DtdProcessing.Ignore leaves &lol2; undeclared:
    // C# SvgPaint.Malformed rejects both text and attribute undeclared entities.
    let billion_laughs_text = concat!(
        "<?xml version=\"1.0\"?>",
        "<!DOCTYPE lolz [",
        "<!ENTITY lol \"lol\">",
        "<!ENTITY lol1 \"&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;\">",
        "<!ENTITY lol2 \"&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;\">",
        "]>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><text>&lol2;</text><rect fill=\"#112233\"/></svg>"
    );
    assert!(
        svg_paint::malformed(billion_laughs_text).is_some(),
        "undeclared entity &lol2; in text must be reported malformed (matching C# XmlReader)"
    );

    let undeclared_attr = "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect fill=\"&lol2;\"/></svg>";
    assert!(
        svg_paint::malformed(undeclared_attr).is_some(),
        "undeclared entity &lol2; in attribute must be reported malformed (matching C# XmlReader)"
    );
}

// ---------------------------------------------------------------------------
// 3. Binary & Parser Edge Cases (pictures, theme_fonts, csv, yaml)
// ---------------------------------------------------------------------------

#[test]
fn pictures_intrinsic_survives_truncated_and_corrupt_headers() {
    let dir = temp_dir("pics_corrupt");

    let write_and_probe = |name: &str, bytes: &[u8]| -> Option<[f64; 2]> {
        let p = dir.join(name);
        fs::write(&p, bytes).unwrap();
        pictures::intrinsic(&p, None)
    };

    // Empty and truncated PNG
    assert_eq!(write_and_probe("empty.png", b""), None);
    assert_eq!(write_and_probe("short.png", b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00"), None);

    // Empty and truncated GIF
    assert_eq!(write_and_probe("empty.gif", b""), None);
    assert_eq!(write_and_probe("short.gif", b"GIF89a\x01\x00"), None);

    // Truncated / corrupt WebP (VP8, VP8L, VP8X)
    assert_eq!(write_and_probe("empty.webp", b""), None);
    assert_eq!(write_and_probe("short.webp", b"RIFF\x00\x00\x00\x00WEBP"), None);
    assert_eq!(
        write_and_probe("unknown_chunk.webp", b"RIFF\x00\x00\x00\x00WEBPVPX "),
        None
    );
    let mut short_vp8 = b"RIFF\x00\x00\x00\x00WEBPVP8 ".to_vec();
    short_vp8.resize(29, 0);
    assert_eq!(write_and_probe("vp8_29.webp", &short_vp8), None);

    // Corrupt JPEG: seg_len = 0, seg_len = 65535, truncated SOF0
    assert_eq!(write_and_probe("empty.jpg", b""), None);
    assert_eq!(write_and_probe("short.jpg", b"\xFF\xD8\xFF\xE0"), None);
    assert_eq!(
        write_and_probe("seglen0.jpg", b"\xFF\xD8\xFF\xE0\x00\x00\x00\x00\x00\x00\x00\x00"),
        None
    );
    assert_eq!(
        write_and_probe("seglen_huge.jpg", b"\xFF\xD8\xFF\xE0\xFF\xFF\x00\x00\x00\x00\x00"),
        None
    );
    assert_eq!(
        write_and_probe("sof_trunc.jpg", b"\xFF\xD8\xFF\xC0\x00\x11\x08\x00"),
        None
    );

    // Corrupt / malformed SVGs (bad UTF-8, dot-only numeric attrs, empty)
    assert_eq!(write_and_probe("empty.svg", b""), None);
    assert_eq!(write_and_probe("badutf8.svg", b"\xFF\xFE\xFD"), None);
    assert_eq!(
        write_and_probe("dot_viewbox.svg", b"<svg viewBox=\"0 0 . .\">"),
        None
    );
    assert_eq!(
        write_and_probe("dot_wh.svg", b"<svg width=\".\" height=\".\">"),
        None
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn theme_fonts_read_survives_corrupt_and_truncated_fonts_and_ignores_woff2() {
    let dir = temp_dir("fonts_corrupt");

    // Ignored extension .woff2
    fs::write(dir.join("ignored.woff2"), b"wOF2corrupt").unwrap();
    // 0-byte .ttf and .otf
    fs::write(dir.join("empty.ttf"), b"").unwrap();
    fs::write(dir.join("empty.otf"), b"OTTO").unwrap();
    // Huge table count (65535) in 16-byte file
    let mut huge_tables = vec![0x00, 0x01, 0x00, 0x00, 0xFF, 0xFF];
    huge_tables.resize(16, 0);
    fs::write(dir.join("huge_tables.ttf"), &huge_tables).unwrap();
    // Table record pointing past EOF / u32::MAX overflow
    let mut bad_rec = vec![0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x10, 0x00, 0x01, 0x00, 0x00];
    bad_rec.extend_from_slice(b"name");
    bad_rec.extend_from_slice(&0u32.to_be_bytes());
    bad_rec.extend_from_slice(&u32::MAX.to_be_bytes());
    bad_rec.extend_from_slice(&100u32.to_be_bytes());
    fs::write(dir.join("overflow_rec.ttf"), &bad_rec).unwrap();
    // Valid sfnt header + name table with odd UTF-16 byte length & invalid surrogate
    let mut bad_utf16 = Vec::new();
    bad_utf16.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    bad_utf16.extend_from_slice(&1u16.to_be_bytes()); // 1 table
    bad_utf16.extend_from_slice(&[0; 6]);
    // Table record: "name" at offset 28, length 22
    bad_utf16.extend_from_slice(b"name");
    bad_utf16.extend_from_slice(&0u32.to_be_bytes());
    bad_utf16.extend_from_slice(&28u32.to_be_bytes());
    bad_utf16.extend_from_slice(&22u32.to_be_bytes());
    // Name table header at offset 28: format=0, count=1, strings_offset=18
    bad_utf16.extend_from_slice(&0u16.to_be_bytes());
    bad_utf16.extend_from_slice(&1u16.to_be_bytes());
    bad_utf16.extend_from_slice(&18u16.to_be_bytes());
    // Name record: platform=3, encoding=1, lang=0x409, id=1, len=4, off=0
    bad_utf16.extend_from_slice(&3u16.to_be_bytes());
    bad_utf16.extend_from_slice(&1u16.to_be_bytes());
    bad_utf16.extend_from_slice(&0x0409u16.to_be_bytes());
    bad_utf16.extend_from_slice(&1u16.to_be_bytes());
    bad_utf16.extend_from_slice(&4u16.to_be_bytes());
    bad_utf16.extend_from_slice(&0u16.to_be_bytes());
    // Unpaired UTF-16BE surrogate 0xD800 followed by 'A'
    bad_utf16.extend_from_slice(&[0xD8, 0x00, 0x00, 0x41]);
    fs::write(dir.join("bad_utf16.ttf"), &bad_utf16).unwrap();

    let faces = theme_fonts::read(&dir, None);
    assert!(faces.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn csv_parse_edge_cases_match_rfc4180_and_csharp_oracle() {
    let err = |line: usize, msg: &str| format!("line {line}: {msg}");

    // CRLF, embedded newlines in quotes, doubled quotes, trailing commas, blank lines
    let input = "a, b ,\" c \"\r\n\"line1\nline2\",\"say \"\"hi\"\"\",\r\n\r\n1,2,3\r\n";
    let rows = csv::parse(input, err).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].line, 1);
    assert_eq!(rows[0].fields, vec!["a", "b", " c "]);
    assert_eq!(rows[1].line, 2);
    assert_eq!(rows[1].fields, vec!["line1\nline2", "say \"hi\"", ""]);
    assert_eq!(rows[2].line, 5);
    assert_eq!(rows[2].fields, vec!["1", "2", "3"]);

    // Unclosed quote reports start line
    let unclosed = "ok,1\n\"open\nstill open";
    assert_eq!(
        csv::parse(unclosed, err).unwrap_err(),
        "line 2: a quoted field is never closed"
    );

    // Unquoted quote reports current line
    let unquoted = "a,b\nfoo\"bar,baz";
    assert_eq!(
        csv::parse(unquoted, err).unwrap_err(),
        "line 2: a quote inside an unquoted field; quote the whole field and double the quote"
    );

    // Empty quoted string on a newline vs at EOF without trailing newline
    assert_eq!(csv::parse("\"\"\n", err).unwrap().len(), 1);
    assert_eq!(csv::parse("\"\"", err).unwrap().len(), 0);
}

#[test]
fn yaml_rejects_duplicate_mapping_keys_matching_oracle() {
    let sf = SourceFile::new("/tmp/dup.yaml", "dup.yaml");
    let block_dup = "layout: blank\nelements:\n  - id: a\n    text: first\n    text: second\n";
    assert!(
        sf.load_text(block_dup, "slides").is_err(),
        "duplicate YAML key 'text' in block mapping must fail (matching C# YamlDotNet)"
    );

    let flow_dup = "{ a: 1, a: 2 }\n";
    assert!(
        sf.load_text(flow_dup, "slides").is_err(),
        "duplicate YAML key 'a' in flow mapping must fail (matching C# YamlDotNet)"
    );
}
