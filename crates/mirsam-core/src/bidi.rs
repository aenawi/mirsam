//! Resolved bidirectional order, via the full UAX#9 algorithm.
//!
//! This is what separates `mirsam` from an attribute linter. Rather than
//! asserting "the RTL flag is absent", the engine resolves what the text will
//! actually look like under each candidate base direction and reports a defect
//! only when the two differ. Plenty of Arabic paragraphs render identically
//! either way; those deserve a hygiene note, not a delivery blocker.

use crate::text::{Direction, TextRange};
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

fn level(direction: Direction) -> Level {
    match direction {
        Direction::Rtl => Level::rtl(),
        Direction::Ltr => Level::ltr(),
    }
}

/// The resolved presentation of one text unit under a given base direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub base: Direction,
    /// Codepoints in visual (left-to-right on screen) order.
    ///
    /// Never print this to a terminal: the terminal will apply bidi to it a
    /// second time. It exists to be compared, and to be rendered by a client
    /// that knows to treat it as pre-ordered.
    pub visual: String,
}

/// Resolve `text` under `base` using UAX#9.
pub fn resolve(text: &str, base: Direction) -> Order {
    let info = BidiInfo::new(text, Some(level(base)));
    let visual = match info.paragraphs.first() {
        Some(para) => info.reorder_line(para, para.range.clone()).into_owned(),
        None => String::new(),
    };
    Order { base, visual }
}

/// The natural base direction of `text`, per UAX#9 rule P2/P3.
pub fn auto_direction(text: &str) -> Direction {
    let info = BidiInfo::new(text, None);
    match info.paragraphs.first() {
        Some(para) if para.level.is_rtl() => Direction::Rtl,
        _ => Direction::Ltr,
    }
}

/// Does `text` render differently under the two base directions?
///
/// `false` means the declared direction is cosmetically irrelevant for this
/// particular string — useful for downgrading a would-be error to a note.
pub fn order_differs(text: &str, a: Direction, b: Direction) -> bool {
    a != b && resolve(text, a).visual != resolve(text, b).visual
}

/// U+2068 FIRST STRONG ISOLATE and U+2069 POP DIRECTIONAL ISOLATE.
///
/// Used only to build the *hypothetical* string [`isolating_changes_order`]
/// resolves, and stripped out of both renderings before they are compared.
/// Invariant 4 forbids writing a control into a document; asking what the
/// algorithm would have produced had one been there is the question that makes
/// the finding provable rather than asserted.
const FSI: char = '\u{2068}';
const PDI: char = '\u{2069}';

/// The order a document *imposes* on `text` when it overrides the algorithm
/// rather than declaring a direction.
///
/// An override sets every character in the run to one level, so the run is laid
/// out in that direction whatever its characters are: left to right leaves them
/// as stored, right to left lays them out in reverse. That is exactly what
/// U+202D and U+202E do to a run, and exactly what `<bdo>` does to an element.
///
/// The result is a *visual*-order string, like [`Order::visual`], and carries
/// the same warning: it exists to be compared, never to be stored or printed.
/// Invariant 5 forbids a document holding one; computing one as evidence is how
/// the tool shows what the document asked for.
pub fn imposed(text: &str, direction: Direction) -> String {
    match direction {
        Direction::Ltr => text.to_string(),
        Direction::Rtl => text.chars().rev().collect(),
    }
}

/// How `text` would resolve under `base` if the byte range
/// `offset..offset + len` were isolated from its surroundings.
///
/// This is the whole of the `<bdi>` question, asked so that it can be answered
/// from the text rather than asserted about the markup. A run that is isolated
/// cannot reorder anything outside it; a run that is not can, because the
/// neutrals on either side resolve against whatever strong direction it happens
/// to begin or end with. Comparing this with [`resolve`] says whether the run's
/// content is deciding the layout of text that is not in it.
///
/// The isolates are taken back out of the result, so the two renderings can be
/// compared on the characters they actually share. `None` for a range that does
/// not fall on character boundaries: an adapter that miscounted costs a finding
/// rather than a panic.
pub fn resolve_isolating(text: &str, base: Direction, offset: usize, len: usize) -> Option<Order> {
    let end = offset.checked_add(len)?;
    let (head, run, tail) = (
        text.get(..offset)?,
        text.get(offset..end)?,
        text.get(end..)?,
    );
    let order = resolve(&format!("{head}{FSI}{run}{PDI}{tail}"), base);
    Some(Order {
        base,
        visual: order
            .visual
            .chars()
            .filter(|c| ![FSI, PDI].contains(c))
            .collect(),
    })
}

/// Does isolating that range change how the rest of `text` is laid out?
///
/// `false` when it does not, and `false` for a range this text does not have:
/// silence is the only safe answer to a question that could not be asked.
pub fn isolating_changes_order(text: &str, base: Direction, offset: usize, len: usize) -> bool {
    resolve_isolating(text, base, offset, len)
        .is_some_and(|isolated| isolated.visual != resolve(text, base).visual)
}

/// U+200F RIGHT-TO-LEFT MARK, standing in for a character whose direction the
/// document forced right to left.
///
/// Put only into the string [`resolve_marked`] hands the algorithm, one for one
/// with the characters it replaces, and never into the order that comes back.
const FORCED: char = '\u{200F}';

/// Whether a right-to-left mark on a run decides the direction of `c`.
///
/// The set is the standard's. `w:rtl` "acts as a right-to-left override" for
/// neutral characters and for the weak ones "except European Number, European
/// Number Terminator, Common Number Separator, Arabic Number" ([ISO 29500-1]
/// §17.3.2.30). That leaves the spaces, the punctuation with no direction of
/// its own, and the plus and minus signs. Letters keep theirs.
///
/// Combining marks are left out because they follow the letter they sit on, and
/// a tab because it returns to the paragraph's direction whatever is around it.
///
/// [ISO 29500-1]: https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.wordprocessing.righttolefttext?view=openxml-3.0.1
fn follows_the_mark(c: char) -> bool {
    matches!(bidi_class(c), BidiClass::WS | BidiClass::ON | BidiClass::ES)
}

/// How `text` resolves under `base` where the stretches in `marked` are marked
/// as right-to-left text ([`SpanBidi::RightToLeft`]).
///
/// The algorithm as [`resolve`] runs it, over a string in which every character
/// the mark decides is a strong right-to-left one. With nothing marked the two
/// agree.
///
/// [`SpanBidi::RightToLeft`]: crate::text::SpanBidi::RightToLeft
pub fn resolve_marked(text: &str, base: Direction, marked: &[TextRange]) -> Order {
    // Space at the end of a line goes back to the paragraph's direction
    // whatever it was given (rule L1), so a mark decides nothing about it.
    let end = text.trim_end().len();
    let stand_in: String = text
        .char_indices()
        .map(|(at, c)| {
            if at < end && follows_the_mark(c) && is_marked(marked, at) {
                FORCED
            } else {
                c
            }
        })
        .collect();

    let info = BidiInfo::new(&stand_in, Some(level(base)));
    let visual = match info.paragraphs.first() {
        Some(para) => {
            let stored: Vec<char> = text.chars().collect();
            let count = stand_in[para.range.clone()].chars().count();
            let levels = info.reordered_levels_per_char(para, para.range.clone());
            BidiInfo::reorder_visual(&levels[..count])
                .into_iter()
                .map(|at| stored[at])
                .collect()
        }
        None => String::new(),
    };
    Order { base, visual }
}

fn is_marked(marked: &[TextRange], at: usize) -> bool {
    marked
        .iter()
        .any(|range| range.offset <= at && at < range.end())
}

/// The left-to-right phrases that a right-to-left mark breaks up: the parts of
/// them that lie inside `marked`, in document order.
///
/// A phrase is what the algorithm itself lays out left to right as one piece
/// under `base`, so it holds its own spaces, its punctuation and a number at the
/// end: `Draft / Edit / Print`, `Q4 2026`. The mark takes those characters away
/// from it, and the words on either side are then laid out as separate pieces.
///
/// Only a phrase the mark gets into is answered: a single word has nothing
/// inside it to take away. And only one whose *letters* are marked, not just the
/// characters around them. Marked numbers are ordinary Arabic. `30-40` is how a
/// range is written, and somebody who types `Q4`, goes back to an Arabic
/// keyboard and types the year has marked the space and the digits by typing
/// them.
pub fn phrases_broken_by_marking(
    text: &str,
    base: Direction,
    marked: &[TextRange],
) -> Vec<TextRange> {
    let info = BidiInfo::new(text, Some(level(base)));
    let Some(para) = info.paragraphs.first() else {
        return Vec::new();
    };

    let mut phrases = Vec::new();
    let mut start = para.range.start;
    while start < para.range.end {
        let level = info.levels[start];
        let end = info.levels[start..para.range.end]
            .iter()
            .position(|other| *other != level)
            .map_or(para.range.end, |len| start + len);
        if level.is_ltr() {
            phrases.extend(broken_parts(text, start, end, marked));
        }
        start = end;
    }
    phrases
}

/// The parts of one left-to-right stretch that a mark covers, if it covers
/// anything that was holding the stretch together.
fn broken_parts(text: &str, start: usize, end: usize, marked: &[TextRange]) -> Vec<TextRange> {
    let stretch = &text[start..end];
    let start = start + (stretch.len() - stretch.trim_start_matches(follows_the_mark).len());
    let phrase = stretch.trim_matches(follows_the_mark);
    let end = start + phrase.len();

    let is_broken = phrase
        .char_indices()
        .any(|(at, c)| follows_the_mark(c) && is_marked(marked, start + at));
    if !is_broken {
        return Vec::new();
    }

    let mut parts: Vec<TextRange> = Vec::new();
    for range in marked {
        let (from, to) = (range.offset.max(start), range.end().min(end));
        if from >= to {
            continue;
        }
        // Two runs side by side are one part of the phrase.
        match parts.last_mut() {
            Some(last) if last.end() == from => last.len = to - last.offset,
            _ => parts.push(TextRange::new(from, to - from)),
        }
    }
    let has_a_word = parts
        .iter()
        .filter_map(|part| part.text(text))
        .flat_map(str::chars)
        .any(|c| c.is_alphabetic() && bidi_class(c) == BidiClass::L);
    if has_a_word { parts } else { Vec::new() }
}

/// `ranges` with every byte in `taken` removed, which is what is still marked
/// once those stretches are taken out of it.
pub fn without(ranges: &[TextRange], taken: &[TextRange]) -> Vec<TextRange> {
    let mut left = Vec::new();
    for range in ranges {
        let mut from = range.offset;
        for cut in taken {
            if cut.end() <= from || cut.offset >= range.end() {
                continue;
            }
            if cut.offset > from {
                left.push(TextRange::new(from, cut.offset - from));
            }
            from = cut.end();
        }
        if from < range.end() {
            left.push(TextRange::new(from, range.end() - from));
        }
    }
    left
}

/// The direction the *bulk* of `text` is written in.
///
/// Distinct from [`auto_direction`], which follows UAX#9's first-strong rule.
/// The two disagree exactly in the case that traps bilingual authors: a
/// mostly-Arabic sentence opening with a Latin acronym is semantically RTL but
/// auto-detects as LTR.
pub fn dominant_direction(text: &str) -> Direction {
    let (mut rtl, mut ltr) = (0usize, 0usize);
    for c in text.chars() {
        if crate::script::is_arabic_letter(c) {
            rtl += 1;
        } else if c.is_alphabetic() && c.is_ascii() {
            ltr += 1;
        }
    }
    if rtl > ltr {
        Direction::Rtl
    } else {
        Direction::Ltr
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &str = "ارتفع الأداء بنسبة 25% في Q4 2026.";
    const PLAIN: &str = "مرحبا بالعالم";

    #[test]
    fn mixed_text_reorders_differently_per_base_direction() {
        assert!(order_differs(MIXED, Direction::Rtl, Direction::Ltr));
    }

    #[test]
    fn plain_arabic_is_direction_insensitive() {
        // No neutrals at the edges, no LTR runs: nothing for the base
        // direction to change. Reporting this as an error would be noise.
        assert!(!order_differs(PLAIN, Direction::Rtl, Direction::Ltr));
    }

    #[test]
    fn auto_direction_follows_first_strong_character() {
        assert_eq!(auto_direction(MIXED), Direction::Rtl);
        assert_eq!(auto_direction("GPS and TCP/IP"), Direction::Ltr);
        // A leading Latin acronym flips the auto-detected base — the classic
        // trap that makes bilingual paragraphs render wrongly.
        assert_eq!(auto_direction("GPS يعتمد عليه النظام"), Direction::Ltr);
    }

    #[test]
    fn dominant_direction_ignores_the_first_strong_trap() {
        let text = "GPS يعتمد عليه النظام في تحديد المواقع";
        assert_eq!(auto_direction(text), Direction::Ltr);
        assert_eq!(dominant_direction(text), Direction::Rtl);
    }

    #[test]
    fn resolution_is_order_preserving_for_pure_ltr() {
        let order = resolve("hello world", Direction::Ltr);
        assert_eq!(order.visual, "hello world");
    }

    #[test]
    fn an_imposed_order_is_the_run_laid_out_one_way_whatever_it_says() {
        // The difference between declaring a direction and overriding the
        // algorithm, in one assertion: under an override the digits go
        // backwards too, which is the defect `<bdo>` and U+202E share.
        assert_eq!(imposed("Q4 2026", Direction::Ltr), "Q4 2026");
        assert_eq!(imposed("Q4 2026", Direction::Rtl), "6202 4Q");
        assert_eq!(resolve("Q4 2026", Direction::Rtl).visual, "Q4 2026");
    }

    #[test]
    fn isolating_a_run_that_decides_its_surroundings_changes_the_order() {
        // The `<bdi>` case: an Arabic name interpolated into an English line.
        // Without isolation the trailing neutrals resolve against the Arabic
        // and move; with it they stay where the English put them.
        let text = "Owner: مالك المشروع - 5";
        let name = text.find('م').expect("the name is in there");
        let len = "مالك المشروع".len();
        assert!(isolating_changes_order(text, Direction::Ltr, name, len));
    }

    #[test]
    fn isolating_a_run_that_decides_nothing_changes_nothing() {
        // A run of the same direction as everything around it has nothing to
        // leak, and a rule built on this stays silent on ordinary markup.
        let text = "ارتفع الأداء في الربع الرابع";
        let word = text.find("الأداء").expect("the word is in there");
        assert!(!isolating_changes_order(
            text,
            Direction::Rtl,
            word,
            "الأداء".len()
        ));
    }

    /// The stretch of `text` that `part` covers.
    fn stretch(text: &str, part: &str) -> TextRange {
        TextRange::new(text.find(part).expect("it is in there"), part.len())
    }

    fn whole(text: &str) -> [TextRange; 1] {
        [TextRange::new(0, text.len())]
    }

    /// The phrases a mark over the whole of `text` breaks up.
    fn broken(text: &str, base: Direction) -> Vec<&str> {
        phrases_broken_by_marking(text, base, &whole(text))
            .into_iter()
            .map(|range| range.text(text).expect("a stretch of this text"))
            .collect()
    }

    #[test]
    fn with_nothing_marked_the_order_is_the_algorithms_own() {
        for text in [
            MIXED,
            PLAIN,
            "",
            " ",
            "hello world",
            "منصة Cloud Portal للتشغيل (v2.1) 30-40% ",
            "GPS يعتمد عليه النظام",
            "a\u{0301}b مُرَكَّب 12/5 - 7",
        ] {
            for base in [Direction::Rtl, Direction::Ltr] {
                assert_eq!(
                    resolve_marked(text, base, &[]),
                    resolve(text, base),
                    "{text:?}"
                );
            }
        }
    }

    #[test]
    fn marking_left_to_right_words_puts_them_in_the_other_order() {
        // The standard's own example of the property: text stored as "first
        // second" and marked right to left is displayed "second first". The
        // letters of each word are left as they were, which is what separates
        // this from an override.
        let text = "first second";
        let marked = resolve_marked(text, Direction::Rtl, &whole(text));
        assert_eq!(marked.visual, "second first");
        assert_eq!(resolve(text, Direction::Rtl).visual, "first second");
        assert_eq!(imposed(text, Direction::Rtl), "dnoces tsrif");
    }

    #[test]
    fn marking_arabic_changes_nothing() {
        // What the mark is for, and why most Word documents carry it on every
        // Arabic run: the spaces between Arabic words already run right to left.
        for text in [PLAIN, "ارتفع الأداء، ثم انخفض.", "الفصل الأول: (مقدمة)"]
        {
            assert_eq!(
                resolve_marked(text, Direction::Rtl, &whole(text)),
                resolve(text, Direction::Rtl),
                "{text:?}"
            );
            assert!(broken(text, Direction::Rtl).is_empty(), "{text:?}");
        }
    }

    #[test]
    fn a_phrase_is_what_the_algorithm_keeps_together_and_the_mark_does_not() {
        for (text, phrases) in [
            ("توفر منصة Cloud Portal إدارة موحدة", vec!["Cloud Portal"]),
            (
                "أنماط Draft / Edit / Print وضوابط Project Guidelines.",
                vec!["Draft / Edit / Print", "Project Guidelines"],
            ),
            // A number after a Latin word belongs to it; one after Arabic does
            // not.
            ("في Q4 2026 فقط", vec!["Q4 2026"]),
            ("في 2026 Cloud Portal", vec!["Cloud Portal"]),
            // The hyphen and the ampersand are the mark's to turn round too.
            ("جائحة COVID-19 وقسم R&D", vec!["COVID-19", "R&D"]),
            // Brackets that belong to the Arabic stay with it.
            ("البوابة (Cloud Portal) هنا", vec!["Cloud Portal"]),
        ] {
            assert_eq!(broken(text, Direction::Rtl), phrases, "{text:?}");
        }
    }

    #[test]
    fn text_the_mark_does_not_get_into_is_not_a_broken_phrase() {
        for text in [
            // One word has nothing inside it to take away, and neither has one
            // with full stops or a slash in it: the standard leaves those out
            // of what the mark decides.
            "مؤشرات KPIs الرئيسية",
            "الموقع www.example.com هنا",
            "القناة A/B هنا",
            // No word at all. This is how a range is written in Arabic, and
            // the mark is what makes it read that way.
            "من 30-40 عميلاً",
            "+971 4 123 4567",
            "30%",
            "",
        ] {
            assert!(broken(text, Direction::Rtl).is_empty(), "{text:?}");
        }
    }

    #[test]
    fn only_the_marked_part_of_a_phrase_is_answered() {
        let text = "توفر منصة Cloud Portal إدارة";
        // Marked up to the end of the first word: the space is outside it.
        let word = [stretch(text, "توفر منصة Cloud")];
        assert!(phrases_broken_by_marking(text, Direction::Rtl, &word).is_empty());
        // With the space inside, the phrase is broken and only this much of it
        // can be taken out of the mark.
        let space = [stretch(text, "توفر منصة Cloud ")];
        assert_eq!(
            phrases_broken_by_marking(text, Direction::Rtl, &space),
            [stretch(text, "Cloud ")]
        );
        // Two runs side by side are one mark.
        let split = [
            stretch(text, "توفر منصة Cloud "),
            stretch(text, "Portal إدارة"),
        ];
        assert_eq!(
            phrases_broken_by_marking(text, Direction::Rtl, &split),
            [stretch(text, "Cloud Portal")]
        );
    }

    #[test]
    fn a_mark_on_what_stands_between_the_words_is_how_it_was_typed() {
        // A Latin word typed on one keyboard, and the space and the year after
        // it on the other. Word marks what came from the Arabic one, and the
        // writer has been looking at the result.
        let text = "في Q4 2026 فقط";
        let typed = [stretch(text, "في "), stretch(text, " 2026 فقط")];
        assert!(phrases_broken_by_marking(text, Direction::Rtl, &typed).is_empty());

        let text = "يشمل Word Excel معًا";
        let typed = [
            stretch(text, "يشمل "),
            TextRange::new(text.find(" Excel").expect("it is in there"), 1),
            stretch(text, " معًا"),
        ];
        assert!(phrases_broken_by_marking(text, Direction::Rtl, &typed).is_empty());
    }

    #[test]
    fn taking_the_phrase_out_of_the_mark_puts_the_words_back() {
        let text = "توفر منصة Cloud Portal إدارة موحدة";
        let marked = whole(text);
        let phrases = phrases_broken_by_marking(text, Direction::Rtl, &marked);
        let left = without(&marked, &phrases);
        assert_eq!(
            left,
            [stretch(text, "توفر منصة "), stretch(text, " إدارة موحدة")]
        );
        assert_ne!(
            resolve_marked(text, Direction::Rtl, &marked),
            resolve(text, Direction::Rtl)
        );
        assert_eq!(
            resolve_marked(text, Direction::Rtl, &left),
            resolve(text, Direction::Rtl)
        );
        assert!(phrases_broken_by_marking(text, Direction::Rtl, &left).is_empty());
    }

    #[test]
    fn a_stretch_can_be_taken_from_anywhere_in_a_range() {
        let ranges = [TextRange::new(0, 10), TextRange::new(20, 10)];
        for (taken, left) in [
            (vec![], vec![(0, 10), (20, 10)]),
            (vec![(0, 10)], vec![(20, 10)]),
            (vec![(0, 3)], vec![(3, 7), (20, 10)]),
            (vec![(7, 3)], vec![(0, 7), (20, 10)]),
            (vec![(2, 2), (6, 2)], vec![(0, 2), (4, 2), (8, 2), (20, 10)]),
            (vec![(5, 20)], vec![(0, 5), (25, 5)]),
        ] {
            let range = |(offset, len)| TextRange::new(offset, len);
            let taken: Vec<_> = taken.into_iter().map(range).collect();
            let left: Vec<_> = left.into_iter().map(range).collect();
            assert_eq!(without(&ranges, &taken), left, "{taken:?}");
        }
    }

    #[test]
    fn a_range_the_text_does_not_have_is_answered_with_silence() {
        // Byte offsets arrive from an adapter, and one that miscounted must
        // cost a finding rather than panic on a user's document.
        let text = "مرحبا";
        assert_eq!(resolve_isolating(text, Direction::Rtl, 1, 2), None);
        assert!(!isolating_changes_order(text, Direction::Rtl, 0, 999));
        assert!(!isolating_changes_order(
            text,
            Direction::Rtl,
            usize::MAX,
            1
        ));
    }
}
