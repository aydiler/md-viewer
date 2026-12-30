// SPDX-License-Identifier: GPL-3.0-or-later
//! Two versions of a document made one (devlog 300): the reader's edits and
//! what another program wrote to the file meanwhile, both changes to the text
//! last read or saved. What only one of them changed is taken from it. Where
//! both changed the same place, the reader is asked.
//!
//! A place is a sentence, a table cell or a line, whichever is shorter.
//! Agents write a paragraph as one line, so with whole lines two edits in one
//! paragraph would collide; with single words, "need the keys" made "do not
//! need the keys" by one and "need the spare keys" by the other would become
//! a sentence nobody meant.

use similar::{Algorithm, DiffOp};
use std::{
    borrow::Cow,
    collections::HashMap,
    ops::Range,
    time::{Duration, Instant},
};

/// How long comparing one version with the text before may take. Past it the
/// differences found are longer than need be: more is asked, nothing lost.
const DIFF_TIMEOUT: Duration = Duration::from_millis(100);

/// A stretch of the merged text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Settled(String),
    Disputed(Dispute),
}

/// What two versions make of the same place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dispute {
    pub(crate) mine: String,
    pub(crate) theirs: String,
}

/// The reader's version and another program's, merged as far as they go
/// together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Merge {
    parts: Vec<Part>,
}

impl Merge {
    /// Merge `mine` and `theirs`, both made from `base`.
    pub(crate) fn new(base: &str, mine: &str, theirs: &str) -> Self {
        if theirs.trim().is_empty() && !base.trim().is_empty() {
            // Emptied: "mine" is the document, not the one sentence of it
            // that was edited.
            let (mine, theirs) = (mine.to_owned(), theirs.to_owned());
            return Self {
                parts: vec![Part::Disputed(Dispute { mine, theirs })],
            };
        }
        // Other line ends in the whole file are no edit of its every line.
        let line_end = line_end(theirs).filter(|end| line_end(base).is_some_and(|b| b != *end));
        let [base, mine] = [base, mine].map(|text| match line_end {
            Some(end) => Cow::Owned(text.replace("\r\n", "\n").replace('\n', end)),
            None => Cow::Borrowed(text),
        });
        let texts = [&*base, &*mine, theirs].map(places);
        // Numbers are quicker to compare.
        let mut numbers: HashMap<&str, usize> = HashMap::new();
        let [base, mine, theirs] = texts.each_ref().map(|places| {
            let mut numbered = Vec::with_capacity(places.len());
            for &place in places {
                let next = numbers.len();
                numbered.push(*numbers.entry(place).or_insert(next));
            }
            numbered
        });
        let mut merge = Self { parts: Vec::new() };
        let mut sides = [
            Side::new(&base, &mine, &texts[1]),
            Side::new(&base, &theirs, &texts[2]),
        ];
        let mut at = 0;
        while let Some(start) = sides.iter_mut().filter_map(Side::next_change).min() {
            // The same up to here.
            merge.settle(&sides[0].take(at..start));
            sides[1].take(at..start);
            // Changes that overlap or touch are one place.
            let mut end = start;
            let mut changed = [false; 2];
            while let Some(side) = (0..2).find(|&side| sides[side].starts_by(end)) {
                end = end.max(sides[side].pass_change());
                changed[side] = true;
            }
            let [mine, theirs] = sides.each_mut().map(|side| side.take(start..end));
            match changed {
                [true, true] if mine != theirs => {
                    merge.parts.push(Part::Disputed(Dispute { mine, theirs }));
                }
                [false, true] => merge.settle(&theirs),
                _ => merge.settle(&mine),
            }
            at = end;
        }
        merge.settle(&sides[0].take(at..base.len()));
        merge
    }

    fn settle(&mut self, text: &str) {
        match self.parts.last_mut() {
            _ if text.is_empty() => {}
            Some(Part::Settled(before)) => before.push_str(text),
            _ => self.parts.push(Part::Settled(text.to_owned())),
        }
    }

    /// The first place not settled.
    pub(crate) fn dispute(&self) -> Option<&Dispute> {
        self.parts.iter().find_map(|part| match part {
            Part::Disputed(dispute) => Some(dispute),
            Part::Settled(_) => None,
        })
    }

    /// How many places are not settled.
    pub(crate) fn disputes(&self) -> usize {
        let disputed = |part: &&Part| matches!(part, Part::Disputed(_));
        self.parts.iter().filter(disputed).count()
    }

    /// Settle the first of them, for the reader's version or the other.
    pub(crate) fn answer(&mut self, mine: bool) {
        for part in &mut self.parts {
            if let Part::Disputed(dispute) = part {
                let kept = if mine {
                    &mut dispute.mine
                } else {
                    &mut dispute.theirs
                };
                *part = Part::Settled(std::mem::take(kept));
                return;
            }
        }
    }

    /// The merged text, once every place is settled.
    pub(crate) fn text(&self) -> Option<String> {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Settled(text) => Some(text.as_str()),
                Part::Disputed(_) => None,
            })
            .collect()
    }
}

/// One version, walked along the text before.
struct Side<'a> {
    places: &'a [&'a str],
    /// What it changed: the places before and those instead of them.
    changes: std::iter::Peekable<std::vec::IntoIter<(Range<usize>, Range<usize>)>>,
    /// The place up to which it was taken.
    taken: usize,
    /// A place of the text before and the same one here, with nothing changed
    /// between it and the next change.
    fits: (usize, usize),
}

impl<'a> Side<'a> {
    fn new(base: &[usize], side: &[usize], places: &'a [&'a str]) -> Self {
        let deadline = Some(Instant::now() + DIFF_TIMEOUT);
        let ops = similar::capture_diff_slices_deadline(Algorithm::Patience, base, side, deadline);
        // A deletion and an insertion side by side are one change.
        let mut changes: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        for op in ops.iter().filter(|op| !matches!(op, DiffOp::Equal { .. })) {
            let (old, new) = (op.old_range(), op.new_range());
            match changes.last_mut() {
                Some(last) if last.0.end == old.start && last.1.end == new.start => {
                    (last.0.end, last.1.end) = (old.end, new.end);
                }
                _ => changes.push((old, new)),
            }
        }
        Self {
            places,
            changes: changes.into_iter().peekable(),
            taken: 0,
            fits: (0, 0),
        }
    }

    fn next_change(&mut self) -> Option<usize> {
        self.changes.peek().map(|(old, _)| old.start)
    }

    fn starts_by(&mut self, end: usize) -> bool {
        self.changes.peek().is_some_and(|(old, _)| old.start <= end)
    }

    /// Go past the next change; where it ends in the text before.
    fn pass_change(&mut self) -> usize {
        let (old, new) = self.changes.next().expect("a change");
        self.fits = (old.end, new.end);
        old.end
    }

    /// This version's text for the next places `range` of the text before,
    /// which end where no change does.
    fn take(&mut self, range: Range<usize>) -> String {
        let end = self.fits.1 + (range.end - self.fits.0);
        let text = self.places[self.taken..end].concat();
        self.taken = end;
        text
    }
}

/// Where the byte `at` of `old` is in `new`, into which changes were merged:
/// in the same sentence, cell or line, the one closest to `near`. `near`
/// itself if that one is gone. A space `at` is behind may be gone.
pub(crate) fn follow(at: usize, old: &str, new: &str, near: usize) -> usize {
    let mut start = 0;
    for place in places(old) {
        if at <= start + place.len() {
            let from = near.saturating_sub(at - start);
            for text in [place.trim_end_matches(['\r', '\n']), place.trim_end()] {
                let found = new.match_indices(text).map(|(found, _)| found);
                match found.min_by_key(|found| found.abs_diff(from)) {
                    Some(found) if !text.is_empty() => {
                        return found + (at - start).min(text.len());
                    }
                    _ => {}
                }
            }
            // Rewritten by the other side: the sentence in its place.
            return replaced(place, at - start, &old[..start], new, near);
        }
        start += place.len();
    }
    near
}

/// Where the caret is when its place was rewritten: as many sentences into
/// the line that starts nearest `near` as it was into its old one, after as
/// much of it as is still there. At the end of a sentence, at the end of the
/// one in its place.
fn replaced(old: &str, into: usize, before: &str, new: &str, near: usize) -> usize {
    let line = |text: &str, end: usize| {
        text[..end.min(text.len())]
            .rfind('\n')
            .map_or(0, |at| at + 1)
    };
    let old_line = line(before, before.len());
    let count = places(&before[old_line..]).len();
    let new_line = line(new, near);
    let end = new[new_line..]
        .find('\n')
        .map_or(new.len(), |at| new_line + at);
    let mut at = new_line;
    for (n, place) in places(&new[new_line..]).into_iter().enumerate() {
        if n == count {
            if into >= old.trim_end_matches(['\r', '\n']).len() {
                // At the end of a sentence: at the end of the one in its place.
                return at + place.trim_end_matches(['\r', '\n']).len();
            }
            // After as much of it as is still there.
            let old = old.trim_end_matches(['\r', '\n']);
            let kept = old
                .chars()
                .zip(place.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let into = old[..into].chars().count().min(kept);
            return at
                + place
                    .char_indices()
                    .nth(into)
                    .map_or(place.len(), |(at, _)| at);
        }
        at += place.len();
        if at >= end {
            break;
        }
    }
    near.max(new_line).min(end)
}

/// How the first line of `text` ends.
fn line_end(text: &str) -> Option<&'static str> {
    let line = &text[..text.find('\n')?];
    Some(if line.ends_with('\r') { "\r\n" } else { "\n" })
}

/// `text` cut after every sentence, table cell and line.
fn places(text: &str) -> Vec<&str> {
    let mut places = Vec::new();
    let (mut start, mut before) = (0, ' ');
    for (at, c) in text.char_indices() {
        let ends = match c {
            '\n' | '。' | '！' | '？' => true,
            ' ' => matches!(before, '.' | '!' | '?' | '|'),
            _ => false,
        };
        if ends {
            let end = at + c.len_utf8();
            places.push(&text[start..end]);
            start = end;
        }
        before = c;
    }
    if start < text.len() {
        places.push(&text[start..]);
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = "# Plan\n\nWe open on Monday. Ana brings the keys. Ben orders the \
                        banner.\n\n## Left\n\n- photos\n- prices\n- banner\n\n| Item | Owner |\n\
                        | --- | --- |\n| Keys | Ana |\n| Banner | Ben |\n\nThe end.\n";

    /// `PLAN` with one part of it replaced.
    fn plan(from: &str, to: &str) -> String {
        assert_eq!(PLAN.matches(from).count(), 1, "{from}");
        PLAN.replace(from, to)
    }

    fn merged(mine: &str, theirs: &str) -> Option<String> {
        Merge::new(PLAN, mine, theirs).text()
    }

    #[test]
    fn changes_in_different_places_are_both_kept() {
        for (mine, theirs) in [
            (("The end.", "The very end."), ("# Plan", "# Big plan")),
            (("## Left", "## Still left"), ("Ben orders", "Ben ordered")),
            // In one paragraph, with a sentence between them.
            (("Monday", "Tuesday"), ("the banner.", "two banners.")),
            (("- photos", "- [x] photos"), ("- banner\n", "")),
            // In one row of a table.
            (("| Keys |", "| Spare keys |"), ("| Ben |", "| Eva |")),
        ] {
            let mine_made = plan(mine.0, mine.1);
            assert_eq!(mine_made.matches(theirs.0).count(), 1, "{theirs:?}");
            let both = mine_made.replace(theirs.0, theirs.1);
            let theirs_made = plan(theirs.0, theirs.1);
            assert_eq!(merged(&mine_made, &theirs_made), Some(both.clone()));
            assert_eq!(merged(&theirs_made, &mine_made), Some(both));
        }
    }

    #[test]
    fn changes_in_the_same_place_are_disputed() {
        let monday = plan("Monday", "Tuesday");
        for (mine, theirs) in [
            (monday.clone(), plan("Monday", "Friday")),
            // Each reads well, but not both together.
            (monday.clone(), plan("We open", "We do not open")),
            // Deleted, or moved away.
            (monday.clone(), plan("We open on Monday. ", "")),
            (plan("- prices\n", ""), plan("- prices", "- all prices")),
            // Side by side.
            (monday, plan("Ana brings", "Eva brings")),
            (
                plan("- banner\n", "- banner\n- cake\n"),
                plan("- banner\n", "- banner\n- music\n"),
            ),
        ] {
            assert_eq!(merged(&mine, &theirs), None, "{mine}\n{theirs}");
            assert_eq!(merged(&theirs, &mine), None);
        }
    }

    #[test]
    fn the_same_change_on_both_sides_is_made_once() {
        let mine = plan("Monday", "Tuesday");
        assert_eq!(merged(&mine, &mine), Some(mine.clone()));
        let theirs = mine.replace("The end.", "Fin.");
        assert_eq!(merged(&mine, &theirs), Some(theirs.clone()));
        assert_eq!(merged(PLAN, &theirs), Some(theirs));
        assert_eq!(merged(&mine, PLAN), Some(mine));
    }

    #[test]
    fn an_answer_settles_one_place_and_leaves_the_others() {
        let mine = plan("Monday", "Tuesday").replace("The end.", "Fin.");
        let theirs = plan("Monday", "Friday")
            .replace("The end.", "Over.")
            .replace("- prices", "- all prices");
        let mut merge = Merge::new(PLAN, &mine, &theirs);
        assert_eq!(merge.disputes(), 2);
        let first = Dispute {
            mine: "We open on Tuesday. ".to_owned(),
            theirs: "We open on Friday. ".to_owned(),
        };
        assert_eq!(merge.dispute(), Some(&first));
        merge.answer(true);
        assert_eq!(merge.disputes(), 1);
        assert_eq!(merge.dispute().unwrap().theirs, "Over.\n");
        assert_eq!(merge.text(), None);
        merge.answer(false);
        let wanted = mine
            .replace("Fin.", "Over.")
            .replace("- prices", "- all prices");
        assert_eq!(merge.text(), Some(wanted));
    }

    #[test]
    fn an_emptied_file_is_one_question_about_the_document() {
        let mine = plan("Monday", "Tuesday");
        for theirs in ["", "\n"] {
            let mut merge = Merge::new(PLAN, &mine, theirs);
            assert_eq!(merge.disputes(), 1);
            merge.answer(true);
            assert_eq!(merge.text().as_ref(), Some(&mine));
        }
        // It was empty before: nothing was removed.
        assert_eq!(Merge::new("", "Mine.\n", "").text().unwrap(), "Mine.\n");
    }

    #[test]
    fn a_file_with_other_line_ends_keeps_them() {
        let theirs = PLAN.replace('\n', "\r\n");
        let mine = plan("Monday", "Tuesday");
        let both = mine.replace('\n', "\r\n");
        assert_eq!(merged(&mine, &theirs), Some(both.clone()));
        assert_eq!(Merge::new(&theirs, &both, PLAN).text(), Some(mine));
    }

    #[test]
    fn a_caret_stays_in_its_sentence() {
        let old = "Ana comes. Ben goes. End.\n\nBen goes.\n";
        let new = "Intro.\n\nAna stays. Ben goes. Fin.\n\nBen goes.\n";
        let caret = |old_at: &str, near: usize| {
            let at = follow(old.find(old_at).unwrap(), old, new, near);
            &new[at..]
        };
        assert!(caret("goes. End", 12).starts_with("goes. Fin"));
        // Its own sentence rewritten: after what is still there of it.
        assert!(caret("comes", 8).starts_with("stays. Ben"));
        assert!(caret("goes.\n", new.len()).starts_with("goes.\n"));

        // At the end of a line another one starts with.
        let old = "- Buy\n- Buy milk\n";
        let new = format!("# List\n\n{old}");
        assert_eq!(follow(5, old, &new, 13), 13);
        assert_eq!(follow(16, old, &new, 24), 24);
        // Between two sentences.
        assert_eq!(follow(5, "One. Two.\n", "Hi. One. Two.\n", 9), 9);
        assert_eq!(follow(5, "One. Two.\n", "Hi.\n\nOne.\n", 6), 9);

        // Its own sentence rewritten: the one in its place.
        let old = "We open on Monday. Ana brings the keys.\n";
        let new = "## New\n\nWe open on Tuesday. Ben brings nothing.\n";
        let near = new.find("We open").unwrap();
        let ben = new.find("Ben brings").unwrap();
        let caret = old.find("brings").unwrap();
        assert_eq!(follow(caret, old, new, near), ben);
        let caret = old.find("keys.").unwrap() + "keys.".len();
        assert_eq!(
            follow(caret, old, new, near),
            ben + "Ben brings nothing.".len()
        );
        // At the end of the sentence before: there.
        let caret = old.find("Ana brings").unwrap();
        assert_eq!(follow(caret, old, new, near), ben);
    }

    #[test]
    fn places_are_sentences_cells_and_lines() {
        assert_eq!(
            places("One. Two! 3.5 é。後\n\n| a | b |\nend"),
            [
                "One. ",
                "Two! ",
                "3.5 é。",
                "後\n",
                "\n",
                "| ",
                "a | ",
                "b |\n",
                "end"
            ]
        );
        assert!(places("").is_empty());
    }

    struct Random(u64);
    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 >> 11).unwrap() % end
        }
    }

    /// Random edits of random documents: what a side wrote is never lost
    /// without a question, what neither did never happens, and `similar`'s
    /// own merge of the same places agrees.
    #[test]
    fn random_edits_are_never_lost_without_a_question() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        let mut asked = 0;
        let rounds = 4000;
        for round in 0..rounds {
            // Few words, so that places repeat as they do in documents.
            let base: Vec<String> = (0..1 + random.below(14))
                .map(|_| match random.below(4) {
                    0 => "\n".to_owned(),
                    1 => format!("w{}.\n", random.below(6)),
                    _ => format!("w{}. ", random.below(30)),
                })
                .collect();
            let mut edited = |side: &str, edits: usize| {
                let mut places = base.clone();
                let mut wrote = Vec::new();
                for edit in 0..edits {
                    let at = random.below(places.len() + 1);
                    let new = format!("{side}{edit}. ");
                    match random.below(3) {
                        0 if at < places.len() => {
                            places.remove(at);
                            continue;
                        }
                        1 if at < places.len() => places[at].clone_from(&new),
                        _ => places.insert(at, new.clone()),
                    }
                    wrote.push(new);
                }
                wrote.retain(|new| places.contains(new));
                (places.concat(), wrote)
            };
            let (mine, my_words) = edited("mine", 1);
            let (theirs, their_words) = edited("theirs", 3);
            let base = base.concat();
            let merge = Merge::new(&base, &mine, &theirs);

            let numbered = |text: &str| -> String {
                let line = |place: &str| format!("{place:?}\n");
                places(text).into_iter().map(line).collect()
            };
            let [b, m, t] = [&base, &mine, &theirs].map(|text| numbered(text));
            let other = similar::TextMerge::configure()
                .algorithm(Algorithm::Patience)
                .merge_lines(b.as_str(), m.as_str(), t.as_str());
            let context = format!("{round}: {base:?} {mine:?} {theirs:?}");
            let emptied = theirs.trim().is_empty() && !base.trim().is_empty();
            if !emptied {
                assert_eq!(merge.disputes(), other.conflict_count(), "{context}");
            }
            let Some(text) = merge.text() else {
                asked += 1;
                continue;
            };
            assert_eq!(numbered(&text), other.to_string(), "{context}");
            for word in my_words.iter().chain(&their_words) {
                assert_eq!(text.matches(word).count(), 1, "{word} in {context}");
            }
        }
        // Both ways are tried.
        assert!((rounds / 10..rounds * 9 / 10).contains(&asked), "{asked}");
    }
}
