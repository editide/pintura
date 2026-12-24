/// A CSV row and the line it starts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvRow {
    pub line: usize,
    pub fields: Vec<String>,
}

/// Reads RFC 4180 CSV: fields with commas, quotes, or line breaks are quoted, and a quote inside one is
/// doubled. Blank lines are skipped.
pub fn parse<E, F>(text: &str, error: F) -> Result<Vec<CsvRow>, E>
where
    F: Fn(usize, &str) -> E,
{
    let mut rows = Vec::new();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut line = 1usize;
    let mut start = 1usize;
    let mut quoted = false;
    let mut was_quoted = false;

    let bytes = text.as_bytes();
    let mut index = 0usize;

    let end_field = |fields: &mut Vec<String>, field: &mut String, was_quoted: &mut bool| {
        if *was_quoted {
            fields.push(std::mem::take(field));
        } else {
            fields.push(field.trim().to_string());
            field.clear();
        }
        *was_quoted = false;
    };

    let end_row = |rows: &mut Vec<CsvRow>,
                   fields: &mut Vec<String>,
                   field: &mut String,
                   was_quoted: &mut bool,
                   start: usize| {
        let quoted_field = *was_quoted;
        end_field(fields, field, was_quoted);
        if fields.len() > 1 || !fields[0].is_empty() || quoted_field {
            rows.push(CsvRow {
                line: start,
                fields: std::mem::take(fields),
            });
        } else {
            fields.clear();
        }
    };

    let chars: Vec<char> = text.chars().collect();
    let _ = bytes;
    while index < chars.len() {
        let current = chars[index];
        if quoted {
            if current == '"' && index + 1 < chars.len() && chars[index + 1] == '"' {
                field.push('"');
                index += 2;
                continue;
            } else if current == '"' {
                quoted = false;
            } else {
                if current == '\n' {
                    line += 1;
                }
                field.push(current);
            }
            index += 1;
            continue;
        }
        match current {
            '"' if field.trim().is_empty() => {
                field.clear();
                quoted = true;
                was_quoted = true;
            }
            '"' => {
                return Err(error(
                    line,
                    "a quote inside an unquoted field; quote the whole field and double the quote",
                ));
            }
            ',' => {
                end_field(&mut fields, &mut field, &mut was_quoted);
            }
            '\r' => {}
            '\n' => {
                end_row(&mut rows, &mut fields, &mut field, &mut was_quoted, start);
                line += 1;
                start = line;
            }
            other => {
                field.push(other);
            }
        }
        index += 1;
    }

    if quoted {
        return Err(error(start, "a quoted field is never closed"));
    }
    if !field.is_empty() || !fields.is_empty() {
        end_row(&mut rows, &mut fields, &mut field, &mut was_quoted, start);
    }
    Ok(rows)
}
