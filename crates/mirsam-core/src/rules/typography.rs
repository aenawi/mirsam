//! Rules about language metadata, fonts and list formatting.

use super::Rule;
use crate::diagnostic::{Diagnostic, Evidence, RuleId, Severity};
use crate::fix::{ComplexFormat, Fix};
use crate::script;
use crate::text::{Bullet, ComplexRun, FontSize, Origin, Paired, SpanBidi, TextUnit};

/// Default locale used when repairing missing language metadata.
pub const DEFAULT_LOCALE: &str = "ar-AE";

/// Whether a BCP-47 tag names Arabic: `ar`, `ar-SA`, `ar-Arab-AE`, …
///
/// The primary subtag alone decides. `arn` (Mapudungun) is not Arabic, and a
/// tag such as `arabic` is not a tag at all.
pub fn is_arabic_tag(tag: &str) -> bool {
    matches!(
        tag.as_bytes(),
        [b'a' | b'A', b'r' | b'R'] | [b'a' | b'A', b'r' | b'R', b'-', ..]
    )
}

/// Arabic text without an Arabic BCP-47 language tag.
///
/// Missing language metadata degrades spell-check, hyphenation, screen-reader
/// pronunciation and font fallback — invisible in a screenshot, real for users.
pub struct LanguageMissing {
    /// The tag a repair writes. Which Arabic locale the author meant is not
    /// something the text can prove, so it is a preference, not a finding.
    pub locale: String,
}

impl Default for LanguageMissing {
    fn default() -> Self {
        Self {
            locale: DEFAULT_LOCALE.to_string(),
        }
    }
}

impl Rule for LanguageMissing {
    fn id(&self) -> RuleId {
        RuleId("language-missing")
    }

    fn description(&self) -> &'static str {
        "Arabic text carries no Arabic language tag"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        if !script::has_arabic(&unit.text) {
            return Vec::new();
        }
        let tagged = unit
            .props
            .language
            .effective()
            .is_some_and(|tag| is_arabic_tag(tag));
        if tagged {
            return Vec::new();
        }

        let found = unit
            .props
            .language
            .effective()
            .map_or("none", String::as_str);
        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                format!("Arabic text tagged as {found}; expected an ar-* language tag"),
            )
            .fixable(),
        ]
    }

    fn fix(&self, _unit: &TextUnit) -> Option<Fix> {
        Some(Fix::SetLanguage(self.locale.clone()))
    }
}

/// A Latin font is chosen but the complex-script slot is empty.
///
/// The Arabic then renders in whatever the application substitutes, which is
/// the most common cause of "it looked fine on my machine".
#[derive(Default)]
pub struct ComplexFontMissing {
    /// The typeface a repair writes into the empty slot. `None` — the default
    /// — reports the finding without proposing a fix: choosing a typeface is
    /// an authoring decision, and `repair --font` is where it is made.
    pub typeface: Option<String>,
}

impl Rule for ComplexFontMissing {
    fn id(&self) -> RuleId {
        RuleId("complex-font-missing")
    }

    fn description(&self) -> &'static str {
        "A Latin font is specified but the Arabic complex-script font slot is empty"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        if !script::has_arabic(&unit.text) {
            return Vec::new();
        }
        if unit.props.latin_font.effective().is_none() {
            return Vec::new();
        }
        if unit.props.complex_font.effective().is_some() {
            return Vec::new();
        }

        let diagnostic = Diagnostic::new(
            self.id(),
            Severity::Warning,
            &unit.id,
            &unit.location,
            "Latin font specified without a complex-script font; Arabic will be substituted",
        );
        // Fixable only once a typeface has been chosen. Without one, no
        // mechanical repair exists, and saying otherwise would be a lie.
        vec![if self.typeface.is_some() {
            diagnostic.fixable()
        } else {
            diagnostic
        }]
    }

    fn fix(&self, _unit: &TextUnit) -> Option<Fix> {
        self.typeface.clone().map(Fix::SetComplexFont)
    }
}

/// A size, bold or italic stated for Latin text only, on a run that is drawn
/// with its complex-script formatting.
///
/// Word keeps the two apart: `w:sz` beside `w:szCs`, `w:b` beside `w:bCs`. Which
/// half a run uses is decided by how the run is marked and not by its letters,
/// so on a run marked right to left a size stated in the Latin half is a size
/// nothing is drawn at. The heading its author made 16-point bold comes out at
/// whatever the style above it says about complex scripts, which is usually the
/// body text's size.
///
/// What separates the defect from a choice is whether the run says anything
/// about the half that is used. A run that states both halves and gives them
/// different values is somebody setting Arabic larger than the Latin beside it,
/// and is left alone. A run that states only the half with no effect has asked
/// for something and not been given it. Where the two come to the same thing, by
/// way of a style, nothing is lost and nothing is reported.
///
/// A warning: the text is legible, and it does not look the way the document
/// says it does.
///
/// The repair needs no option. Other repairs wait for the caller because the
/// document does not say which font, or which side of the page. Here it does
/// say, in the run's own words, and the repair writes the same value into the
/// half that is used.
pub struct ComplexFormatMissing;

/// What a run states for Latin text and does not get, or `None` where it states
/// nothing, gets it, or says something else about the half that is drawn.
///
/// `otherwise` is what the text gets where no source supplies a value.
fn unmet<T: Copy + PartialEq>(pair: &Paired<T>, otherwise: Option<T>) -> Option<T> {
    let stated = pair.latin?;
    let drawn = pair.complex.effective().copied().or(otherwise);
    (!pair.complex.is_explicit() && drawn != Some(stated)).then_some(stated)
}

/// The formatting a run is missing, or `None` where it is missing none.
fn missing_format(run: &ComplexRun) -> Option<ComplexFormat> {
    let format = ComplexFormat {
        offset: run.offset,
        len: run.len,
        // No size stated anywhere leaves the choice to the application, which
        // is not what the run asked for whatever it turns out to be.
        size: unmet(&run.size, None),
        bold: unmet(&run.bold, Some(false)),
        italic: unmet(&run.italic, Some(false)),
    };
    (format.size.is_some() || format.bold.is_some() || format.italic.is_some()).then_some(format)
}

/// Where the value a run gets instead of the one it states comes from, for the
/// first property it is missing that has an answer.
fn supplied_by<'a>(run: &'a ComplexRun, missing: &ComplexFormat) -> Option<&'a Origin> {
    let size = missing.size.and(run.size.complex.origin());
    let bold = missing.bold.and(run.bold.complex.origin());
    let italic = missing.italic.and(run.italic.complex.origin());
    size.or(bold).or(italic)
}

/// One line for each property a run is missing: what it states, what it is
/// drawn as instead, and the bytes of the text it is about.
fn describe(run: &ComplexRun, missing: &ComplexFormat) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(stated) = missing.size {
        let drawn = run.size.complex.effective().map_or(
            "the application's own size".to_string(),
            FontSize::to_string,
        );
        lines.push(format!("{stated} drawn at {drawn}"));
    }
    for (stated, on, off) in [
        (missing.bold, "bold", "regular"),
        (missing.italic, "italic", "upright"),
    ] {
        match stated {
            Some(true) => lines.push(format!("{on} drawn {off}")),
            Some(false) => lines.push(format!("{off} drawn {on}")),
            None => {}
        }
    }
    lines
        .into_iter()
        .map(|line| format!("{line} @{}..{}", run.offset, run.range().end()))
        .collect()
}

impl Rule for ComplexFormatMissing {
    fn id(&self) -> RuleId {
        RuleId("complex-format-missing")
    }

    fn description(&self) -> &'static str {
        "A size, bold or italic is stated for Latin text only, on a run drawn as complex script"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        // Arabic, or anything at all the document itself marks as right-to-left
        // text: a run of digits beside the Arabic is drawn with the same half
        // and comes out a different size from it. Other complex scripts are not
        // this tool's business.
        let marked = unit
            .spans
            .iter()
            .any(|span| span.bidi == SpanBidi::RightToLeft);
        if !script::has_arabic(&unit.text) && !marked {
            return Vec::new();
        }
        let (runs, missing): (Vec<&ComplexRun>, Vec<ComplexFormat>) = unit
            .complex_runs
            .iter()
            .filter_map(|run| Some((run, missing_format(run)?)))
            .unzip();
        if missing.is_empty() {
            return Vec::new();
        }
        let each = || runs.iter().copied().zip(&missing);

        vec![
            Diagnostic::new(
                self.id(),
                Severity::Warning,
                &unit.id,
                &unit.location,
                format!(
                    "this text is drawn with its complex-script formatting and states its {} for \
                     Latin text only, so what it states has no effect",
                    ComplexFormat::properties(&missing)
                ),
            )
            .with_evidence(Evidence {
                logical: Some(unit.text.clone()),
                offenders: each()
                    .flat_map(|(run, format)| describe(run, format))
                    .collect(),
                // What supplies the value it gets instead, which is what a
                // reviewer has to look at to check the claim (invariant 6).
                inherited_from: each()
                    .find_map(|(run, format)| supplied_by(run, format))
                    .map(Origin::to_string),
                ..Default::default()
            })
            .fixable(),
        ]
    }

    fn fix(&self, unit: &TextUnit) -> Option<Fix> {
        let runs: Vec<ComplexFormat> = unit
            .complex_runs
            .iter()
            .filter_map(missing_format)
            .collect();
        (!runs.is_empty()).then_some(Fix::SetComplexFormat(runs))
    }
}

/// A typed bullet glyph standing in for a real list.
#[derive(Default)]
pub struct LiteralBullet {
    /// Whether a repair replaces the glyph with a native list. Off by default:
    /// unlike every other fix this one edits the text itself, not only the
    /// properties around it, so the caller opts in.
    pub convert: bool,
}

/// Marker glyphs commonly typed in place of a native list.
const MARKERS: [char; 5] = ['\u{2022}', '\u{25E6}', '\u{25AA}', '\u{2023}', '\u{2043}'];

fn leading_marker(text: &str) -> Option<char> {
    let trimmed = text.trim_start();
    let marker = trimmed.chars().next()?;
    if !MARKERS.contains(&marker) {
        return None;
    }
    // Require whitespace after the glyph, so a bullet used as real content
    // (a legend key, say) is not mistaken for list formatting.
    trimmed[marker.len_utf8()..]
        .starts_with(char::is_whitespace)
        .then_some(marker)
}

impl Rule for LiteralBullet {
    fn id(&self) -> RuleId {
        RuleId("literal-bullet")
    }

    fn description(&self) -> &'static str {
        "A typed bullet glyph is used instead of the format's native list feature"
    }

    fn check(&self, unit: &TextUnit) -> Vec<Diagnostic> {
        if unit.props.bullet == Bullet::Native {
            return Vec::new();
        }
        let Some(marker) = leading_marker(&unit.text) else {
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
                format!("paragraph begins with a typed {marker:?}; use a native list instead"),
            )
            .fixable(),
        ]
    }

    fn fix(&self, unit: &TextUnit) -> Option<Fix> {
        if !self.convert {
            return None;
        }
        leading_marker(&unit.text).map(|marker| Fix::ConvertLiteralBullet { marker })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Properties, Resolved, Span};

    const HEADING: &str = "ملخص التقرير";

    fn points(points: u32) -> FontSize {
        FontSize::from_half_points(points * 2)
    }

    fn from_defaults<T>(value: T, property: &str) -> Resolved<T> {
        Resolved::Inherited(
            value,
            Origin::new(
                "word/styles.xml",
                format!("docDefaults/rPrDefault/rPr@{property}"),
            ),
        )
    }

    /// One run over the whole of `text`, with nothing stated for either half.
    fn run(text: &str) -> ComplexRun {
        ComplexRun {
            len: text.len(),
            ..Default::default()
        }
    }

    fn unit_of(text: &str, run: ComplexRun) -> TextUnit {
        TextUnit::new("word/document.xml#p1", text).with_complex_runs(vec![run])
    }

    /// 16-point bold, stated for Latin only, over body text of 11 points: a
    /// heading as a generator that does not know about the other half writes it.
    fn heading() -> TextUnit {
        unit_of(
            HEADING,
            ComplexRun {
                size: Paired {
                    latin: Some(points(16)),
                    complex: from_defaults(points(11), "szCs"),
                },
                bold: Paired {
                    latin: Some(true),
                    complex: Resolved::Unset,
                },
                ..run(HEADING)
            },
        )
    }

    #[test]
    fn a_size_stated_for_latin_only_is_reported_with_what_the_text_gets() {
        let found = ComplexFormatMissing.check(&heading());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Warning);
        assert!(found[0].fixable);
        assert!(
            found[0]
                .message
                .contains("states its size and bold for Latin text only"),
            "{found:#?}"
        );
        let len = HEADING.len();
        assert_eq!(
            found[0].evidence.offenders,
            [
                format!("16 pt drawn at 11 pt @0..{len}"),
                format!("bold drawn regular @0..{len}"),
            ]
        );
        assert_eq!(
            found[0].evidence.inherited_from.as_deref(),
            Some("word/styles.xml docDefaults/rPrDefault/rPr@szCs")
        );
    }

    #[test]
    fn the_repair_writes_the_runs_own_values_and_only_the_missing_ones() {
        assert_eq!(
            ComplexFormatMissing.fix(&heading()),
            Some(Fix::SetComplexFormat(vec![ComplexFormat {
                offset: 0,
                len: HEADING.len(),
                size: Some(points(16)),
                bold: Some(true),
                italic: None,
            }]))
        );
    }

    #[test]
    fn a_size_with_nothing_behind_it_is_the_applications_to_choose() {
        let mut unit = heading();
        unit.complex_runs[0].size.complex = Resolved::Unset;
        let found = ComplexFormatMissing.check(&unit);
        assert!(
            found[0].evidence.offenders[0].starts_with("16 pt drawn at the application's own size"),
            "{found:#?}"
        );
        assert_eq!(found[0].evidence.inherited_from, None);
    }

    #[test]
    fn what_the_author_said_about_the_half_that_is_used_is_a_choice() {
        // Arabic set larger than the Latin beside it, and not made bold with
        // it. Both are ordinary Arabic typography, and both were written down.
        let unit = unit_of(
            HEADING,
            ComplexRun {
                size: Paired {
                    latin: Some(points(11)),
                    complex: Resolved::Explicit(points(13)),
                },
                bold: Paired {
                    latin: Some(true),
                    complex: Resolved::Explicit(false),
                },
                ..run(HEADING)
            },
        );
        assert!(ComplexFormatMissing.check(&unit).is_empty());
        assert_eq!(ComplexFormatMissing.fix(&unit), None);
    }

    #[test]
    fn a_value_the_text_gets_anyway_is_not_missing() {
        let unit = unit_of(
            HEADING,
            ComplexRun {
                size: Paired {
                    latin: Some(points(11)),
                    complex: from_defaults(points(11), "szCs"),
                },
                // Not bold, and nothing above it says otherwise.
                bold: Paired {
                    latin: Some(false),
                    complex: Resolved::Unset,
                },
                italic: Paired {
                    latin: Some(true),
                    complex: from_defaults(true, "iCs"),
                },
                ..run(HEADING)
            },
        );
        assert!(ComplexFormatMissing.check(&unit).is_empty());
    }

    #[test]
    fn weight_taken_off_the_latin_only_is_reported_too() {
        // A run under a bold heading style that says it is not bold. The Latin
        // half stops being bold, and the Arabic goes on being it.
        let unit = unit_of(
            HEADING,
            ComplexRun {
                bold: Paired {
                    latin: Some(false),
                    complex: from_defaults(true, "bCs"),
                },
                ..run(HEADING)
            },
        );
        let found = ComplexFormatMissing.check(&unit);
        assert_eq!(
            found[0].evidence.offenders,
            [format!("regular drawn bold @0..{}", HEADING.len())]
        );
    }

    #[test]
    fn a_run_that_states_nothing_for_latin_asked_for_nothing() {
        let unit = unit_of(
            HEADING,
            ComplexRun {
                size: Paired {
                    latin: None,
                    complex: from_defaults(points(11), "szCs"),
                },
                ..run(HEADING)
            },
        );
        assert!(ComplexFormatMissing.check(&unit).is_empty());
        // And a format with no second half has no such run to report.
        assert!(
            ComplexFormatMissing
                .check(&TextUnit::new("u1", HEADING))
                .is_empty()
        );
    }

    #[test]
    fn only_the_runs_at_fault_are_named() {
        let text = "ملخص التقرير ومواعيده";
        let second = text.find("ومواعيده").expect("it is in there");
        let sized = |offset, len, complex| ComplexRun {
            offset,
            len,
            size: Paired {
                latin: Some(points(16)),
                complex,
            },
            ..Default::default()
        };
        let unit = TextUnit::new("u1", text).with_complex_runs(vec![
            sized(0, second, Resolved::Explicit(points(16))),
            sized(second, text.len() - second, Resolved::Unset),
        ]);
        let Some(Fix::SetComplexFormat(runs)) = ComplexFormatMissing.fix(&unit) else {
            panic!("a repair was expected");
        };
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].range().text(text), Some("ومواعيده"));
    }

    #[test]
    fn digits_marked_right_to_left_are_judged_and_other_scripts_are_not() {
        let sized = |text: &str| {
            unit_of(
                text,
                ComplexRun {
                    size: Paired {
                        latin: Some(points(9)),
                        complex: from_defaults(points(11), "szCs"),
                    },
                    ..run(text)
                },
            )
        };
        let marked = |text: &str| {
            sized(text).with_spans(vec![Span::new(
                0,
                text.len(),
                SpanBidi::RightToLeft,
                Origin::new("word/document.xml", "r/rPr@rtl"),
            )])
        };
        assert_eq!(ComplexFormatMissing.check(&marked("30%")).len(), 1);
        // Thai is a complex script as well, and a run of it is marked as one
        // without being marked right to left.
        assert!(ComplexFormatMissing.check(&sized("สวัสดี")).is_empty());
    }

    #[test]
    fn marker_requires_trailing_space() {
        assert_eq!(leading_marker("• بند أول"), Some('\u{2022}'));
        assert_eq!(leading_marker("  • بند"), Some('\u{2022}'));
        // A lone glyph used as content, not as list formatting.
        assert_eq!(leading_marker("•"), None);
        assert_eq!(leading_marker("بند أول"), None);
    }

    #[test]
    fn arabic_tags_are_recognised_by_their_primary_subtag() {
        for tag in ["ar", "AR", "ar-SA", "ar-AE", "ar-Arab-EG", "Ar-sa"] {
            assert!(is_arabic_tag(tag), "{tag} should count as Arabic");
        }
        for tag in ["", "a", "en-US", "arn", "arabic", "fa-IR", "-ar", "ar_SA"] {
            assert!(!is_arabic_tag(tag), "{tag} should not count as Arabic");
        }
    }

    #[test]
    fn a_bullet_is_converted_only_on_request() {
        let unit = TextUnit::new("u1", "• بند أول");
        assert_eq!(LiteralBullet::default().fix(&unit), None);
        assert_eq!(
            LiteralBullet { convert: true }.fix(&unit),
            Some(Fix::ConvertLiteralBullet { marker: '•' })
        );
        // Reported, and reported as fixable, either way.
        assert!(LiteralBullet::default().check(&unit)[0].fixable);
    }

    #[test]
    fn a_complex_font_is_proposed_only_once_chosen() {
        let unit = TextUnit::new("u1", "مرحبا").with_props(Properties {
            latin_font: Resolved::Explicit("Calibri".into()),
            ..Default::default()
        });
        let unchosen = ComplexFontMissing::default();
        assert_eq!(unchosen.fix(&unit), None);
        assert!(!unchosen.check(&unit)[0].fixable);

        let chosen = ComplexFontMissing {
            typeface: Some("Dubai".into()),
        };
        assert_eq!(chosen.fix(&unit), Some(Fix::SetComplexFont("Dubai".into())));
        assert!(chosen.check(&unit)[0].fixable);
    }

    #[test]
    fn the_language_written_is_the_one_configured() {
        let unit = TextUnit::new("u1", "مرحبا");
        assert_eq!(
            LanguageMissing::default().fix(&unit),
            Some(Fix::SetLanguage("ar-AE".into()))
        );
        let rule = LanguageMissing {
            locale: "ar-EG".into(),
        };
        assert_eq!(rule.fix(&unit), Some(Fix::SetLanguage("ar-EG".into())));
        // And the configured tag is one the check accepts, so the repair sticks.
        let repaired = unit.with_props(Properties {
            language: Resolved::Explicit("ar-EG".into()),
            ..Default::default()
        });
        assert!(rule.check(&repaired).is_empty());
    }
}
