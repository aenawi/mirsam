# Changelog

All notable changes to this project are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versioning follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Milestones M1 through M5 have landed since `v0.1.0`: byte-preserving `repair`,
inheritance resolution, the DOCX and XLSX adapters with their writers, the HTML
reader, and shaping and font-coverage checks behind `--fonts`. M6, the
read-only PDF adapter, is under way: its object layer has landed and text
extraction is next. See [`docs/PLAN.md`](docs/PLAN.md) and
[`docs/ROADMAP.md`](docs/ROADMAP.md).

### Added

- **`alignment-end`.** Right-to-left text aligned to its *end* edge, which is
  the left one, is reported as a warning. In Word that edge is what `right`
  means: `w:jc` is measured from the paragraph's own `w:bidi`, so a document
  that states both "right to left" and "right" reads as correct and is laid out
  down the left side of the page. Nothing used to report it. CSS's
  `text-align: end` is the same value and is reported the same way; PowerPoint
  and Excel name physical edges and cannot state it.

  The repair writes the start edge, and only under `--align`, because a
  signature placed on the left on purpose is stored as the same value. Where a
  style states the end edge instead of the paragraph, the finding is an
  `alignment-unset` note that names the style. The reasoning, and what it costs,
  is in [ADR 0011](docs/adr/0011-the-end-edge-of-right-to-left-text-is-the-left-one.md).

- **`complex-format-missing`.** Word formats a run twice, with `w:sz` and `w:b`
  for Latin text and `w:szCs` and `w:bCs` for complex scripts, and a run marked
  `w:rtl` is drawn with the second set only. A heading that states 16-point bold
  in the first is drawn like body text. The finding says what the run asks for and
  what it gets, and the repair copies the run's own values across. A run that
  states both sets is never reported, even where they differ. Reasoning and limits
  for this rule and the next two entries are in
  [ADR 0012](docs/adr/0012-a-runs-mark-and-a-cells-table-say-what-its-text-does-not.md).

- **`run-direction`.** English words inside a run marked `w:rtl` can be laid out
  in the wrong order, because the mark also decides which way the spaces between
  them go. The repair gives the phrase a run of its own without the mark and
  leaves the text as it was. A warning: the standard does not say what an
  application does with such a run, and LibreOffice shows the words correctly.

- **Table cells with no Arabic in them, under `alignment-end` and
  `alignment-unset`.** `--align` used to move a column's Arabic heading to the
  right and leave the `30%` under it on the left. A cell that stands at the end
  edge with all the Arabic in its table is now reported and moved with it. A blank
  cell lined up the same way is a note. Word tables are repaired, and HTML tables
  are reported.

- **`mirsam-pdf`, the PDF object layer.** The package layer of a format that is
  not a package: both spellings of the cross-reference table, `/Prev` chains,
  hybrid-reference files, object streams, the general-purpose stream filters,
  the page tree with the four attributes it inherits, and content streams
  decoded and joined. Nothing is wired into the CLI yet — `mirsam audit`
  still turns a `.pdf` away — because text extraction is PLAN §6.2, and a
  binary that accepted a `.pdf` before it could read one would be making a
  claim this milestone has not earned.

  **The parser is written here and the decompressor is taken**, which PLAN
  §6.1 asked for as an ADR rather than a `Cargo.toml` line. What settled it was
  which half of ISO 32000-1 mirsam asks for: the object graph and the content
  streams are §7.2 to §7.8, and everything from §8 on is the rendering this
  project has said it will never do. The deciding cost was the second one — a
  library's object model becomes the adapter's vocabulary, and with it every
  answer to *is a dangling reference null, is a wrong `/Length` readable, is a
  stale `startxref` fatal*, which are exactly the honesty decisions §6.2 turns
  on. `flate2` is taken for `FlateDecode`, pinned to the `zlib-rs` backend
  `zip` already resolves, so no dependency entered the tree. See
  [ADR 0010](docs/adr/0010-write-the-pdf-object-layer-take-the-decompressor.md).

  **An encrypted document is refused by name.** `AES-256 (/Standard security
  handler, V5 R6)`, read out of the `/Encrypt` dictionary that §7.6.1 keeps in
  the clear — including the permissions-only wrapper with an empty user
  password, because a tool that opened those is one nobody could run on a file
  they were given. The alternative was extracting nothing and reporting a clean
  file, which is the failure the whole milestone is arranged against.

  **What could not be read is named, and so is what had to be rebuilt.** The
  four image codecs are named rather than decoded — a stream behind `DCTDecode`
  is not text this crate failed to read, it is text that is not in the file —
  and a scanned page therefore reaches `unread` as `5 0 R — /DCTDecode, a
  filter this tool does not decode`. That is ADR 0009 reaching the format that
  needs it most. Separately, a file whose `startxref` has gone stale is
  recovered from by scanning for `obj`, the way every viewer opens it, and says
  so: a document reported unreadable while a reader opens it is the wrong half
  of standing rule 4.

  Eight fixtures, one per generator family, are written byte by byte by
  `scripts/make-pdf-fixture.py` and regenerate with `make pdfs` — a fixture
  built by the library under test proves only that the library agrees with
  itself.

- **The DOCX writer.** `mirsam repair report.docx fixed.docx` works, and
  `repair` stops turning a Word document away as a readable format without a
  writer. A repair writes `w:pPr/w:bidi`, `w:pPr/w:jc`, `w:rPr/w:lang@w:bidi`,
  `w:rPr/w:rFonts@w:cs`, `w:pPr/w:numPr` and `w:tblPr/w:bidiVisual`, each
  placed by rank against the schema sequence its parent is — WordprocessingML's
  property elements are `xsd:sequence`, and a correct element in the wrong
  position is a document Word offers to repair. `word.rs` is the third
  vocabulary built on the same token-rewrite scaffold, and `token.rs` did not
  have to learn a Word element name to carry it.

  **The writer needs no inherited direction, unlike PowerPoint's.**
  DrawingML's `algn` names physical edges, so lowering a `Start` there without
  knowing the paragraph's direction reproduces the defect being repaired.
  Word's `w:jc` is evaluated against the paragraph's own `w:bidi`, so `start`
  is the start edge whichever way the paragraph runs — the inheritance pass is
  absent from this adapter rather than skipped in it.

  **Two repairs are refused, and both refusals are the format's.** Word has no
  spelling for a *physical* edge, which is the refusal the conformance suite
  already records for the reading side, so `SetAlignment(Left)` appears in
  `repairs.skipped` rather than being lowered onto whichever relative edge
  lands left today. And a typed bullet becomes a `w:numPr` pointing into the
  numbering part, so `--convert-bullets` can only join a list the document
  already defines — preferring one that draws the marker the author typed —
  and is skipped otherwise. Filling `@w:cs` also clears `@w:cstheme` beside
  it, because the theme reference is what Word renders and leaving it standing
  would be a repair that changes what the file says and not what a reader
  sees. See [`docs/PLAN.md`](docs/PLAN.md) §3.6.

  The two corpus Word documents recorded the refusal this replaces, so the
  change arrives as a repair report and a part-level diff on
  `quarterly-review.docx` — whose `after` audit is now empty — rather than as
  a test somebody remembered to update.

- **The XLSX adapter, and the second format `repair` can write.** `mirsam
  audit book.xlsx` reads a workbook and `mirsam repair book.xlsx fixed.xlsx`
  writes one. A cell is a paragraph and the worksheet around it is the
  container: `sheetView/@rightToLeft` decides which side column A sits on,
  which is what a table's direction states in the other two formats — reported
  only where the sheet holds text in two or more columns, on the reasoning that
  made a text body a `Columns` container at `numCol >= 2` and not below it. A
  cell's `readingOrder` and `horizontal` are its own word, `cellStyleXfs` the
  named style behind them, and the sheet supplies the reading order to a cell
  that states none, unless the cell opens on a letter of the other direction —
  which makes Excel the first format where a container is also the chain above
  its cells, and it is the format's rule rather than the adapter's.

  `readingOrder="0"` and `horizontal="general"` both come back `Unset`: the
  first is *context dependent*, the same guess-from-the-first-strong-character
  `dir="auto"` asks for, and the second is Excel's default chosen by the cell's
  data type rather than an edge anybody stated. A formula cell produces no unit
  — its `<v>` is a cache Excel recomputes on open — and one whose cache carries
  Arabic is named in `sources.unread`, which is
  [ADR 0009](docs/adr/0009-a-source-the-adapter-could-not-read-is-part-of-the-report.md)
  reaching a second format.

  **The writer had to append where every previous one edited.** A cell's
  formatting is not in the cell: `<c s="3"/>` names a record that forty cells
  may share, so a repair clones that record, changes the one attribute and
  repoints that cell's `@s` — every other cell keeps what it had, byte for
  byte. Shared strings work the same way, cloned so their rich-text runs
  survive. `<f>` formulas and `xl/workbook.xml`'s `<definedNames>` come through
  untouched, and mechanically so. Excel has no language slot on a cell and no
  list feature at all, so `SetLanguage` and `ConvertLiteralBullet` are refused
  and appear in `repairs.skipped` — listed, never claimed. See
  [`docs/PLAN.md`](docs/PLAN.md) §5.3.

- **Two corpus workbooks**, `quarterly-figures.xlsx` and
  `quarterly-figures-correct.xlsx`, generated by
  `scripts/make-excel-fixture.py` and regenerated with `make fixtures`. The
  first carries one instance of every defect the adapter can see plus a formula
  and two defined names; the second is the workbook the tool must leave
  completely alone. Both validate against the published ECMA-376 schemas, and
  so does the repaired copy.

- **Four rules for the four defects the web can write and the other formats
  cannot.** `bidi-override` reports `<bdo>` and `unicode-bidi: bidi-override`,
  which give the same instruction as an embedded U+202E and replace the
  bidirectional algorithm rather than informing it — an error when the imposed
  order is not the one the run reads in, with both renderings as evidence, and
  a warning when it happens to be. `isolation-missing` is the `<bdi>` rule,
  and it is proved rather than asserted: the paragraph is resolved twice, once
  as it stands and once with the run isolated, and the finding is the
  difference. `inset-physical` reports `margin-left` where
  `margin-inline-start` was meant, which under Arabic puts the indent at the
  end of the line. `order-reversed` reports a layout made to look right to left
  by reversing its boxes instead of stating a direction.

  They are rules in `mirsam-core` rather than in the HTML adapter, because a
  rule that lives in a format adapter is one the next format re-implements or
  quietly lacks. The shared model grew the vocabulary instead, and the formats
  that cannot speak it say so: four new refusals in the conformance suite, and
  a rule that is structurally silent on `.pptx` and `.docx` the way
  `complex-font-missing` is structurally silent on HTML.
- **`TextUnit::spans`, the first thing the model has said about a *part* of a
  paragraph.** Whether a range is isolated from its neighbours, and whether its
  order was imposed rather than resolved, are properties of a range, and
  neither is recoverable from the characters — a run boundary is something only
  the document knows. Byte offsets into the text a report shows, the same
  coordinates `tatweel-padding` gives its offenders. Empty for both OOXML
  adapters, and empty means *nothing was said* rather than *one plain run*.
- **An HTML reader**, `mirsam-html`, and with it `mirsam audit page.html`.
  The web is the third format and the first that is not a package. It is also
  the first where the direction is usually *not in the document*: `dir="rtl"`
  is the version an attribute linter sees, and `body { direction: rtl }` in a
  stylesheet is where a great many Arabic sites actually state it. An adapter
  that read attributes alone would report `direction-unset` on every one of
  those pages — a finding on formatting the author chose, which is the failure
  this project treats as worse than a miss — so the adapter runs a real, if
  small, cascade over `<style>`, the `style` attribute, and stylesheets linked
  by a relative path on this machine. `dir` enters it at the origin a browser
  gives it, so a page whose CSS says `direction: ltr` under a `dir="rtl"` is
  reported as left to right: what the reader sees is what the tool reports.
- **`sources` in every report**, and it is the second `NOT RUN`. A stylesheet
  named by an absolute URL is not fetched — mirsam makes no network calls, and
  an audit whose answer depended on a server would not be reproducible — so
  the rules in it are rules nobody applied, and a `direction-unset` finding on
  such a page may be answered by CSS the tool never saw. `"sources":
  {"unread": [...]}` names every one of them; it reads `{"unread": []}` on a
  `.pptx` or `.docx`, because a package holds everything that decides its own
  text. This is the one core change M5 needed, and
  [ADR 0009](docs/adr/0009-a-source-the-adapter-could-not-read-is-part-of-the-report.md)
  records why the port and not the CLI is where it belongs.
- **`dir="auto"` is read as unset**, which is the honest reading rather than a
  harsh one: `auto` asks the browser to guess from the first strong character,
  and that is what `Resolved::Unset` already says. It gets `مرحبا 2026` right
  and `2026 مرحبا` wrong, so a paragraph correct under it is correct by luck
  of today's text. Reported as a warning, the fragile tier. It also *stops*
  inheriting, because a browser stops consulting the ancestors too.
- **The conformance suite moved to `mirsam-conformance`**, a crate with no
  library code in it. The suite asks whether the adapters agree, so it has to
  see all of them; living inside `mirsam-ooxml` it would have made that crate
  depend on its peers. Twenty-four of its twenty-nine cases pass with HTML
  among the formats without a line changing. The five that moved record two
  new refusals, both properties of CSS rather than of the adapter —
  `text-align` has no distributed value, and one `font-family` cannot fill a
  Latin slot and leave the complex-script one empty, which is why
  `complex-font-missing` is structurally silent on HTML — and the mirror of
  the second: CSS's `left` *is* a physical edge, so `alignment-incoherent` is
  live on the web in a way it is not in Word, and both formats that can state
  a hard left edge are now asserted to report it identically.
- **Two HTML corpus documents.** `quarterly-page.html` carries one instance of
  each defect the adapter can see, including the unread stylesheet and the
  refusal `repair` gives a readable format with no writer;
  `quarterly-page-correct.html` is the page the tool must leave completely
  alone. Unlike the decks beside them they are not generated: a page is its
  own source.
- **`tatweel-padding`**, and the threshold it needed before it could exist.
  U+0640 is legitimate — it is the kashida, and a font inserts it during
  layout, which is why justified Arabic has none of it in the stored string —
  so the rule judges what surrounds each run rather than the character. Two or
  more in a row joined to a letter is a word stretched to a width; one wedged
  between two characters that already join is width and no change to any
  letter's form. One carrying a harakat is the base that mark sits on, one at
  a joining edge is how a letter's contextual form is written alone, and a run
  joined to nothing is a rule somebody drew: none of the three is reported.
  A warning, because the text renders as arranged and what is wrong is the
  string behind it — search, spell-check and screen readers all read the
  padding, and it does not survive a change of width, font or size.
  `evidence.offenders` gives each run as `U+0640 ARABIC TATWEEL ×N @OFFSET`.
- **`repair --strip-tatweel`**, the second repair that edits the characters an
  author typed rather than the properties around them, and off by default for
  `--convert-bullets`' reason and more so. It deletes exactly the runs the
  finding listed. A run a join already crosses is provably safe to delete —
  both neighbours keep the form they had — and a stretched word reverting to
  its unpadded shape is the repair, not a loss.
- **`font-coverage` and `shaping-broken`**, the two rules that turn 4.1's and
  4.2's facts into findings. They are two defects, not one, and the advice
  differs: a font with no glyph for the Arabic renders empty boxes, and a font
  with every letter and no shaping tables renders a row of disconnected
  letters. `font-coverage` names the exact characters that will not render —
  `U+067E ARABIC LETTER PEH` — as an error when the font answers for none of
  the text and a warning when it misses part of it. Neither is `fixable`: the
  repair for both is a different typeface, and unlike `complex-font-missing`,
  which fills an *empty* slot, these would be overwriting a font the author
  chose.
- **`mirsam audit --fonts`**, and it is opt-in on purpose. These are the only
  rules that ask about the machine rather than the document, and an audit that
  resolved fonts without being asked would report differently on a laptop and
  on a CI runner looking at one file. Every report now says which of the two
  audits it is — `fonts NOT RUN` for a human, `"fonts": {"checked": false}` for
  an agent — so their silence is never mistaken for a pass. `--font-dir <DIR>`
  searches given directories instead of the platform's, which is what makes the
  result reproducible. The claim runs one way only: a font that is *here* and
  cannot draw the text will not draw it anywhere, and a font that is here and
  draws it proves nothing about the reader's machine.
- The shaping threshold ADR 0008 left open is **four required joins**, counted
  over letters the font actually has. A final form exists only because the
  letter before it joined forwards, so every final has a companion initial or
  medial — the dual-joining letters a font like Arial does shape. Two joins are
  therefore one such letter, which is exactly the design choice the ADR forbids
  concluding from, and is the whole of a two-letter word. Unmapped letters are
  excluded so that a Latin-only font cannot produce a `shaping-broken` finding
  beside its `font-coverage` one: the tool would be arguing with itself about
  one paragraph.
- **`latin.ttf`**, a fifth generated fixture font: printable ASCII, no Arabic,
  no `GSUB`. Helvetica under a complex-script slot, reduced to its principle,
  so PLAN §4.3's acceptance is a committed test rather than a manual check.
  Validated beyond the fixtures against macOS — `Helvetica` and `Comic Sans MS`
  report every Arabic character of every paragraph, while `Times New Roman`,
  `Geeza Pro`, `Mishafi`, `Al Nile`, `Baghdad` and `Arial` report nothing at
  all.
- **Font coverage.** `mirsam-core::coverage` asks the question underneath
  shaping — does the font have the letter at all? A font with no shaping
  tables renders Arabic as disconnected letters; a font with no Arabic renders
  it as a row of empty boxes, and no shaping table would have saved it. They
  are different defects with different repairs, so they are reported
  separately. Each missing character comes back with its Unicode name,
  `U+067E ARABIC LETTER PEH`, and how many times it occurs — one letter
  repeated forty times is a heavier defect than forty appearing once.
- A font is judged **only over the characters it answers for**. The Latin, the
  European digits and the ASCII punctuation of a mixed paragraph belong to the
  other font slot, so reporting an Arabic font for having no `Q` would be
  reporting a font for text it was never asked to draw. Format characters are
  excluded because they are meaning rather than shape — no font draws U+0600
  ARABIC NUMBER SIGN — and presentation forms because pre-shaped text is
  already a blocking defect with a repair of its own, and a second finding
  there would be the tool arguing with itself about one character.
- **`mirsam-fonts`**, the adapter behind the new `ports::FontSource` port:
  which file on this machine draws the typeface a document names. It indexes
  the platform's font directories by reading each file's naming table alone
  rather than the file, which is 690 families in 118 ms on macOS instead of
  half a gigabyte of outlines. A family nobody has is an answer, not an error.
  Two things it learned from real fonts rather than from the specification:
  macOS states English family names in Mac Roman and keeps the Unicode records
  for the localisations, so refusing the legacy encoding leaves
  `Helvetica.ttc` nameless; and a family is spread over many files that all
  state the family name, so `Arial` must resolve to the *regular* face —
  taking the first match gives `Arial Bold Italic.ttf`, which on macOS has no
  Arabic while `Arial.ttf` has.
- **A fourth hand-built font**, `bold.ttf`: `Mirsam Joining` claimed a second
  time, sorting before `joining.ttf` and shaping nothing, so the regular-face
  rule fails a committed fixture rather than a user's deck.
- **`mirsam-core::charname`**, the Arabic script's Unicode names, generated by
  `scripts/make-char-names.py` from the UCD Python ships — no network, no
  third-party module — and refreshed by `make names`. It answers nothing
  outside the four logical-order Arabic blocks rather than inventing a name,
  the same refusal `joining` makes for the letters its table does not state.
- **Shaping.** `mirsam-core::joining` states, from logical-order text alone
  and with no font in the room, which contextual form each Arabic letter is
  required to take — the Unicode Joining_Type property and the rule the
  standard states over it. `mirsam-core::shape` hands each Arabic run to
  `rustybuzz` and reports what a real font actually produced. The gap between
  them is a defect no document format can express and no amount of reading XML
  will find: correct Unicode, correct direction, correct alignment, rendered
  as a row of disconnected letters.
- The shaping modules **report and do not judge**, because one letter drawn
  standalone is not a defect: macOS's Arial gives no final form to reh or meem
  and renders Arabic perfectly, since the stroke that joins to a reh belongs
  to the letter before it. What survives is the aggregate — a font with no
  shaping tables produces *no* joins in a run that required several — and
  turning that into a finding is the rule work still to come.
  [ADR 0008](docs/adr/0008-a-standalone-letter-is-not-a-shaping-defect.md).
- **Three hand-built fonts**, written byte by byte by
  `scripts/make-shaping-fixture.py` with nothing but Python's `struct` and
  regenerated by `make fonts`. They differ in one thing each: `joining.ttf`
  carries all three form features, `nonjoining.ttf` has no `GSUB` at all, and
  `partial.ttf` is Arial's behaviour reduced to its principle — so a check
  that regressed to a per-letter verdict fails against a committed fixture
  rather than on a user's deck.
- **One conformance suite, both adapters.**
  `crates/mirsam-ooxml/tests/conformance.rs` states each situation once, in the
  shared text model's vocabulary, and runs it against PPTX and DOCX through
  `DocumentReader` alone: the same situation must come back as the same
  finding, with the same evidence, whichever application wrote the file. No
  case that asserts what the tool reports names an element, an attribute or a
  format. No line of `mirsam-core` changed to make DOCX pass, which is what the
  suite existed to find out. Where a format genuinely cannot state a situation
  — Word's `w:jc` is direction-relative, DrawingML's `a:pPr/@algn` is physical
  — the vocabulary returns the reason and the committed list of refusals is
  asserted, so nothing is silently skipped.
- **Two Word documents joined the golden corpus**, built by
  `scripts/make-word-fixture.py`: `quarterly-review.docx` carries every defect
  the reader can find beside text that is correct and text that is English,
  and `quarterly-review-correct.docx` is the same document authored properly,
  which the tool must leave completely alone. Both exercise Word's style
  chain. `make validate-fixtures` now validates `.docx` against `wml.xsd` as
  well, and the OPC-level invariants in `corpus_packages.rs` run over every
  corpus document rather than the decks alone.
- The golden corpus records the **refusal** `repair` gives a readable format
  with no writer — the message and the exit code — in place of a repair
  report, so the day the Word writer lands it shows up as a diff on a real
  document. The key naming the file in an expected report is now `document`
  rather than `deck`; the corpus is no longer only decks.
- **Word tables are audited.** A `w:tbl` is now a container unit of its own —
  `word/document.xml#tbl1`, the same shape a PowerPoint table carries — and
  `container-direction` reports one whose cells read right to left without the
  `w:tblPr/w:bidiVisual` that reverses its columns, and stays silent where the
  column order already agrees with the text. The paragraphs in the cells stay
  units in their own right and now say which cell they are in:
  `location.container` reads `table 1 row 2 cell 3`. Nested tables are each a
  container, and the text of an inner one is laid out by the outer as well.
- A table's column order is resolved through the **table style chain** — the
  style its `w:tblStyle` names, the `w:basedOn` walk above it, or the
  document's default table style — and a table style now also answers the
  paragraphs in its cells, below their own style and above `w:docDefaults`
  ([ECMA-376] Part 1 §17.7.2). Conditional formatting (`w:tblStylePr`) is
  still not read: it applies only where `w:tblLook` and a cell's position say
  it does.
- **`mirsam-ooxml::style`** — Word's style chain. A property a paragraph does
  not state is now taken from the character style its run names, the paragraph
  style it names (or the document's default one, where it names none), the
  `w:basedOn` chain above either, and finally `w:docDefaults` — each finding
  citing the `w:styleId` that actually supplied the value, as
  `word/styles.xml style[Normal]/pPr@bidi`. This is `inherit`'s job for the
  other vocabulary, and it shares no element name with it; the stylesheet and
  the theme are reached by the relationship pointing at them, never by their
  conventional path.
- `w:rFonts/@w:cstheme` is resolved against the document's theme, so a
  complex-script font named `minorBidi` no longer reads as unset. A theme's
  `a:fontScheme` is DrawingML in both formats, so Word's theme is read by the
  same code PowerPoint's is. Where a `w:rFonts` states both `@w:cs` and
  `@w:cstheme`, the theme wins and the name beside it is the fallback.
- A list supplied by a paragraph style is now a list: Word's own list styles
  carry the `w:numPr`, and `literal-bullet` was reporting a typed glyph on
  paragraphs that already had real numbering. `w:numId w:val="0"` reads as
  `Bullet::Suppressed`, which is what it means — the removal of a list a style
  supplies, not the presence of one.
- **`mirsam-ooxml::docx`** — a Word reader. `mirsam audit report.docx` now
  works, reading `w:p`, `w:pPr/w:bidi`, `w:jc`, `w:lang/@w:bidi` and
  `w:rFonts/@w:cs` (with `@w:ascii`) from every `word/**/*.xml` part, so a
  header, a footer and a footnote are audited alongside the body. No line of
  `mirsam-core` changed to accommodate it, which is what M3 set out to test.
  `DocumentWriter` is deliberately not implemented yet.
- Word's `w:jc` is lowered as **direction-relative**: `left`/`right` become
  `Start`/`End`, because Word evaluates them against `w:bidi` whatever the
  standard says ([MS-OE376] Part 4 §2.3.1.13, note b). One consequence is
  worth stating outright — `alignment-incoherent` is structurally silent on
  DOCX, since a Word author cannot write the defect it reports. Reading
  `left` as a physical edge would have raised it on every left-aligned Arabic
  paragraph in Word.
- `is_true` moved from `pptx` to `token`, the format-neutral layer. `ST_OnOff`
  is defined once in ECMA-376 and names no element, so both vocabularies now
  read a document's booleans through one definition rather than Word's reader
  depending on PowerPoint's.

- **A container's direction can now be inherited, and an inherited one that
  contradicts the text is reported.** `container-direction` used to treat any
  inherited direction as the design and stay silent, because no adapter could
  produce one. A Word table style can, so the rule applies
  [ADR 0007](docs/adr/0007-an-inherited-default-is-not-a-choice.md) §1's
  agreement test: a column order that agrees with the text is silent, one that
  contradicts it is reported exactly as an absent one and names the style that
  supplied it. No `.pptx` reads differently — no PowerPoint container can
  inherit.
- Revision records are no longer read as the document. `w:pPrChange`,
  `w:tblPrChange` and the rest of the `*Change` family hold the properties as
  they stood *before* a tracked change, in the same elements that state them
  now and written after them — so a paragraph whose alignment had been revised
  reported the value it no longer has, and a table would have taken its column
  order from a layout somebody had already corrected.

[ECMA-376]: https://ecma-international.org/publications-and-standards/standards/ecma-376/
[MS-OE376]: https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/26ecf09a-0f0b-4574-9907-ebd1ddf3015f

- **`mirsam-ooxml::package`** — the shared OOXML package layer, and the
  round-trip guarantee the repair milestone is built on. A rewrite copies every
  entry it was not asked to edit as already-compressed bytes, so no part can be
  silently re-encoded. Refuses to overwrite its own source, writes through a
  temporary and renames into place, and rejects an edit naming a part the
  package does not contain rather than discarding it.
- `tests/fixtures/torture.pptx`, the M1 acceptance deck: `mc:AlternateContent`,
  an embedded chart and its `.xlsx` workbook, speaker notes, a
  percent-encoded item name, and four compression settings across 25
  entries. Reproducible via
  `scripts/make-torture-fixture.py` (`make fixtures`).
- `tests/fixtures/clean.pptx`, a correctly marked deck the tool must leave
  alone, so exit code `0` from `audit` is provable rather than assumed.
- A CLI suite covering the exit-code contract, which previously had no test at
  any level.

- **`mirsam-ooxml::rewrite`** — token-stream repair for every `Fix` variant.
  Attributes are spliced in their raw bytes rather than rebuilt, so
  neighbouring attributes keep their exact quoting; inserted children are
  placed by DrawingML schema rank.
- **`NormalizePresentationForms` is expressed.** Pre-shaped Arabic
  Presentation Forms in a run are replaced by the logical-order codepoints
  they stand for, one character at a time, through
  `mirsam_core::script::normalize_presentation_forms`; a run without a form
  is not rewritten and keeps its character references verbatim. Hamza forms
  come back precomposed (U+FE83 becomes U+0623), and nothing beside a form —
  a combining mark the author placed, a Latin ligature, a word ligature — is
  touched. `mirsam-core` gained `unicode-normalization` for this, used only
  on single flagged characters; the decision, the measured cost and the
  reason whole-string NFKC was rejected are in
  [ADR 0005](docs/adr/0005-presentation-forms-via-unicode-normalization.md).
  On the corpus deck this moves the one skipped repair to applied, and the
  written deck audits clean under `--strict`.
- **`alignment-unset`** and **`repair --align`.** Right-to-left text with
  no alignment of its own takes one from a layout the tool cannot yet read;
  on an English template that is the left edge. It is reported as a *note*
  — never blocking, `--strict` or not — and repaired only when asked, with
  `--align`, because what the paragraph inherits may be a layout's design.
  Decided on visual evidence from the first application check (#6, #8) and
  recorded in
  [ADR 0006](docs/adr/0006-judge-from-the-text-not-the-template.md): a
  paragraph is judged from its own letters, never from an assumed template.
  The golden corpus repairs under `--align`, and the repaired corpus deck
  now carries the alignment its correctly authored twin has.
- **`container-direction`.** A container is a unit of its own kind beside the
  paragraphs inside it: its text is the text it lays out, its direction is its
  own, and that direction decides which side the reader starts on. Two
  containers so far — a **table** (`a:tblPr/@rtl`, which decides whether the
  first column sits on the right or the left) and a **text body in two or
  more columns** (`a:bodyPr/@rtlCol`, which decides which column the reader
  starts in; a single-column body is not a container, because `rtlCol` on it
  changes nothing a reader sees). A container whose text reads right-to-left
  but which declares no direction, or declares the contrary one, is a warning
  with a repair that sets that direction and nothing else — the paragraphs
  inside stay the paragraph rules' business, because DrawingML does not make
  them inherit from their container. Judged from the letters, like a
  paragraph. Tables were found by a person looking at the repaired corpus
  deck (#8 follow-up); columns are [#12](https://github.com/aenawi/mirsam/issues/12).
  Unit ids are `<part>#tbl<n>` and `<part>#cols<n>`; `Rule::applies_to` lets
  a rule say which kind it judges, so no paragraph rule ever sees a
  container. The corpus's broken decks carry a table and a two-column body
  with no direction so the rule is exercised, and their correctly authored
  twins keep `rtl="1"` and `rtlCol="1"`.
- **Chart text containers**, the third kind of container and the first whose
  text is not paragraphs at all
  ([#18](https://github.com/aenawi/mirsam/issues/18)). A chart's category
  labels and series names are cached strings, not `a:p` elements, and the
  direction they are drawn in belongs to `c:catAx/c:txPr`,
  `c:legend/c:txPr` or `c:dLbls/c:txPr` — which most generated charts do not
  have at all, so Arabic labels are drawn with no direction selected. Found
  by a person opening the corpus deck in PowerPoint 2016. `mirsam-ooxml::chart`
  is a second pass over any part whose root is `c:chartSpace`; ids are
  `<part>#catax<n>`, `#legend<n>` and `#dlbls<n>`, and the repair creates the
  whole `c:txPr` in schema position when there is none. What a container
  draws is read from the file rather than assumed: an axis draws the
  categories of the chart that names it in `c:axId`, a legend its series'
  names (or its categories, on a pie), data labels whichever of those their
  `c:showCatName` / `c:showSerName` flags turn on. A value axis draws
  numbers and the chart-level `c:txPr` draws nothing of its own, so neither
  is a unit. The torture deck's chart already carried the defect; its report
  and its repair now show it.
- **`direction-mismatch` gains a warning tier.** An explicit direction
  contrary to the text's own is reported even when the letter order comes
  out identical — pure Arabic marked left-to-right — because the paragraph
  direction still decides which edge is the start and where punctuation
  lands, and no alignment repair can be lowered correctly while it is
  wrong. The error tier, proven by two differing renderings, is unchanged.
- **`mirsam repair <in> <out>`** — writes a repaired copy and audits it,
  reporting the audit of the input beside the audit of the file actually
  written. `--lang` chooses the language tag, `--font` the complex-script
  typeface, `--convert-bullets` opts into replacing typed bullets with native
  lists, `--force` replaces an existing output. Refuses to overwrite its
  input under any flag, refuses an existing output without `--force`, and
  refuses an output whose extension differs from the input's. The exit code
  follows the after-audit, with `--strict` promoting warnings, so CI can run
  `repair` where it ran `audit`. `--format json` carries the options, every
  repair applied, every repair the adapter could not express, and both
  audits.
- **`DocumentWriter` for PPTX.** `PptxDocument::apply` groups repairs by part
  and paragraph, rewrites each part once and stages nothing unless every part
  succeeds; `write` copies every unedited entry raw. The port gained a default
  `supports` method, so a fix an adapter cannot express yet is reported as
  not applied instead of failing the whole run.
- **`RepairOptions`** and `Engine::with_options` — the authoring decisions a
  repair needs (language tag, complex-script typeface, whether to convert
  bullets), configured on the rules that propose the fixes rather than in the
  CLI. `complex-font-missing` becomes fixable only once a typeface is chosen.
- `Fix` and `Alignment` implement `Display`; `Repair` and `RepairOptions`
  serialise.
- **The golden corpus** (`crates/mirsam-cli/tests/golden.rs`). Every deck
  under `tests/fixtures/` has a committed `<deck>.expected.json` recording
  the audit, the repair under `--convert-bullets --font Dubai`, a tag-level
  diff of every package entry the repair changed, and the exit codes. The
  suite regenerates each report and fails on any difference, showing it as a
  diff; a deck without a report fails, and so does a report without a deck.
  `make golden` regenerates the reports and refuses to under `CI`, so a
  change in behaviour can only land inside the commit that explains it.
- `tests/fixtures/quarterly-report.pptx`, the first corpus deck shaped like
  a real one — six slides on PowerPoint's default template, with every
  defect the rule set knows spread across placeholders, a text box, a
  grouped text box, a table and speaker notes, and one paragraph pasted
  from a PDF with pre-shaped presentation forms — and
  `quarterly-report-correct.pptx`, the same deck authored correctly, which
  the tool leaves completely alone. Generated deterministically by
  `scripts/make-corpus.py` (`make corpus`).

- **`mirsam-ooxml::rels`** — the package relationship graph, and the first
  half of the inheritance milestone. It reads every `_rels/*.rels` and
  answers, for any part, which parts it inherits from and in what order:
  slide → layout → master → theme, notes slide → notes master → theme.
  `PptxDocument::relationships()` exposes it. No report changes yet — walking
  the chain to resolve properties is the next item — so the golden corpus is
  untouched.

  What a part *is* comes from the relationship type pointing at it, never
  from its directory: OPC does not require `ppt/slides/`, and a name match
  cannot settle the ambiguity that matters — a slide master relates to its
  layouts as well as its theme, so following the first relationship upward
  walks a master back down into a layout. Types are matched against the full
  standard namespace, so a Microsoft extension of the same name is not
  mistaken for a standard one. Targets resolve to the item names the ZIP
  actually stores, percent-encoding included, because the only useful thing
  to do with a resolved target is read that part. A cycle terminates the walk
  instead of hanging.

- **`mirsam-ooxml::inherit`** — property chain resolution, the second half of
  the inheritance milestone and the answer to #8. A paragraph that states no
  direction or alignment of its own now takes one from the list style on its
  shape, from the matching placeholder on its slide layout, from the same
  placeholder on the master, and last from the master's `titleStyle`,
  `bodyStyle` or `otherStyle` — `notesStyle` on a notes slide. A shape that is
  not a placeholder at all takes `otherStyle`; the placeholder match follows
  `@idx` first, with an absent `@idx` meaning index zero and `@type`
  defaulting to `body` as the schema defaults it.

  Resolution happens in the adapter, so `mirsam-core` still performs no I/O.

- **Nine list levels, selected by `a:pPr/@lvl`.** Every style source states its
  properties once per level, `a:lvl1pPr` through `a:lvl9pPr`, and a paragraph
  now reads the level it is actually at rather than always the first — at each
  hop of the walk, not only at the master. `@lvl` is zero-based, so `lvl="1"`
  reads `lvl2pPr`, and evidence cites the level it read:
  `ppt/slideMasters/slideMaster1.xml bodyStyle/lvl2pPr@rtl`. A level a source
  does not state is not answered by that source's first level — PowerPoint's
  own fallback there is its application default — so the walk carries on
  instead of reporting a value no reader will see.

- **The complex-script font slot resolves, through the theme where it has to.**
  A master naming a typeface in `a:lvlNpPr/a:defRPr/a:cs` now supplies it to
  the paragraphs below, and a real master names a *reference* — `+mn-cs`, into
  the theme's `a:fontScheme` — which `mirsam-ooxml::inherit::FontScheme`
  reads through `RelationshipGraph::theme_of`. A finding names the theme
  rather than the master that pointed at it, because the theme is where the
  typeface a reader will see can be checked in one look.

  A reference the theme answers with `<a:cs typeface=""/>` — which is what the
  stock Office theme states — resolves to nothing rather than to the empty
  string, so `quarterly-report.pptx` keeps all four of its
  `complex-font-missing` warnings. The Latin slot is deliberately not
  inherited: `complex-font-missing` fires only where a Latin font is chosen,
  and inheriting a template's `+mn-lt` would manufacture that precondition on
  every Arabic paragraph in every deck.

  An inherited `lang` is still unresolved, and deliberately: ADR 0007's
  agreement test is stated for direction and alignment, and there is no
  decided answer for an inherited language tag that disagrees with the letters.

### Changed

- **`repair` writes `ar-AE` where it used to write `ar-SA`.** This is the tag
  that answers `language-missing`, on Arabic text with no language tag or a
  non-Arabic one, and `--lang` still chooses another. Text already marked with
  any `ar-*`, `ar-SA` included, is correct and is left alone.
- **`Alignment::is_rtl_coherent` answers `false` for `End`.** It called every
  direction-relative alignment legitimate, and the end edge of right-to-left
  text is the left one.
- **`--version` carries attribution, and a bare invocation prints help.** The
  long form names the copyright holder, the licence and the repository;
  `-V` stays the bare `mirsam 0.1.0`, so anything parsing it is unaffected. The
  strings come from Cargo metadata rather than a second copy that can drift
  from `Cargo.toml`. Attribution is something a reader asks for, so no run that
  produces a report prints a banner ahead of it — a header on stdout is a
  header in whatever the pipe on the other end is parsing. `mirsam` with no
  arguments now prints the help to *stderr* and exits `2` (`exit::USAGE`),
  which leaves stdout empty for the same reason.
- **The conformance suite states a table of two cells where it stated one.** A
  one-cell table has no column order in any format; PowerPoint and Word happen
  to emit a container for it anyway, and Excel does not, because a worksheet's
  grid is a container only where the sheet has more than one column of text. The
  four cases that stated a degenerate table now state a real one, which is a
  situation that proves more rather than less.
- **Four refusals join the committed list, and one assertion widens.** A native
  list and two paragraphs in different languages are Excel's alone to refuse;
  a direction-relative alignment and an unevenly filled pair of font slots are
  now refused by Excel beside PowerPoint and HTML respectively.
  `alignment-incoherent` is asserted on three formats where it was asserted on
  two — `.xlsx` can write a hard left edge, and reports it identically.
- `rels::Role::Presentation` is now `Role::OfficeDocument`, and
  `RelationshipGraph::presentation` is `office_document`. One relationship type
  reaches the main part of both formats, and a `Presentation` role on
  `word/document.xml` would be the graph misreporting what it read.
- **The token-rewrite scaffold is now `mirsam-ooxml::token`**, a module that
  names no element (PLAN M3 3.1). Reading a part into events and writing it
  back, `passthrough`, the raw-byte attribute splice, element lookup and
  ranges, schema-ranked child creation and run-text rewriting all moved there
  from `rewrite`, which keeps its public API and is now what it always was:
  DrawingML's repair vocabulary, performing no XML editing of its own. Where
  the scaffold had `a:t` it now takes the element name as an argument, and
  `remove_controls` / `normalize_presentation_forms` became the vocabulary-free
  `remove_at_offsets` / `map_runs`. A second OOXML format reuses this rather
  than reimplementing it, exactly as it already reuses `package`. Sixteen new
  tests drive the scaffold entirely in WordprocessingML, which is the only way
  to prove no DrawingML name is left in it. No report or byte of output
  changed.
- `rewrite::passthrough` moved to `token::passthrough`.
- **An inherited value that agrees with the text now silences its finding, and
  one that contradicts it keeps it** ([ADR 0007](docs/adr/0007-an-inherited-default-is-not-a-choice.md)).
  Arabic under an `rtl="1"` master is the layout doing its job and is no
  longer reported; Arabic under an English template's untouched `rtl="0"` is a
  default nobody aimed at the text and is reported exactly as an absent one
  is, at the same severity. `alignment-unset` reads the same way: a layout
  that centres or right-aligns is silent, `algn="l"` under right-to-left text
  is not. That retires ADR 0006's cost note — `repair --align` no longer
  proposes pushing a centred title to the right edge.

  In the corpus: the three RTL-mastered decks lost every paragraph-level
  `direction-unset` and `alignment-unset` finding they had;
  `quarterly-report.pptx` kept all seven `direction-unset` warnings with the
  reason changed, and lost the four `alignment-unset` notes on its centred
  titles; `quarterly-report-correct.pptx` is still clean. Every committed
  report regenerated.

- **`Evidence` gains `inherited_from`**, naming the part and property that
  supplied a value the unit did not state —
  `ppt/slideMasters/slideMaster1.xml bodyStyle/lvl1pPr@rtl`. A finding on an
  inherited value is not checkable without it. The field is additive and
  `null` on every finding about a value the unit stated itself, so the JSON
  report gains a key and loses none.

- **`Resolved::Inherited` carries an `Origin`.** `Inherited(T)` is now
  `Inherited(T, Origin)`, where `Origin` is the part and property that
  supplied the value. Source-breaking for anything constructing or matching
  the variant; `Resolved::effective`, `is_unset` and `is_explicit` are
  unchanged, and `origin()` and `is_inherited()` are new.

- **`direction-mismatch` does not report an inherited direction.** It reports a
  direction the author wrote, or — where none is written, and none that agrees
  with the text is inherited — what the renderer would auto-detect. Judging by
  an inherited direction that contradicts the text would turn five of
  `quarterly-report.pptx`'s warnings into errors on the strength of a template
  default; those paragraphs are reported by `direction-unset` at warning
  severity, naming the master (ADR 0007 §3).

- `pptx::scan_xml` resolves nothing, because a caller holding one part has no
  package and so no chain. `pptx::scan_xml_with` takes a `StyleIndex` for
  callers that do.

- **A theme reference is no longer reported as a typeface.** A run writing
  `<a:cs typeface="+mn-cs"/>` used to put `complex_font: "+mn-cs"` in the
  report, naming a font nobody has. It now resolves through the theme, or —
  where there is no theme to read, as in `pptx::scan_xml` — stays `Unset`.

- `tests/fixtures/torture.pptx` writes its master's complex-script slot both
  ways a real deck does: `+mj-cs` in `titleStyle` and `+mn-cs` in `bodyStyle`,
  the literal `Dubai` in `otherStyle`. A byte change with no report change, so
  the corpus exercises the theme reference rather than only the literal name.

### Fixed

- **Arabic was taken for English for the length of a name in it.** Which way a
  text reads was judged by counting its letters, so the heading
  `الربط مع Salesforce وHubSpot` was an error for being right to left. A line of
  code with a long Arabic label was one for being left to right, and an Arabic
  table of identifiers for its column order. `repair` then turned each of them
  round. Words are counted now, code is known by its shape and indentation, and
  acronyms, currencies and units do not count against Arabic.

  Where the words still do not settle it, as in `Microsoft Teams للاجتماعات`, a
  direction somebody declared stands and is not reported. With none declared, the
  finding is a `direction-unset` warning that says so. `mirsam explain` says it
  too, as `direction_settled` in JSON. `bidi::dominant_direction` is gone from
  `mirsam-core`, and `reading::of_text` replaces it. Reasoning, costs and limits
  are in [ADR 0013](docs/adr/0013-a-text-reads-the-way-its-words-do-or-is-left-open.md).
- **`repair` could delete letters from an Excel cell.** `&`, `<`, `>` and any
  letter stored as a number were left out of a cell's text as it was read, and the
  writer counted them. In a cell with one of those ahead of a bidi control or a
  padding tatweel, `repair` removed the wrong characters and could report the
  result clean. Removing controls needs no flag, so a plain `repair` did it. Both
  sides count the same text now. The audit also missed Arabic that a workbook
  stores as numbers, and reads it now.
- **Correct text was blocked for opening on a word of the other script.** An
  Arabic sentence beginning with "GPS" was a `direction-mismatch` error when its
  right-to-left direction came from a Word style, a slide master or the page
  around it, and so was an English sentence opening on an Arabic name. The rule
  set every inherited direction aside and guessed from the first letter, which
  is what a renderer does only when nothing states one. An inherited direction
  that agrees with the text is now the one the text is judged by.
  `isolation-missing` made the same guess, so in such a paragraph it reported
  runs that were fine and missed runs that were not. The Word and HTML documents
  the tool must leave alone each carry a sentence like this now.

  Two cases still go by the first letter, because the application does: a CSS
  box under `unicode-bidi: plaintext`, and an Excel cell that states no reading
  order. The second follows Microsoft's notes on the format and has not been
  checked in Excel. A `direction-unset` finding on either no longer names the
  page or the sheet where that is not what orders the text.
- **`repair` moved text to the other side of the page in Word.** Arabic aligned
  `right` with no `w:bidi` is on the right edge. Writing the missing direction
  turned that same `right` into the left edge, and the audit of the repaired
  copy reported it clean. A mostly English sentence wrongly declared
  right-to-left was moved the opposite way. The start edge is now written
  together with the direction wherever the text would otherwise move, whether
  the paragraph states the alignment itself or takes it from a style. It does
  not need `--align`, because the text stays where its author put it.
- **The Word corpus aligned its correct Arabic to the wrong edge.**
  `quarterly-review-correct.docx`, the document the tool must leave alone,
  stated `end` on its Arabic paragraphs. It states `start` now, and
  `quarterly-review.docx` gains the three cases above: the end edge under a
  correct direction, under a wrong one, and from a style.
- **`make validate-fixtures` reported a part that was there (#21).**
  `check_container` unquoted a relationship target and then looked for the
  result among the *raw* ZIP item names, so every percent-encoded part looked
  missing — `torture.pptx` had been red since it gained one. A relationship
  resolves against part names, and a part name is the decoded item name;
  both sides are decoded now, as `check_package` in
  `make-torture-fixture.py` already did. `scripts/validate-ooxml.py
  --self-test` guards the repair with three in-memory packages — an encoded
  target that resolves, and an encoded and a plain one that do not — so a
  check that stops reporting anything fails as loudly as the bug did.
  `make validate-fixtures` runs it before the corpus.
- **The audit was silent on right-to-left paragraphs left on the left edge
  by their layout (#8).** Found by a person opening the repaired corpus deck
  beside its correctly authored twin: the only difference on every Arabic
  paragraph was `algn="r"`. See `alignment-unset` and the `direction-mismatch`
  warning tier above.
- **`presentation-forms` reported characters no repair could change.** The
  predicate was a range check over the two Presentation Forms blocks, which
  also matched U+FEFF (a byte-order mark that leaked into a run), the ornate
  parentheses, the pedagogical symbol dots and sixty unassigned codepoints.
  A run with a stray BOM was reported as pre-shaped text and marked fixable;
  once the repair existed it would have applied, changed nothing, and been
  reported again by the after-audit. A character is now a presentation form
  exactly when the repair will change it, so the rule and the repair share
  one definition.
- **`Fix` did not serialise.** It was declared internally tagged, which
  serde cannot do for a newtype variant carrying a string or a list:
  `SetDirection(Rtl)` came out as `{"kind":"set_direction","rtl":null}` and
  `RemoveControls` failed outright. Nothing emitted it before `repair`. It is
  adjacently tagged now, `{"kind": …, "value": …}`, matching `Resolved<T>`.
- A direction-relative alignment repair was lowered against the paragraph's
  own `rtl` attribute alone. A left-aligned paragraph inheriting its
  direction from its body therefore had `Start` lowered to the *left* edge —
  the defect being repaired. The writer now passes the scanner's resolved
  inheritance into the rewriter.
- The rewriter applied text repairs in the order the plan listed them, so a
  bullet conversion ahead of a control removal shifted the control's offset
  and the removal missed. Controls are now always removed first.
- `language-missing` accepted any tag beginning with `ar`, including `arn`
  (Mapudungun). The primary subtag itself must now be `ar`.

- **Text written as character or entity references was invisible.** quick-xml
  reports `&#1585;` as an event of its own, and the PPTX scanner read only
  `Event::Text`, so a run stored that way — a routine encoding for Arabic in
  Office documents — arrived empty and was dropped as a blank paragraph. Such
  paragraphs produced no text unit and therefore no findings: a deck could be
  thoroughly defective and audit as clean. The scanner and the rewriter both
  read `Event::GeneralRef` now.
- `alignment-incoherent` proposed `Alignment::End` for right-to-left text
  aligned left. The end edge in RTL *is* the left edge, so applying the fix
  reproduced the defect it reported. It now proposes `Alignment::Start` — the
  side reading begins on — which stays direction-relative, as intended.
- `audit` on a format mirsam does not read yet returned `3` (document
  unreadable) where `README.md` and `AGENTS.md` both promise `2` (bad
  invocation). Exit codes are now selected by matching the error's *type*
  rather than by searching its rendered message, so the contract no longer
  depends on wording — or on text that happens to appear in a user's document.
- A missing file reported itself as an "unsupported or malformed document",
  which it is not, and repeated its own path. It now has its own error variant.

### Changed

- **Word ligatures are reported, not expanded.** U+FDF0–U+FDFF (ﷺ, ﷼, ﷽ and
  their kin) are content the author chose; expanding ﷺ to the eighteen
  codepoints of its phrase would rewrite what they wrote. They are now a
  *warning* under `presentation-forms` — many fonts lack the glyph, and a
  search for the spelled-out phrase will not match — with no fix attached.
  Before, they were an error with a repair that could not be made.
- `presentation-forms` findings carry the offending codepoints as `U+XXXX`
  in `evidence.offenders`, so a reviewer can verify them without rendering
  the text.
- The PPTX adapter reads through `package::Package` instead of opening the ZIP
  itself, so audit and repair cannot drift apart. `pptx::read_part` and
  `pptx::source_path` are superseded by `Package::read_text` /
  `Package::read_bytes` and `PptxDocument::path`.
- A malformed package is now rejected when it is opened rather than when it is
  scanned. The exit code is unchanged (`3`).

- `scripts/validate-ooxml.py` and `make validate-fixtures` — validate every
  corpus deck against the published ECMA-376 transitional schemas, plus the
  OPC container around them. The schemas are fetched once into
  `target/ooxml-schemas/`; nothing is vendored. Not run in CI, because it
  needs the network; `corpus_packages.rs` covers the same ground there.
- `make fixtures` regenerates the hand-built decks and their reports, the way
  `make corpus` already did for the generated ones.

### Fixed

- **`torture.pptx` made PowerPoint 2016 offer to repair it** (#9, the
  remaining cause). The deck carried a media part named `صورة.png`, and
  PowerPoint 2016 does not resolve a relationship to a part whose name has
  a non-ASCII octet — raw UTF-8 or percent-encoded, in the item name, the
  `.rels` target or both, Arabic or a single Latin letter. It prompts to
  repair, and a picture shape showing the part reports "The picture can't
  be displayed". Found by a person on PowerPoint 2016 across a 23-deck
  bisect: additive, subtractive, then every encoding of that one name.
  Every one of those decks validated against the ECMA-376 schemas, so
  schema validity is now known to be necessary and not sufficient. The
  part is now `ppt/media/my%20image.png`: still percent-encoded, so a
  rewriter that decodes item names is still caught, and proven to open.
  The fixture guard asserts an encoded name is present and that no item
  name leaves ASCII; the generator's own check refuses one. What mirsam
  reports and writes on the corpus is unchanged.
- **The three hand-built corpus decks were not valid OOXML** (#9).
  `torture.pptx` made PowerPoint offer to repair it *before* mirsam touched
  it, which meant the M1 application check — "PowerPoint opens the result
  without a repair prompt" — could not be asked of it either way.
  `clean.pptx` and `broken-arabic.pptx` had the same class of defect. Against
  the ECMA-376 schema: every `p:spTree` was missing the `p:grpSpPr` required
  after `p:nvGrpSpPr`; the theme carried a font scheme but neither of the
  colour and format schemes, and its font collections had no `a:ea`; the bar
  chart had neither of its `c:axId`s nor the axes they name; the notes slide
  had no notes master; `docProps/core.xml` and `docProps/app.xml` were
  untyped and unrelated; `clean.pptx` and `broken-arabic.pptx` had
  relationships pointing at parts that were not in the package. All three are
  regenerated and now validate, and every deck keeps the hazards it carried —
  what mirsam reports and writes on the corpus is byte-for-byte unchanged, so
  no expected report moved.
- `crates/mirsam-ooxml/tests/corpus_packages.rs` asserts the structural half
  of "an application would open this" over the committed decks on every
  `cargo test`, so a regenerated fixture cannot quietly lose it again.

### Notes

- **Application check, run by a person on 2026-09-03 (#6).** PowerPoint
  opened the repaired `quarterly-report.pptx` without a repair prompt.
  `torture.pptx` prompted before any repair, so that half was inconclusive.
  The fixture was the cause and is fixed (#9). **Second pass, 2026-09-04,
  PowerPoint 2016 on Windows 10:** `clean.pptx`, `broken-arabic.pptx` and
  their repaired copies open without a prompt and render right-to-left; the
  repaired `quarterly-report.pptx` renders every Arabic slide right-to-left
  with the table's first column on the right; `torture.pptx` still
  prompted, and the bisect named the media item name above. The torture
  deck's left-to-right title before repair is its seeded
  `direction-mismatch`, and the repaired copy showed it right-to-left. The
  regenerated `torture.pptx` and its repaired copy, with the media part
  renamed, then opened without a prompt, the repaired one with its title
  right-to-left. The M1 application check is verified on every corpus
  deck. The same pass found chart category-axis labels with no text
  properties and no direction, which no rule sees yet. The repaired deck's
  Arabic paragraphs keep the template's left alignment, which the audit does
  not yet report (#8). The tests prove structural correctness; this is the
  record of what was actually seen.

- **Invariant 2 is narrowed, ahead of 2.2:**
  [ADR 0007](docs/adr/0007-an-inherited-default-is-not-a-choice.md). An
  English template's slide master says `rtl="0" algn="l"` in all three text
  styles, and both PowerPoint-authored corpus decks sit on that same master —
  including the correctly authored one, which inherits none of it and writes
  `rtl="1" algn="r"` on every Arabic paragraph itself. So a master's `rtl="0"`
  is a template default nobody aimed at the text, not a design decision. Read
  literally, "a rule that fires on `Inherited` is a bug" would make every
  Arabic finding on `quarterly-report.pptx` vanish the moment M2 can resolve
  the chain — the tool reporting *less* after learning to see more.
  `Inherited` now counts as a choice only where it *agrees* with the text:
  Arabic under `rtl="1"`, or under a layout that centres or right-aligns it,
  stays silent; `rtl="0"` or `algn="l"` under Arabic is reported as an absent
  value is, and names the part that supplied it. Decided by the maintainer on
  three questions worked through the corpus. `AGENTS.md` and `PLAN.md`'s
  standing rule 2 are restated to match. No code changed with the ADR; 2.2 is
  what implements it.

## [0.1.0] — 2026-09-02 · "Steppe Eagle"

Foundation release. Audit only, PowerPoint only — the architecture proven
end-to-end on one format before it is generalised.

### Added

- **`mirsam-core`** — Arabic script, bidi and typography engine with no I/O.
  - `Resolved<T>` property model distinguishing explicit, inherited and unset
    values, so inherited formatting is never reported as missing.
  - UAX#9 resolution via `unicode-bidi`: `resolve`, `auto_direction`,
    `dominant_direction`, `order_differs`.
  - Arabic script detection, presentation-form detection, and bidi-control
    scanning that deliberately preserves ZWJ and ZWNJ.
  - `Rule` trait and engine with eight default rules.
  - `DocumentReader` / `DocumentWriter` ports, split so read-only formats are
    never obliged to implement repair.
- **`mirsam-ooxml`** — PPTX reader over a `quick-xml` token stream.
- **`mirsam-cli`** — `audit`, `explain` and `rules`, with text and JSON output
  and stable exit codes (`0` clean, `1` findings, `2` usage, `3` unreadable).

### Notes

- `direction-mismatch` reports a defect only when the resolved visual order
  actually differs, rather than when an attribute is absent. On the reference
  fixture this yields one error where attribute-based checking reported eight.
- Inheritance resolution through layouts and masters is milestone M2; until it
  lands, an absent property is reported as a warning rather than an error.

No `v*` tag has been pushed yet, so `0.1.0` below names the foundation
described in `VERSION` rather than a downloadable release. Tagging and
publishing are milestone M7; the compare links go in with the first tag.

[Unreleased]: https://github.com/aenawi/mirsam/commits/main
[0.1.0]: https://github.com/aenawi/mirsam/commits/main
