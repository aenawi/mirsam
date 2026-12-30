//! Rules about base direction and alignment.

use super::Rule;
use crate::bidi;
use crate::diagnostic::{Diagnostic, Evidence, RuleId, Severity};
use crate::fix::Fix;
use crate::reading::{self, Reading};
use crate::script;
use crate::text::{Alignment, Direction, Origin, Resolved, TextUnit, UnitKind};

/// The direction `unit` should run in, for the rules that do not ask how sure
/// that is.
fn reads(unit: &TextUnit) -> Direction {
    reading::of_unit(unit).direction
}

/// The direction these rules judge: the one written on the paragraph, the one
/// it inherits where that agrees with the text, or — failing both — UAX#9's
/// first-strong auto-detection.
///
/// An inherited direction that agrees is what the reader gets, and is right
/// whatever letter the text opens on (ADR 0007 §4). Auto-detection calls an
/// Arabic sentence opening on "GPS" left-to-right, and judging it by that
/// would report an error on a line its template lays out correctly.
///
/// Deliberately *not* `Resolved::effective`, which would hand back an
/// inherited value that contradicts the text too. Resolving the chain says
/// what the reader will see; it does not say that anyone wrote a direction
/// here, and an English template's untouched `rtl="0"` is not a claim about
/// the Arabic under it. Feeding it to `direction-mismatch` would turn a deck's
/// warnings into errors on the strength of a template default. A contradicting
/// inherited value is `direction-unset`'s finding, at the severity an absent
/// one carries (ADR 0007 §3).
pub(super) fn judged_direction(unit: &TextUnit) -> Direction {
    match unit.props.direction {
        Resolved::Explicit(direction) => direction,
        Resolved::Inherited(direction, _) if direction == reads(unit) => direction,
        _ => bidi::auto_direction(&unit.text),
    }
}

/// Whether correcting this paragraph's direction would move it to the other
/// edge of the page.
///
/// The end edge is whichever one the direction makes it: the right while a
/// paragraph runs left to right, the left once it runs right to left. So text
/// aligned to it that does not run the way it reads is about to be moved by this
/// tool's own repair, because `direction-mismatch` or `direction-unset` reports
/// every such paragraph that has Arabic in it. The alignment rules answer that
/// by proposing the start edge alongside, which is where the text already is.
///
/// `Resolved::effective` here, where [`judged_direction`] refuses it. Who wrote
/// the direction does not matter to this question; which one the paragraph gets
/// does, and one nobody stated is left to right.
///
/// Never true of text with no Arabic in it, because nothing corrects its
/// direction.
fn moves_when_direction_is_corrected(unit: &TextUnit) -> bool {
    let runs = unit.props.direction.effective().copied();
    script::has_arabic(&unit.text)
        && unit.props.alignment.effective() == Some(&Alignment::End)
        && runs.unwrap_or(Direction::Ltr) != reads(unit)
}

/// Whether this is a table cell with no Arabic in it that stands at its end edge
/// together with all the Arabic in its table.
///
/// A cell holding `30%` does not say which side it belongs on, and on its own it
/// is nobody's finding: numbers down the left of a right-to-left table are a
/// design, and the Arabic beside them sits on the right. Here the Arabic is on
/// the left too. It is reported for that and moved for it, and a cell left
/// where it was would end up opposite the heading it was lined up with. The
/// repair would have split what the author had put together (ADR 0012).
///
/// The cell has to run right to left as well. One that runs left to right has
/// its end edge on the right, which is where the Arabic is going.
fn stands_with_the_arabic(unit: &TextUnit) -> bool {
    !script::has_arabic(&unit.text)
        && unit.table_edge == Some(Alignment::End)
        && unit.props.alignment.effective() == Some(&Alignment::End)
        && unit.props.direction.effective() == Some(&Direction::Rtl)
}

/// How a finding names a reading direction, and which side of the page the end
/// edge of text read that way is on.
fn end_edge(reads: Direction) -> (&'static str, &'static str) {
    match reads {
        Direction::Rtl => ("right-to-left", "left"),
        Direction::Ltr => ("left-to-right", "right"),
    }
}

/// A value taken from a stand-in ancestor, for the tests below: what matters
/// to a rule is that it was not written on the unit, not which part said it.
#[cfg(test)]
fn inherited<T>(value: T) -> Resolved<T> {
    Resolved::Inherited(
        value,
        crate::text::Origin::new("ppt/slideMasters/slideMaster1.xml", "bodyStyle/lvl1pPr"),
    )
}

/// The declared direction disagrees with the text's own.
///
/// Two tiers. When the two directions resolve to different visual orders the
/// finding is an error, proven by the two renderings in its evidence; this
/// is the flagship rule. The renderings prove that the direction matters, and
/// not which of the two is right. That is judged from the words, so text whose
/// words leave it open is never reported here ([`crate::reading`], ADR 0013).
/// When the orders happen to coincide — pure Arabic reorders identically under
/// either base — an *explicit* contrary direction is still reported, as a
/// warning: the paragraph direction decides which edge is the start and
/// where edge punctuation lands, and no alignment repair can be lowered
/// correctly while it is wrong. That tier was added on visual evidence
/// (ADR 0006); the evidence it carries shows the two orders equal, which is
/// exactly the claim.
pub struct DirectionMismatch;

impl Rule for DirectionMismatch {
    fn id(&self) -> RuleId {
        RuleId("direction-mismatch")
    }

    fn description(&self) -> &'static str {
        "Declared base direction resolves to a different visual order than the text's own direction"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        if !script::has_arabic(&unit.text) {
            return Vec::new();
        }
        let Reading {
            direction: expected,
            settled,
        } = reading::of_unit(unit);
        let actual = judged_direction(unit);
        let evidence = || Evidence {
            logical: Some(unit.text.clone()),
            visual_declared: Some(bidi::resolve(&unit.text, actual).visual),
            visual_expected: Some(bidi::resolve(&unit.text, expected).visual),
            offenders: Vec::new(),
            // The direction a finding here is about is one the author wrote
            // or the renderer's own auto-detection: an inherited one is judged
            // only where it agrees, and then there is no finding. Neither has
            // a part to name, and naming one the rule did not consult would be
            // worse than naming none.
            inherited_from: None,
        };

        if settled && bidi::order_differs(&unit.text, actual, expected) {
            return vec![
                Diagnostic::new(
                    self.id(),
                    Severity::Error,
                    &unit.id,
                    &unit.location,
                    format!(
                        "renders as {actual} but reads as {expected}; visual order differs from the logical text"
                    ),
                )
                .with_evidence(evidence())
                .fixable(),
            ];
        }

        // Same order either way. Only a direction the author *wrote* is
        // reported: an absent one is `direction-unset`'s business, and so is
        // an inherited one that contradicts the text.
        let Resolved::Explicit(declared) = unit.props.direction else {
            return Vec::new();
        };
        if declared == expected {
            return Vec::new();
        }
        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                format!(
                    "declared {declared} but reads as {expected}; letter order is unaffected, but alignment and edge punctuation follow the paragraph direction"
                ),
            )
            .with_evidence(evidence())
            .fixable(),
        ]
    }

    fn fix(&self, unit: &TextUnit) -> Option<Fix> {
        Some(Fix::SetDirection(reads(unit)))
    }
}

/// Arabic text with no base direction of its own.
///
/// Two cases, one finding. The paragraph declares nothing and nothing above it
/// does either, so the renderer auto-detects — fragile rather than broken, and
/// a warning. Or the chain does supply a direction, but one that *contradicts*
/// the text: an English template's untouched `rtl="0"` under Arabic, which
/// is the absence of a decision wearing the same clothes as one. Inheritance
/// resolves the value; it does not establish that anyone chose it
/// (ADR 0007 §1), so that case is the same warning, and its evidence names the
/// part that supplied the value so a reader can check the claim.
///
/// An inherited direction that *agrees* with the text is the layout doing its
/// job, and is silent. That is the milestone's acceptance (ADR 0007 §4).
///
/// Text whose words leave its direction open is reported here too where nothing
/// declares one, and only here: whatever a reader gets, it cannot be proven
/// wrong. The repair writes the likelier direction (ADR 0013).
pub struct DirectionUnset;

impl Rule for DirectionUnset {
    fn id(&self) -> RuleId {
        RuleId("direction-unset")
    }

    fn description(&self) -> &'static str {
        "Arabic text has no base direction of its own, and none is inherited that agrees with it"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        // A direction the author wrote is `direction-mismatch`'s business,
        // whether it agrees with the text or not.
        if !script::has_arabic(&unit.text) || unit.props.direction.is_explicit() {
            return Vec::new();
        }
        let Reading {
            direction: expected,
            settled,
        } = reading::of_unit(unit);
        // An inherited value consistent with the text is a choice; nothing to
        // report, and the whole point of resolving the chain.
        if unit.props.direction.effective() == Some(&expected) {
            return Vec::new();
        }
        // Already reported, with both renderings as evidence, by
        // DirectionMismatch: with nothing written here, and nothing inherited
        // that agrees, it judges the auto-detected direction (ADR 0007 §3).
        if settled && bidi::order_differs(&unit.text, judged_direction(unit), expected) {
            return Vec::new();
        }

        let (message, evidence) = match (
            unit.props.direction.effective(),
            unit.props.direction.origin(),
        ) {
            (Some(inherited), Some(origin)) => (
                format!(
                    "no base direction of its own; inherits {inherited}, but this {} {expected}",
                    if settled {
                        "reads as"
                    } else {
                        "is likelier to read as"
                    }
                ),
                Evidence {
                    inherited_from: Some(origin.to_string()),
                    ..Default::default()
                },
            ),
            _ if settled => (
                "no base direction declared; correct today only by auto-detection".to_string(),
                Evidence::default(),
            ),
            // Somebody has to read this one to know, so it comes with the text.
            _ => (
                format!(
                    "no base direction declared, and the words do not settle which way this \
                     reads; {expected} is likelier, and a repair writes that"
                ),
                Evidence {
                    logical: Some(unit.text.clone()),
                    ..Default::default()
                },
            ),
        };

        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                message,
            )
            .with_evidence(evidence)
            .fixable(),
        ]
    }

    fn fix(&self, unit: &TextUnit) -> Option<Fix> {
        // On the paragraph the finding names, never on the master that
        // supplied the contradicting value: setting `rtl="1"` there would
        // change every paragraph in the deck (ADR 0007 §6).
        Some(Fix::SetDirection(reads(unit)))
    }
}

/// A hard left alignment written on right-to-left text.
///
/// Centre, justify and the start edge are all legitimate and are deliberately
/// left alone. The end edge is the same left one under another name, and is
/// `alignment-end`'s finding. An *inherited* left alignment is
/// `alignment-unset`'s: the severity differs because writing `algn="l"` on
/// Arabic is a mistake someone made, while inheriting it is a template default
/// nobody aimed at the text (ADR 0007 §3).
pub struct AlignmentIncoherent;

impl Rule for AlignmentIncoherent {
    fn id(&self) -> RuleId {
        RuleId("alignment-incoherent")
    }

    fn description(&self) -> &'static str {
        "Right-to-left text is explicitly aligned left"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        if !script::has_arabic(&unit.text) {
            return Vec::new();
        }
        if reads(unit) != Direction::Rtl {
            return Vec::new();
        }
        // Only a left alignment the author *wrote* is this finding. An
        // inherited one is `alignment-unset`'s, at note severity.
        if unit.props.alignment != Resolved::Explicit(Alignment::Left) {
            return Vec::new();
        }

        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                "right-to-left text is explicitly aligned left",
            )
            .fixable(),
        ]
    }

    fn fix(&self, _unit: &TextUnit) -> Option<Fix> {
        // Direction-relative rather than a hard `Right`, so the paragraph stays
        // correct if it is ever re-used in a left-to-right context.
        //
        // `Start`, not `End`: the start edge is the side reading begins on —
        // the right in RTL, the left in LTR. `End` in an RTL paragraph is the
        // left edge, which is the defect this rule reports, so proposing it
        // would hand back the very alignment being flagged.
        Some(Fix::SetAlignment(Alignment::Start))
    }
}

/// Text written to sit at its *end* edge, which for right-to-left text is the
/// left one.
///
/// The placement `alignment-incoherent` reports, arrived at from the opposite
/// intention, which is why it is a finding of its own. A hard left on Arabic
/// says left and means it. This one usually means right: Word evaluates
/// `w:jc w:val="right"` against the paragraph's own direction, so a document
/// that declares a paragraph right-to-left *and* aligns it right — the obvious
/// way to ask for the right edge — is laid out on the left.
///
/// A warning under every declared direction, because the value is wrong under
/// every one of them: this text has to run right to left, and once it does its
/// end edge is the left. What the direction decides is who asks for the repair.
///
/// - **It already runs the way it reads.** The text is on the left now, and
///   moving it is the caller's decision (`RepairOptions::align`). A signature
///   somebody placed on the left of an Arabic letter is stored as exactly this
///   value, and nothing in the text tells the two apart.
/// - **It does not yet.** The direction repair this same audit proposes would
///   carry the text to the other side of the page. Leaving it where the author
///   put it is part of making that repair correctly, not a second decision, so
///   nobody has to ask (ADR 0011 §3).
///
/// Left-to-right text is reported in the second case only: an English sentence
/// with an Arabic name in it, declared right to left, is on the left until its
/// direction is corrected. One that already runs left to right is right-aligned
/// English, which is a design and none of this tool's business.
///
/// Text with no Arabic in it is reported in one place, a table cell that stands
/// at the end edge with all the Arabic in its table
/// ([`stands_with_the_arabic`]). A cell with no text at all, lined up the same
/// way, is a note: no text is on the wrong side yet, and whatever goes into the
/// cell will be.
pub struct AlignmentEnd {
    /// Whether the caller asked for alignment repairs.
    pub align: bool,
}

impl AlignmentEnd {
    /// The finding on a table cell with no Arabic in it, if it has one.
    fn beside_the_arabic(&self, unit: &TextUnit) -> Option<Diagnostic> {
        if !stands_with_the_arabic(unit) {
            return None;
        }
        let empty = unit.text.trim().is_empty();
        let (severity, message) = if empty {
            (
                Severity::Note,
                "a cell with no text in it is aligned to its end edge, as all the Arabic in its \
                 table is; that is the left one, and it is where anything put in the cell will \
                 start",
            )
        } else {
            (
                Severity::Warning,
                "a cell with no Arabic in it is aligned to its end edge, as all the Arabic in \
                 its table is; that is the left one, and the cell belongs on the side the \
                 Arabic starts from",
            )
        };
        Some(
            Diagnostic::new(self.id(), severity, &unit.id, &unit.location, message)
                .with_evidence(Evidence {
                    logical: (!empty).then(|| unit.text.clone()),
                    ..Default::default()
                })
                .fixable(),
        )
    }
}

impl Rule for AlignmentEnd {
    fn id(&self) -> RuleId {
        RuleId("alignment-end")
    }

    fn description(&self) -> &'static str {
        "Text is aligned to its end edge, which for right-to-left text is the left one"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        // Only an end edge the author *wrote*. An inherited one is
        // `alignment-unset`'s, at note severity, as an inherited left is.
        if unit.props.alignment != Resolved::Explicit(Alignment::End) {
            return Vec::new();
        }
        if !script::has_arabic(&unit.text) {
            return self.beside_the_arabic(unit).into_iter().collect();
        }
        let reads = reads(unit);
        let (reading, end) = end_edge(reads);

        // Which edge the text is on today is claimed only where the direction
        // is known. An unset one is laid out left to right by Word and by the
        // first strong letter under HTML's `dir="auto"`, and both arrive here
        // as `Unset`.
        let message = if moves_when_direction_is_corrected(unit) {
            format!(
                "{reading} text is aligned to its end edge; once its direction is declared \
                 correctly, that is the {end} edge and not the one a {reading} reader starts from"
            )
        } else if reads == Direction::Rtl {
            format!(
                "{reading} text is aligned to its end edge, which is the {end} one; a {reading} \
                 reader starts from the other"
            )
        } else {
            return Vec::new();
        };
        // A mechanical repair exists whether or not this run opts into it,
        // which is what `fixable` reports.
        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                message,
            )
            .with_evidence(Evidence {
                logical: Some(unit.text.clone()),
                ..Default::default()
            })
            .fixable(),
        ]
    }

    fn fix(&self, unit: &TextUnit) -> Option<Fix> {
        (self.align || moves_when_direction_is_corrected(unit))
            .then_some(Fix::SetAlignment(Alignment::Start))
    }
}

/// A physical left inset on right-to-left text.
///
/// The sibling of `alignment-incoherent`, and the same argument. An indent, a
/// margin or a padding measured from the *start* edge is on the right in Arabic
/// and on the left in English, and follows the text wherever it is re-used. One
/// measured from the physical left edge does not follow anything: under
/// right-to-left text it lands at the end of the line, so the paragraph is
/// indented on the side the reader finishes at and flush against the side they
/// begin from.
///
/// A warning, matching `alignment-incoherent`, and for the same reason: the
/// text renders and reads, and what is wrong is the shape of the block around
/// it. Only the left edge is reported — the right one is correct today, and
/// `Start`/`End` are correct by construction.
///
/// **Reported wherever it was stated**, which is where this rule parts company
/// with `alignment-incoherent`, and the difference is worth stating because it
/// looks at first like a breach of invariant 2. An *absent* alignment is a real
/// state that a template fills in, so an inherited one may be a design nobody
/// aimed at this text and the rules split into a written tier and an inherited
/// one. An absent inset is not a state anything fills in: a box with no inset
/// is simply not indented, and there is no default left inset for a paragraph
/// to fall into. So a left inset on right-to-left text exists because somebody
/// wrote it, and the only open question is where — which the evidence answers
/// by naming the declaration.
///
/// Not `fixable`. The repair is to write the direction-relative property
/// instead of the physical one, which is an edit to the document's markup or
/// stylesheet rather than to a value in the shared vocabulary, and no adapter
/// in this build can make it. Claiming otherwise would be the inferred
/// capability `AGENTS.md` forbids.
pub struct InsetPhysical;

impl Rule for InsetPhysical {
    fn id(&self) -> RuleId {
        RuleId("inset-physical")
    }

    fn description(&self) -> &'static str {
        "Right-to-left text is inset from the physical left edge instead of the start edge"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        if !script::has_arabic(&unit.text) || reads(unit) != Direction::Rtl {
            return Vec::new();
        }
        if unit
            .props
            .inset
            .effective()
            .is_none_or(|inset| inset.is_rtl_coherent())
        {
            return Vec::new();
        }

        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                "right-to-left text is inset from the physical left edge; the indent lands at \
                 the end of the line rather than the start, and does not follow the text if the \
                 direction ever changes",
            )
            .with_evidence(Evidence {
                logical: Some(unit.text.clone()),
                // Which declaration inset it, when it was not the unit itself
                // that said so (invariant 6).
                inherited_from: unit.props.inset.origin().map(Origin::to_string),
                ..Default::default()
            }),
        ]
    }
}

/// Right-to-left text with no alignment of its own, and none inherited that
/// reads correctly.
///
/// Where the chain supplies nothing, the renderer's own default decides, and
/// on a left-to-right template that is the left edge — the very thing
/// `alignment-incoherent` reports when it is written on the paragraph. Where
/// the chain supplies `algn="l"`, the reader really does start on the edge
/// they do not read from, and that is reported for the same reason: an
/// inherited default is not the author's choice (ADR 0007 §1). An inherited
/// *end* edge is that same left one, and is reported with it.
///
/// A centred or right-aligned inherited value is silent. A layout that centres
/// a title has made a design decision that reads correctly in either
/// direction, and this is the case that earns the distinction — it is what
/// retires ADR 0006's cost note that `--align` pushes such a title to the
/// right edge.
///
/// A table cell with no Arabic in it is reported where `alignment-end` reports
/// one, when the end edge it stands at came from a style instead of the cell.
///
/// A note either way: it never blocks, and it is repaired only when the caller
/// asks with `RepairOptions::align`. The one exception is `alignment-end`'s: an
/// inherited end edge on a paragraph whose direction is about to be corrected is
/// answered along with the direction, so the text stays where it was.
pub struct AlignmentUnset {
    /// Whether the caller asked for the repair.
    pub align: bool,
}

impl Rule for AlignmentUnset {
    fn id(&self) -> RuleId {
        RuleId("alignment-unset")
    }

    fn description(&self) -> &'static str {
        "Right-to-left text has no alignment of its own, and none is inherited that reads correctly"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        // An alignment the author wrote is `alignment-incoherent`'s business,
        // or `alignment-end`'s.
        let beside_the_arabic = stands_with_the_arabic(unit);
        if unit.props.alignment.is_explicit()
            || !(script::has_arabic(&unit.text) || beside_the_arabic)
        {
            return Vec::new();
        }
        // Left-to-right text only in `alignment-end`'s second case: an end edge
        // that its direction repair is about to put on the other side.
        let reads = reads(unit);
        if reads != Direction::Rtl && !moves_when_direction_is_corrected(unit) && !beside_the_arabic
        {
            return Vec::new();
        }
        // `Left` and `End` contradict right-to-left text, being the same edge
        // of it; centre, justify, `Right` and `Start` all read correctly.
        let message = match unit.props.alignment.effective() {
            Some(inherited) if inherited.is_rtl_coherent() => return Vec::new(),
            Some(_) if beside_the_arabic => "no alignment of its own, and no Arabic in it; like \
                 all the Arabic in its table it inherits the end edge, which is the left one"
                .to_string(),
            Some(Alignment::End) => {
                let (reading, end) = end_edge(reads);
                format!(
                    "no alignment of its own; the alignment it inherits is the end edge, which \
                     in a {reading} paragraph is the {end} one"
                )
            }
            Some(_) => "no alignment of its own; the alignment it inherits is left, \
                 the edge a right-to-left reader does not start from"
                .to_string(),
            None => "no alignment declared; a left-to-right layout places this on the left edge"
                .to_string(),
        };
        let diagnostic =
            Diagnostic::new(self.id(), Severity::Note, &unit.id, &unit.location, message)
                .with_evidence(Evidence {
                    logical: (!unit.text.trim().is_empty()).then(|| unit.text.clone()),
                    inherited_from: unit.props.alignment.origin().map(Origin::to_string),
                    ..Default::default()
                });
        vec![if self.fix(unit).is_some() {
            diagnostic.fixable()
        } else {
            diagnostic
        }]
    }

    fn fix(&self, unit: &TextUnit) -> Option<Fix> {
        // `Start`, for the same reason as `alignment-incoherent`: the right
        // edge in RTL, and still correct if the paragraph is ever re-used
        // left-to-right.
        (self.align || moves_when_direction_is_corrected(unit))
            .then_some(Fix::SetAlignment(Alignment::Start))
    }
}

/// How a finding on one kind of container reads: what to call it, how to
/// refer to the text it lays out, and what goes wrong when its direction is
/// not the one that text reads.
fn wording(kind: UnitKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        UnitKind::Table => ("table", "its cells read", "the columns run the wrong way"),
        UnitKind::Columns => (
            "text body",
            "its text reads",
            "the columns flow the wrong way",
        ),
        // Which chart container it is — axis, legend, labels — is in the
        // finding's location, where a reader looks to find it in the file.
        UnitKind::ChartText => (
            "chart text",
            "the strings it draws read",
            "they are laid out the wrong way round",
        ),
        // `applies_to` never hands this rule a paragraph.
        UnitKind::Paragraph => ("container", "its text reads", "it starts on the wrong side"),
    }
}

/// A container whose contents run against the direction they read.
///
/// A container is a unit of its own kind: its text is the text it lays out,
/// and its direction is its own — `a:tblPr/@rtl` for a table,
/// `a:bodyPr/@rtlCol` for a text body in two or more columns — which decides
/// which side the reader starts on. Judged from its words, like a paragraph
/// (ADR 0013). The paragraphs inside keep their own direction and alignment
/// and stay the paragraph rules' business: DrawingML does not make a cell's
/// or a column's text inherit the container's, so both have to be right, and
/// both are reported separately.
///
/// One rule rather than one per container, because the judgement does not
/// vary with the container: only the attribute an adapter lowers the repair
/// onto does, and that is the adapter's business.
///
/// A container's direction can be inherited — Word answers a `w:tbl` that
/// states no `w:bidiVisual` from the table style above it — and ADR 0007 §1
/// decides what to conclude from that: an inherited value that agrees with
/// the text is the design doing its job and is silent, and one that
/// contradicts it is a default nobody aimed at this container and is reported
/// exactly as an absent one. The repair still writes to the container the
/// finding names, never to the style (ADR 0007 §6).
pub struct ContainerDirection;

impl Rule for ContainerDirection {
    fn id(&self) -> RuleId {
        RuleId("container-direction")
    }

    fn description(&self) -> &'static str {
        "A container's contents run against the direction its text reads"
    }

    fn applies_to(&self, kind: UnitKind) -> bool {
        kind != UnitKind::Paragraph
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        if !script::has_arabic(&unit.text) {
            return Vec::new();
        }
        let (subject, reading, consequence) = wording(unit.kind);
        let expected = reads(unit);
        let message = match unit.props.direction {
            // Whoever said it, a direction that agrees with the text is the
            // container laid out the way it reads (ADR 0007 §1, §4).
            Resolved::Explicit(declared) | Resolved::Inherited(declared, _)
                if declared == expected =>
            {
                return Vec::new();
            }
            Resolved::Explicit(declared) => {
                format!("{subject} declared {declared} but {reading} {expected}; {consequence}")
            }
            // Left-to-right is what an undeclared container gets, and is right.
            Resolved::Unset | Resolved::Inherited(..) if expected == Direction::Ltr => {
                return Vec::new();
            }
            // Undeclared, or declared by a style whose value contradicts the
            // text — a default nobody aimed at this container, reported
            // exactly as an absent one and at the severity an absent one
            // carries (ADR 0007 §1, §3).
            Resolved::Unset | Resolved::Inherited(..) => {
                format!("{subject} declares no direction; {reading} {expected}, so {consequence}")
            }
        };
        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                message,
            )
            .with_evidence(Evidence {
                logical: Some(unit.text.clone()),
                // Present exactly when a source above the container supplied
                // the direction, so a reviewer can check the claim without
                // opening the application (invariant 6, ADR 0007 §5).
                inherited_from: unit.props.direction.origin().map(Origin::to_string),
                ..Default::default()
            })
            .fixable(),
        ]
    }

    fn fix(&self, unit: &TextUnit) -> Option<Fix> {
        Some(Fix::SetDirection(reads(unit)))
    }
}

/// A container laid out backwards instead of laid out right to left.
///
/// The web's version of reversing a string, and the same defect invariant 5
/// forbids one level up: rather than declaring that the container runs right to
/// left, the document leaves the direction alone and reverses the order the
/// boxes are *displayed* in. The screenshot comes out right. Nothing else does
/// — the reading order a screen reader announces, the order a selection copies,
/// the order the boxes fall back into when the reversal is not applied, and the
/// direction every neutral between them resolves against are all still the ones
/// the document states, which is the wrong way round.
///
/// Reported whichever direction is declared, because both cases are wrong and
/// they are wrong differently. With no right-to-left direction the layout and
/// the reading order disagree, which is the fake. With one, the reversal *undoes*
/// it and the boxes come back out left to right — two answers to one question,
/// cancelling.
///
/// Not `fixable`, for `inset-physical`'s reason: the repair is to delete the
/// reversal and state the direction, and deleting a declaration is not something
/// the shared repair vocabulary can name.
pub struct OrderReversed;

impl Rule for OrderReversed {
    fn id(&self) -> RuleId {
        RuleId("order-reversed")
    }

    fn description(&self) -> &'static str {
        "A container's boxes are displayed in reverse of the order it stores them"
    }

    fn applies_to(&self, kind: UnitKind) -> bool {
        kind != UnitKind::Paragraph
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        let Some(origin) = &unit.props.reversed else {
            return Vec::new();
        };
        if !script::has_arabic(&unit.text) || reads(unit) != Direction::Rtl {
            return Vec::new();
        }
        let (subject, _, _) = wording(unit.kind);

        let message = if unit.props.direction.effective() == Some(&Direction::Rtl) {
            format!(
                "{subject} is declared right to left and its boxes are reversed as well; the two \
                 cancel and the boxes come out left to right"
            )
        } else {
            format!(
                "{subject} reads right to left and is made to look it by reversing the boxes \
                 rather than by declaring the direction; the layout is right and the reading \
                 order, the selection order and every neutral between the boxes are not"
            )
        };

        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                message,
            )
            .with_evidence(Evidence {
                logical: Some(unit.text.clone()),
                // What reversed it, so the claim can be checked against the
                // document rather than taken on trust (invariant 6).
                inherited_from: Some(origin.to_string()),
                ..Default::default()
            }),
        ]
    }
}

#[cfg(test)]
mod inset_tests {
    use super::*;
    use crate::text::{Inset, Properties};

    const ARABIC: &str = "ارتفع الأداء في الربع الرابع";
    const ENGLISH: &str = "Performance rose in the fourth quarter";

    fn inset(text: &str, inset: Resolved<Inset>) -> TextUnit {
        TextUnit::new("page.html#p1", text).with_props(Properties {
            inset,
            ..Default::default()
        })
    }

    #[test]
    fn a_physical_left_inset_on_arabic_is_a_warning() {
        let found = InsetPhysical.check(&inset(ARABIC, Resolved::Explicit(Inset::Left)));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Warning);
        // The repair is an edit to the stylesheet, not a value this vocabulary
        // can name, so nothing here claims to make it.
        assert!(!found[0].fixable);
        assert_eq!(
            InsetPhysical.fix(&inset(ARABIC, Resolved::Explicit(Inset::Left))),
            None
        );
    }

    #[test]
    fn the_edges_that_read_correctly_are_left_alone() {
        for edge in [Inset::Start, Inset::End, Inset::Right] {
            assert!(
                InsetPhysical
                    .check(&inset(ARABIC, Resolved::Explicit(edge)))
                    .is_empty(),
                "{edge} was reported"
            );
        }
    }

    #[test]
    fn an_inset_stated_elsewhere_is_reported_and_says_where() {
        // The stylesheet is where this is written in practice, and a rule that
        // asked for it to be on the element would be silent on every real page.
        // Nothing fills in an absent inset, so wherever it was written,
        // somebody wrote it.
        let found = InsetPhysical.check(&inset(ARABIC, inherited(Inset::Left)));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Warning);
        assert!(
            found[0].evidence.inherited_from.is_some(),
            "a finding a reviewer cannot locate is not finished"
        );
    }

    #[test]
    fn a_box_with_no_inset_is_a_box_that_is_not_indented() {
        assert!(
            InsetPhysical
                .check(&inset(ARABIC, Resolved::Unset))
                .is_empty()
        );
    }

    #[test]
    fn a_left_inset_on_left_to_right_text_is_where_it_belongs() {
        assert!(
            InsetPhysical
                .check(&inset(ENGLISH, Resolved::Explicit(Inset::Left)))
                .is_empty()
        );
    }
}

#[cfg(test)]
mod order_reversed_tests {
    use super::*;
    use crate::text::{Origin, Properties};

    const ARABIC: &str = "المؤشر\nالربع الثالث\nالربع الرابع";
    const ENGLISH: &str = "Metric\nThird quarter\nFourth quarter";

    fn reversed(text: &str, direction: Resolved<Direction>, reversed: bool) -> TextUnit {
        TextUnit::new("page.html#cols1", text)
            .with_kind(UnitKind::Columns)
            .with_props(Properties {
                direction,
                reversed: reversed.then(|| Origin::new("page.html", "div.row@flex-direction")),
                ..Default::default()
            })
    }

    #[test]
    fn boxes_reversed_instead_of_a_direction_declared_is_reported() {
        let found = OrderReversed.check(&reversed(ARABIC, Resolved::Unset, true));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Warning);
        assert!(
            found[0].message.contains("reversing the boxes"),
            "{found:#?}"
        );
        assert_eq!(
            found[0].evidence.inherited_from.as_deref(),
            Some("page.html div.row@flex-direction"),
            "a finding a reviewer cannot locate is not finished"
        );
    }

    #[test]
    fn a_direction_and_a_reversal_together_cancel_and_are_reported_as_that() {
        let found =
            OrderReversed.check(&reversed(ARABIC, Resolved::Explicit(Direction::Rtl), true));
        assert_eq!(found.len(), 1);
        assert!(found[0].message.contains("cancel"), "{found:#?}");
    }

    #[test]
    fn a_container_that_reverses_nothing_is_silent() {
        for direction in [Resolved::Unset, Resolved::Explicit(Direction::Rtl)] {
            assert!(
                OrderReversed
                    .check(&reversed(ARABIC, direction, false))
                    .is_empty()
            );
        }
    }

    #[test]
    fn a_left_to_right_container_laid_out_backwards_is_not_this_tools_business() {
        assert!(
            OrderReversed
                .check(&reversed(ENGLISH, Resolved::Unset, true))
                .is_empty()
        );
    }

    #[test]
    fn a_paragraph_is_never_handed_to_it() {
        assert!(!OrderReversed.applies_to(UnitKind::Paragraph));
        for kind in [UnitKind::Table, UnitKind::Columns, UnitKind::ChartText] {
            assert!(OrderReversed.applies_to(kind), "{kind:?}");
        }
    }
}

#[cfg(test)]
mod container_direction_tests {
    use super::*;
    use crate::rules::Engine;
    use crate::text::Properties;

    fn container(kind: UnitKind, text: &str, direction: Resolved<Direction>) -> TextUnit {
        TextUnit::new("s#c1", text)
            .with_kind(kind)
            .with_props(Properties {
                direction,
                ..Default::default()
            })
    }

    fn table(text: &str, direction: Resolved<Direction>) -> TextUnit {
        container(UnitKind::Table, text, direction)
    }

    fn columns(text: &str, direction: Resolved<Direction>) -> TextUnit {
        container(UnitKind::Columns, text, direction)
    }

    const ARABIC: &str = "المؤشر\nالربع الثالث\nالربع الرابع\n2,100\n2,300";

    #[test]
    fn an_arabic_container_with_no_direction_is_a_warning_with_a_fix() {
        for u in [
            table(ARABIC, Resolved::Unset),
            columns(ARABIC, Resolved::Unset),
        ] {
            let found = ContainerDirection.check(&u);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].severity, Severity::Warning);
            assert!(found[0].fixable);
            assert_eq!(
                ContainerDirection.fix(&u),
                Some(Fix::SetDirection(Direction::Rtl))
            );
        }
    }

    #[test]
    fn each_kind_is_named_in_its_own_words() {
        // The finding has to say what is wrong with *this* container, or a
        // reader cannot act on it without opening the file.
        let table = &ContainerDirection.check(&table(ARABIC, Resolved::Unset))[0];
        assert!(
            table.message.contains("table declares no direction"),
            "{table:#?}"
        );
        assert!(table.message.contains("the columns run the wrong way"));

        let columns = &ContainerDirection.check(&columns(ARABIC, Resolved::Unset))[0];
        assert!(
            columns.message.contains("text body declares no direction"),
            "{columns:#?}"
        );
        assert!(columns.message.contains("the columns flow the wrong way"));
    }

    #[test]
    fn a_declared_direction_contrary_to_the_contents_is_a_warning_either_way() {
        assert_eq!(
            ContainerDirection
                .check(&table(ARABIC, Resolved::Explicit(Direction::Ltr)))
                .len(),
            1
        );
        assert_eq!(
            ContainerDirection
                .check(&columns(ARABIC, Resolved::Explicit(Direction::Ltr)))
                .len(),
            1
        );
        // An English table forced right-to-left has its columns reversed too.
        let english = table(
            "Metric\nThird quarter\nFourth quarter\nRevenue (قطاع الطاقة)",
            Resolved::Explicit(Direction::Rtl),
        );
        assert_eq!(ContainerDirection.check(&english).len(), 1);
        assert_eq!(
            ContainerDirection.fix(&english),
            Some(Fix::SetDirection(Direction::Ltr))
        );
    }

    #[test]
    fn a_correct_inherited_or_english_container_is_silent() {
        for u in [
            table(ARABIC, Resolved::Explicit(Direction::Rtl)),
            // The style laid the table out the way its text reads: the design
            // doing its job, and never a finding (ADR 0007 §1).
            table(ARABIC, inherited(Direction::Rtl)),
            table("Metric\nQ3\nQ4", Resolved::Unset),
            table("Metric\nQ3\nQ4", inherited(Direction::Ltr)),
            table(
                "Metric\nThird quarter (قطاع الطاقة)\nFourth quarter",
                Resolved::Unset,
            ),
            columns(ARABIC, Resolved::Explicit(Direction::Rtl)),
            columns(ARABIC, inherited(Direction::Rtl)),
            columns("Two columns of English prose", Resolved::Unset),
        ] {
            assert!(ContainerDirection.check(&u).is_empty(), "{u:#?}");
        }
    }

    #[test]
    fn an_inherited_direction_contradicting_the_text_is_reported_as_an_absent_one() {
        // A table style that lays its tables out left to right is a default
        // nobody aimed at Arabic, and the reader still meets the columns the
        // wrong way round. ADR 0007 §1 and §3: reported, at the severity an
        // absent direction carries, and naming the source so the claim can be
        // checked without opening Word (§5).
        for u in [
            table(ARABIC, inherited(Direction::Ltr)),
            columns(ARABIC, inherited(Direction::Ltr)),
        ] {
            let found = ContainerDirection.check(&u);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].severity, Severity::Warning);
            assert!(found[0].message.contains("declares no direction"));
            assert_eq!(
                found[0].evidence.inherited_from.as_deref(),
                Some("ppt/slideMasters/slideMaster1.xml bodyStyle/lvl1pPr")
            );
            // The repair writes to the container, never to the source
            // above it (ADR 0007 §6).
            assert_eq!(
                ContainerDirection.fix(&u),
                Some(Fix::SetDirection(Direction::Rtl))
            );
        }
    }

    #[test]
    fn a_direction_written_on_the_container_names_no_source() {
        let found = &ContainerDirection.check(&table(ARABIC, Resolved::Unset))[0];
        assert!(found.evidence.inherited_from.is_none(), "{found:#?}");
    }

    #[test]
    fn the_engine_hands_each_kind_only_the_rules_that_judge_it() {
        // A container unit carries no language, font or alignment of its own;
        // the paragraph rules must not report those as missing on it. And a
        // paragraph is never a container.
        let engine = Engine::with_default_rules();
        for u in [
            table(ARABIC, Resolved::Unset),
            columns(ARABIC, Resolved::Unset),
        ] {
            let report = engine.audit(&[u]);
            let rules: Vec<_> = report.diagnostics.iter().map(|d| d.rule.0).collect();
            assert_eq!(rules, ["container-direction"], "{report:#?}");
        }

        let paragraph = TextUnit::new("s#p1", "المؤشر");
        assert!(
            engine
                .audit(&[paragraph])
                .diagnostics
                .iter()
                .all(|d| d.rule.0 != "container-direction")
        );
    }
}

#[cfg(test)]
mod direction_tier_tests {
    use super::*;
    use crate::text::Properties;

    fn unit(text: &str, direction: Resolved<Direction>) -> TextUnit {
        TextUnit::new("u1", text).with_props(Properties {
            direction,
            ..Default::default()
        })
    }

    #[test]
    fn a_different_order_is_still_an_error() {
        let found = DirectionMismatch.check(&unit(
            "ارتفع الأداء بنسبة 25% في Q4 2026.",
            Resolved::Explicit(Direction::Ltr),
        ));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Error);
    }

    #[test]
    fn an_explicit_contrary_direction_with_the_same_order_is_a_warning() {
        // Pure Arabic: the letters come out the same either way, so nothing
        // is proven about order. The evidence says so — both renderings are
        // equal — and the direction is still wrong for alignment.
        let u = unit("التقرير الفصلي", Resolved::Explicit(Direction::Ltr));
        let found = DirectionMismatch.check(&u);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].severity, Severity::Warning);
        assert!(found[0].fixable);
        assert_eq!(
            found[0].evidence.visual_declared,
            found[0].evidence.visual_expected
        );
        assert_eq!(
            DirectionMismatch.fix(&u),
            Some(Fix::SetDirection(Direction::Rtl))
        );
    }

    #[test]
    fn the_warning_tier_needs_a_direction_the_author_wrote() {
        // Absent is direction-unset's finding, and so is inherited: an
        // inherited value is not one anyone wrote here.
        for direction in [Resolved::Unset, inherited(Direction::Ltr)] {
            assert!(
                DirectionMismatch
                    .check(&unit("التقرير الفصلي", direction))
                    .is_empty()
            );
        }
        assert!(
            DirectionMismatch
                .check(&unit("التقرير الفصلي", Resolved::Explicit(Direction::Rtl)))
                .is_empty()
        );
    }

    #[test]
    fn an_inherited_contradiction_does_not_escalate_a_warning_into_an_error() {
        // ADR 0007 §3. This text reorders differently under the two
        // directions, so judging it by the master's `rtl="0"` would make it
        // an error. The finding stays `direction-unset`'s warning, at the
        // severity an absent direction carries, and it names the part.
        let text = "ارتفع الأداء بنسبة 25% في Q4 2026.";
        let u = unit(text, inherited(Direction::Ltr));
        assert!(DirectionMismatch.check(&u).is_empty(), "{u:#?}");

        let found = DirectionUnset.check(&u);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].severity, Severity::Warning);
        assert_eq!(
            found[0].evidence.inherited_from.as_deref(),
            Some("ppt/slideMasters/slideMaster1.xml bodyStyle/lvl1pPr")
        );
        // Written on the paragraph the finding names, never on the master
        // that supplied the value (ADR 0007 §6).
        assert_eq!(
            DirectionUnset.fix(&u),
            Some(Fix::SetDirection(Direction::Rtl))
        );

        // The same text with the direction actually written is still an error.
        let written = unit(text, Resolved::Explicit(Direction::Ltr));
        assert_eq!(
            DirectionMismatch.check(&written)[0].severity,
            Severity::Error
        );
    }

    #[test]
    fn an_inherited_direction_that_agrees_with_the_text_is_silent() {
        // The case invariant 2 was written to protect: Arabic under an Arabic
        // master, which no rule may report, and English under an English one.
        // The second of each pair opens on a word of the other script. Its
        // auto-detected direction is the wrong one, and nobody is
        // auto-detecting: the master said which way it runs.
        for (text, direction) in [
            ("التقرير الفصلي", Direction::Rtl),
            ("GPS يعتمد عليه النظام في تتبّع الشحنات", Direction::Rtl),
            ("Quarterly report", Direction::Ltr),
            (
                "قطاع الطاقة revenue rose in the fourth quarter",
                Direction::Ltr,
            ),
        ] {
            let u = unit(text, inherited(direction));
            assert!(DirectionUnset.check(&u).is_empty(), "{u:#?}");
            assert!(DirectionMismatch.check(&u).is_empty(), "{u:#?}");
        }
    }

    #[test]
    fn an_inherited_contradiction_gets_the_verdict_an_absent_direction_gets() {
        // ADR 0007 §3, for every way the first letter and the rest of the text
        // can disagree. Only an inherited direction that agrees with the text
        // may change what is said about it.
        let verdict = |text: &str, direction: Resolved<Direction>| {
            let u = unit(text, direction);
            let mut found = DirectionMismatch.check(&u);
            found.extend(DirectionUnset.check(&u));
            found
                .iter()
                .map(|d| (d.rule, d.severity))
                .collect::<Vec<_>>()
        };
        for (text, contrary) in [
            ("التقرير الفصلي", Direction::Ltr),
            ("ارتفع الأداء بنسبة 25% في Q4 2026.", Direction::Ltr),
            ("GPS يعتمد عليه النظام في تتبّع الشحنات", Direction::Ltr),
            (
                "Revenue for قطاع الطاقة rose in the fourth quarter",
                Direction::Rtl,
            ),
            (
                "قطاع الطاقة revenue rose in the fourth quarter",
                Direction::Rtl,
            ),
        ] {
            let absent = verdict(text, Resolved::Unset);
            assert_eq!(absent.len(), 1, "{text}: {absent:?}");
            assert_eq!(verdict(text, inherited(contrary)), absent, "{text}");
        }
    }

    #[test]
    fn nothing_declared_anywhere_still_reads_as_auto_detection() {
        // The message an unset paragraph carries does not change with M2, and
        // it names no part, because none supplied a value.
        let found = DirectionUnset.check(&unit("التقرير الفصلي", Resolved::Unset));
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0]
                .message
                .contains("correct today only by auto-detection"),
            "{:?}",
            found[0].message
        );
        assert_eq!(found[0].evidence.inherited_from, None);
    }

    #[test]
    fn mostly_arabic_decides_not_the_first_letter() {
        // Opens with a Latin acronym, but is an Arabic sentence. Judged by its
        // words it reads right-to-left, so an explicit LTR on it is a finding;
        // judged by the first strong letter it would pass.
        let found = DirectionMismatch.check(&unit(
            "GPS يعتمد عليه النظام في تتبّع الشحنات",
            Resolved::Explicit(Direction::Ltr),
        ));
        assert_eq!(found.len(), 1, "{found:#?}");
    }
}

/// Text whose words do not settle which way it reads (ADR 0013).
#[cfg(test)]
mod open_reading_tests {
    use super::*;
    use crate::rules::Engine;
    use crate::text::Properties;

    /// Likelier left to right, and likelier right to left.
    const LEANS_LTR: [&str; 2] = [
        "Microsoft Teams للاجتماعات",
        "Prepared by إدارة الاستراتيجية والتميز المؤسسي",
    ];
    const LEANS_RTL: [&str; 3] = [
        "دليل Visual Studio Code",
        "شغّل docker compose up",
        "label: عنوان الصفحة الرئيسية",
    ];
    const CODE: &str = "    A->>B: طلب المصادقة من الخادم";
    const TOOLS: &str = "Tool\nالاستخدام\nMicrosoft Teams\nالاجتماعات\nSharePoint\nالمستندات";

    fn unit(text: &str, direction: Resolved<Direction>) -> TextUnit {
        TextUnit::new("u1", text).with_props(Properties {
            direction,
            ..Default::default()
        })
    }

    fn direction_findings(unit: &TextUnit) -> Vec<Diagnostic> {
        [DirectionMismatch.check(unit), DirectionUnset.check(unit)].concat()
    }

    #[test]
    fn a_direction_somebody_gave_it_stands() {
        for text in LEANS_LTR.iter().chain(&LEANS_RTL) {
            for stated in [
                Resolved::Explicit(Direction::Rtl),
                Resolved::Explicit(Direction::Ltr),
                inherited(Direction::Rtl),
            ] {
                let u = unit(text, stated);
                assert!(direction_findings(&u).is_empty(), "{u:#?}");
            }
        }
    }

    #[test]
    fn with_none_it_is_a_warning_and_the_repair_is_the_likelier_one() {
        let cases = LEANS_LTR
            .iter()
            .map(|text| (text, Direction::Ltr))
            .chain(LEANS_RTL.iter().map(|text| (text, Direction::Rtl)));
        for (text, likelier) in cases {
            let u = unit(text, Resolved::Unset);
            let found = direction_findings(&u);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].rule.0, "direction-unset");
            assert_eq!(found[0].severity, Severity::Warning);
            assert!(found[0].message.contains("do not settle"), "{found:#?}");
            // Only a person can settle it, and not without the text.
            assert_eq!(found[0].evidence.logical.as_deref(), Some(*text));
            assert_eq!(DirectionUnset.fix(&u), Some(Fix::SetDirection(likelier)));
            // And the repair is the end of it.
            assert!(direction_findings(&unit(text, Resolved::Explicit(likelier))).is_empty());
        }
    }

    #[test]
    fn it_is_no_error_where_a_renderer_would_guess_the_other_way() {
        // An invisible mark in front decides what auto-detection makes of the
        // text and changes nothing about how its words read.
        let text = format!("\u{200E}{}", LEANS_RTL[1]);
        assert_eq!(bidi::auto_direction(&text), Direction::Ltr);
        let found = direction_findings(&unit(&text, Resolved::Unset));
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].rule.0, "direction-unset");
        assert_eq!(found[0].severity, Severity::Warning);
    }

    #[test]
    fn a_templates_left_to_right_is_not_somebody_deciding() {
        // Every template ships with one (ADR 0007), so text likelier to be
        // Arabic is reported under it as it always was.
        for text in LEANS_RTL {
            let u = unit(text, inherited(Direction::Ltr));
            let found = direction_findings(&u);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].severity, Severity::Warning);
            assert!(found[0].message.contains("likelier"), "{found:#?}");
            assert!(found[0].evidence.inherited_from.is_some());
            assert_eq!(
                DirectionUnset.fix(&u),
                Some(Fix::SetDirection(Direction::Rtl))
            );
        }
        for text in LEANS_LTR {
            let u = unit(text, inherited(Direction::Ltr));
            assert!(direction_findings(&u).is_empty(), "{u:#?}");
        }
    }

    #[test]
    fn a_line_of_code_declared_right_to_left_is_an_error() {
        // Not open: the indent settles it, however long the label is.
        let u = unit(CODE, Resolved::Explicit(Direction::Rtl));
        let found = direction_findings(&u);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].severity, Severity::Error);
        assert_eq!(
            DirectionMismatch.fix(&u),
            Some(Fix::SetDirection(Direction::Ltr))
        );
        assert!(direction_findings(&unit(CODE, Resolved::Explicit(Direction::Ltr))).is_empty());
    }

    #[test]
    fn the_alignment_rules_take_the_direction_it_was_given() {
        let rule = AlignmentEnd { align: false };
        let mut u = unit(LEANS_LTR[0], Resolved::Explicit(Direction::Rtl));
        u.props.alignment = Resolved::Explicit(Alignment::End);
        // On the left, as any right-to-left text there is.
        assert_eq!(rule.check(&u).len(), 1);
        // On the right, where right-aligned English is.
        u.props.direction = Resolved::Explicit(Direction::Ltr);
        assert!(rule.check(&u).is_empty());
    }

    #[test]
    fn a_table_keeps_the_column_order_it_has() {
        let table = |direction| unit(TOOLS, direction).with_kind(UnitKind::Table);
        for direction in [
            Resolved::Explicit(Direction::Rtl),
            Resolved::Explicit(Direction::Ltr),
            inherited(Direction::Rtl),
            inherited(Direction::Ltr),
            // Left to right is what this one gets, and it opens on a Latin
            // heading. Turning it round would be a guess.
            Resolved::Unset,
        ] {
            let report = Engine::with_default_rules().audit(&[table(direction)]);
            assert!(report.diagnostics.is_empty(), "{report:#?}");
        }

        // Boxes turned round on top of a stated direction cancel it, whatever
        // is in them. With none stated, nothing says they are meant to run
        // right to left.
        let mut boxes = table(Resolved::Explicit(Direction::Rtl));
        boxes.props.reversed = Some(Origin::new("page.html", "style@flex-direction"));
        assert_eq!(OrderReversed.check(&boxes).len(), 1);
        boxes.props.direction = Resolved::Unset;
        assert!(OrderReversed.check(&boxes).is_empty());
    }
}

#[cfg(test)]
mod alignment_end_tests {
    use super::*;
    use crate::rules::{Engine, RepairOptions};
    use crate::text::Properties;

    const ARABIC: &str = "ارتفع الأداء في الربع الرابع";
    /// Opens with a Latin acronym, so its auto-detected direction is the wrong
    /// one and `direction-mismatch` reports it where `direction-unset` would.
    const ACRONYM_FIRST: &str = "GPS يعتمد عليه النظام في تتبّع الشحنات";
    const ENGLISH: &str = "Performance rose in the fourth quarter";
    /// Reads left to right, with enough Arabic in it to be judged at all.
    const ENGLISH_WITH_ARABIC: &str = "Revenue for قطاع الطاقة rose in the fourth quarter";
    /// The same, opening on the Arabic: auto-detection gets this one wrong too.
    const ARABIC_FIRST: &str = "قطاع الطاقة revenue rose in the fourth quarter";

    fn unit(
        text: &str,
        direction: Resolved<Direction>,
        alignment: Resolved<Alignment>,
    ) -> TextUnit {
        TextUnit::new("u1", text).with_props(Properties {
            direction,
            alignment,
            ..Default::default()
        })
    }

    fn end(direction: Resolved<Direction>) -> TextUnit {
        unit(ARABIC, direction, Resolved::Explicit(Alignment::End))
    }

    fn already_rtl() -> [Resolved<Direction>; 2] {
        [
            Resolved::Explicit(Direction::Rtl),
            inherited(Direction::Rtl),
        ]
    }

    fn not_yet_rtl() -> [Resolved<Direction>; 3] {
        [
            Resolved::Unset,
            inherited(Direction::Ltr),
            Resolved::Explicit(Direction::Ltr),
        ]
    }

    /// Text beside every direction that is not the one it reads.
    fn running_the_wrong_way() -> Vec<(&'static str, Resolved<Direction>)> {
        let mut found = Vec::new();
        for text in [ARABIC, ACRONYM_FIRST] {
            found.extend(not_yet_rtl().map(|direction| (text, direction)));
        }
        for text in [ENGLISH_WITH_ARABIC, ARABIC_FIRST] {
            found.extend(already_rtl().map(|direction| (text, direction)));
        }
        found
    }

    /// What the default engine would do to one unit, unasked.
    fn unasked(unit: &TextUnit) -> Vec<Fix> {
        Engine::with_default_rules()
            .plan(std::slice::from_ref(unit))
            .into_iter()
            .map(|repair| repair.fix)
            .collect()
    }

    /// The unit as those repairs leave it.
    fn repaired(unit: &TextUnit) -> TextUnit {
        let mut repaired = unit.clone();
        for fix in unasked(unit) {
            match fix {
                Fix::SetDirection(to) => repaired.props.direction = Resolved::Explicit(to),
                Fix::SetAlignment(to) => repaired.props.alignment = Resolved::Explicit(to),
                _ => {}
            }
        }
        repaired
    }

    /// The side of the page a unit is laid out on, where nothing declared means
    /// left to right and the start edge. `None` where it favours neither.
    fn side(unit: &TextUnit) -> Option<Alignment> {
        let rtl = unit.props.direction.effective() == Some(&Direction::Rtl);
        match unit
            .props
            .alignment
            .effective()
            .unwrap_or(&Alignment::Start)
        {
            Alignment::Start if rtl => Some(Alignment::Right),
            Alignment::Start => Some(Alignment::Left),
            Alignment::End if rtl => Some(Alignment::Left),
            Alignment::End => Some(Alignment::Right),
            Alignment::Left => Some(Alignment::Left),
            Alignment::Right => Some(Alignment::Right),
            Alignment::Center | Alignment::Justify | Alignment::Distributed => None,
        }
    }

    #[test]
    fn right_to_left_text_at_its_end_edge_is_a_warning_whatever_is_declared() {
        for direction in already_rtl().into_iter().chain(not_yet_rtl()) {
            let found = AlignmentEnd { align: false }.check(&end(direction.clone()));
            assert_eq!(found.len(), 1, "{direction:?}: {found:#?}");
            assert_eq!(found[0].severity, Severity::Warning);
            assert!(found[0].fixable, "{direction:?}");
            assert_eq!(found[0].evidence.logical.as_deref(), Some(ARABIC));
            // Written on the paragraph, so there is no other part to name.
            assert_eq!(found[0].evidence.inherited_from, None);
        }
    }

    #[test]
    fn the_text_is_said_to_be_on_the_left_only_where_it_is() {
        for direction in already_rtl() {
            let found = AlignmentEnd { align: false }.check(&end(direction.clone()));
            assert!(
                found[0].message.contains("which is the left one"),
                "{direction:?}: {found:#?}"
            );
        }
        // A left-to-right paragraph has its end edge on the right, which is
        // where this text sits until the direction is corrected.
        for direction in not_yet_rtl() {
            let found = AlignmentEnd { align: false }.check(&end(direction.clone()));
            assert!(
                found[0]
                    .message
                    .contains("once its direction is declared correctly"),
                "{direction:?}: {found:#?}"
            );
        }
    }

    #[test]
    fn moving_text_that_already_runs_right_to_left_is_the_callers_decision() {
        // The stored value for a signature placed on the left on purpose and
        // for a generator's mistake is the same one, so an unasked repair would
        // move both.
        for direction in already_rtl() {
            let u = end(direction);
            assert_eq!(AlignmentEnd { align: false }.fix(&u), None, "{u:#?}");
            assert_eq!(
                AlignmentEnd { align: true }.fix(&u),
                Some(Fix::SetAlignment(Alignment::Start)),
                "{u:#?}"
            );
        }
    }

    #[test]
    fn correcting_the_direction_never_carries_the_text_to_the_other_edge() {
        // The end edge changes sides with the direction, so writing a direction
        // and nothing else over one moves the text: Arabic from the right to the
        // left, and a mostly English sentence from the left to the right. That
        // is this tool creating the defect it reports. So the start edge is
        // written with it, whether the paragraph said `End` itself or got it
        // from a style.
        for (text, direction) in running_the_wrong_way() {
            for alignment in [
                Resolved::Explicit(Alignment::End),
                inherited(Alignment::End),
            ] {
                let u = unit(text, direction.clone(), alignment);
                let fixes = unasked(&u);
                let reads = reading::of_text(text).direction;
                assert!(
                    fixes.contains(&Fix::SetDirection(reads)),
                    "{u:#?}\n{fixes:?}"
                );
                assert!(
                    fixes.contains(&Fix::SetAlignment(Alignment::Start)),
                    "{u:#?}\n{fixes:?}"
                );
                assert_eq!(side(&repaired(&u)), side(&u), "{u:#?}");
            }
        }
    }

    #[test]
    fn no_unasked_repair_moves_text_off_the_edge_its_reader_starts_from() {
        // The same claim with nothing left out: every direction and every
        // alignment, stated and inherited, under text that reads each way.
        let directions = || already_rtl().into_iter().chain(not_yet_rtl());
        let alignments = || {
            [
                Alignment::Start,
                Alignment::End,
                Alignment::Left,
                Alignment::Right,
                Alignment::Center,
                Alignment::Justify,
                Alignment::Distributed,
            ]
            .into_iter()
            .flat_map(|a| [Resolved::Explicit(a), inherited(a)])
            .chain([Resolved::Unset])
        };
        for text in [ARABIC, ACRONYM_FIRST, ENGLISH_WITH_ARABIC, ARABIC_FIRST] {
            let start = match reading::of_text(text).direction {
                Direction::Rtl => Alignment::Right,
                Direction::Ltr => Alignment::Left,
            };
            for direction in directions() {
                for alignment in alignments() {
                    let u = unit(text, direction.clone(), alignment);
                    if side(&u) == Some(start) {
                        assert_eq!(side(&repaired(&u)), Some(start), "{u:#?}");
                    }
                }
            }
        }
    }

    #[test]
    fn no_other_alignment_is_written_unasked() {
        // The other half of the property above: an alignment goes along with a
        // direction only where the direction would otherwise move the text. A
        // hard left is not in the list because `alignment-incoherent` repairs
        // it whether or not the direction changes.
        for text in [ARABIC, ENGLISH_WITH_ARABIC] {
            for direction in already_rtl().into_iter().chain(not_yet_rtl()) {
                for alignment in [
                    Resolved::Unset,
                    Resolved::Explicit(Alignment::Start),
                    Resolved::Explicit(Alignment::Right),
                    Resolved::Explicit(Alignment::Center),
                    Resolved::Explicit(Alignment::Justify),
                    inherited(Alignment::Left),
                    inherited(Alignment::Center),
                ] {
                    let u = unit(text, direction.clone(), alignment);
                    let fixes = unasked(&u);
                    assert!(
                        !fixes.iter().any(|f| matches!(f, Fix::SetAlignment(_))),
                        "{u:#?}\n{fixes:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_other_alignment_is_another_rules_finding_or_none() {
        for alignment in [
            Resolved::Unset,
            Resolved::Explicit(Alignment::Start),
            Resolved::Explicit(Alignment::Left), // alignment-incoherent's
            Resolved::Explicit(Alignment::Right),
            Resolved::Explicit(Alignment::Center),
            Resolved::Explicit(Alignment::Justify),
            Resolved::Explicit(Alignment::Distributed),
            inherited(Alignment::End), // alignment-unset's
        ] {
            let u = unit(ARABIC, Resolved::Explicit(Direction::Rtl), alignment);
            assert!(AlignmentEnd { align: true }.check(&u).is_empty(), "{u:#?}");
        }
        // And no unit is ever reported by both of them.
        let both = end(Resolved::Explicit(Direction::Rtl));
        assert!(AlignmentIncoherent.check(&both).is_empty());
    }

    #[test]
    fn left_to_right_text_at_its_end_edge_is_where_somebody_put_it() {
        // Right-aligned English is a design. So is English with an Arabic name
        // in it: mostly left-to-right is what decides.
        for text in [ENGLISH, ENGLISH_WITH_ARABIC] {
            for direction in not_yet_rtl() {
                let u = unit(text, direction, Resolved::Explicit(Alignment::End));
                assert!(AlignmentEnd { align: true }.check(&u).is_empty(), "{u:#?}");
            }
        }
        // And text with no Arabic in it is not judged whatever it declares.
        let u = unit(
            ENGLISH,
            Resolved::Explicit(Direction::Rtl),
            Resolved::Explicit(Alignment::End),
        );
        assert!(AlignmentEnd { align: true }.check(&u).is_empty(), "{u:#?}");
    }

    /// A cell of a table whose Arabic is all laid out at `edge`.
    fn cell(
        text: &str,
        direction: Resolved<Direction>,
        alignment: Resolved<Alignment>,
        edge: Option<Alignment>,
    ) -> TextUnit {
        unit(text, direction, alignment).with_table_edge(edge)
    }

    /// Cells a right-to-left table holds beside its Arabic.
    const NO_ARABIC: [&str; 4] = ["30%", "/ 100", "—", "Net Margin"];

    #[test]
    fn a_cell_with_no_arabic_is_reported_where_it_stands_with_the_arabic() {
        for text in NO_ARABIC {
            for direction in already_rtl() {
                let u = cell(
                    text,
                    direction,
                    Resolved::Explicit(Alignment::End),
                    Some(Alignment::End),
                );
                let found = AlignmentEnd { align: false }.check(&u);
                assert_eq!(found.len(), 1, "{u:#?}");
                assert_eq!(found[0].severity, Severity::Warning);
                assert!(found[0].fixable);
                assert_eq!(found[0].evidence.logical.as_deref(), Some(text));
                // Moved with the Arabic and on the same terms: only when the
                // caller asks.
                assert!(unasked(&u).is_empty(), "{u:#?}");
                assert_eq!(
                    AlignmentEnd { align: true }.fix(&u),
                    Some(Fix::SetAlignment(Alignment::Start))
                );
            }
        }
    }

    #[test]
    fn a_cell_with_no_text_lined_up_the_same_way_is_a_note() {
        for text in ["", " "] {
            let u = cell(
                text,
                Resolved::Explicit(Direction::Rtl),
                Resolved::Explicit(Alignment::End),
                Some(Alignment::End),
            );
            let found = AlignmentEnd { align: true }.check(&u);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].severity, Severity::Note);
            assert!(found[0].fixable);
            assert_eq!(found[0].evidence.logical, None, "there is nothing to show");
        }
    }

    #[test]
    fn a_cell_with_no_arabic_is_left_alone_everywhere_else() {
        let rtl = || Resolved::Explicit(Direction::Rtl);
        let end = || Resolved::Explicit(Alignment::End);
        for text in NO_ARABIC.into_iter().chain([""]) {
            for u in [
                // The Arabic is on the right, or split, or there is none: the
                // numbers are on the left because somebody wanted them there.
                cell(text, rtl(), end(), Some(Alignment::Start)),
                cell(text, rtl(), end(), None),
                // Already where the Arabic is going.
                cell(
                    text,
                    Resolved::Explicit(Direction::Ltr),
                    end(),
                    Some(Alignment::End),
                ),
                cell(text, Resolved::Unset, end(), Some(Alignment::End)),
                // A hard left says left and means it, and the others favour
                // neither edge or the right one.
                cell(
                    text,
                    rtl(),
                    Resolved::Explicit(Alignment::Left),
                    Some(Alignment::End),
                ),
                cell(
                    text,
                    rtl(),
                    Resolved::Explicit(Alignment::Center),
                    Some(Alignment::End),
                ),
                cell(
                    text,
                    rtl(),
                    Resolved::Explicit(Alignment::Start),
                    Some(Alignment::End),
                ),
                cell(text, rtl(), Resolved::Unset, Some(Alignment::End)),
            ] {
                let engine = Engine::with_options(&RepairOptions {
                    align: true,
                    ..Default::default()
                });
                let found = engine.audit(std::slice::from_ref(&u)).diagnostics;
                assert!(found.is_empty(), "{u:#?}\n{found:#?}");
            }
        }
    }

    #[test]
    fn a_cell_that_inherits_the_edge_is_a_note_naming_the_style() {
        for text in NO_ARABIC.into_iter().chain([""]) {
            let u = cell(
                text,
                Resolved::Explicit(Direction::Rtl),
                inherited(Alignment::End),
                Some(Alignment::End),
            );
            assert!(AlignmentEnd { align: true }.check(&u).is_empty());
            let found = AlignmentUnset { align: true }.check(&u);
            assert_eq!(found.len(), 1, "{u:#?}");
            assert_eq!(found[0].severity, Severity::Note);
            assert!(found[0].evidence.inherited_from.is_some(), "{found:#?}");
            assert_eq!(
                AlignmentUnset { align: true }.fix(&u),
                Some(Fix::SetAlignment(Alignment::Start))
            );
            assert!(unasked(&u).is_empty(), "{u:#?}");
        }
    }

    #[test]
    fn left_to_right_text_is_reported_where_correcting_its_direction_would_move_it() {
        // Declared right to left, so its end edge is the left one: where it
        // belongs, until the direction is corrected and that edge becomes the
        // right. The finding names the side it would end up on.
        for direction in already_rtl() {
            let u = unit(
                ENGLISH_WITH_ARABIC,
                direction.clone(),
                Resolved::Explicit(Alignment::End),
            );
            let found = AlignmentEnd { align: false }.check(&u);
            assert_eq!(found.len(), 1, "{direction:?}: {found:#?}");
            assert_eq!(found[0].severity, Severity::Warning);
            assert!(
                found[0].message.contains("that is the right edge"),
                "{found:#?}"
            );

            let u = unit(ENGLISH_WITH_ARABIC, direction, inherited(Alignment::End));
            let found = AlignmentUnset { align: false }.check(&u);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].severity, Severity::Note);
            assert!(found[0].fixable, "{found:#?}");
            assert!(found[0].message.contains("is the right one"), "{found:#?}");
            assert!(found[0].evidence.inherited_from.is_some(), "{found:#?}");
        }
    }

    #[test]
    fn the_repaired_paragraph_is_not_reported_again() {
        let engine = Engine::with_options(&RepairOptions {
            align: true,
            ..Default::default()
        });
        let repaired = unit(
            ARABIC,
            Resolved::Explicit(Direction::Rtl),
            Resolved::Explicit(Alignment::Start),
        );
        let rules: Vec<_> = engine
            .audit(&[repaired])
            .diagnostics
            .iter()
            .map(|d| d.rule.0)
            .collect();
        // The unit carries no language tag and nothing here is about one.
        assert_eq!(rules, ["language-missing"]);
    }
}

#[cfg(test)]
mod alignment_unset_tests {
    use super::*;
    use crate::text::Properties;

    fn unit(text: &str, alignment: Resolved<Alignment>) -> TextUnit {
        TextUnit::new("u1", text).with_props(Properties {
            alignment,
            ..Default::default()
        })
    }

    #[test]
    fn rtl_text_with_no_alignment_is_a_note_and_not_repaired_unless_asked() {
        let u = unit("التقرير الفصلي", Resolved::Unset);
        let rule = AlignmentUnset { align: false };
        let found = rule.check(&u);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].severity, Severity::Note);
        assert!(!found[0].fixable);
        assert_eq!(rule.fix(&u), None);

        let rule = AlignmentUnset { align: true };
        let found = rule.check(&u);
        assert!(found[0].fixable);
        assert_eq!(rule.fix(&u), Some(Fix::SetAlignment(Alignment::Start)));
    }

    #[test]
    fn an_alignment_the_author_wrote_is_not_this_finding() {
        let rule = AlignmentUnset { align: true };
        for alignment in [
            Resolved::Explicit(Alignment::Center),
            Resolved::Explicit(Alignment::Left), // alignment-incoherent's
            Resolved::Explicit(Alignment::End),  // alignment-end's
        ] {
            assert!(
                rule.check(&unit("التقرير الفصلي", alignment.clone()))
                    .is_empty(),
                "{alignment:?}"
            );
        }
    }

    #[test]
    fn an_inherited_alignment_that_reads_correctly_is_silent() {
        // ADR 0007 §4. A layout that centres or right-aligns has made a
        // decision that reads correctly right-to-left, and silencing it is
        // what retires ADR 0006's cost note about `--align` pushing a centred
        // title to the right edge.
        let rule = AlignmentUnset { align: true };
        for alignment in [
            Alignment::Center,
            Alignment::Right,
            Alignment::Start,
            Alignment::Justify,
        ] {
            assert!(
                rule.check(&unit("التقرير الفصلي", inherited(alignment)))
                    .is_empty(),
                "{alignment:?}"
            );
        }
    }

    #[test]
    fn an_inherited_left_alignment_is_reported_and_names_its_source() {
        // An English template's untouched `algn="l"` under Arabic puts the
        // text on the edge a reader does not start from. Same note severity
        // as an absent alignment (ADR 0007 §3), and the part is named so the
        // claim can be checked without opening the application.
        let rule = AlignmentUnset { align: true };
        let u = unit("التقرير الفصلي", inherited(Alignment::Left));
        let found = rule.check(&u);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].severity, Severity::Note);
        assert_eq!(
            found[0].evidence.inherited_from.as_deref(),
            Some("ppt/slideMasters/slideMaster1.xml bodyStyle/lvl1pPr")
        );
        assert_eq!(rule.fix(&u), Some(Fix::SetAlignment(Alignment::Start)));

        // Still a note, and still not repaired unless the caller asks.
        let found = AlignmentUnset { align: false }.check(&u);
        assert!(!found[0].fixable);
    }

    #[test]
    fn an_inherited_end_alignment_is_the_same_left_edge_and_is_reported_like_it() {
        // A named style stating the end edge leaves every Arabic paragraph
        // under it on the left. Being direction-relative does not make it a
        // design that reads correctly.
        let u = TextUnit::new("u1", "التقرير الفصلي").with_props(Properties {
            direction: Resolved::Explicit(Direction::Rtl),
            alignment: inherited(Alignment::End),
            ..Default::default()
        });
        for align in [false, true] {
            let rule = AlignmentUnset { align };
            let found = rule.check(&u);
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].severity, Severity::Note);
            assert!(found[0].message.contains("the end edge"), "{found:#?}");
            assert_eq!(
                found[0].evidence.inherited_from.as_deref(),
                Some("ppt/slideMasters/slideMaster1.xml bodyStyle/lvl1pPr")
            );
            // It already runs right to left, so where it sits may be a design
            // and moving it waits to be asked for.
            assert_eq!(found[0].fixable, align);
            assert_eq!(
                rule.fix(&u),
                align.then_some(Fix::SetAlignment(Alignment::Start))
            );
        }
    }

    #[test]
    fn text_that_reads_left_to_right_is_left_alone() {
        let rule = AlignmentUnset { align: true };
        assert!(
            rule.check(&unit(
                "Q4 results for قطاع الطاقة were strong",
                Resolved::Unset
            ))
            .is_empty()
        );
        assert!(
            rule.check(&unit("Quarterly report", Resolved::Unset))
                .is_empty()
        );
        // Mostly Arabic, though it opens with an acronym: reported.
        assert_eq!(
            rule.check(&unit(
                "GPS يعتمد عليه النظام في تتبّع الشحنات",
                Resolved::Unset
            ))
            .len(),
            1
        );
    }
}

#[cfg(test)]
mod alignment_fix_tests {
    use super::*;
    use crate::text::Properties;

    fn rtl_unit_aligned_left() -> TextUnit {
        TextUnit::new("u1", "ارتفع الأداء بنسبة 25%").with_props(Properties {
            alignment: Resolved::Explicit(Alignment::Left),
            ..Default::default()
        })
    }

    #[test]
    fn left_aligned_rtl_text_is_reported() {
        let found = AlignmentIncoherent.check(&rtl_unit_aligned_left());
        assert_eq!(found.len(), 1, "{found:#?}");
    }

    #[test]
    fn the_proposed_alignment_would_not_be_reported_again() {
        // The property that matters: applying the fix must clear the finding.
        // `End` would clear this rule while leaving the text on the left edge
        // it reports, so this asserts the reading direction, not merely that
        // some non-Left value was chosen.
        let Some(Fix::SetAlignment(proposed)) = AlignmentIncoherent.fix(&rtl_unit_aligned_left())
        else {
            panic!("expected an alignment fix");
        };
        assert_eq!(
            proposed,
            Alignment::Start,
            "the fix must align to the side RTL reading begins on — the right"
        );

        let repaired = TextUnit::new("u1", "ارتفع الأداء بنسبة 25%").with_props(Properties {
            alignment: Resolved::Explicit(proposed),
            ..Default::default()
        });
        assert!(
            AlignmentIncoherent.check(&repaired).is_empty(),
            "the repaired paragraph is still reported"
        );
    }
}
