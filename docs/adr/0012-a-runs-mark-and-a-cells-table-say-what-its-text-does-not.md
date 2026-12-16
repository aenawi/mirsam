# 12. A run's mark and a cell's table say what its text does not

**Status:** accepted · 2026-12-16

## Context

The Word document behind
[ADR 0011](0011-the-end-edge-of-right-to-left-text-is-the-left-one.md) was
repaired and audited clean, and three things in it were still wrong.

- **Its headings looked like body text.** Each asked for 16-point bold with
  `w:sz` and `w:b`, which format Latin text. Word keeps a second set for complex
  scripts, `w:szCs` and `w:bCs`. `w:rtl` or `w:cs` on the run decides which set
  is used, and the letters in the run have no say ([MS-OI29500]). Every run was
  marked `w:rtl` and none stated the second set, so the headings were drawn at 11
  points and regular.
- **Its English phrases could come out reversed.** `w:rtl` also makes the spaces
  and punctuation of a run go right to left. That changes nothing between Arabic
  words. In `Cloud Portal` it turns round the space between the two, and
  `Portal` comes first. The standard shows this with an example, then says the
  property "shall not be used with strongly left-to-right text" and leaves the
  result unspecified ([ISO 29500-1] §17.3.2.30).
- **Its numbers stood opposite their headings.** ADR 0011 left a cell with no
  Arabic in it alone. `--align` therefore moved a column's heading to the right
  and left the `30%` under it on the left. The author had lined the two up, and
  the repair separated them.

No paragraph's own text settles any of these. The first two depend on how a run
is marked, and the third on the rest of the table.

## Decision

The maintainer asked for rules that catch all three before the document was
repaired again. The rest was settled while writing them.

1. **`complex-format-missing` reports a size, bold or italic stated for Latin
   text only, on a run drawn with its complex-script set.** What tells a defect
   from a choice is whether the run says anything about the set that is used. A
   run that states both and gives them different values is somebody setting Arabic
   larger than the Latin beside it, and is left alone. A run that states only the
   set with no effect has asked for something and not been given it. Where a style
   supplies the same value anyway, nothing is lost and nothing is reported.

2. **`run-direction` reports left-to-right words marked as right-to-left text,
   where the mark changes the order they come in.** Both orders are the evidence
   (ADR 0004). The words themselves have to be marked: a year typed after `Q4` on
   an Arabic keyboard carries the mark too, and that is ordinary typing. It is a
   warning, because the standard does not say what an application does with such a
   run. The repair splits the run, so that the phrase has one of its own with the
   mark turned off and the same size and weight.

3. **A table cell with no Arabic in it goes where the Arabic beside it goes.**
   `alignment-end` reports it, or `alignment-unset` where a style placed it, only
   if all the right-to-left text in its table stands at the end edge with it.
   `--align` then moves them together. Numbers on the left under Arabic on the
   right are a design, and ADR 0011's limit stands for them. A cell with no text
   at all is a note: nothing is misplaced yet, and whatever goes into it will be.

4. **The first two are repaired without an option.** `--font` and `--align` exist
   because a document does not say which typeface it wants, or which side of the
   page. Here it does. The size is in the run, and the words are stored in the
   order they should be read.

## Consequences

- The rules are in `mirsam-core`, and the shared model gained what they read: a
  span marked right to left, the runs drawn with a complex-script set, and the
  edge a table's Arabic shares. Only Word states the first two, and the
  conformance suite records the other formats' refusals. HTML gains the table
  rule, because `text-align: end` is the same value.
- A blank cell that states an alignment is now a unit. Its findings carry no
  `evidence.logical`. In HTML it also takes a paragraph number, so the ids after
  it move.
- **Cost:** a Word or HTML document that passed `--strict` before can fail it now.
- **Cost:** `run-direction` reports phrases that some applications show in the
  right order. LibreOffice is one.
- **Limit:** only what the run itself says about Latin text counts. A heading
  *style* that gives a size for Latin text and none for complex scripts is not
  reported, for the reason the Latin font slot is not inherited.
- **Limit:** a run with no text in it is not judged. A generator can leave the
  formatting of a blank cell on one, and nothing says so.
- **Limit:** the table is asked as a whole and not column by column. One Arabic
  cell on the other edge leaves the question open, and nothing is reported.
- **Limit:** PowerPoint and Excel can still separate a number from its heading.
  `alignment-incoherent` moves Arabic off a hard left unasked, and a `30%` stated
  the same way stays where it was. Neither adapter reads what a table's cells
  have in common yet.
- **Limit:** Word can impose an order on a run with `w:bdo`, as `<bdo>` does, and
  embed a direction with `w:dir`. The reader takes the text inside and says
  nothing about either, so `bidi-override` misses one. `AGENTS.md` and PLAN §5.2
  said that OOXML could not state this, which is wrong of Word.
- **NOT RUN:** none of this has been checked in Word. Which set of formatting it
  uses is Microsoft's documentation, and the order of a marked phrase is the
  standard's.

[ISO 29500-1]: https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.wordprocessing.righttolefttext?view=openxml-3.0.1
[MS-OI29500]: https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/40f37d66-6eb1-4e72-b768-a8bfec1f78df
