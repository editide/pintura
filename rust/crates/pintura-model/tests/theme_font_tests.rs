use pintura_model::theme_fonts::{self, FontFace};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir() -> std::path::PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "pintura_model_font_test_{}_{}",
        std::process::id(),
        seq
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_font_bytes(
    family: &str,
    weight: u16,
    typographic: Option<&str>,
    bold: bool,
    italic: bool,
) -> Vec<u8> {
    let subfamily = if bold {
        if italic { "Bold Italic" } else { "Bold" }
    } else if italic {
        "Italic"
    } else {
        "Regular"
    };
    let mut names: Vec<(u16, &str)> = vec![(1, family), (2, subfamily)];
    if let Some(typo) = typographic {
        names.push((16, typo));
    }

    // Build name table
    let mut name_table = Vec::new();
    name_table.extend_from_slice(&0u16.to_be_bytes());
    name_table.extend_from_slice(&(names.len() as u16).to_be_bytes());
    name_table.extend_from_slice(&((6 + 12 * names.len()) as u16).to_be_bytes());
    let mut strings = Vec::new();
    for (id, value) in names {
        let mut text_bytes = Vec::new();
        for unit in value.encode_utf16() {
            text_bytes.extend_from_slice(&unit.to_be_bytes());
        }
        name_table.extend_from_slice(&3u16.to_be_bytes());
        name_table.extend_from_slice(&1u16.to_be_bytes());
        name_table.extend_from_slice(&0x0409u16.to_be_bytes());
        name_table.extend_from_slice(&id.to_be_bytes());
        name_table.extend_from_slice(&(text_bytes.len() as u16).to_be_bytes());
        name_table.extend_from_slice(&(strings.len() as u16).to_be_bytes());
        strings.extend_from_slice(&text_bytes);
    }
    name_table.extend_from_slice(&strings);

    // Build OS/2 table
    let mut os2 = vec![0u8; 78];
    os2[4..6].copy_from_slice(&weight.to_be_bytes());
    let selection: u16 =
        (if italic { 1 } else { 0 }) | (if bold { 1 << 5 } else { 0 }) | (if !bold && !italic { 1 << 6 } else { 0 });
    os2[62..64].copy_from_slice(&selection.to_be_bytes());

    let tables: [(&[u8; 4], &[u8]); 2] = [(b"OS/2", &os2), (b"name", &name_table)];
    let mut file = Vec::new();
    file.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    file.extend_from_slice(&(tables.len() as u16).to_be_bytes());
    file.extend_from_slice(&0u16.to_be_bytes());
    file.extend_from_slice(&0u16.to_be_bytes());
    file.extend_from_slice(&0u16.to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in tables {
        file.extend_from_slice(tag);
        file.extend_from_slice(&0u32.to_be_bytes());
        file.extend_from_slice(&(offset as u32).to_be_bytes());
        file.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += data.len();
    }
    for (_, data) in tables {
        file.extend_from_slice(data);
    }
    file
}

fn format_faces(faces: &[FontFace]) -> Vec<String> {
    faces
        .iter()
        .map(|face| {
            let file_name = Path::new(&face.path)
                .file_name()
                .unwrap()
                .to_string_lossy();
            format!(
                "{} {} {} {}",
                face.family,
                face.weight,
                if face.italic { "italic" } else { "normal" },
                file_name
            )
        })
        .collect()
}

#[test]
fn a_weight_beyond_regular_and_bold_answers_to_its_windows_family_and_to_its_family_at_its_weight() {
    let dir = temp_dir();
    std::fs::write(
        dir.join("Plex-Medium.ttf"),
        make_font_bytes("Plex Medm", 500, Some("Plex"), false, false),
    )
    .unwrap();
    let faces = theme_fonts::read(&dir, None);
    assert_eq!(
        format_faces(&faces),
        vec![
            "Plex 500 normal Plex-Medium.ttf",
            "Plex Medm 400 normal Plex-Medium.ttf"
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bold_italic_face_is_one_family_at_its_weight_and_slant() {
    let dir = temp_dir();
    std::fs::write(
        dir.join("Plex-BoldItalic.otf"),
        make_font_bytes("Plex", 700, None, true, true),
    )
    .unwrap();
    let faces = theme_fonts::read(&dir, None);
    assert_eq!(
        format_faces(&faces),
        vec!["Plex 700 italic Plex-BoldItalic.otf"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_that_are_not_fonts_are_passed_over() {
    let dir = temp_dir();
    std::fs::write(dir.join("OFL.txt"), "SIL Open Font License").unwrap();
    std::fs::write(dir.join("Broken.ttf"), [1u8, 2, 3]).unwrap();
    let faces = theme_fonts::read(&dir, None);
    assert!(faces.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
