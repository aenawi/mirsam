//! What the cells of one table have in common.
//!
//! A rule judges one unit at a time, and that is enough for a paragraph of
//! Arabic: the text says which way it reads, and so which edge it starts from. A
//! cell holding `30%` says neither. What settles it is the Arabic in the same
//! table, because an author who lined the two up meant them to stay lined up.
//!
//! So an adapter asks [`shared_edge`] once per table, when the table closes, and
//! records the answer on the paragraphs in its cells
//! ([`TextUnit::table_edge`]). The judgement is here rather than in the adapters
//! so that every format reaches the same one.

use crate::text::{Alignment, Direction, TextUnit};
use crate::{reading, script};

/// The edge the right-to-left text among `cells` is laid out at: `Start`,
/// `End`, or `None` where there is no such text or it does not agree.
///
/// `cells` is every paragraph laid out by one table, and not by a table nested
/// inside it: a nested table is lined up on its own terms.
///
/// Centred and justified text favours neither edge and is not counted. Arabic
/// that does not run right to left yet is on neither edge of right-to-left text,
/// and one such paragraph leaves the question open for the whole table.
pub fn shared_edge<'a>(cells: impl IntoIterator<Item = &'a TextUnit>) -> Option<Alignment> {
    let mut shared = None;
    for cell in cells {
        if !script::has_arabic(&cell.text) || reading::of_unit(cell).direction != Direction::Rtl {
            continue;
        }
        let edge = match cell.props.alignment.effective() {
            Some(Alignment::Center | Alignment::Justify | Alignment::Distributed) => continue,
            Some(alignment) if !alignment.is_rtl_coherent() => Alignment::End,
            // Nothing stated is the start edge, as it is for any other text.
            _ => Alignment::Start,
        };
        if cell.props.direction.effective() != Some(&Direction::Rtl)
            || shared.is_some_and(|found| found != edge)
        {
            return None;
        }
        shared = Some(edge);
    }
    shared
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Origin, Properties, Resolved};

    const ARABIC: &str = "المؤشر";

    fn cell(text: &str, direction: Resolved<Direction>, alignment: Alignment) -> TextUnit {
        TextUnit::new("u1", text).with_props(Properties {
            direction,
            alignment: Resolved::Explicit(alignment),
            ..Default::default()
        })
    }

    fn rtl(text: &str, alignment: Alignment) -> TextUnit {
        cell(text, Resolved::Explicit(Direction::Rtl), alignment)
    }

    #[test]
    fn a_table_whose_arabic_agrees_has_an_edge() {
        let at_end = [
            rtl(ARABIC, Alignment::End),
            rtl("القيمة", Alignment::End),
            rtl("30%", Alignment::Start),
            rtl("Cloud Portal", Alignment::Left),
        ];
        assert_eq!(
            shared_edge(&at_end),
            Some(Alignment::End),
            "text with no Arabic in it does not take part"
        );
        // One placement under two names, as `Alignment::is_rtl_coherent` has it.
        assert_eq!(
            shared_edge(&[rtl(ARABIC, Alignment::End), rtl(ARABIC, Alignment::Left)]),
            Some(Alignment::End)
        );
        assert_eq!(
            shared_edge(&[
                rtl(ARABIC, Alignment::Start),
                rtl(ARABIC, Alignment::Right),
                TextUnit::new("u2", ARABIC).with_props(Properties {
                    direction: Resolved::Explicit(Direction::Rtl),
                    ..Default::default()
                }),
            ]),
            Some(Alignment::Start)
        );
    }

    #[test]
    fn an_edge_handed_down_by_a_style_counts_as_one_written_on_the_cell() {
        let mut inherited = rtl(ARABIC, Alignment::End);
        inherited.props.alignment = Resolved::Inherited(
            Alignment::End,
            Origin::new("word/styles.xml", "style[Cell]/pPr@jc"),
        );
        assert_eq!(shared_edge([&inherited]), Some(Alignment::End));
    }

    #[test]
    fn a_table_that_is_split_has_none() {
        assert_eq!(
            shared_edge(&[rtl(ARABIC, Alignment::End), rtl(ARABIC, Alignment::Start)]),
            None
        );
    }

    #[test]
    fn centred_and_justified_text_takes_no_side() {
        assert_eq!(
            shared_edge(&[
                rtl(ARABIC, Alignment::Center),
                rtl(ARABIC, Alignment::End),
                rtl(ARABIC, Alignment::Justify),
            ]),
            Some(Alignment::End)
        );
        assert_eq!(shared_edge(&[rtl(ARABIC, Alignment::Center)]), None);
    }

    #[test]
    fn arabic_that_does_not_run_right_to_left_leaves_it_open() {
        // `End` is the right edge there, and correcting the direction moves it.
        for direction in [Resolved::Unset, Resolved::Explicit(Direction::Ltr)] {
            assert_eq!(
                shared_edge(&[
                    rtl(ARABIC, Alignment::End),
                    cell(ARABIC, direction, Alignment::End),
                ]),
                None
            );
        }
    }

    #[test]
    fn arabic_with_a_long_name_in_it_takes_part() {
        // More of it is Latin, and it was set right to left all the same.
        assert_eq!(
            shared_edge(&[
                rtl(ARABIC, Alignment::End),
                rtl("دليل Visual Studio Code", Alignment::Start),
            ]),
            None
        );
    }

    #[test]
    fn a_table_with_no_arabic_has_none() {
        assert_eq!(shared_edge(&[rtl("30%", Alignment::End)]), None);
        assert_eq!(shared_edge(&[]), None);
    }
}
