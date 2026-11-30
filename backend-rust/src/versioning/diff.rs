use std::{collections::HashMap, ops::Range};

use serde::Serialize;

const MAX_PATCH_LINES: usize = 600;

#[derive(Serialize)]
pub(super) struct Line<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    content: &'a str,
}

#[derive(Default)]
pub(super) struct Changes<'a> {
    pub insertions: usize,
    pub deletions: usize,
    pub patch: Vec<Line<'a>>,
}

impl Changes<'_> {
    pub fn truncated(&self) -> bool {
        self.insertions + self.deletions > self.patch.len()
    }
}

pub(super) fn compare<'a>(before: &'a str, after: &'a str, include_patch: bool) -> Changes<'a> {
    if before == after {
        return Changes::default();
    }
    let before = lines(before);
    let after = lines(after);
    let matcher = Matcher::new(&before, &after);
    let mut changes = Changes::default();
    let mut previous = Match::default();
    for next in matcher.blocks().into_iter().chain([Match {
        before: before.len(),
        after: after.len(),
        len: 0,
    }]) {
        let removed = &before[previous.before + previous.len..next.before];
        let added = &after[previous.after + previous.len..next.after];
        changes.deletions += removed.len();
        changes.insertions += added.len();
        if include_patch {
            changes.patch.extend(
                removed
                    .iter()
                    .map(|content| Line {
                        kind: "remove",
                        content,
                    })
                    .chain(added.iter().map(|content| Line {
                        kind: "add",
                        content,
                    }))
                    .take(MAX_PATCH_LINES - changes.patch.len()),
            );
        }
        previous = next;
    }
    changes
}

fn lines(text: &str) -> Vec<&str> {
    // Match Python str.splitlines(), including CRLF and Unicode line boundaries.
    let mut result = Vec::new();
    let mut chars = text.char_indices().peekable();
    let mut start = 0;
    while let Some((index, character)) = chars.next() {
        if matches!(
            character,
            '\n' | '\r' | '\x0b' | '\x0c' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}'
        ) {
            result.push(&text[start..index]);
            start = index + character.len_utf8();
            if character == '\r' && chars.next_if(|(_, next)| *next == '\n').is_some() {
                start += 1;
            }
        }
    }
    if start < text.len() {
        result.push(&text[start..]);
    }
    result
}

#[derive(Default)]
struct Match {
    before: usize,
    after: usize,
    len: usize,
}

struct Matcher<'a> {
    before: &'a [&'a str],
    after: &'a [&'a str],
    positions: HashMap<&'a str, Vec<usize>>,
}

impl<'a> Matcher<'a> {
    fn new(before: &'a [&str], after: &'a [&'a str]) -> Self {
        let mut positions = HashMap::<_, Vec<_>>::new();
        for (index, &line) in after.iter().enumerate() {
            positions.entry(line).or_default().push(index);
        }
        // SequenceMatcher excludes popular lines from the initial search on long
        // files, then includes them when extending an adjacent matching block.
        if after.len() >= 200 {
            positions.retain(|_, positions| positions.len() <= after.len() / 100 + 1);
        }
        Self {
            before,
            after,
            positions,
        }
    }

    fn blocks(&self) -> Vec<Match> {
        let mut search = vec![(0..self.before.len(), 0..self.after.len())];
        let mut matches = Vec::new();
        while let Some((before, after)) = search.pop() {
            let longest = self.longest(&before, &after);
            if longest.len == 0 {
                continue;
            }
            if before.start < longest.before && after.start < longest.after {
                search.push((before.start..longest.before, after.start..longest.after));
            }
            let end_before = longest.before + longest.len;
            let end_after = longest.after + longest.len;
            if end_before < before.end && end_after < after.end {
                search.push((end_before..before.end, end_after..after.end));
            }
            matches.push(longest);
        }
        matches.sort_unstable_by_key(|part| (part.before, part.after));
        matches
    }

    fn longest(&self, before: &Range<usize>, after: &Range<usize>) -> Match {
        let mut best = Match {
            before: before.start,
            after: after.start,
            len: 0,
        };
        let mut previous = HashMap::<usize, usize>::new();
        let mut current = HashMap::new();
        for i in before.clone() {
            if let Some(positions) = self.positions.get(self.before[i]) {
                let first = positions.partition_point(|&j| j < after.start);
                for &j in positions[first..].iter().take_while(|&&j| j < after.end) {
                    let len = previous.get(&j.wrapping_sub(1)).copied().unwrap_or(0) + 1;
                    current.insert(j, len);
                    if len > best.len {
                        best = Match {
                            before: i + 1 - len,
                            after: j + 1 - len,
                            len,
                        };
                    }
                }
            }
            std::mem::swap(&mut current, &mut previous);
            current.clear();
        }
        while best.before > before.start
            && best.after > after.start
            && self.before[best.before - 1] == self.after[best.after - 1]
        {
            best.before -= 1;
            best.after -= 1;
            best.len += 1;
        }
        while best.before + best.len < before.end
            && best.after + best.len < after.end
            && self.before[best.before + best.len] == self.after[best.after + best.len]
        {
            best.len += 1;
        }
        best
    }
}

/// Merge two independent sets of line replacements against the exact same byte baseline.
/// Keep line terminators: restoring an edit must preserve CRLF and a missing final newline.
/// Returns `None` when the two sides touch the same lines, insert at the same point or
/// otherwise leave an ambiguous result; callers turn that into a hard conflict instead of
/// silently picking one side's edit.
pub(super) fn merge_independent(base: &str, earlier: &str, current: &str) -> Option<String> {
    // Binary payloads are never line-merged. Callers already gate on NUL, keep the invariant
    // local so a future caller cannot splice NUL-separated records line by line.
    if base.contains('\0') || earlier.contains('\0') || current.contains('\0') {
        return None;
    }
    let base: Vec<_> = base.split_inclusive('\n').collect();
    let earlier: Vec<_> = earlier.split_inclusive('\n').collect();
    let current: Vec<_> = current.split_inclusive('\n').collect();
    let mut changes = replacements(&base, &earlier);
    changes.extend(replacements(&base, &current));
    changes.sort_by_key(|(range, _)| (range.start, range.end));
    let mut result = String::new();
    let mut cursor = 0;
    let mut last_insert = None;
    for (range, replacement) in changes {
        if range.start < cursor || last_insert == Some(range.start) { return None; }
        result.extend(base[cursor..range.start].iter().copied());
        result.extend(replacement.iter().copied());
        last_insert = range.is_empty().then_some(range.start);
        cursor = range.end;
    }
    result.extend(base[cursor..].iter().copied());
    Some(result)
}

fn replacements<'a>(base: &[&str], result: &'a [&'a str]) -> Vec<(Range<usize>, &'a [&'a str])> {
    let mut regions = Vec::new();
    let (mut left, mut right) = (0, 0);
    for block in Matcher::new(base, result).blocks().into_iter().chain([Match { before: base.len(), after: result.len(), len: 0 }]) {
        if left != block.before || right != block.after {
            regions.push((left..block.before, &result[right..block.after]));
        }
        left = block.before + block.len;
        right = block.after + block.len;
    }
    regions
}

#[cfg(test)]
mod tests {
    use super::merge_independent;

    fn merge(base: &str, earlier: &str, current: &str) -> Option<String> {
        merge_independent(base, earlier, current)
    }

    #[test]
    fn same_position_replacements_are_rejected() {
        // Both sides rewrite the same line: never pick one silently.
        assert_eq!(
            merge("alpha\nbeta\ngamma\n", "alpha\nBETA\ngamma\n", "alpha\nbeta!\ngamma\n"),
            None
        );
    }

    #[test]
    fn identical_replacements_are_still_a_conflict() {
        // Even an equal result stays a conflict: the merge layer cannot prove intent.
        assert_eq!(merge("a\nb\n", "a\nB\n", "a\nB\n"), None);
    }

    #[test]
    fn insertions_at_the_same_point_are_rejected() {
        assert_eq!(merge("a\nb\n", "a\nx\nb\n", "a\ny\nb\n"), None);
    }

    #[test]
    fn insertion_inside_the_other_sides_replacement_is_rejected() {
        // earlier replaces b..c (1..3); current inserts a line between them (2..2).
        assert_eq!(
            merge("a\nb\nc\nd\n", "a\nB1\nB2\nd\n", "a\nb\nNEW\nc\nd\n"),
            None
        );
    }

    #[test]
    fn disjoint_replacements_merge() {
        assert_eq!(
            merge(
                "one\ntwo\nthree\nfour\nfive\n",
                "one\nTWO\nthree\nfour\nfive\n",
                "one\ntwo\nthree\nFOUR\nfive\n"
            )
            .as_deref(),
            Some("one\nTWO\nthree\nFOUR\nfive\n")
        );
    }

    #[test]
    fn insert_and_delete_merge() {
        assert_eq!(
            merge("a\nb\nc\nd\n", "a\nb\nb2\nc\nd\n", "a\nb\nc\n").as_deref(),
            Some("a\nb\nb2\nc\n")
        );
    }

    #[test]
    fn crlf_terminators_survive_the_merge() {
        let merged = merge(
            "a\r\nb\r\nc\r\n",
            "a\r\nB\r\nc\r\n",
            "a\r\nb\r\nC\r\n",
        )
        .expect("disjoint CRLF edits merge");
        assert_eq!(merged, "a\r\nB\r\nC\r\n");
        assert!(merged.split_inclusive('\n').all(|line| line.ends_with("\r\n")));
    }

    #[test]
    fn a_missing_final_newline_stays_missing() {
        let merged = merge("a\nb", "A\nb", "a\nB").expect("disjoint edits on a no-EOL file merge");
        assert_eq!(merged, "A\nB");
        assert!(!merged.ends_with('\n'));
    }

    #[test]
    fn duplicate_lines_keep_both_positional_edits() {
        // Two identical `dup` lines; each side edits a different occurrence.
        assert_eq!(
            merge("x\ndup\ndup\ny\n", "x\ndup\nA\ny\n", "x\nB\ndup\ny\n").as_deref(),
            Some("x\nB\nA\ny\n")
        );
    }

    #[test]
    fn duplicate_lines_never_disambiguate_by_picking_a_side() {
        // Same occurrence, different content: must not "resolve" by choosing one.
        assert_eq!(merge("x\ndup\ndup\n", "x\nA\ndup\n", "x\nB\ndup\n"), None);
    }

    #[test]
    fn append_at_the_end_by_both_sides_is_a_conflict() {
        // The classic async case: two writers append a different line at EOF.
        assert_eq!(merge("a\nb\n", "a\nb\nx\n", "a\nb\ny\n"), None);
    }

    #[test]
    fn binary_payloads_are_never_line_merged() {
        assert_eq!(merge("a\0b\n", "A\0b\n", "a\0B\n"), None);
        assert_eq!(merge("a\nb\n", "a\nb\n", "a\0B\n"), None);
    }
}
