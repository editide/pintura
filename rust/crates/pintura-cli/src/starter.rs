use std::fs;
use std::io;
use std::path::Path;

/// The default theme's files, embedded so the binary needs nothing beside it.
const THEME: [(&str, &str); 6] = [
    ("theme.yaml", include_str!("../../../../themes/default/theme.yaml")),
    ("styles.yaml", include_str!("../../../../themes/default/styles.yaml")),
    ("layouts/blank.yaml", include_str!("../../../../themes/default/layouts/blank.yaml")),
    ("layouts/content.yaml", include_str!("../../../../themes/default/layouts/content.yaml")),
    ("layouts/section.yaml", include_str!("../../../../themes/default/layouts/section.yaml")),
    ("layouts/title.yaml", include_str!("../../../../themes/default/layouts/title.yaml")),
];

const PRESENTATION: &str = "\
name: New presentation
theme: theme

fields:
  footer: Draft

slides:
  - cover
";

const COVER: &str = "\
layout: title
title: A title that says what the presentation shows

placeholders:
  subtitle: Who it's for, and when
";

/// A new presentation: the default theme, copied in as files to read and change, and one slide.
pub struct Starter;

impl Starter {
    /// Writes a presentation into `folder`, which must be empty or not exist yet.
    pub fn create(folder: &Path) -> io::Result<()> {
        if folder.is_file() || folder.is_dir() && fs::read_dir(folder)?.next().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "{} isn't empty; pick an empty folder, or one that doesn't exist yet",
                    folder.display()
                ),
            ));
        }
        fs::create_dir_all(folder.join("theme/layouts"))?;
        fs::create_dir_all(folder.join("slides"))?;
        for (name, text) in THEME {
            fs::write(folder.join("theme").join(name), text)?;
        }
        fs::write(folder.join("presentation.yaml"), PRESENTATION)?;
        fs::write(folder.join("slides/cover.yaml"), COVER)
    }
}
