# 13. A text reads the way its words do, or is left open

**Status:** accepted · 2026-12-30

## Context

[ADR 0006](0006-judge-from-the-text-not-the-template.md) §1 judges which way a
text reads by counting its letters. On a Word document from outside the corpus
that was wrong about 40 of the 710 paragraphs with Arabic in them, and about one
of its 14 tables. It went wrong in three ways.

- **A long name outvoted the Arabic around it.** `الربط مع Salesforce وHubSpot` is
  an Arabic heading with 8 Arabic letters in it and 17 Latin ones.
- **A long label outvoted the code it was in.** `A->>B: طلب المصادقة من الخادم` is
  a line of a diagram with 2 Latin letters in it and 19 Arabic ones.
- **Identifiers outvoted the headings over them.** An Arabic table with
  `customer_reference_number` and the like in its cells was taken for English.

With every direction in the document right, each of those paragraphs was still a
`direction-mismatch` error, and `repair` would have turned it round. The two
renderings in its evidence were correct. They show that the direction matters,
and not which of the two is right.

Some text cannot be told by anybody. `label: عنوان الصفحة` is a line of code in
one document and a line of a glossary in the next.

## Decision

The maintainer asked for the counting to be fixed. The rest was settled while
writing it.

1. **Words are counted, not letters.** A name is one word, however long it is. An
   acronym, a currency or a unit (`AED`, `Q4`, the `kg` of `10 kg`) does not count
   against text that opens on Arabic, because Arabic is written with those too.

2. **A reading says whether the words settle it.** An English sentence is known by
   words that a name or a command does not have, such as `the`, `is` and `was`.
   Code is known by its shape and its indentation together. What neither of those
   nor the count decides is *open*: `Microsoft Teams للاجتماعات`,
   `شغّل docker compose up`, `label: عنوان الصفحة`.

3. **Where they do not settle it, the document does.** A direction written on the
   text stands, whichever it is, and so does an inherited right-to-left. An
   inherited left-to-right does not, because every template ships with one
   ([ADR 0007](0007-an-inherited-default-is-not-a-choice.md)). `direction-mismatch`
   is never raised on open text. Where nothing gives it a direction it is a
   `direction-unset` warning, and the repair writes the likelier one.

4. **A table is English only where none of its cells is Arabic.** It is right to
   left where most of its words are Arabic. Anything between the two is open and
   is left as it was found: a column order somebody stated stands, and one that
   nobody stated is not reported.

## Consequences

- The judgement is one module, `mirsam_core::reading`. Every rule that used
  `bidi::dominant_direction` asks it instead, and that function is gone.
  `mirsam explain --format json` keeps the key `dominant_direction` and gains
  `direction_settled`.
- On the document above, no settled reading is wrong and one paragraph is open. No
  report in the corpus changed. The Word and HTML documents the tool must leave
  alone carry a long name, a table of product names and some code now. Counting
  letters finds five errors and two warnings in them.
- **Cost:** less is reported. `Quarterly Revenue Report for قطاع الطاقة` declared
  right to left was an error, and so was `firewall: جدار الحماية` declared left to
  right. Both are open, and both are silent.
- **Cost:** the judgement rests on a short list of English words and a few shapes
  of code. Text in another language written in Latin letters has no such list, and
  is open more often.
- **Limit:** a line of code that is not indented is open, so it keeps whichever
  direction it has. `repair` does not correct one declared right to left.
- **Limit:** a glossary line in lower case that somebody set in with spaces is
  taken for code.
- **Limit:** `Name: أحمد محمد علي` on an English form is read as Arabic, as it was
  before. `API: واجهة برمجة التطبيقات` has the same shape and is Arabic.
- **Limit:** the indentation has to be in the text. HTML drops it outside `<pre>`.
  The Word and PowerPoint readers leave tabs and line breaks out of a paragraph's
  text, so a block of code kept in one paragraph is judged as one line.
- **NOT RUN:** the repaired document has not been opened in Word.
