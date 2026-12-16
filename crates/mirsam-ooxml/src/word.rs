//! WordprocessingML's repair vocabulary: which element and which attribute
//! each `Fix` lands on, and where a created element goes.
//!
//! [`crate::rewrite`] is this module's opposite number for DrawingML and
//! [`crate::sheet`] Excel's; the three share [`crate::token`] and
//! [`crate::package`] and not one element name. The guarantee is the same at
//! both scales: a part no repair touches survives byte for byte, and inside a
//! part that *is* rewritten, a token no repair addresses comes out as it went
//! in.
//!
//! ## Word's alignment is already direction-relative, so nothing is lowered
//!
//! `a:pPr/@algn` names physical edges, so the PowerPoint rewriter has to be
//! told the direction each paragraph reads in before it can write a `Start`
//! down — that is what [`crate::rewrite::Inherited`] is for, and getting it
//! wrong reproduces the defect being repaired.
//!
//! **This module needs no such map, and that is Word's doing rather than a
//! shortcut.** `w:jc`'s values are evaluated against the paragraph's own
//! `w:bidi` ([MS-OE376] Part 4 §2.3.1.13, note b), so `Start` is written as
//! `start` whichever way the paragraph runs and stays the start edge if the
//! direction is changed afterwards. The same fact read from the other side is
//! why [`crate::docx`] never produces `Alignment::Left`: a physical edge is
//! not a thing WordprocessingML can say, so [`Alignment::Left`] and
//! [`Alignment::Right`] are *refused* here rather than lowered onto the edge
//! they happen to mean today. The conformance suite states that refusal for
//! the reading side, and this is its writing half.
//!
//! It also means that writing `w:bidi` moves an `end`-aligned paragraph to the
//! other side of the page. This module writes the fixes it is handed and does
//! not second-guess them: `alignment-end` and `alignment-unset` are what
//! propose the start edge beside such a direction, so that correcting one does
//! not undo the other (ADR 0011 §3).
//!
//! ## `<w:bidi/>` is on, so left-to-right must be written out
//!
//! An `ST_OnOff` element with no `w:val` is true, which is the form Word
//! writes far more often than the explicit one. A repair setting a paragraph
//! left-to-right therefore writes `w:val="0"` and never an empty element:
//! creating `<w:bidi/>` to mean *off* would turn the repair into the defect.
//!
//! ## A typed bullet becomes a list this document already has
//!
//! DrawingML answers `ConvertLiteralBullet` with `a:buChar`, an attribute on
//! the paragraph. Word has no such thing: a list is a `w:numPr` pointing into
//! `word/numbering.xml`, and a paragraph cannot carry the definition itself.
//! [`bullet_list`] finds a definition the document already stores — preferring
//! one that draws the marker the author typed — and the repair points at it.
//! A document with no bulleted list at all is *refused*, because
//! [`crate::package`] rewrites the entries a package has and creating
//! `word/numbering.xml`, its content-type override and its relationship is
//! three new parts rather than an edit.
//!
//! ## Two repairs are to a run rather than to its paragraph
//!
//! `SetComplexFormat` writes `w:szCs`, `w:bCs` and `w:iCs` on the runs it names,
//! and no others: a run that was already formatted for both scripts keeps what
//! its author gave it. The paragraph mark's own formatting is completed beside
//! them, from what the mark itself states.
//!
//! `SeparateLeftToRight` takes a phrase out of a run marked `w:rtl`. WordprocessingML
//! marks a run and not a stretch of one, so the run is *split*, into as many
//! pieces as it takes for the phrase to have one of its own. Each piece is a copy of
//! the run it came from, properties and all, and the phrase's says
//! `w:rtl w:val="0"`. Written out rather than left off, for the reason `w:bidi` is:
//! the mark may have come from a style, and leaving it off would bring the
//! style's back. The text is not changed, only where one run ends and the next
//! begins, which is how Word itself stores a line of both languages.
//!
//! Without the mark the phrase is drawn with the run's *Latin* formatting. What
//! the run states for complex scripts and not for Latin text is written there
//! too, or the words would change size beside the Arabic they are in.
//!
//! ## Which runs belong to the paragraph being repaired
//!
//! A `w:txbxContent` nests whole paragraphs inside a run, and each of them is
//! a unit in its own right with its own text, its own ordinal and its own
//! repairs. An `mc:Fallback` spells out the same paragraphs as the
//! `mc:Choice` beside it and [`crate::docx`] reads neither it nor them. So
//! both are stepped over here — when the elements are counted, so a repair
//! lands on the paragraph the report named, and when a paragraph's runs are
//! edited, so an offset the domain computed cannot reach text nobody scanned.
//!
//! [MS-OE376]: https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/26ecf09a-0f0b-4574-9907-ebd1ddf3015f

use crate::token::{
    self, child_or_insert, edit_tag, element_range, element_ranges_outside, find_direct_child,
    get_attribute, remove_attribute, set_attribute,
};
use mirsam_core::error::{Error, Result};
use mirsam_core::script;
use mirsam_core::text::{Alignment, Direction, TextRange};
use mirsam_core::{ComplexFormat, Fix};
use quick_xml::events::Event;
use std::collections::BTreeMap;
use std::ops::Range;

/// Repairs for one part, keyed by paragraph index.
///
/// The index counts every `w:p` in the part, 1-based, exactly as
/// [`crate::docx`] counts them — including the paragraphs that produced no
/// text unit, and excluding everything inside an `mc:Fallback`, so the two
/// numberings cannot drift.
pub type PartFixes = BTreeMap<usize, Vec<Fix>>;

/// Repairs for one part's tables, keyed by table index: every `w:tbl` in the
/// part, 1-based, as the scanner counts them.
pub type TableFixes = BTreeMap<usize, Vec<Fix>>;

/// The list a typed marker is converted to, by the marker that was typed.
///
/// Supplied by the adapter, which is the half of this that can read
/// `word/numbering.xml`; see [`bullet_list`].
pub type Bullets = BTreeMap<char, String>;

/// Everything to change in one part.
#[derive(Debug, Default, Clone)]
pub struct PartPlan {
    pub paragraphs: PartFixes,
    pub tables: TableFixes,
}

impl PartPlan {
    /// How many repairs the plan carries.
    pub fn len(&self) -> usize {
        [&self.paragraphs, &self.tables]
            .into_iter()
            .flat_map(|fixes| fixes.values())
            .map(Vec::len)
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ---------------------------------------------------------------- schema order

/// `CT_PPr`, in schema sequence order: `CT_PPrBase` followed by the paragraph
/// mark's run properties, the section properties and the revision record.
const PPR_ORDER: &[&str] = &[
    "w:pStyle",
    "w:keepNext",
    "w:keepLines",
    "w:pageBreakBefore",
    "w:framePr",
    "w:widowControl",
    "w:numPr",
    "w:suppressLineNumbers",
    "w:pBdr",
    "w:shd",
    "w:tabs",
    "w:suppressAutoHyphens",
    "w:kinsoku",
    "w:wordWrap",
    "w:overflowPunct",
    "w:topLinePunct",
    "w:autoSpaceDE",
    "w:autoSpaceDN",
    "w:bidi",
    "w:adjustRightInd",
    "w:snapToGrid",
    "w:spacing",
    "w:ind",
    "w:contextualSpacing",
    "w:mirrorIndents",
    "w:suppressOverlap",
    "w:jc",
    "w:textDirection",
    "w:textAlignment",
    "w:textboxTightWrap",
    "w:outlineLvl",
    "w:divId",
    "w:cnfStyle",
    "w:rPr",
    "w:sectPr",
    "w:pPrChange",
];

/// `CT_RPr`, in schema sequence order, with the four revision markers
/// `CT_ParaRPr` puts in front of the same sequence.
///
/// One list for both, because the paragraph mark's run properties and a run's
/// carry the same elements in the same order; the markers simply never occur
/// in a `w:rPr` that is not a paragraph mark's, and an element that never
/// occurs cannot be ranked wrongly.
const RPR_ORDER: &[&str] = &[
    "w:ins",
    "w:del",
    "w:moveFrom",
    "w:moveTo",
    "w:rStyle",
    "w:rFonts",
    "w:b",
    "w:bCs",
    "w:i",
    "w:iCs",
    "w:caps",
    "w:smallCaps",
    "w:strike",
    "w:dstrike",
    "w:outline",
    "w:shadow",
    "w:emboss",
    "w:imprint",
    "w:noProof",
    "w:snapToGrid",
    "w:vanish",
    "w:webHidden",
    "w:color",
    "w:spacing",
    "w:w",
    "w:kern",
    "w:position",
    "w:sz",
    "w:szCs",
    "w:highlight",
    "w:u",
    "w:effect",
    "w:bdr",
    "w:shd",
    "w:fitText",
    "w:vertAlign",
    "w:rtl",
    "w:cs",
    "w:em",
    "w:lang",
    "w:eastAsianLayout",
    "w:specVanish",
    "w:oMath",
    "w:rPrChange",
];

/// `CT_TblPrBase`, in schema sequence order, with the revision record
/// `CT_TblPr` adds after it.
const TBLPR_ORDER: &[&str] = &[
    "w:tblStyle",
    "w:tblpPr",
    "w:tblOverlap",
    "w:bidiVisual",
    "w:tblStyleRowBandSize",
    "w:tblStyleColBandSize",
    "w:tblW",
    "w:jc",
    "w:tblCellSpacing",
    "w:tblInd",
    "w:tblBorders",
    "w:shd",
    "w:tblLayout",
    "w:tblCellMar",
    "w:tblLook",
    "w:tblCaption",
    "w:tblDescription",
    "w:tblPrChange",
];

/// `CT_Tbl`: the properties, then the grid, then the rows.
const TBL_ORDER: &[&str] = &["w:tblPr", "w:tblGrid", "w:tr"];

/// `CT_NumPr`, in schema sequence order.
const NUMPR_ORDER: &[&str] = &["w:ilvl", "w:numId", "w:numberingChange", "w:ins"];

/// `CT_P`: `w:pPr` precedes every run.
const P_ORDER: &[&str] = &["w:pPr"];

/// `CT_R`: `w:rPr` precedes the run's content.
const R_ORDER: &[&str] = &["w:rPr"];

/// The element a run's characters live in.
const W_T: &str = "w:t";

/// Regions of a part whose paragraphs are not the paragraph being repaired:
/// the text boxes that nest whole units inside a run, and the fallback
/// [`crate::docx`] steps over.
const NESTED: &[&str] = &["w:txbxContent", "mc:Fallback"];

/// Regions of a part that [`crate::docx`] does not count, and so regions this
/// module must not count either.
///
/// A `w:txbxContent` is missing on purpose: the paragraphs in a text box *are*
/// counted by the scanner and are units of their own, and only their text and
/// their run properties belong to the inner paragraph rather than the outer.
const UNCOUNTED: &[&str] = &["mc:Fallback"];

// ------------------------------------------------------------------- lexemes

/// An `ST_OnOff` value, written out in full.
///
/// Never the empty element: `<w:bidi/>` is *on*, so a left-to-right repair has
/// to say `w:val="0"` or it writes the opposite of what it was asked for.
fn on_off(direction: Direction) -> &'static str {
    if direction == Direction::Rtl {
        "1"
    } else {
        "0"
    }
}

/// Lower an alignment onto `w:jc`, which names the paragraph's own start and
/// end edges rather than the page's.
///
/// `None` for a physical edge. Word evaluates `left` and `right` against the
/// paragraph's `w:bidi`, so there is no value here that means "the left of the
/// page whatever the direction"; writing the relative spelling that happens to
/// land left today would be answering a different question from the one asked,
/// and one that comes apart the moment the direction changes.
fn word_alignment(alignment: Alignment) -> Option<&'static str> {
    Some(match alignment {
        Alignment::Start => "start",
        Alignment::End => "end",
        Alignment::Center => "center",
        Alignment::Justify => "both",
        Alignment::Distributed => "distribute",
        Alignment::Left | Alignment::Right => return None,
    })
}

// ------------------------------------------------------------------ numbering

/// One attribute of the tag at `at`.
fn attribute(events: &[Event<'static>], at: usize, name: &str) -> Option<String> {
    match &events[at] {
        Event::Start(tag) | Event::Empty(tag) => get_attribute(tag, name),
        _ => None,
    }
}

/// The direct children of the element at `at`, as absolute indices.
fn children(events: &[Event<'static>], at: usize) -> Vec<usize> {
    let range = element_range(events, at);
    token::direct_children(&events[range.clone()])
        .into_iter()
        .map(|i| range.start + i)
        .collect()
}

/// The `w:numId` of a list in `word/numbering.xml` that draws a bullet,
/// preferring one whose first level draws `marker` itself.
///
/// A repair converting a typed glyph into a real list has to point at a
/// definition, and this is the only honest place to get one: the definitions
/// the document already carries. Preferring the marker the author typed keeps
/// the repaired page looking like the page they were aiming at; falling back
/// to any bulleted list keeps the repair possible when it does not, because
/// the defect being fixed is the glyph in the text and not which glyph it is.
///
/// `None` when the document defines no bulleted list, which is a refusal
/// rather than a licence to invent one: a `w:num` this module wrote would name
/// an `w:abstractNum` it also wrote, and neither is a repair to a paragraph.
///
/// A `w:lvlOverride` inside a `w:num` is not read. It can restate a level's
/// format, and a definition this function accepted on the strength of its
/// abstract while an override said otherwise would be a list drawing something
/// else — so only a `w:num` whose abstract says `bullet` and which overrides
/// nothing at level zero is offered.
pub fn bullet_list(part: &str, xml: &str, marker: char) -> Result<Option<String>> {
    let events = token::read_events(part, xml)?;

    // Abstract definitions whose first level draws a bullet, and the glyph
    // each of them draws.
    let mut abstracts: BTreeMap<String, Option<String>> = BTreeMap::new();
    for at in token::element_starts_outside(&events, "w:abstractNum", &[]) {
        let Some(id) = attribute(&events, at, "w:abstractNumId") else {
            continue;
        };
        let Some(level) = children(&events, at).into_iter().find(|&i| {
            token::name_of(&events[i]).as_deref() == Some("w:lvl")
                && attribute(&events, i, "w:ilvl").as_deref() == Some("0")
        }) else {
            continue;
        };
        let format = find_direct_child(&events, level, "w:numFmt")
            .and_then(|i| attribute(&events, i, "w:val"));
        if format.as_deref() != Some("bullet") {
            continue;
        }
        let text = find_direct_child(&events, level, "w:lvlText")
            .and_then(|i| attribute(&events, i, "w:val"));
        abstracts.insert(id, text);
    }

    // The lists pointing at them, in document order, with the ones that draw
    // the typed marker first.
    let typed = marker.to_string();
    let mut exact = None;
    let mut any = None;
    for at in token::element_starts_outside(&events, "w:num", &[]) {
        let Some(num_id) = attribute(&events, at, "w:numId") else {
            continue;
        };
        if children(&events, at)
            .into_iter()
            .any(|i| token::name_of(&events[i]).as_deref() == Some("w:lvlOverride"))
        {
            continue;
        }
        let Some(abstract_id) = find_direct_child(&events, at, "w:abstractNumId")
            .and_then(|i| attribute(&events, i, "w:val"))
        else {
            continue;
        };
        let Some(drawn) = abstracts.get(&abstract_id) else {
            continue;
        };
        let slot = if drawn.as_deref() == Some(typed.as_str()) {
            &mut exact
        } else {
            &mut any
        };
        if slot.is_none() {
            *slot = Some(num_id);
        }
    }

    Ok(exact.or(any))
}

// ------------------------------------------------------------------- editing

/// The paragraph's `w:pPr`, created in schema position if it has none.
fn ensure_ppr(para: &mut Vec<Event<'static>>) -> usize {
    child_or_insert(para, 0, P_ORDER, "w:pPr")
}

/// The content ranges of the runs that are this paragraph's own.
fn own_text(para: &[Event<'static>]) -> Vec<Range<usize>> {
    token::text_content_ranges_outside(para, W_T, NESTED)
}

/// Apply `f` to every run-property element the paragraph owns, creating
/// `w:rPr` for runs that lack one.
///
/// Runs are visited back to front: creating a `w:rPr` shifts every index after
/// it, and the ones still to be visited must not move. The paragraph mark's
/// own properties come last, because `w:pPr` sits in front of every run and so
/// does not move when one of them gains a child — and they are edited only
/// where they already exist, matching how the DrawingML rewriter treats an
/// `a:endParaRPr`: the mark is the pilcrow's formatting, and a paragraph that
/// never stated any is not made to.
fn for_each_run_property(
    para: &mut Vec<Event<'static>>,
    mut f: impl FnMut(&mut Vec<Event<'static>>, usize),
) {
    for at in token::element_starts_outside(para, "w:r", NESTED)
        .into_iter()
        .rev()
    {
        let rpr = child_or_insert(para, at, R_ORDER, "w:rPr");
        f(para, rpr);
    }

    if let Some(ppr) = find_direct_child(para, 0, "w:pPr")
        && let Some(rpr) = find_direct_child(para, ppr, "w:rPr")
    {
        f(para, rpr);
    }
}

/// Every run of the paragraph's own that holds text, with the bytes of the
/// paragraph's text it holds: the same range [`crate::docx`] reported it under.
///
/// A run with another run inside it is not answered, as the reader does not
/// report one. Its text is still counted, because the offsets after it are.
fn own_runs(para: &[Event<'static>]) -> Vec<(usize, TextRange)> {
    let starts = token::element_starts_outside(para, "w:r", NESTED);
    let mut texts = own_text(para).into_iter().peekable();
    let mut offset = 0usize;
    let mut runs = Vec::new();
    for (i, &at) in starts.iter().enumerate() {
        let end = element_range(para, at).end;
        if starts.get(i + 1).is_some_and(|next| *next < end) {
            continue;
        }
        while let Some(text) = texts.next_if(|text| text.start < at) {
            offset += token::read_content(&para[text]).len();
        }
        let start = offset;
        while let Some(text) = texts.next_if(|text| text.start < end) {
            offset += token::read_content(&para[text]).len();
        }
        if offset > start {
            runs.push((at, TextRange::new(start, offset - start)));
        }
    }
    runs
}

/// The properties a run states once for Latin text and once for complex-script
/// text, the Latin element first.
const HALVES: [(&str, &str); 3] = [("w:sz", "w:szCs"), ("w:b", "w:bCs"), ("w:i", "w:iCs")];

/// Give the `w:rPr` at `rpr` a `to` that says what its `from` says, where it has
/// the second and not the first.
fn copy_if_absent(para: &mut Vec<Event<'static>>, rpr: usize, from: &str, to: &str) {
    if find_direct_child(para, rpr, to).is_some() {
        return;
    }
    let Some(stated) = find_direct_child(para, rpr, from) else {
        return;
    };
    let value = attribute(para, stated, "w:val");
    let at = child_or_insert(para, rpr, RPR_ORDER, to);
    // An on/off element with no value is on, and so is the copy of one.
    if let Some(value) = value {
        edit_tag(para, at, |tag| set_attribute(tag, "w:val", &value));
    }
}

/// Write an on/off property of a run out in full.
fn set_on_off(para: &mut Vec<Event<'static>>, rpr: usize, name: &str, on: bool) {
    let at = child_or_insert(para, rpr, RPR_ORDER, name);
    let value = if on { "1" } else { "0" };
    edit_tag(para, at, |tag| set_attribute(tag, "w:val", value));
}

/// Give each run named in `formats` the complex-script formatting it is missing.
fn set_complex_format(
    part: &str,
    para: &mut Vec<Event<'static>>,
    formats: &[ComplexFormat],
) -> Result<()> {
    let runs = own_runs(para);
    if let Some(lost) = formats
        .iter()
        .find(|format| !runs.iter().any(|(_, range)| *range == format.range()))
    {
        return Err(no_such_stretch(part, lost.range()));
    }
    // Back to front, because a property created on one run moves every run
    // after it.
    for (at, range) in runs.into_iter().rev() {
        let Some(format) = formats.iter().find(|format| format.range() == range) else {
            continue;
        };
        let rpr = child_or_insert(para, at, R_ORDER, "w:rPr");
        if let Some(size) = format.size {
            let at = child_or_insert(para, rpr, RPR_ORDER, "w:szCs");
            let value = size.half_points().to_string();
            edit_tag(para, at, |tag| set_attribute(tag, "w:val", &value));
        }
        if let Some(bold) = format.bold {
            set_on_off(para, rpr, "w:bCs", bold);
        }
        if let Some(italic) = format.italic {
            set_on_off(para, rpr, "w:iCs", italic);
        }
    }

    // The paragraph mark has properties of its own, and Word draws a list's
    // number with them. A mark that left out the same half is given what it
    // states itself, or a heading would grow and its number would not. One that
    // states nothing is not made to, as everywhere else here.
    if let Some(ppr) = find_direct_child(para, 0, "w:pPr")
        && let Some(rpr) = find_direct_child(para, ppr, "w:rPr")
    {
        let repaired = [
            formats.iter().any(|format| format.size.is_some()),
            formats.iter().any(|format| format.bold.is_some()),
            formats.iter().any(|format| format.italic.is_some()),
        ];
        for ((latin, complex), repaired) in HALVES.into_iter().zip(repaired) {
            if repaired {
                copy_if_absent(para, rpr, latin, complex);
            }
        }
    }
    Ok(())
}

/// Take each stretch in `phrases` out of the right-to-left runs it is in.
///
/// The paragraph's text is the same afterwards, so an offset into it still means
/// what it meant.
fn separate_left_to_right(
    part: &str,
    para: &mut Vec<Event<'static>>,
    phrases: &[TextRange],
) -> Result<()> {
    let runs = own_runs(para);
    let overlap = |phrase: &TextRange, run: &TextRange| {
        phrase.offset < run.end() && run.offset < phrase.end()
    };
    if let Some(lost) = phrases
        .iter()
        .find(|phrase| !runs.iter().any(|(_, run)| overlap(phrase, run)))
    {
        return Err(no_such_stretch(part, *lost));
    }
    for (at, range) in runs.into_iter().rev() {
        if phrases.iter().any(|phrase| overlap(phrase, &range)) {
            let element = element_range(para, at);
            let pieces = split_run(&para[element.clone()], range.offset, phrases);
            para.splice(element, pieces);
        }
    }
    Ok(())
}

fn no_such_stretch(part: &str, range: TextRange) -> Error {
    Error::Format(format!(
        "{part}: no run at bytes {}..{} of a paragraph; the document and the report disagree",
        range.offset,
        range.end()
    ))
}

/// One run as the runs it becomes once the stretches in `phrases` are marked as
/// left-to-right text and the rest is left as it was.
///
/// `offset` is where the run's text starts in the paragraph's. Whatever the run
/// holds besides text — a break, a tab, a drawing — stays between the characters
/// it was between.
fn split_run(run: &[Event<'static>], offset: usize, phrases: &[TextRange]) -> Vec<Event<'static>> {
    let body = match find_direct_child(run, 0, "w:rPr") {
        Some(rpr) => element_range(run, rpr).end,
        None => 1,
    };
    let last = run.len() - 1;
    let (head, tail) = (&run[..body], &run[last..]);

    // Each piece is whether it is a phrase, and what it holds.
    let mut pieces: Vec<(bool, Vec<Event<'static>>)> = Vec::new();
    // What came before the first text, which goes with it.
    let mut leading: Vec<Event<'static>> = Vec::new();
    let mut offset = offset;
    let mut at = body;
    while at < last {
        let item = match &run[at] {
            Event::Start(_) | Event::Empty(_) => element_range(run, at),
            _ => at..at + 1,
        };
        at = item.end;
        let item = &run[item];
        if token::name_of(&item[0]).as_deref() != Some(W_T) {
            match pieces.last_mut() {
                Some((_, held)) => held.extend_from_slice(item),
                None => leading.extend_from_slice(item),
            }
            continue;
        }
        for (is_phrase, part) in split_text(item, offset, phrases) {
            match pieces.last_mut() {
                Some((same, held)) if *same == is_phrase => held.extend(part),
                _ => {
                    let mut held = std::mem::take(&mut leading);
                    held.extend(part);
                    pieces.push((is_phrase, held));
                }
            }
        }
        offset += token::read_content(item).len();
    }
    if pieces.is_empty() {
        return run.to_vec();
    }

    pieces
        .into_iter()
        .flat_map(|(is_phrase, held)| {
            let mut piece = [head, &held[..], tail].concat();
            if is_phrase {
                let rpr = child_or_insert(&mut piece, 0, R_ORDER, "w:rPr");
                set_on_off(&mut piece, rpr, "w:rtl", false);
                for (latin, complex) in HALVES {
                    copy_if_absent(&mut piece, rpr, complex, latin);
                }
            }
            piece
        })
        .collect()
}

/// One `w:t`, cut where a phrase starts or ends, with whether each part is in
/// one. An element no phrase divides comes back as it was.
fn split_text(
    element: &[Event<'static>],
    offset: usize,
    phrases: &[TextRange],
) -> Vec<(bool, Vec<Event<'static>>)> {
    let text = token::read_content(element);
    let end = offset + text.len();

    let mut parts = Vec::new();
    let mut from = offset;
    loop {
        let phrase = phrases
            .iter()
            .find(|phrase| phrase.offset <= from && from < phrase.end());
        let to = match phrase {
            Some(phrase) => phrase.end().min(end),
            None => phrases
                .iter()
                .map(|phrase| phrase.offset)
                .filter(|start| *start > from)
                .fold(end, usize::min),
        };
        if from == offset && to == end {
            return vec![(phrase.is_some(), element.to_vec())];
        }

        let (start, stop) = (from - offset, to - offset);
        let mut tag = element[0].clone();
        // The cut usually falls beside a space, and a `w:t` that does not say
        // its space matters loses it from either end.
        if let Event::Start(open) = &tag
            && text[start..stop] != *text[start..stop].trim()
        {
            tag = Event::Start(set_attribute(open, "xml:space", "preserve"));
        }
        let mut part = vec![tag];
        part.extend(cut_content(&element[1..element.len() - 1], start..stop));
        part.push(element[element.len() - 1].clone());
        parts.push((phrase.is_some(), part));

        from = to;
        if from >= end {
            return parts;
        }
    }
}

/// The events that hold the bytes in `range` of some text content.
///
/// An event wholly inside is kept as it was written, so a letter stored as a
/// character reference is still one. Only an event the cut goes through is
/// written again.
fn cut_content(content: &[Event<'static>], range: Range<usize>) -> Vec<Event<'static>> {
    let mut kept = Vec::new();
    let mut at = 0usize;
    for event in content {
        let text = token::read_content(std::slice::from_ref(event));
        let (start, end) = (at, at + text.len());
        at = end;
        if start >= range.start && end <= range.end && start < range.end {
            kept.push(event.clone());
        } else if start < range.end && end > range.start {
            let inside = start.max(range.start) - start..end.min(range.end) - start;
            kept.push(token::write_text(&text[inside]));
        }
    }
    kept
}

/// Mark the runs whose text changed as significant-whitespace, where it now
/// is.
///
/// WordprocessingML is the one vocabulary here where this matters. A `w:t`
/// without `xml:space="preserve"` has its leading and trailing whitespace
/// collapsed away, so a repair that strips a typed `•` and leaves the space
/// behind it — or deletes a control character that was standing in front of
/// one — would silently lose a space it never meant to touch. Only runs this
/// repair actually rewrote are marked, so nothing else in the paragraph moves.
fn preserve_space(para: &mut Vec<Event<'static>>, before: &[String]) {
    let ranges = own_text(para);
    if ranges.len() != before.len() {
        return;
    }
    let after = token::read_runs(para, &ranges);
    for (i, range) in ranges.iter().enumerate() {
        let changed = before[i] != after[i];
        let padded =
            after[i].starts_with(char::is_whitespace) || after[i].ends_with(char::is_whitespace);
        if changed && padded && range.start > 0 {
            edit_tag(para, range.start - 1, |tag| {
                set_attribute(tag, "xml:space", "preserve")
            });
        }
    }
}

/// Apply every repair for one paragraph.
fn apply_to_paragraph(
    part: &str,
    para: &mut Vec<Event<'static>>,
    fixes: &[Fix],
    bullets: &Bullets,
) -> Result<()> {
    // Runs before text. Both repairs name their runs by byte offsets into the
    // text as it was scanned, and neither changes that text, so whatever comes
    // after still finds the offsets it was given. Formatting before splitting,
    // because it names whole runs.
    for fix in fixes {
        if let Fix::SetComplexFormat(formats) = fix {
            set_complex_format(part, para, formats)?;
        }
    }
    for fix in fixes {
        if let Fix::SeparateLeftToRight(phrases) = fix {
            separate_left_to_right(part, para, phrases)?;
        }
    }

    // Then text, on the same terms the DrawingML rewriter states: these
    // replace text events in place, so they neither move nor are moved by the
    // structural edits that follow; deletions come before anything else
    // whatever order the fixes arrived in, because both kinds carry byte
    // offsets into the text as it was scanned; and both sets are deleted in
    // one pass, because they index the same original string.
    let text_before = token::read_runs(para, &own_text(para));

    let deletions: Vec<usize> = fixes
        .iter()
        .filter_map(|fix| match fix {
            Fix::RemoveControls(offsets) | Fix::RemoveTatweel(offsets) => Some(offsets),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    if !deletions.is_empty() {
        let ranges = own_text(para);
        token::remove_at_offsets_in(para, &ranges, &deletions);
    }
    if fixes.contains(&Fix::NormalizePresentationForms) {
        let ranges = own_text(para);
        token::map_runs_in(para, &ranges, script::normalize_presentation_forms);
    }
    for fix in fixes {
        if let Fix::ConvertLiteralBullet { marker } = fix {
            let ranges = own_text(para);
            token::strip_leading_marker_in(para, &ranges, *marker);
        }
    }
    preserve_space(para, &text_before);

    for fix in fixes {
        match fix {
            Fix::SetDirection(direction) => {
                let ppr = ensure_ppr(para);
                let bidi = child_or_insert(para, ppr, PPR_ORDER, "w:bidi");
                edit_tag(para, bidi, |tag| {
                    set_attribute(tag, "w:val", on_off(*direction))
                });
            }

            Fix::SetAlignment(alignment) => {
                let Some(value) = word_alignment(*alignment) else {
                    return Err(Error::Format(format!(
                        "{part}: cannot {fix}; w:jc names the paragraph's own start \
                         and end edges, and Word has no spelling for a physical one"
                    )));
                };
                let ppr = ensure_ppr(para);
                let jc = child_or_insert(para, ppr, PPR_ORDER, "w:jc");
                edit_tag(para, jc, |tag| set_attribute(tag, "w:val", value));
            }

            // The complex-script language, `w:lang/@w:bidi`. `@w:val` is the
            // Latin one and is left exactly as it was, for the reason
            // [`crate::docx`] reads the one and not the other: Arabic tagged
            // `en-US` in `@w:val` and `ar-SA` in `@w:bidi` is correctly
            // tagged, and this repair has nothing to say about the Latin.
            Fix::SetLanguage(tag_value) => {
                for_each_run_property(para, |events, at| {
                    let lang = child_or_insert(events, at, RPR_ORDER, "w:lang");
                    edit_tag(events, lang, |tag| set_attribute(tag, "w:bidi", tag_value));
                });
            }

            // `w:rFonts/@w:cs`, and the theme reference beside it goes.
            // `@w:cstheme` is what Word renders and `@w:cs` the resolved value
            // it caches for consumers that do not implement themes; writing
            // the typeface into the cache and leaving the reference standing
            // would change what the file says and not what a reader sees.
            Fix::SetComplexFont(typeface) => {
                for_each_run_property(para, |events, at| {
                    let fonts = child_or_insert(events, at, RPR_ORDER, "w:rFonts");
                    edit_tag(events, fonts, |tag| set_attribute(tag, "w:cs", typeface));
                    edit_tag(events, fonts, |tag| remove_attribute(tag, "w:cstheme"));
                });
            }

            // The marker itself was stripped above; what is left is to point
            // the paragraph at a list. The indent comes from the numbering
            // definition's own `w:lvl/w:pPr/w:ind`, so unlike DrawingML there
            // is nothing for the paragraph to state about it.
            Fix::ConvertLiteralBullet { marker } => {
                let Some(num_id) = bullets.get(marker) else {
                    return Err(Error::Format(format!(
                        "{part}: cannot {fix}; this document defines no bulleted list \
                         for a paragraph to join"
                    )));
                };
                let ppr = ensure_ppr(para);
                let numpr = child_or_insert(para, ppr, PPR_ORDER, "w:numPr");
                let level = child_or_insert(para, numpr, NUMPR_ORDER, "w:ilvl");
                edit_tag(para, level, |tag| set_attribute(tag, "w:val", "0"));
                let num = child_or_insert(para, numpr, NUMPR_ORDER, "w:numId");
                edit_tag(para, num, |tag| set_attribute(tag, "w:val", num_id));
            }

            // Both done above, before anything could move the text.
            Fix::SetComplexFormat(_) | Fix::SeparateLeftToRight(_) => {}

            Fix::RemoveControls(_) | Fix::RemoveTatweel(_) | Fix::NormalizePresentationForms => {}
        }
    }

    Ok(())
}

/// Apply every repair for one table, whose `w:tbl` starts at `at`.
///
/// A table has one property of its own this tool reasons about — its
/// direction, `w:tblPr/w:bidiVisual`, which decides which side the first cell
/// in the file is displayed on. Anything else a plan names on a table is a
/// mistake upstream and is refused rather than guessed at.
fn apply_to_table(
    part: &str,
    events: &mut Vec<Event<'static>>,
    at: usize,
    fixes: &[Fix],
) -> Result<()> {
    for fix in fixes {
        match fix {
            Fix::SetDirection(direction) => {
                let tblpr = child_or_insert(events, at, TBL_ORDER, "w:tblPr");
                let bidi = child_or_insert(events, tblpr, TBLPR_ORDER, "w:bidiVisual");
                edit_tag(events, bidi, |tag| {
                    set_attribute(tag, "w:val", on_off(*direction))
                });
            }
            other => {
                return Err(Error::Format(format!(
                    "{part}: cannot {other} on a table; only its direction is a table's own"
                )));
            }
        }
    }
    Ok(())
}

/// Every `w:p` in the part, counted as [`crate::docx`] counts them.
fn paragraph_ranges(events: &[Event<'static>]) -> Vec<(usize, Range<usize>)> {
    element_ranges_outside(events, "w:p", UNCOUNTED)
}

/// Every `w:tbl` in the part, on the same terms.
fn table_ranges(events: &[Event<'static>]) -> Vec<(usize, Range<usize>)> {
    element_ranges_outside(events, "w:tbl", UNCOUNTED)
}

/// The event range of the `index`th element of a kind, or the error that says
/// the report and the document have come apart.
fn locate(
    part: &str,
    ranges: Vec<(usize, Range<usize>)>,
    index: usize,
    what: &str,
) -> Result<Range<usize>> {
    ranges
        .into_iter()
        .find(|(i, _)| *i == index)
        .map(|(_, range)| range)
        .ok_or_else(|| {
            Error::Format(format!(
                "{part}: no {what} {index}; the document and the report disagree"
            ))
        })
}

/// Apply repairs to a part's paragraphs, leaving every token they do not
/// address untouched.
pub fn apply(part: &str, xml: &str, fixes: &PartFixes) -> Result<String> {
    let plan = PartPlan {
        paragraphs: fixes.clone(),
        ..Default::default()
    };
    apply_plan(part, xml, &plan, &Bullets::new())
}

/// Apply a whole part's plan — paragraphs and tables — leaving every token it
/// does not address untouched.
///
/// `bullets` names the list each typed marker is converted to; see
/// [`bullet_list`]. There is no inherited direction to pass: `w:jc` is
/// relative to the paragraph's own, so nothing here has to know it.
pub fn apply_plan(part: &str, xml: &str, plan: &PartPlan, bullets: &Bullets) -> Result<String> {
    if plan.is_empty() {
        return token::passthrough(part, xml);
    }

    let mut events = token::read_events(part, xml)?;

    // Every index the plan names, checked before anything is edited, so a plan
    // that does not fit the document is refused whole rather than half-applied.
    for index in plan.paragraphs.keys() {
        locate(part, paragraph_ranges(&events), *index, "paragraph")?;
    }
    for index in plan.tables.keys() {
        locate(part, table_ranges(&events), *index, "table")?;
    }

    // Back to front: splicing a paragraph changes every index after it. The
    // ranges are taken afresh each time rather than once, because a paragraph
    // in a text box sits *inside* another paragraph, and repairing the inner
    // one moves the end of the outer one's range.
    for index in plan.paragraphs.keys().rev() {
        let range = locate(part, paragraph_ranges(&events), *index, "paragraph")?;
        let mut para: Vec<Event<'static>> = events[range.clone()].to_vec();
        apply_to_paragraph(part, &mut para, &plan.paragraphs[index], bullets)?;
        events.splice(range, para);
    }

    // Tables after paragraphs, and again back to front: a paragraph edit
    // inside a table moved its range, and a `w:tblPr` created on one table
    // moves every table after it.
    for index in plan.tables.keys().rev() {
        let range = locate(part, table_ranges(&events), *index, "table")?;
        apply_to_table(part, &mut events, range.start, &plan.tables[index])?;
    }

    token::write_events(part, &events)
}
