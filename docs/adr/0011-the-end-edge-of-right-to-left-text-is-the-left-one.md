# 11. The end edge of right-to-left text is the left one

**Status:** accepted · 2026-12-15

## Context

A Word document from outside the corpus audited with no errors, and its
repaired copy was still laid out down the left side of the page. Every Arabic
paragraph in it declared its direction correctly. Every one of them also said
`<w:jc w:val="right"/>`.

Word measures `w:jc` from the paragraph's own `w:bidi`: *"Left is the right
side of a right-to-left paragraph, and right is the left side of a
right-to-left paragraph"* ([MS-OE376] Part 4 §2.3.1.13, note b). So "right to
left" and "right" written together, the obvious way to ask for Arabic on the
right, put it on the left. It is an easy mistake for a generator to make and a
hard one to see in the file, because the file reads as correct.

The reader had the fact right. It has lowered `right` to `Alignment::End` since
M3. The conclusion drawn from it was wrong. `docx.rs` and `AGENTS.md` said that
Arabic on the wrong edge in Word is a `w:bidi` defect, PLAN §3.2 and §3.5 that
Word has no way to write the defect, and `Alignment::is_rtl_coherent` called
every direction-relative alignment legitimate. `End` is direction-relative and
is the left edge.

That belief had two more consequences, both found while correcting it:

- **`repair` created the defect.** Arabic aligned `right` with no `w:bidi` is on
  the right edge. Writing the missing direction, and nothing else, turned that
  same value into the left edge, and the audit of the copy reported it clean.
- **The corpus's correct document carried it.** `quarterly-review-correct.docx`,
  the one the tool must leave alone because it is authored properly, aligned its
  Arabic paragraphs to `end`.

## Decision

The maintainer chose a rule over a one-off edit to the document, at warning
severity because of the deliberate case in §2. The rest was settled while
writing it.

1. **An end edge written on right-to-left text is reported by a rule of its
   own, `alignment-end`.** It is the same placement `alignment-incoherent`
   reports, but not the same mistake: a hard left says left and means it, and
   this one usually means right. The two are also repaired on different terms,
   and a caller who reads the rule id should be able to tell which they have.
   `Alignment::is_rtl_coherent` now answers `false` for `Left` and `End` alike.
   Left-to-right text is reported only in §3's case: right-aligned English is a
   design.

2. **It is a warning, and text that already runs right to left is moved only
   when asked, with `--align`.** Somebody who places a signature or a date on
   the left of an Arabic letter gets this same value, because Word has no other
   way to store it. Nothing in the text separates the two, so the tool shows
   the reader the paragraph and leaves the decision there.

3. **Correcting a direction does not move the text.** The end edge changes sides
   with the direction. So where a paragraph aligned to it does not run the way it
   reads yet, the direction repair alone would carry it across the page: Arabic
   with no direction from the right to the left, and a mostly English sentence
   declared right-to-left from the left to the right. The start edge is written
   with the direction, without `--align`, because that keeps the text where its
   author put it. It holds whether the paragraph states the end edge or inherits
   it.

4. **An inherited end edge is `alignment-unset`'s finding**, a note naming the
   style that said so. That is ADR 0007 §3 and §5 unchanged; its §4 table named
   `Left` as the only alignment that contradicts right-to-left text, and this
   adds the other.

## Consequences

- HTML gains the rule with no work of its own: `text-align: end` reaches the
  same shared value. PowerPoint and Excel name physical edges and cannot state
  it, which the conformance suite records as a refusal.
- **Cost:** a deliberately placed signature is reported on every run. It is a
  warning, so it blocks only under `--strict`, and there is no way yet to mark
  one finding as intended.
- **Cost:** `--align` is one switch for the whole document. It moves that
  signature along with the mistakes around it.
- **Cost:** a Word or HTML document that passed `--strict` before can fail it
  now.
- **Limit:** a paragraph with no Arabic letters in it is not judged. A table
  cell holding only `30%` can carry the same `w:bidi` and `right` as the Arabic
  cell beside it, and is neither reported nor moved. Which side a bare number
  belongs on is a design decision, and the corpus's correct deck puts its own on
  the left.

  **Amended, 2026-12-16, by [ADR 0012](0012-a-runs-mark-and-a-cells-table-say-what-its-text-does-not.md).**
  Where all the Arabic in the table stands at the end edge with it, the cell is
  reported, and `--align` moves it with the Arabic.

[MS-OE376]: https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/26ecf09a-0f0b-4574-9907-ebd1ddf3015f
