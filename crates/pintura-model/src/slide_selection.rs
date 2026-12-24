use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlideSelectionError {
    InvalidSyntax(String),
    MissingSlide(String),
}

impl std::fmt::Display for SlideSelectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSyntax(msg) | Self::MissingSlide(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for SlideSelectionError {}

/// The slides `--slides` names for an export or an import, as a comma-separated list of ids, numbers
/// from 1, and ranges such as `3-5`. Picked slides keep the deck's order, whatever order the list gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlideSelection {
    ids: Vec<String>,
    ranges: Vec<(usize, usize)>,
}

impl SlideSelection {
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.ranges.is_empty()
    }

    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn ranges(&self) -> &[(usize, usize)] {
        &self.ranges
    }

    pub fn parse(list: &str) -> Result<Self, SlideSelectionError> {
        let mut selection = Self::default();
        for entry in list.split(',') {
            let token = entry.trim();
            let ends: Vec<&str> = token.split('-').collect();
            if ends.len() == 2 {
                if let (Some(first), Some(last)) = (parse_number(ends[0]), parse_number(ends[1])) {
                    if last < first {
                        return Err(SlideSelectionError::InvalidSyntax(format!(
                            "--slides: the range {token} runs backwards."
                        )));
                    }
                    selection.ranges.push((first, last));
                    continue;
                }
            }
            if let Some(number) = parse_number(token) {
                selection.ranges.push((number, number));
            } else if token.is_empty() || token.chars().all(|c| c.is_ascii_digit() || c == '-') {
                return Err(SlideSelectionError::InvalidSyntax(format!(
                    "--slides takes ids, numbers from 1, and ranges such as 3-5, comma-separated; found '{token}' in '{list}'."
                )));
            } else {
                selection.ids.push(token.to_string());
            }
        }
        Ok(selection)
    }

    pub fn pick<'a, T, FId>(&self, slides: &'a [T], id_fn: FId) -> Result<Vec<&'a T>, SlideSelectionError>
    where
        FId: Fn(&T) -> Option<&str>,
    {
        self.pick_with_aliases(slides, id_fn, |_| Vec::new())
    }

    pub fn pick_with_aliases<'a, T, FId, FAlias>(
        &self,
        slides: &'a [T],
        id_fn: FId,
        aliases_fn: FAlias,
    ) -> Result<Vec<&'a T>, SlideSelectionError>
    where
        FId: Fn(&T) -> Option<&str>,
        FAlias: Fn(&T) -> Vec<String>,
    {
        for &(_, last) in &self.ranges {
            if last > slides.len() {
                return Err(SlideSelectionError::MissingSlide(format!(
                    "no slide {last}; the deck has {}",
                    slides.len()
                )));
            }
        }
        let known: Vec<Option<&str>> = slides.iter().map(&id_fn).collect();
        let names: Vec<HashSet<String>> = slides
            .iter()
            .map(|s| aliases_fn(s).into_iter().collect())
            .collect();

        for wanted in &self.ids {
            let found_known = known.iter().any(|k| *k == Some(wanted.as_str()));
            let found_alias = names.iter().any(|set| set.contains(wanted));
            if !found_known && !found_alias {
                if known.iter().all(|c| c.is_none()) {
                    return Err(SlideSelectionError::MissingSlide(format!(
                        "no slide '{wanted}': this deck's slides are picked by number"
                    )));
                } else {
                    let available: Vec<&str> = known.iter().flatten().copied().collect();
                    return Err(SlideSelectionError::MissingSlide(format!(
                        "no slide '{wanted}'. Available: {}",
                        available.join(", ")
                    )));
                }
            }
        }

        let mut picked = Vec::new();
        for (index, slide) in slides.iter().enumerate() {
            let slide_id = id_fn(slide).unwrap_or("");
            let matches_id = self.ids.iter().any(|id| id == slide_id);
            let matches_alias = self.ids.iter().any(|id| names[index].contains(id));
            let matches_range = self
                .ranges
                .iter()
                .any(|&(first, last)| index + 1 >= first && index + 1 <= last);
            if matches_id || matches_alias || matches_range {
                picked.push(slide);
            }
        }
        Ok(picked)
    }

    pub fn split<FInDeck>(&self, in_deck: FInDeck, extra: &HashSet<String>) -> (Self, HashSet<String>)
    where
        FInDeck: Fn(&str) -> bool,
    {
        let mut remaining = Self {
            ids: Vec::new(),
            ranges: self.ranges.clone(),
        };
        let mut matched = HashSet::new();
        for id in &self.ids {
            if !in_deck(id) && extra.contains(id) {
                matched.insert(id.clone());
            } else {
                remaining.ids.push(id.clone());
            }
        }
        (remaining, matched)
    }
}

fn parse_number(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = text.parse().ok()?;
    if n > 0 { Some(n) } else { None }
}
