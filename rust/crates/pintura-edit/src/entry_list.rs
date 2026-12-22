use chrono::NaiveDateTime;

/// Text surgery on top-level YAML sequence files such as `comments.yaml` and `picks.yaml`.
pub struct EntryList;

impl EntryList {
    pub fn stamp(now: NaiveDateTime) -> String {
        now.format("%Y-%m-%d %H:%M").to_string()
    }

    pub fn line_start(text: &str, index: usize) -> usize {
        if index == 0 {
            return 0;
        }
        let end = index.min(text.len());
        match text[..end].rfind('\n') {
            Some(pos) => pos + 1,
            None => 0,
        }
    }

    pub fn append(text: &str, count: usize, lines: &str) -> String {
        if count == 0 {
            format!("{lines}\n")
        } else {
            format!("{}\n\n{lines}\n", text.trim_end())
        }
    }

    pub fn insert(text: &str, starts: &[usize], index: usize, lines: &str) -> String {
        if starts.is_empty() {
            return format!("{lines}\n");
        }
        if index < starts.len() {
            let at = starts[index];
            format!("{}{lines}\n\n{}", &text[..at], &text[at..])
        } else {
            format!("{}\n\n{lines}\n", text.trim_end())
        }
    }

    /// The text without an entry and the blank lines after it, or `None` when it was the only one.
    pub fn without(text: &str, starts: &[usize], index: usize) -> Option<String> {
        if starts.len() == 1 {
            return None;
        }
        if index + 1 < starts.len() {
            Some(format!(
                "{}{}",
                &text[..starts[index]],
                &text[starts[index + 1]..]
            ))
        } else {
            Some(format!("{}\n", text[..starts[index]].trim_end()))
        }
    }
}
