//! Declarative repairs.
//!
//! The domain decides *what* must change; an adapter decides *how* to express
//! that in DrawingML, WordprocessingML or CSS. Keeping `Fix` free of format
//! vocabulary is what lets one rule serve every document type.

use crate::text::{Alignment, Direction, FontSize, TextRange, UnitId};
use std::fmt;

/// The complex-script formatting to write on one run, by the byte range the run
/// has in the unit's text. A property that is `None` is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ComplexFormat {
    pub offset: usize,
    pub len: usize,
    pub size: Option<FontSize>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
}

impl ComplexFormat {
    pub fn range(&self) -> TextRange {
        TextRange::new(self.offset, self.len)
    }

    /// The properties `formats` write between them, for a report: `size and
    /// bold`.
    pub(crate) fn properties(formats: &[Self]) -> &'static str {
        let written = |has: fn(&Self) -> bool| formats.iter().any(has);
        match (
            written(|format| format.size.is_some()),
            written(|format| format.bold.is_some()),
            written(|format| format.italic.is_some()),
        ) {
            (true, true, true) => "size, bold and italic",
            (true, true, false) => "size and bold",
            (true, false, true) => "size and italic",
            (true, false, false) => "size",
            (false, true, true) => "bold and italic",
            (false, true, false) => "bold",
            (false, false, true) => "italic",
            (false, false, false) => "formatting",
        }
    }
}

/// One mechanical change to a text unit.
///
/// Serialised adjacently tagged — `{"kind": "set_direction", "value": "rtl"}`
/// — because an internal tag cannot carry a newtype variant whose payload is
/// a string or a list, and `SetDirection` and `RemoveControls` are exactly
/// that. The shape matches [`crate::text::Resolved`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(
    feature = "serde",
    serde(tag = "kind", content = "value", rename_all = "snake_case")
)]
pub enum Fix {
    SetDirection(Direction),
    SetAlignment(Alignment),
    /// BCP-47 tag, e.g. `ar-AE`.
    SetLanguage(String),
    SetComplexFont(String),
    /// Write the size, bold or italic each run states for Latin text into its
    /// complex-script half as well.
    SetComplexFormat(Vec<ComplexFormat>),
    /// Take these stretches out of the right-to-left marking they are in, and
    /// leave the rest of each run marked. The text itself does not change.
    SeparateLeftToRight(Vec<TextRange>),
    /// Remove explicit bidi controls. Byte offsets into the unit's text,
    /// ascending; the adapter must apply them back-to-front.
    RemoveControls(Vec<usize>),
    /// Remove typed tatweel that pads text to a width. Byte offsets into the
    /// unit's text, ascending, on the same terms as `RemoveControls` — and an
    /// adapter given both must delete from one merged, descending sequence,
    /// since each set indexes the text as it was scanned.
    RemoveTatweel(Vec<usize>),
    /// Replace a typed marker glyph with the format's native list feature.
    ConvertLiteralBullet {
        marker: char,
    },
    /// Replace pre-shaped presentation forms with logical-order codepoints.
    NormalizePresentationForms,
}

impl fmt::Display for Fix {
    /// One line, imperative, for the human repair report.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SetDirection(direction) => write!(f, "set direction {direction}"),
            Self::SetAlignment(alignment) => write!(f, "set alignment {alignment}"),
            Self::SetLanguage(tag) => write!(f, "set language {tag}"),
            Self::SetComplexFont(typeface) => write!(f, "set complex-script font {typeface:?}"),
            Self::SetComplexFormat(runs) => write!(
                f,
                "set complex-script {} on {} run(s)",
                ComplexFormat::properties(runs),
                runs.len()
            ),
            Self::SeparateLeftToRight(phrases) => write!(
                f,
                "take {} left-to-right phrase(s) out of the right-to-left marking",
                phrases.len()
            ),
            Self::RemoveControls(offsets) => {
                write!(f, "remove {} explicit bidi control(s)", offsets.len())
            }
            Self::RemoveTatweel(offsets) => {
                write!(f, "remove {} padding tatweel(s)", offsets.len())
            }
            Self::ConvertLiteralBullet { marker } => {
                write!(f, "convert typed {marker:?} to a native bullet")
            }
            Self::NormalizePresentationForms => f.write_str("normalise presentation forms"),
        }
    }
}

/// A repair bound to the unit it applies to.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Repair {
    pub unit: UnitId,
    pub fix: Fix,
}

impl Repair {
    pub fn new(unit: &UnitId, fix: Fix) -> Self {
        Self {
            unit: unit.clone(),
            fix,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formatting_repair_names_the_properties_it_writes() {
        let run = |size, bold, italic| ComplexFormat {
            offset: 0,
            len: 4,
            size,
            bold,
            italic,
        };
        let size = Some(FontSize::from_half_points(32));
        for (runs, line) in [
            (
                vec![run(size, None, None)],
                "set complex-script size on 1 run(s)",
            ),
            (
                vec![run(size, None, None), run(None, Some(true), Some(false))],
                "set complex-script size, bold and italic on 2 run(s)",
            ),
        ] {
            assert_eq!(Fix::SetComplexFormat(runs).to_string(), line);
        }
    }
}
