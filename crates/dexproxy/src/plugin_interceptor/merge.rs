//! What is to be saved of an edit that started from a changed text: the
//! original, with what the user did to the text they were shown.

/// Most pairs of words compared; past it a text is taken as the user sent it.
const MAX_COMPARED: usize = 16_000_000;

/// A stretch of the shown text, in words, and what stands there instead.
struct Change<'a> {
    start: usize,
    end: usize,
    instead: &'a [&'a str],
}

impl Change<'_> {
    /// Whether both are about the same words. Two things put in at one place
    /// are not: both go there.
    fn overlaps(&self, other: &Change<'_>) -> bool {
        self.start < other.end && other.start < self.end
    }
}

/// `original` was shown as `shown`, and the user saved `sent`. Where they left
/// the shown text as it was, the original's words are put back; where they
/// changed what had been changed, theirs stand.
pub(super) fn restored(original: &str, shown: &str, sent: &str) -> String {
    // Discord sends a message without the space around it.
    let shown = shown.trim();
    if sent == shown {
        return original.to_string();
    }
    if sent == original {
        return sent.to_string();
    }
    let (base, before, after) = (words(shown), words(original.trim()), words(sent));
    let (Some(plugin), Some(user)) = (changes(&base, &before), changes(&base, &after)) else {
        return sent.to_string();
    };
    let mut all: Vec<&Change<'_>> = plugin
        .iter()
        .filter(|undone| !user.iter().any(|made| made.overlaps(undone)))
        .collect();
    all.extend(&user);
    // The original's words first where both put something in at one place.
    all.sort_by_key(|change| (change.start, change.end > change.start));

    let mut saved = String::new();
    let mut at = 0;
    for change in all {
        saved.extend(base[at..change.start.max(at)].iter().copied());
        saved.extend(change.instead.iter().copied());
        at = at.max(change.end);
    }
    saved.extend(base[at..].iter().copied());
    saved
}

/// `text` as runs of letters and digits, runs of space, and single other marks.
fn words(text: &str) -> Vec<&str> {
    let kind = |c: char| match c {
        c if c.is_alphanumeric() => 1,
        c if c.is_whitespace() => 2,
        _ => 0,
    };
    let mut words = Vec::new();
    let mut start = 0;
    let mut last = None;
    for (at, c) in text.char_indices() {
        let now = kind(c);
        if last.is_some_and(|last| last != now || now == 0) {
            words.push(&text[start..at]);
            start = at;
        }
        last = Some(now);
    }
    if last.is_some() {
        words.push(&text[start..]);
    }
    words
}

/// How `to` differs from `from`, in order; `None` where that is too much work.
fn changes<'a>(from: &[&str], to: &'a [&'a str]) -> Option<Vec<Change<'a>>> {
    let head = from.iter().zip(to).take_while(|(a, b)| a == b).count();
    let tail = (from[head..].iter().rev())
        .zip(to[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (&from[head..from.len() - tail], &to[head..to.len() - tail]);
    let width = b.len() + 1;
    let cells = (a.len() + 1).checked_mul(width)?;
    if cells > MAX_COMPARED {
        return None;
    }
    // How many words the rest of both have in common, from each pair of places.
    let mut common = vec![0u16; cells];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i * width + j] = if a[i] == b[j] {
                common[(i + 1) * width + j + 1].saturating_add(1)
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }

    let mut changes = Vec::new();
    let (mut i, mut j) = (0, 0);
    // Where the change being gathered began, if one is.
    let mut open: Option<(usize, usize)> = None;
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            if let Some((from_i, from_j)) = open.take() {
                changes.push(Change {
                    start: head + from_i,
                    end: head + i,
                    instead: &b[from_j..j],
                });
            }
            i += 1;
            j += 1;
            continue;
        }
        open.get_or_insert((i, j));
        if j == b.len() || (i < a.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            i += 1;
        } else {
            j += 1;
        }
    }
    if let Some((from_i, from_j)) = open {
        changes.push(Change {
            start: head + from_i,
            end: head + i,
            instead: &b[from_j..],
        });
    }
    Some(changes)
}
