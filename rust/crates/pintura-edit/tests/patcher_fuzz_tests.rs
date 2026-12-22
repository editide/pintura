use pintura_edit::{Patcher, ValueEdit};
use pintura_model::{Markup, MarkupContext, Origin, YamlNode, parse_raw_yaml};

const DEFAULT_CASES: usize = 300;
const MARK: char = Patcher::FIELD_MARK;

fn cases() -> usize {
    std::env::var("PINTURA_FUZZ_CASES")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(DEFAULT_CASES)
}

fn seed_offset() -> u64 {
    std::env::var("PINTURA_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

fn context() -> MarkupContext {
    MarkupContext {
        is_style: Box::new(|s| matches!(s, "lead" | "positive")),
        field_problem: Box::new(|f| {
            if matches!(f, "date" | "slide") {
                None
            } else {
                Some(format!("unknown field {f}"))
            }
        }),
        is_named_color: Box::new(|_| false),
        levels: 2,
    }
}

// Simple deterministic PRNG (xorshift64*)
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next(&mut self, max: usize) -> usize {
        (self.next_u64() as usize) % max
    }

    fn next_range(&mut self, min: usize, max: usize) -> usize {
        min + self.next(max - min)
    }
}

#[test]
fn random_edits_to_markup_apply_and_read_back_as_typed() {
    let failures = run_fuzz(|seed| gen_markup(&mut Rng::new(seed)), "elements.note.text", false);
    assert!(
        failures.is_empty(),
        "markup fuzz failures ({}):\n{}",
        failures.len(),
        failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n\n")
    );
}

#[test]
fn random_edits_to_a_title_apply_and_read_back_as_typed() {
    let failures = run_fuzz(|seed| gen_title(&mut Rng::new(seed)), "title", true);
    assert!(
        failures.is_empty(),
        "title fuzz failures ({}):\n{}",
        failures.len(),
        failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n\n")
    );
}

fn run_fuzz(file_gen: impl Fn(u64) -> String, path: &str, plain: bool) -> Vec<String> {
    let ctx = context();
    let mut failures = Vec::new();
    let n = cases();
    let off = seed_offset();
    for index in 0..n {
        let seed = off + index as u64;
        let text = file_gen(seed);
        let mut rng = Rng::new(seed.wrapping_mul(7919).wrapping_add(1));
        let value = value_at(&text, path).expect("value at path");
        let before = paragraphs(&value, plain, &ctx);
        let after = gen_edit(&mut rng, &before, plain);
        let bs_mark = format!("\\{MARK}");
        if after == before || (plain && after[0].contains(&bs_mark)) {
            continue;
        }
        let mut expected = after.clone();
        while expected.len() > 1 && expected.last().is_some_and(String::is_empty) {
            expected.pop();
        }
        let source = Patcher::source_at(&text, path).unwrap();
        let edit = ValueEdit {
            path: path.to_string(),
            source,
            paragraphs: Some(after.clone()),
            ..Default::default()
        };
        let outcome = match Patcher::apply(&text, &[edit], &ctx) {
            Ok(patched) => {
                let written = value_at(&patched.text, path).expect("written value");
                let read = paragraphs(&written, plain, &ctx);
                if read != expected {
                    Some(format!(
                        "reads back as {}\n  wrote {}",
                        show(&read),
                        show(&[patched.text])
                    ))
                } else if let Some(moved) = reformatted(
                    &formats(&value, plain, &ctx),
                    &formats(&written, plain, &ctx),
                    &aligned(&before, &expected),
                ) {
                    Some(format!(
                        "reformatted: {moved}\n  wrote {}",
                        show(&[patched.text])
                    ))
                } else {
                    None
                }
            }
            Err(err) => Some(format!("refused: {}", err.message)),
        };
        if let Some(outcome) = outcome {
            failures.push(format!(
                "seed {seed}: {} -> {}\n  {outcome}\n  file {}",
                show(&before),
                show(&after),
                show(&[text])
            ));
        }
    }
    failures
}

fn show(paras: &[String]) -> String {
    let parts: Vec<String> = paras
        .iter()
        .map(|p| p.replace('\n', "\\n").replace(MARK, "§"))
        .collect();
    format!("[{}]", parts.join(" | "))
}

fn gen_edit(rng: &mut Rng, paras: &[String], plain: bool) -> Vec<String> {
    let mut chars: Vec<char> = paras.join("\n").chars().collect();
    let edits = rng.next_range(1, 4);
    for _ in 0..edits {
        let len = chars.len();
        let start = rng.next(len + 1);
        let end = match rng.next(4) {
            0 => start,
            1 => (start + 1).min(len),
            2 => (start + rng.next_range(1, 8)).min(len),
            _ => rng.next_range(start, len + 1),
        };
        let mut typed = if rng.next(3) == 0 && end > start {
            String::new()
        } else {
            gen_typed(rng)
        };
        if start == end && typed.is_empty() {
            typed.push('x');
        }
        let typed_chars: Vec<char> = typed.chars().collect();
        chars.splice(start..end, typed_chars);
    }
    let text: String = chars.into_iter().collect();
    if plain {
        vec![text]
    } else {
        text.split('\n').map(str::to_string).collect()
    }
}

fn gen_typed(rng: &mut Rng) -> String {
    const LETTERS: &[u8] = b"abcdefg  ";
    const AWKWARD: &[u8] = b"*[]{}()$\\-1.#_`!:";
    let len = rng.next_range(1, 7);
    let mut out = String::new();
    for _ in 0..len {
        let b = if rng.next(4) == 0 {
            AWKWARD[rng.next(AWKWARD.len())]
        } else {
            LETTERS[rng.next(LETTERS.len())]
        };
        out.push(b as char);
    }
    if rng.next(5) == 0 {
        format!("1. {out}")
    } else if rng.next(5) == 0 {
        format!("- {out}")
    } else {
        out
    }
}

fn gen_markup(rng: &mut Rng) -> String {
    let mut lines = Vec::new();
    let count = rng.next_range(1, 5);
    for i in 0..count {
        if rng.next(5) == 0 {
            lines.push("{.lead}".to_string());
        }
        let prefix = match rng.next(5) {
            0 => "- ".to_string(),
            1 => "  - ".to_string(),
            2 => format!("{}. ", i + 1),
            _ => String::new(),
        };
        lines.push(format!("{prefix}{}", gen_line(rng, false)));
    }
    if lines[0].starts_with("  ") {
        lines[0] = lines[0].trim_start().to_string();
    }
    let mut out = String::from("elements:\n  - id: note\n    text: |\n");
    for l in lines {
        out.push_str(&format!("      {l}\n"));
    }
    out
}

fn gen_title(rng: &mut Rng) -> String {
    let line = gen_line(rng, true);
    let escaped = line.replace('\\', "\\\\").replace('"', "\\\"");
    format!("title: \"{escaped}\"\n")
}

fn gen_line(rng: &mut Rng, plain: bool) -> String {
    let mut line = String::new();
    let pieces = rng.next_range(1, 6);
    for i in 0..pieces {
        let piece = if plain {
            gen_plain_piece(rng)
        } else {
            gen_piece(rng)
        };
        let glued = line.ends_with('*') && piece.starts_with('*');
        if i > 0 && (glued || rng.next(3) > 0) {
            line.push(' ');
        }
        line.push_str(&piece);
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
        "word".to_string()
    } else {
        trimmed.to_string()
    }
}

fn gen_piece(rng: &mut Rng) -> String {
    match rng.next(10) {
        0 => format!("**{}**", gen_words(rng)),
        1 => format!("*{}*", gen_words(rng)),
        2 => format!("[{}](https://example.com)", gen_words(rng)),
        3 => format!("[{}]{{.positive}}", gen_words(rng)),
        4 => "${date}".to_string(),
        5 => format!("**[{}]{{.positive}}**", gen_words(rng)),
        6 => format!("**{} ${{slide}} {}**", gen_words(rng), gen_words(rng)),
        7 => format!("\\*{}", gen_words(rng)),
        _ => gen_words(rng),
    }
}

fn gen_plain_piece(rng: &mut Rng) -> String {
    match rng.next(5) {
        0 => "${date}".to_string(),
        1 => "${slide}".to_string(),
        2 => "$4.7B *".to_string(),
        _ => gen_words(rng),
    }
}

fn gen_words(rng: &mut Rng) -> String {
    const WORDS: &[&str] = &[
        "sales", "grew", "rent", "is", "of", "spend", "a", "board", "$11.4B", "33%",
    ];
    let n = rng.next_range(1, 4);
    (0..n)
        .map(|_| WORDS[rng.next(WORDS.len())])
        .collect::<Vec<_>>()
        .join(" ")
}

fn value_at(text: &str, path: &str) -> Option<String> {
    let root = parse_raw_yaml(text).ok()?;
    let mut node = &root;
    for key in path.split('.') {
        node = match node {
            YamlNode::Mapping { children, .. } => children.iter().find_map(|(k, v)| match k {
                YamlNode::Scalar { value, .. } if value == key => Some(v),
                _ => None,
            })?,
            YamlNode::Sequence { children, .. } => children.iter().find(|child| {
                if let YamlNode::Mapping { children: map, .. } = child {
                    map.iter().any(|(k, v)| {
                        matches!(k, YamlNode::Scalar { value, .. } if value == "id")
                            && matches!(v, YamlNode::Scalar { value, .. } if value == key)
                    })
                } else {
                    false
                }
            })?,
            _ => return None,
        };
    }
    match node {
        YamlNode::Scalar { value, .. } => Some(value.clone()),
        _ => None,
    }
}

fn paragraphs(value: &str, plain: bool, ctx: &MarkupContext) -> Vec<String> {
    let origin = Origin::new("", 0, 0);
    let parsed = if plain {
        vec![pintura_model::Paragraph {
            runs: Markup::parse_plain_str(value, &origin, ctx.field_problem.as_ref()).unwrap(),
            ..Default::default()
        }]
    } else {
        Markup::parse_str(value, |_| origin.clone(), ctx).unwrap()
    };
    parsed
        .into_iter()
        .map(|p| {
            p.runs
                .into_iter()
                .map(|r| {
                    if r.field.is_some() {
                        MARK.to_string()
                    } else {
                        r.text
                    }
                })
                .collect::<String>()
        })
        .collect()
}

fn formats(value: &str, plain: bool, ctx: &MarkupContext) -> Vec<(char, String)> {
    let origin = Origin::new("", 0, 0);
    let parsed = if plain {
        vec![pintura_model::Paragraph {
            runs: Markup::parse_plain_str(value, &origin, ctx.field_problem.as_ref()).unwrap(),
            ..Default::default()
        }]
    } else {
        Markup::parse_str(value, |_| origin.clone(), ctx).unwrap()
    };
    let mut out = Vec::new();
    for (idx, p) in parsed.iter().enumerate() {
        if idx > 0 {
            out.push(('\n', String::new()));
        }
        for r in &p.runs {
            let fmt = format!(
                "{}{}{} {}",
                if r.bold == Some(true) { "bold " } else { "" },
                if r.italic == Some(true) { "italic " } else { "" },
                r.link.as_deref().unwrap_or(""),
                r.styles.as_ref().map(|s| s.join(" ")).unwrap_or_default()
            );
            if r.field.is_some() {
                out.push((MARK, fmt));
            } else {
                for ch in r.text.chars() {
                    out.push((ch, fmt.clone()));
                }
            }
        }
    }
    out
}

fn aligned(before: &[String], after: &[String]) -> Vec<isize> {
    if before.len() != after.len() {
        return aligned_str(&before.join("\n"), &after.join("\n"), 0);
    }
    let mut origins = Vec::new();
    let mut offset = 0usize;
    for i in 0..before.len() {
        if i > 0 {
            origins.push((offset - 1) as isize);
        }
        origins.extend(aligned_str(&before[i], &after[i], offset));
        offset += before[i].chars().count() + 1;
    }
    origins
}

fn aligned_str(before: &str, after: &str, offset: usize) -> Vec<isize> {
    let mut origins = Vec::new();
    let mut pos = 0usize;
    for (start, end, typed) in Patcher::hunks(before, after) {
        for p in pos..start {
            origins.push((offset + p) as isize);
        }
        for _ in typed.chars() {
            origins.push(-1);
        }
        pos = end;
    }
    let blen = before.chars().count();
    for p in pos..blen {
        origins.push((offset + p) as isize);
    }
    origins
}

fn reformatted(
    before: &[(char, String)],
    after: &[(char, String)],
    origins: &[isize],
) -> Option<String> {
    for (idx, &(ch, ref fmt)) in after.iter().enumerate() {
        let orig = origins[idx];
        if orig >= 0 && ch != ' ' && before[orig as usize].1 != *fmt {
            return Some(format!(
                "'{ch}' at {idx} was '{}', is '{fmt}'",
                before[orig as usize].1
            ));
        }
    }
    None
}
