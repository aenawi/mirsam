//! The exit-code contract.
//!
//! `README.md` and `AGENTS.md` both tell callers to branch on the exit code and
//! never to parse the human output. That makes these four numbers a public API,
//! and public APIs need tests: the codes were previously decided by searching
//! the rendered error message for a substring, so `mirsam audit notes.md`
//! returned 3 ("document unreadable") where the documentation promised 2 ("bad
//! invocation") — a silent breach no unit test could see, because the defect
//! lived in the wiring between `run` and `main`.

use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_mirsam");

/// The documented codes, restated here so a change to `main.rs` has to be a
/// deliberate change to this contract as well.
mod exit {
    pub const OK: i32 = 0;
    pub const FINDINGS: i32 = 1;
    pub const USAGE: i32 = 2;
    pub const UNREADABLE: i32 = 3;
}

struct Output {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(args: &[&str]) -> Output {
    let out = Command::new(BIN)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("could not run {BIN}: {e}"));
    Output {
        code: out.status.code().expect("process was killed by a signal"),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// A scratch directory that removes itself.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mirsam-cli-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self, name: &str, contents: &[u8]) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, contents).unwrap();
        path.to_string_lossy().into_owned()
    }
    /// A path inside the directory, not yet created.
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
    /// A private copy of a fixture, for tests that must not touch the original.
    fn copy_of(&self, fixture_name: &str) -> String {
        let path = self.0.join(fixture_name);
        std::fs::copy(fixture(fixture_name), &path).unwrap();
        path.to_string_lossy().into_owned()
    }
}

fn parse_json(out: &Output) -> serde_json::Value {
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "--format json emitted invalid JSON: {e}\nstdout:\n{}\nstderr:\n{}",
            out.stdout, out.stderr
        )
    })
}

fn rule_ids(diagnostics: &serde_json::Value) -> Vec<String> {
    diagnostics
        .as_array()
        .expect("a diagnostics array")
        .iter()
        .map(|d| d["rule"].as_str().unwrap().to_string())
        .collect()
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ------------------------------------------------------------------ exit 0

#[test]
fn a_correctly_marked_deck_exits_zero() {
    let out = run(&["audit", &fixture("clean.pptx")]);
    assert_eq!(out.code, exit::OK, "stdout:\n{}", out.stdout);
    assert!(out.stdout.contains("PASS"), "stdout:\n{}", out.stdout);
}

#[test]
fn a_correctly_marked_deck_exits_zero_under_strict() {
    // --strict promotes warnings to blocking. A deck with nothing to report
    // must survive it, or `--strict` is unusable in CI.
    let out = run(&["audit", &fixture("clean.pptx"), "--strict"]);
    assert_eq!(out.code, exit::OK, "stdout:\n{}", out.stdout);
}

#[test]
fn rules_and_explain_exit_zero() {
    assert_eq!(run(&["rules"]).code, exit::OK);
    assert_eq!(run(&["explain", "GPS يعتمد عليه النظام"]).code, exit::OK);
}

#[test]
fn explain_says_which_way_a_text_reads_and_whether_that_is_settled() {
    for (text, direction, settled) in [
        ("GPS يعتمد عليه النظام", "rtl", true),
        ("Microsoft Teams للاجتماعات", "ltr", false),
    ] {
        let out = run(&["explain", text, "--format", "json"]);
        assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
        let json = parse_json(&out);
        assert_eq!(json["dominant_direction"], direction, "{text}");
        assert_eq!(json["direction_settled"], settled, "{text}");

        let doubt = run(&["explain", text]).stdout.contains("do not settle it");
        assert_eq!(doubt, !settled, "{text}");
    }
}

// ------------------------------------------------------------------ exit 1

#[test]
fn a_deck_with_findings_exits_one() {
    let out = run(&["audit", &fixture("torture.pptx")]);
    assert_eq!(out.code, exit::FINDINGS, "stdout:\n{}", out.stdout);
    assert!(out.stdout.contains("FAIL"), "stdout:\n{}", out.stdout);
}

// ------------------------------------------------------------------ exit 2

#[test]
fn an_unsupported_extension_is_a_usage_error_not_an_unreadable_document() {
    // The regression this suite exists for. A format mirsam does not read yet
    // is the caller's mistake, not a broken file: 2, never 3.
    let scratch = Scratch::new("ext");
    let path = scratch.file("notes.md", b"# not a deck");

    let out = run(&["audit", &path]);
    assert_eq!(
        out.code,
        exit::USAGE,
        "expected USAGE for an unsupported extension\nstderr:\n{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("md"),
        "the error should name the extension:\n{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("ROADMAP"),
        "the error should point at the roadmap:\n{}",
        out.stderr
    );
}

#[test]
fn a_file_that_merely_looks_unreadable_is_still_classified_by_type() {
    // Guards against classifying by substring again: this document's own text
    // contains the words a message-matching implementation would key on, yet it
    // is a genuinely unreadable .pptx and must be 3.
    let scratch = Scratch::new("decoy");
    let path = scratch.file("decoy.pptx", b"no adapter for extension");

    assert_eq!(run(&["audit", &path]).code, exit::UNREADABLE);
}

#[test]
fn a_missing_subcommand_or_argument_is_a_usage_error() {
    assert_eq!(run(&[]).code, exit::USAGE);
    assert_eq!(run(&["audit"]).code, exit::USAGE);
    assert_eq!(run(&["nosuchcommand"]).code, exit::USAGE);
}

// ------------------------------------------------------------------ exit 3

#[test]
fn a_missing_file_is_unreadable() {
    let out = run(&["audit", "/nonexistent/deck.pptx"]);
    assert_eq!(out.code, exit::UNREADABLE, "stderr:\n{}", out.stderr);
    assert!(
        out.stderr.contains("no such file"),
        "stderr:\n{}",
        out.stderr
    );
    // The path belongs in the context, once.
    assert_eq!(
        out.stderr.matches("no such file").count(),
        1,
        "the message stutters:\n{}",
        out.stderr
    );
}

#[test]
fn a_file_that_is_not_a_package_is_unreadable() {
    let scratch = Scratch::new("notzip");
    let path = scratch.file("broken.pptx", b"this is not a ZIP archive");
    assert_eq!(run(&["audit", &path]).code, exit::UNREADABLE);
}

// ------------------------------------------------------------------- output

#[test]
fn json_output_is_machine_readable() {
    let out = run(&["audit", &fixture("torture.pptx"), "--format", "json"]);
    assert_eq!(out.code, exit::FINDINGS);

    let value: serde_json::Value = serde_json::from_str(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "audit --format json emitted invalid JSON: {e}\n{}",
            out.stdout
        )
    });

    for key in [
        "file",
        "format",
        "strict",
        "blocking",
        "summary",
        "diagnostics",
    ] {
        assert!(value.get(key).is_some(), "missing key {key:?} in {value}");
    }
    assert_eq!(value["format"], "pptx");
    assert_eq!(value["blocking"], true);

    let diagnostics = value["diagnostics"].as_array().expect("diagnostics array");
    assert!(!diagnostics.is_empty(), "the torture deck has findings");
    for d in diagnostics {
        assert!(d.get("rule").is_some(), "a finding with no rule id: {d}");
        assert!(
            d.get("evidence").is_some(),
            "a finding a reviewer cannot verify: {d}"
        );
    }
}

#[test]
fn rules_json_lists_every_rule_with_an_id() {
    let out = run(&["rules", "--format", "json"]);
    assert_eq!(out.code, exit::OK);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("valid JSON");
    let rules = value.as_array().expect("an array of rules");
    assert_eq!(rules.len(), 20, "expected the twenty documented rules");
    for rule in rules {
        assert!(rule.get("id").is_some(), "a rule with no id: {rule}");
    }
    // The two font rules are listed whether or not this invocation could have
    // run them: `mirsam rules` describes the rule set, not the last audit.
    let ids: Vec<&str> = rules.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"font-coverage") && ids.contains(&"shaping-broken"));
}

#[test]
fn nothing_is_written_to_stdout_on_failure() {
    // A pipeline reading stdout must not receive a half-report when the
    // document could not be read at all.
    let out = run(&["audit", "/nonexistent/deck.pptx"]);
    assert!(
        out.stdout.is_empty(),
        "stdout was not empty:\n{}",
        out.stdout
    );
}

// ------------------------------------------------------------------- repair

#[test]
fn repairing_the_m0_fixture_clears_every_fixable_finding_and_is_then_a_no_op() {
    // PLAN M1 1.3 acceptance, through the binary.
    let scratch = Scratch::new("repair");
    let once = scratch.path("once.pptx");

    let out = run(&[
        "repair",
        &fixture("broken-arabic.pptx"),
        &once,
        "--convert-bullets",
        "--align",
        "--format",
        "json",
    ]);
    assert_eq!(
        out.code,
        exit::OK,
        "stdout:\n{}\nstderr:\n{}",
        out.stdout,
        out.stderr
    );
    let value = parse_json(&out);
    assert_eq!(value["format"], "pptx");
    assert_eq!(value["blocking"], false);
    assert!(
        value["before"]["summary"]["errors"].as_u64().unwrap() > 0,
        "the fixture must start with errors: {}",
        value["before"]
    );
    assert!(
        !value["repairs"]["applied"].as_array().unwrap().is_empty(),
        "nothing was applied"
    );
    assert!(
        value["repairs"]["skipped"].as_array().unwrap().is_empty(),
        "the adapter skipped repairs it should express: {}",
        value["repairs"]["skipped"]
    );

    let after = value["after"]["diagnostics"].as_array().unwrap();
    let fixable_left: Vec<_> = after.iter().filter(|d| d["fixable"] == true).collect();
    assert!(
        fixable_left.is_empty(),
        "fixable findings survived the repair: {fixable_left:#?}"
    );
    assert!(after.is_empty(), "findings remain: {after:#?}");

    // The written file audits clean on its own, through the ordinary path.
    assert_eq!(run(&["audit", &once, "--strict"]).code, exit::OK);

    // Repairing the repaired deck finds nothing to do and reproduces it byte
    // for byte.
    let twice = scratch.path("twice.pptx");
    let again = run(&[
        "repair",
        &once,
        &twice,
        "--convert-bullets",
        "--align",
        "--format",
        "json",
    ]);
    assert_eq!(again.code, exit::OK, "stderr:\n{}", again.stderr);
    let value = parse_json(&again);
    assert!(
        value["repairs"]["applied"].as_array().unwrap().is_empty(),
        "a second repair still had work: {}",
        value["repairs"]
    );
    assert!(
        std::fs::read(&once).unwrap() == std::fs::read(&twice).unwrap(),
        "a second repair changed the bytes"
    );
}

#[test]
fn repair_align_writes_the_start_edge_only_when_asked() {
    // `quarterly-report.pptx` sits on an English master whose `bodyStyle` and
    // `otherStyle` say `algn="l"`, so its Arabic paragraphs are left on the
    // edge a reader does not start from and state no alignment of their own.
    // Without the flag that is a note — reported, never blocking, never
    // written. With it, the start edge is written and the note is gone.
    //
    // Not `broken-arabic.pptx`, which since M2 has nothing to report here: it
    // sits on an `algn="r"` master, and a paragraph that inherits a coherent
    // alignment is the layout doing its job (ADR 0007 §4).
    let scratch = Scratch::new("align");

    let out = run(&[
        "repair",
        &fixture("quarterly-report.pptx"),
        &scratch.path("plain.pptx"),
        "--convert-bullets",
        // Everything else this deck can be repaired for, so that what remains
        // under `--strict` below is notes and nothing else.
        "--font",
        "Dubai",
        "--format",
        "json",
    ]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let value = parse_json(&out);
    assert_eq!(value["options"]["align"], false);
    let notes: Vec<_> = value["after"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["rule"] == "alignment-unset")
        .collect();
    assert!(
        !notes.is_empty(),
        "the fixture must carry paragraphs with no alignment of their own"
    );
    assert!(
        notes
            .iter()
            .all(|d| d["severity"] == "note" && d["fixable"] == false),
        "{notes:#?}"
    );
    // Scoped to the units this rule is about: the same deck carries
    // `alignment-incoherent` findings, whose repair writes an alignment
    // unconditionally and always has.
    let noted: Vec<&str> = notes.iter().map(|d| d["unit"].as_str().unwrap()).collect();
    assert!(
        !value["repairs"]["applied"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["fix"]["kind"] == "set_alignment"
                && noted.contains(&r["unit"].as_str().unwrap())),
        "an alignment was written on a noted paragraph without --align: {}",
        value["repairs"]["applied"]
    );
    // A note never blocks, strict or not.
    assert_eq!(
        run(&["audit", &scratch.path("plain.pptx"), "--strict"]).code,
        exit::OK
    );

    let out = run(&[
        "repair",
        &fixture("quarterly-report.pptx"),
        &scratch.path("aligned.pptx"),
        "--convert-bullets",
        "--font",
        "Dubai",
        "--align",
        "--format",
        "json",
    ]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let value = parse_json(&out);
    assert_eq!(value["options"]["align"], true);
    assert!(
        value["repairs"]["applied"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["fix"]["kind"] == "set_alignment"),
        "{}",
        value["repairs"]
    );
    assert!(
        value["after"]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["rule"] != "alignment-unset"),
        "{}",
        value["after"]
    );
}

#[test]
fn repair_never_modifies_its_input() {
    let scratch = Scratch::new("input");
    let input = scratch.copy_of("broken-arabic.pptx");
    let before = std::fs::read(&input).unwrap();

    let out = run(&[
        "repair",
        &input,
        &scratch.path("out.pptx"),
        "--convert-bullets",
    ]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    assert_eq!(std::fs::read(&input).unwrap(), before, "the input changed");
}

#[test]
fn repair_leaves_a_typed_bullet_alone_unless_asked() {
    // Converting a bullet edits the text itself, so it is opt-in. Without the
    // flag the finding must remain — reported, not silently dropped. `--align`
    // is given so the alignment notes on the same paragraphs do not crowd
    // the assertion; that flag has its own test.
    let scratch = Scratch::new("bullet");
    let out = run(&[
        "repair",
        &fixture("broken-arabic.pptx"),
        &scratch.path("out.pptx"),
        "--align",
        "--format",
        "json",
    ]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let value = parse_json(&out);

    assert_eq!(rule_ids(&value["after"]["diagnostics"]), ["literal-bullet"]);
    assert!(
        !value["repairs"]["applied"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["fix"]["kind"] == "convert_literal_bullet"),
        "{}",
        value["repairs"]
    );
    assert_eq!(value["options"]["convert_bullets"], false);
}

#[test]
fn repair_writes_the_requested_language_tag() {
    let scratch = Scratch::new("lang");
    let out = run(&[
        "repair",
        &fixture("broken-arabic.pptx"),
        &scratch.path("out.pptx"),
        "--lang",
        // Not the default, which would come back whether or not the flag was
        // read.
        "ar-EG",
        "--format",
        "json",
    ]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let value = parse_json(&out);

    let languages: Vec<_> = value["repairs"]["applied"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["fix"]["kind"] == "set_language")
        .map(|r| r["fix"]["value"].clone())
        .collect();
    assert!(!languages.is_empty(), "{}", value["repairs"]);
    assert!(languages.iter().all(|l| l == "ar-EG"), "{languages:?}");
    assert!(
        !rule_ids(&value["after"]["diagnostics"]).contains(&"language-missing".to_string()),
        "{}",
        value["after"]
    );
}

#[test]
fn repair_rejects_a_language_tag_the_rule_would_still_report() {
    // Writing `en-US` and then reporting it as missing would make the second
    // pass not a no-op, and the first pass a lie. The caller's mistake: 2.
    let scratch = Scratch::new("badlang");
    let output = scratch.path("out.pptx");
    let out = run(&[
        "repair",
        &fixture("broken-arabic.pptx"),
        &output,
        "--lang",
        "en-US",
    ]);
    assert_eq!(out.code, exit::USAGE, "stderr:\n{}", out.stderr);
    assert!(out.stderr.contains("en-US"), "{}", out.stderr);
    assert!(
        !Path::new(&output).exists(),
        "a refused repair wrote output"
    );
}

#[test]
fn repair_refuses_to_overwrite_its_source_even_when_forced() {
    let scratch = Scratch::new("source");
    let deck = scratch.copy_of("broken-arabic.pptx");
    let before = std::fs::read(&deck).unwrap();

    for args in [
        vec!["repair", &deck, &deck],
        vec!["repair", &deck, &deck, "--force"],
    ] {
        let out = run(&args);
        assert_eq!(out.code, exit::USAGE, "{args:?}\nstderr:\n{}", out.stderr);
        assert!(
            out.stderr.contains("overwrite the source"),
            "{args:?}: the error should say why:\n{}",
            out.stderr
        );
        assert_eq!(
            std::fs::read(&deck).unwrap(),
            before,
            "{args:?}: the source changed"
        );
    }
}

#[test]
fn repair_refuses_an_existing_output_unless_forced() {
    let scratch = Scratch::new("exists");
    let output = scratch.file("out.pptx", b"precious");

    let out = run(&["repair", &fixture("broken-arabic.pptx"), &output]);
    assert_eq!(out.code, exit::USAGE, "stderr:\n{}", out.stderr);
    assert!(out.stderr.contains("--force"), "{}", out.stderr);
    assert_eq!(
        std::fs::read(&output).unwrap(),
        b"precious",
        "the existing file was replaced without --force"
    );

    let out = run(&["repair", &fixture("broken-arabic.pptx"), &output, "--force"]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    assert_eq!(run(&["audit", &output]).code, exit::OK);
}

#[test]
fn repair_refuses_an_output_of_a_different_extension() {
    // The repaired document is the same format as its input; a `.docx` name
    // on a PPTX package would mislead the next reader — including this tool.
    let scratch = Scratch::new("ext");
    let output = scratch.path("out.docx");
    let out = run(&["repair", &fixture("broken-arabic.pptx"), &output]);
    assert_eq!(out.code, exit::USAGE, "stderr:\n{}", out.stderr);
    assert!(!Path::new(&output).exists());
}

#[test]
fn repair_follows_the_audit_exit_codes_for_what_remains() {
    // Without --convert-bullets the torture deck keeps one warning after
    // repair: not blocking by default, blocking under --strict.
    let scratch = Scratch::new("codes");
    let lenient = scratch.path("lenient.pptx");
    let out = run(&["repair", &fixture("torture.pptx"), &lenient]);
    assert_eq!(
        out.code,
        exit::OK,
        "stdout:\n{}\nstderr:\n{}",
        out.stdout,
        out.stderr
    );

    let strict = scratch.path("strict.pptx");
    let out = run(&["repair", &fixture("torture.pptx"), &strict, "--strict"]);
    assert_eq!(out.code, exit::FINDINGS, "stdout:\n{}", out.stdout);
    assert!(out.stdout.contains("literal-bullet"), "{}", out.stdout);
    assert!(
        Path::new(&strict).exists(),
        "a blocking after-audit is a verdict on the output, not a reason to withhold it"
    );
}

#[test]
fn repair_usage_and_unreadable_errors_match_audit() {
    let scratch = Scratch::new("errors");

    let output = scratch.path("out.md");
    let out = run(&[
        "repair",
        &scratch.file("notes.md", b"# not a deck"),
        &output,
    ]);
    assert_eq!(out.code, exit::USAGE, "stderr:\n{}", out.stderr);
    assert!(!Path::new(&output).exists());

    let output = scratch.path("out.pptx");
    let out = run(&["repair", "/nonexistent/deck.pptx", &output]);
    assert_eq!(out.code, exit::UNREADABLE, "stderr:\n{}", out.stderr);
    assert!(out.stderr.contains("no such file"), "{}", out.stderr);
    assert!(!Path::new(&output).exists());
    assert!(
        out.stdout.is_empty(),
        "stdout was not empty:\n{}",
        out.stdout
    );

    assert_eq!(
        run(&["repair", &fixture("broken-arabic.pptx")]).code,
        exit::USAGE
    );
}

#[test]
fn repair_text_output_reports_both_audits_and_what_changed() {
    let scratch = Scratch::new("text");
    let out = run(&[
        "repair",
        &fixture("broken-arabic.pptx"),
        &scratch.path("out.pptx"),
        "--convert-bullets",
    ]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    for needle in [
        "mirsam repair",
        // Five, not the seven before M2: the two title paragraphs inherit
        // `rtl="1" algn="r"` from this deck's master and need no direction or
        // alignment written on them.
        "applied 5 repair(s)",
        "ppt/slides/slide1.xml:paragraph-2:Title 1",
        "remove 1 explicit bidi control(s)",
        "set direction rtl",
        "set language ar-AE",
        "convert typed '•' to a native bullet",
        // The two-column body is repaired beside the paragraphs, and is
        // named by its shape rather than by a paragraph number.
        "ppt/slides/slide1.xml:Columns 2",
        "before  errors=1 warnings=4",
        "after   errors=0 warnings=0",
        "PASS",
    ] {
        assert!(
            out.stdout.contains(needle),
            "missing {needle:?} in:\n{}",
            out.stdout
        );
    }
    assert!(!out.stdout.contains("not applied"), "{}", out.stdout);
}

// ------------------------------------------------------- the second format

/// Write a minimal Word package holding one paragraph of Arabic with the
/// given `w:pPr`, and return its path.
///
/// Built here rather than committed as a fixture because what these cases
/// assert is the CLI's wiring — which adapter an extension selects, and what
/// each command does with the answer — and a binary in the tree would put the
/// interesting part of that out of a reviewer's sight.
fn docx(scratch: &Scratch, name: &str, p_pr: &str) -> String {
    use std::io::Write;
    let path = scratch.0.join(name);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
    )
    .unwrap();
    zip.start_file("word/document.xml", options).unwrap();
    write!(
        zip,
        concat!(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
            "<w:body><w:p>{}<w:r><w:t>ارتفع الأداء بنسبة 25% في Q4 2026.</w:t></w:r></w:p></w:body>",
            "</w:document>",
        ),
        p_pr
    )
    .unwrap();
    zip.finish().unwrap();
    path.to_string_lossy().into_owned()
}

/// The body of a Word package on disk, as text.
fn document_xml(path: &str) -> String {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut document = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("word/document.xml").unwrap(),
        &mut document,
    )
    .unwrap();
    document
}

#[test]
fn a_word_document_is_audited_and_reports_as_docx() {
    let scratch = Scratch::new("docx-audit");
    let path = docx(
        &scratch,
        "broken.docx",
        r#"<w:pPr><w:bidi w:val="0"/></w:pPr>"#,
    );

    let out = run(&["audit", &path, "--format", "json"]);
    assert_eq!(out.code, exit::FINDINGS, "stderr:\n{}", out.stderr);
    let json = parse_json(&out);
    assert_eq!(json["format"], "docx");
    assert!(rule_ids(&json["diagnostics"]).contains(&"direction-mismatch".to_string()));
}

#[test]
fn a_correctly_marked_word_document_exits_zero() {
    let scratch = Scratch::new("docx-clean");
    let path = docx(
        &scratch,
        "clean.docx",
        concat!(
            r#"<w:pPr><w:bidi/><w:jc w:val="start"/>"#,
            r#"<w:rPr><w:lang w:bidi="ar-SA"/><w:rFonts w:ascii="Calibri" w:cs="Dubai"/></w:rPr>"#,
            "</w:pPr>",
        ),
    );
    let out = run(&["audit", &path, "--strict"]);
    assert_eq!(
        out.code,
        exit::OK,
        "stdout:\n{}\nstderr:\n{}",
        out.stdout,
        out.stderr
    );
}

#[test]
fn repairing_a_readable_but_unwritable_format_says_so_rather_than_denying_it() {
    // `html` is not an unknown extension — `audit` reads it. Reporting it as
    // one would be the tool contradicting itself between two commands, so the
    // refusal names the real reason and stays a usage error.
    //
    // This case was written against `.docx`, which is the format that used to
    // answer it. Word gained a writer, so the claim moved to the format that
    // still has none rather than being deleted with the adapter that outgrew
    // it: what is under test is the refusal, not which format gives it.
    let scratch = Scratch::new("html-repair");
    let input = scratch.file(
        "page.html",
        "<p dir=\"rtl\">ارتفع الأداء بنسبة 25%</p>".as_bytes(),
    );
    let out = run(&["repair", &input, &scratch.path("out.html")]);

    assert_eq!(out.code, exit::USAGE, "stderr:\n{}", out.stderr);
    assert!(
        out.stderr.contains("audited") && out.stderr.contains("not yet repaired"),
        "stderr:\n{}",
        out.stderr
    );
    // And nothing was written.
    assert!(!Path::new(&scratch.path("out.html")).exists());
}

#[test]
fn a_word_document_is_repaired_and_the_repaired_copy_audits_clean() {
    // The other side of the case above: `repair` no longer turns a `.docx`
    // away, and what it writes is a document the same binary reads back with
    // the finding gone.
    let scratch = Scratch::new("docx-repaired");
    let input = docx(
        &scratch,
        "broken.docx",
        r#"<w:pPr><w:bidi w:val="0"/></w:pPr>"#,
    );
    let output = scratch.path("fixed.docx");

    let out = run(&["repair", &input, &output, "--format", "json"]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);

    let json = parse_json(&out);
    assert_eq!(json["format"], "docx");
    assert!(
        !json["repairs"]["applied"].as_array().unwrap().is_empty(),
        "{json:#?}"
    );
    assert!(
        json["repairs"]["skipped"].as_array().unwrap().is_empty(),
        "nothing in this document is beyond WordprocessingML:\n{json:#?}"
    );
    assert!(
        rule_ids(&json["before"]["diagnostics"]).contains(&"direction-mismatch".to_string()),
        "{json:#?}"
    );
    assert!(
        !rule_ids(&json["after"]["diagnostics"]).contains(&"direction-mismatch".to_string()),
        "{json:#?}"
    );

    // The input is never modified, and the direction landed on the paragraph.
    let document = document_xml(&output);
    assert!(document.contains(r#"<w:bidi w:val="1"/>"#), "{document}");
}

#[test]
fn right_on_a_right_to_left_word_paragraph_is_reported_and_moved_only_when_asked() {
    // Word measures `w:jc` from the paragraph's direction, so this paragraph
    // asks for the right edge and is laid out on the left one. Its direction is
    // correct and the rest of it is marked, so the alignment is the one finding
    // there is.
    let scratch = Scratch::new("docx-end");
    let input = docx(
        &scratch,
        "end.docx",
        concat!(
            r#"<w:pPr><w:bidi/><w:jc w:val="right"/>"#,
            r#"<w:rPr><w:rFonts w:ascii="Calibri" w:cs="Dubai"/><w:lang w:bidi="ar-AE"/></w:rPr>"#,
            "</w:pPr>",
        ),
    );

    let out = run(&["audit", &input, "--format", "json"]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let found = &parse_json(&out)["diagnostics"];
    assert_eq!(rule_ids(found), ["alignment-end"], "{found:#?}");
    assert_eq!(found[0]["severity"], "warning", "{found:#?}");
    assert_eq!(run(&["audit", &input, "--strict"]).code, exit::FINDINGS);

    // Unasked, it is reported and left where it is: a signature somebody placed
    // on the left is stored as the same value.
    let plain = scratch.path("plain.docx");
    let out = run(&["repair", &input, &plain, "--format", "json"]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let json = parse_json(&out);
    assert_eq!(json["options"]["align"], false);
    assert_eq!(rule_ids(&json["after"]["diagnostics"]), ["alignment-end"]);
    let document = document_xml(&plain);
    assert!(document.contains(r#"<w:jc w:val="right"/>"#), "{document}");

    let aligned = scratch.path("aligned.docx");
    let out = run(&[
        "repair", &input, &aligned, "--align", "--strict", "--format", "json",
    ]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let after = &parse_json(&out)["after"]["diagnostics"];
    assert!(rule_ids(after).is_empty(), "{after:#?}");
    let document = document_xml(&aligned);
    assert!(
        document.contains(r#"<w:bidi/><w:jc w:val="start"/>"#),
        "{document}"
    );
}

#[test]
fn correcting_a_word_paragraphs_direction_keeps_its_text_on_the_same_edge() {
    // Arabic pushed to the right by hand, with no direction declared, is on the
    // right today. `w:bidi` alone would turn that same `right` into the left
    // edge, so both are written — without `--align`, because the second is what
    // the first would otherwise break rather than a change of its own.
    let scratch = Scratch::new("docx-same-edge");
    let input = docx(
        &scratch,
        "pushed.docx",
        r#"<w:pPr><w:jc w:val="right"/></w:pPr>"#,
    );
    let output = scratch.path("fixed.docx");

    let out = run(&["repair", &input, &output, "--format", "json"]);
    assert_eq!(out.code, exit::OK, "stderr:\n{}", out.stderr);
    let json = parse_json(&out);
    assert_eq!(json["options"]["align"], false);
    let after = &json["after"]["diagnostics"];
    assert!(rule_ids(after).is_empty(), "{after:#?}");
    let document = document_xml(&output);
    assert!(
        document.contains(r#"<w:bidi w:val="1"/><w:jc w:val="start"/>"#),
        "{document}"
    );
}

#[test]
fn what_a_run_states_itself_is_repaired_unasked_and_a_table_cell_waits_for_align() {
    // The document says what size it wants and which words are English, so
    // writing that where it takes effect is no decision of the caller's. Which
    // side of the page a number stands on is, and it moves with the Arabic it
    // is lined up with or not at all.
    let scratch = Scratch::new("docx-runs");
    let repair = |name: &str, options: &[&str]| {
        let input = fixture("quarterly-review.docx");
        let output = scratch.path(name);
        let mut args = vec!["repair", &input, &output, "--format", "json"];
        args.extend(options);
        parse_json(&run(&args))
    };
    let number = |report: &serde_json::Value| {
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["evidence"]["logical"] == "30%")
            .count()
    };

    let plain = repair("plain.docx", &[]);
    let (before, after) = (
        rule_ids(&plain["before"]["diagnostics"]),
        rule_ids(&plain["after"]["diagnostics"]),
    );
    for rule in ["complex-format-missing", "run-direction"] {
        assert!(before.iter().any(|found| found == rule), "{before:?}");
        assert!(!after.iter().any(|found| found == rule), "{after:?}");
    }
    assert_eq!((number(&plain["before"]), number(&plain["after"])), (1, 1));

    let aligned = repair("aligned.docx", &["--align"]);
    assert_eq!(number(&aligned["after"]), 0);
    assert!(
        !rule_ids(&aligned["after"]["diagnostics"]).contains(&"alignment-end".to_string()),
        "{:#?}",
        aligned["after"]
    );
}

#[test]
fn an_unknown_extension_names_every_format_that_can_be_read() {
    let scratch = Scratch::new("unknown");
    let path = scratch.file("notes.md", b"# notes");
    let out = run(&["audit", &path]);

    assert_eq!(out.code, exit::USAGE);
    assert!(
        out.stderr.contains(".pptx") && out.stderr.contains(".docx"),
        "the hint should list what this build reads:\n{}",
        out.stderr
    );
}

// -------------------------------------------------------------- font checks

/// The shaping fixtures, a directory of four fonts that is the same on every
/// machine — which is what makes a font check reproducible at all.
fn font_dir() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mirsam-core/tests/fonts")
        .canonicalize()
        .expect("the fixture fonts are committed")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn the_font_checks_are_reported_as_not_run_unless_asked_for() {
    // Standing rule 4. `font-coverage` and `shaping-broken` are the only rules
    // that read the machine rather than the document, so they are opt-in — and
    // a report that did not say so would let their silence be mistaken for a
    // pass. Both output formats have to say it: an agent reading JSON must
    // never have to scrape the human text for it.
    let out = run(&["audit", &fixture("torture.pptx")]);
    assert!(
        out.stdout.contains("fonts NOT RUN"),
        "stdout:\n{}",
        out.stdout
    );

    let out = run(&["audit", &fixture("torture.pptx"), "--format", "json"]);
    assert_eq!(
        parse_json(&out)["fonts"]["checked"],
        serde_json::json!(false)
    );

    // And neither rule can have reported anything.
    let ids = rule_ids(&parse_json(&out)["diagnostics"]);
    assert!(
        !ids.iter()
            .any(|id| id == "font-coverage" || id == "shaping-broken"),
        "{ids:?}"
    );
}

#[test]
fn asking_for_them_says_so_in_both_formats() {
    // A fixed directory rather than the platform's, so this asserts what the
    // binary did and not what fonts the developer happens to have installed.
    let dir = font_dir();
    let out = run(&[
        "audit",
        &fixture("torture.pptx"),
        "--font-dir",
        &dir,
        "--format",
        "json",
    ]);
    assert_eq!(
        parse_json(&out)["fonts"]["checked"],
        serde_json::json!(true)
    );

    let out = run(&["audit", &fixture("torture.pptx"), "--font-dir", &dir]);
    assert!(
        out.stdout.contains("fonts checked"),
        "stdout:\n{}",
        out.stdout
    );
}

#[test]
fn a_typeface_this_machine_does_not_have_changes_nothing() {
    // The deck names Calibri and Dubai; the fixture directory has neither, so
    // the source answers `None` for every one of them. That is the tool losing
    // the ability to say what the reader will see — a fact about the machine,
    // not a defect in the deck — and it must not move the exit code.
    let plain = run(&["audit", &fixture("torture.pptx"), "--format", "json"]);
    let checked = run(&[
        "audit",
        &fixture("torture.pptx"),
        "--font-dir",
        &font_dir(),
        "--format",
        "json",
    ]);

    assert_eq!(plain.code, checked.code);
    assert_eq!(
        rule_ids(&parse_json(&plain)["diagnostics"]),
        rule_ids(&parse_json(&checked)["diagnostics"]),
    );
}

#[test]
fn repair_reports_the_font_checks_too() {
    // The repair report holds two audits, and the same caveat applies to both.
    let scratch = Scratch::new("fonts-repair");
    let output = scratch.path("repaired.pptx");
    let out = run(&[
        "repair",
        &fixture("broken-arabic.pptx"),
        &output,
        "--format",
        "json",
    ]);
    assert_eq!(
        parse_json(&out)["fonts"]["checked"],
        serde_json::json!(false)
    );
}
