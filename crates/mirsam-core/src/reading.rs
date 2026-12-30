//! Which way a text reads, judged from its words, and what decides it where the
//! words do not.
//!
//! Every direction rule compares the direction a document gives a text with the
//! one the text reads in. The bidirectional algorithm proves what the text looks
//! like under each of the two. It says nothing about which one is right, and
//! this module is where that is judged.
//!
//! A judgement can be unsure, so an answer here says whether the words settle
//! it. Where they do not, a direction somebody declared is not one this tool may
//! call wrong (ADR 0013).

use crate::script;
use crate::text::{Direction, Resolved, TextUnit, UnitKind};
use unicode_bidi::{BidiClass, bidi_class};

/// Which way a text reads, and whether that is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub direction: Direction,
    /// Whether the words settle it. Where they do not, `direction` is what the
    /// document says, or, where it says nothing, the likelier of the two.
    pub settled: bool,
}

impl Reading {
    fn settled(direction: Direction) -> Self {
        Self {
            direction,
            settled: true,
        }
    }

    fn open(direction: Direction) -> Self {
        Self {
            direction,
            settled: false,
        }
    }
}

/// The direction `unit` should run in: the one its words settle, or, where they
/// settle none, the one the document gives it.
///
/// An inherited left-to-right is the exception. Every template ships with one,
/// so it is no sign that anybody decided anything about this text (ADR 0007),
/// and the text goes the way it leans. Nothing ships right to left, so an
/// inherited right-to-left is a decision and stands.
pub fn of_unit(unit: &TextUnit) -> Reading {
    let words = match unit.kind {
        UnitKind::Paragraph => of_text(&unit.text),
        UnitKind::Table | UnitKind::Columns | UnitKind::ChartText => of_container(&unit.text),
    };
    match unit.props.direction {
        Resolved::Explicit(stated) | Resolved::Inherited(stated @ Direction::Rtl, _)
            if !words.settled =>
        {
            Reading::open(stated)
        }
        _ => words,
    }
}

/// Which way a paragraph reads, from its words alone.
///
/// | The text | reads |
/// |---|---|
/// | is code: its Arabic is all in lines like `    title: …` | left to right |
/// | is a name or a mark and its Arabic: `title: …`, `print("…")` | open |
/// | opens on Arabic, and an English sentence runs on from that | left to right |
/// | opens on Arabic otherwise | right to left; open if most of its words are Latin |
/// | opens on Latin, and is an English sentence | left to right |
/// | opens on English that goes on into the Arabic: `Prepared by …` | open |
/// | opens on Latin, and most of its words are Arabic | right to left |
/// | opens on Latin otherwise | open |
///
/// Words are counted and not letters, because `SharePoint` is one word in an
/// Arabic heading and ten letters.
///
/// An open text leans the way it opens. `title: …` leans the way most of its
/// words go, because it is as likely to be a line of an Arabic glossary as of
/// code.
pub fn of_text(text: &str) -> Reading {
    let words = Words::count(text);
    let lines: Vec<Line> = text.lines().filter_map(Line::of).collect();
    let Some(first) = lines.first() else {
        return Reading::settled(Direction::Ltr);
    };
    if is_code(&lines) {
        return Reading::settled(Direction::Ltr);
    }
    let english = words.latin > words.arabic && has_sentence_word(text);
    match (opening(text), first.lead) {
        (_, Lead::Label) if words.arabic > words.latin => Reading::open(Direction::Rtl),
        (_, Lead::Label | Lead::Value | Lead::Code) => Reading::open(Direction::Ltr),
        (Direction::Rtl, _) if english && latin_runs_on(text) => Reading::settled(Direction::Ltr),
        (Direction::Rtl, _) => words.right_to_left(),
        (Direction::Ltr, _) if english => Reading::settled(Direction::Ltr),
        (Direction::Ltr, Lead::Prose) if words.arabic > words.latin => {
            Reading::settled(Direction::Rtl)
        }
        (Direction::Ltr, _) => Reading::open(Direction::Ltr),
    }
}

/// Which way the text of a container reads: the cells of a table, the paragraphs
/// of a body in columns, the strings a chart draws. Each is a line of `text`.
///
/// Right to left where most of the words are Arabic, and left to right where no
/// line is Arabic, only English with an Arabic name in it. A table of product
/// names under Arabic headings is neither, and is open. It leans left to right,
/// because that is how a container that states nothing is laid out, and nothing
/// here shows that to be wrong.
fn of_container(text: &str) -> Reading {
    let words = Words::count(text);
    let arabic = match opening(text) {
        Direction::Rtl => words.right_to_left().settled,
        Direction::Ltr => words.arabic > words.latin,
    };
    if arabic {
        Reading::settled(Direction::Rtl)
    } else if text.lines().any(|line| opening(line) == Direction::Rtl) {
        Reading::open(Direction::Ltr)
    } else {
        Reading::settled(Direction::Ltr)
    }
}

/// How many words of a text hold a letter of each kind. `وGrafana` holds both
/// and counts as both: a conjunction in Arabic and a name.
///
/// "Latin" is every left-to-right script here.
struct Words {
    arabic: usize,
    latin: usize,
    /// How many of the Latin ones are symbols: `AED`, `Q4`, the `kg` of `10 kg`.
    symbols: usize,
}

impl Words {
    fn count(text: &str) -> Self {
        let mut words = Self {
            arabic: 0,
            latin: 0,
            symbols: 0,
        };
        let mut after_number = false;
        for word in text.split_whitespace() {
            words.arabic += usize::from(word.contains(script::is_arabic_letter));
            if word.contains(is_latin_letter) {
                words.latin += 1;
                words.symbols += usize::from(is_symbol(word, after_number));
            }
            after_number = word.ends_with(char::is_numeric);
        }
        words
    }

    /// The reading of a text that opens on Arabic and is not English.
    ///
    /// Symbols are left out here. A row of amounts in `AED` is as Arabic as its
    /// heading, and counting the currency would make it foreign. They do count
    /// where a text opens on Latin, which is where English full of acronyms is.
    fn right_to_left(&self) -> Reading {
        if self.arabic >= self.latin - self.symbols {
            Reading::settled(Direction::Rtl)
        } else {
            Reading::open(Direction::Rtl)
        }
    }
}

/// Whether a Latin word is an acronym, a currency or a unit. Arabic is written
/// with those as English is, so they are no sign of either.
fn is_symbol(word: &str, after_number: bool) -> bool {
    let letters: Vec<char> = word.chars().filter(|c| is_latin_letter(*c)).collect();
    letters.len() <= 4
        && (after_number
            || word.contains(char::is_numeric)
            || !letters.iter().any(|c| c.is_lowercase()))
}

fn is_latin_letter(c: char) -> bool {
    c.is_alphabetic() && bidi_class(c) == BidiClass::L
}

/// The direction of the first letter in `text`, on whatever line it is.
fn opening(text: &str) -> Direction {
    match text.find(|c| script::is_arabic_letter(c) || is_latin_letter(c)) {
        Some(at) if text[at..].starts_with(script::is_arabic_letter) => Direction::Rtl,
        _ => Direction::Ltr,
    }
}

/// Words an English sentence has and a name, a command or a title does not: the
/// article, and verbs that need a subject.
const SENTENCE_WORDS: [&str; 12] = [
    "the", "is", "are", "was", "were", "has", "have", "had", "will", "can", "must", "should",
];

fn has_sentence_word(text: &str) -> bool {
    text.split_whitespace()
        .map(|word| word.trim_matches(|c: char| c.is_ascii_punctuation()))
        .any(|word| SENTENCE_WORDS.contains(&word))
}

/// Words that lead on to what they are about, so an Arabic name after one is
/// still in the English phrase. `in` and `on` are not here: `Sign in` ends there.
const LINKING_WORDS: [&str; 8] = ["of", "for", "by", "from", "with", "to", "and", "between"];

/// Whether `lead` is English that goes on into the Arabic after it:
/// `Prepared by إدارة المشاريع`, `This is وزارة الاقتصاد`.
///
/// Not where punctuation closes it. `"Access is denied" رسالة تظهر` is Arabic,
/// about an English message.
fn goes_on(lead: &str) -> bool {
    lead.ends_with(char::is_alphabetic)
        && (has_sentence_word(lead)
            || lead
                .split_whitespace()
                .next_back()
                .is_some_and(|word| LINKING_WORDS.contains(&word)))
}

/// Whether the first Latin word follows an Arabic one with only space between.
///
/// It does in `قطاع الطاقة revenue rose in the fourth quarter`, where the Arabic
/// is a name in an English sentence. It does not in `رسالة الخطأ: the connection
/// was refused`, where the English is what the Arabic is about.
fn latin_runs_on(text: &str) -> bool {
    text.find(is_latin_letter).is_some_and(|at| {
        text[..at]
            .trim_end()
            .ends_with(|c| script::is_arabic_letter(c) || script::is_arabic_mark(c))
    })
}

/// A line with Arabic in it.
struct Line {
    lead: Lead,
    indented: bool,
}

/// What stands in front of the first Arabic on a line, and so what the Arabic is
/// to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lead {
    /// Nothing, or words the Arabic goes on from: `GPS يعتمد عليه النظام`.
    Prose,
    /// English that goes on into the Arabic: `Prepared by إدارة المشاريع`.
    Phrase,
    /// A name for the Arabic: `title: …`, `A->>B: …`, or the mark of a comment. A
    /// line of code and a line of an Arabic glossary can look exactly like this,
    /// so it settles nothing.
    Label,
    /// Something the Arabic is inside: `print("…")`, `<p>…`, `DB[…]`. Nearly
    /// always code, and `km(كيلومتر)` is not.
    Value,
    /// Either of them on an indented line, or a statement in lower case on one.
    Code,
}

/// What starts a comment. On its own and with a space after it: `#اليوم_الوطني`
/// is a tag and `25% ارتفاع` is an amount.
const COMMENT_MARKS: [&str; 5] = ["#", "//", "/*", "<!--", "%%"];

/// What somebody types to start a list by hand, which also indents it.
const LIST_MARKS: [&str; 3] = ["- ", "* ", "\u{2022} "];

impl Line {
    /// `None` for a line with no Arabic in it, which says nothing here.
    fn of(line: &str) -> Option<Self> {
        let lead = &line[..line.find(script::is_arabic_letter)?];
        let gives = lead.trim_end();
        let latin = lead.chars().find(|c| is_latin_letter(*c));

        // A name in a sentence starts with a capital. An identifier does not.
        let identifier = latin.is_some_and(char::is_lowercase);
        let arrow = ["->", "=>", "<-"].iter().any(|arrow| lead.contains(arrow));
        let named =
            latin.is_some() && (gives.ends_with([':', '=', '|', '#']) || gives.ends_with("//"));
        let comment = lead.ends_with(' ') && COMMENT_MARKS.contains(&lead.trim());
        let label = comment || (named && (identifier || arrow));

        // Only where it touches the Arabic: `<p>مرحبا` is markup, and `<div> هو
        // عنصر` is a sentence about some.
        let inside = lead.ends_with(['"', '\'', '(', '[', '{', '>']);
        // A box in a diagram, whose name can be a capital. Prose puts a space
        // before a bracket.
        let node = lead
            .strip_suffix(['[', '{'])
            .is_some_and(|name| name.ends_with(char::is_alphanumeric));
        let value = node || (inside && (identifier || (arrow && latin.is_some())));

        let indented =
            lead.starts_with('\t') || lead.chars().take_while(|c| c.is_whitespace()).count() >= 2;
        let listed = LIST_MARKS
            .iter()
            .any(|mark| lead.trim_start().starts_with(mark));
        let as_code = indented && !listed;
        let words = Words::count(line);
        let statement = identifier && words.latin >= words.arabic;

        let lead = if as_code && (label || value || statement) {
            Lead::Code
        } else if value {
            Lead::Value
        } else if label || (as_code && named) {
            Lead::Label
        } else if goes_on(gives) {
            Lead::Phrase
        } else {
            Lead::Prose
        };
        Some(Self { lead, indented })
    }
}

/// Whether a text is code, going by the lines of it that have Arabic in them:
/// one of them is, and the rest are indented with it or could be.
///
/// An Arabic paragraph that quotes a line of code is not. Its own lines start
/// where lines start.
fn is_code(lines: &[Line]) -> bool {
    lines.iter().any(|line| line.lead == Lead::Code)
        && lines
            .iter()
            .all(|line| line.indented || matches!(line.lead, Lead::Label | Lead::Value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Origin, Properties};

    const RTL: Direction = Direction::Rtl;
    const LTR: Direction = Direction::Ltr;

    #[track_caller]
    fn all_settled(direction: Direction, texts: &[&str]) {
        for text in texts {
            assert_eq!(of_text(text), Reading::settled(direction), "{text:?}");
        }
    }

    #[track_caller]
    fn all_open(direction: Direction, texts: &[&str]) {
        for text in texts {
            assert_eq!(of_text(text), Reading::open(direction), "{text:?}");
        }
    }

    #[test]
    fn a_name_counts_once_however_long_it_is() {
        // Every one of these has more Latin letters in it than Arabic ones.
        all_settled(
            RTL,
            &[
                "وحدة Kubernetes",
                "3.2 إعداد Elasticsearch",
                "الربط مع Salesforce وHubSpot",
                "يعمل على Kubernetes وPrometheus وGrafana",
                "راجع https://example.com/docs/getting-started أولاً",
                "الحقل customer_reference_number مطلوب",
            ],
        );
    }

    #[test]
    fn arabic_that_opens_on_a_latin_word_is_still_arabic() {
        // The trap a renderer falls into when it goes by the first letter.
        let text = "GPS يعتمد عليه النظام في تحديد المواقع";
        assert_eq!(crate::bidi::auto_direction(text), LTR);
        all_settled(
            RTL,
            &[
                text,
                "Cloud Portal منصة موحدة للفروع والعملاء",
                "PASS — ناجح، أو FAIL — راسب، أو SKIP — متروك.",
                "API: واجهة برمجة التطبيقات",
                "API (واجهة برمجة التطبيقات)",
                "Step 1: افتح صفحة الإعدادات",
                "a) النص الأول من القائمة",
                "git هو نظام لإدارة الإصدارات",
            ],
        );
    }

    #[test]
    fn a_currency_a_unit_or_an_acronym_does_not_count_against_arabic() {
        // More Latin words than Arabic ones in all of these.
        all_settled(
            RTL,
            &[
                "الإيرادات: AED 10 M في Q1 و AED 12 M في Q2",
                "السعة 500 GB / 10 Gbps",
                "الوزن: 10 kg / 22 lb",
                "البروتوكولات: DNS, LDAP, SMTP, VPN",
            ],
        );
        // English that is mostly acronyms is not Arabic for that.
        all_open(
            LTR,
            &[
                "SLA for VPN, DNS, LDAP (قطاع الطاقة)",
                "AWS, GCP, OCI (الحوسبة السحابية)",
            ],
        );
    }

    #[test]
    fn english_that_goes_on_into_an_arabic_name_is_not_arabic_for_its_length() {
        all_open(
            LTR,
            &[
                "Prepared by إدارة الاستراتيجية والتميز المؤسسي",
                "Report for وزارة الطاقة والبنية التحتية",
                "This is قطاع الطاقة والمياه والبيئة",
            ],
        );
        // The English is over before the Arabic starts.
        all_settled(
            RTL,
            &[
                "\"Access is denied\" رسالة تظهر عند عدم وجود صلاحية كافية",
                "Sign in تسجيل الدخول إلى الحساب",
            ],
        );
    }

    #[test]
    fn arabic_that_mentions_code_is_not_code() {
        all_settled(
            RTL,
            &[
                "C# لغة برمجة كائنية التوجه",
                "<div> هو عنصر حاوٍ في الصفحة",
                "user_id هو المعرّف الفريد للمستخدم",
                "Settings -> Privacy ثم اضغط على زر التفعيل",
                "120 km/ساعة هي السرعة القصوى",
                // Set in by hand, which is not enough on its own.
                "    git هو نظام لإدارة الإصدارات",
                "  - Kubernetes: منصة لإدارة الحاويات",
                "مثال:\n    print(\"مرحبا\")\nيطبع هذا السطر رسالة ترحيب",
                // Neither of these is a comment.
                "#اليوم_الوطني",
                "25% ارتفاع في الإيرادات",
            ],
        );
    }

    #[test]
    fn an_english_sentence_is_english_wherever_the_arabic_in_it_is() {
        all_settled(
            LTR,
            &[
                "Revenue for قطاع الطاقة rose in the fourth quarter",
                "قطاع الطاقة revenue rose in the fourth quarter",
                "Q4 results for قطاع الطاقة were strong",
                "The ministry (وزارة الاقتصاد والسياحة) is closed on Friday",
            ],
        );
    }

    #[test]
    fn code_reads_left_to_right_however_much_arabic_is_in_it() {
        all_settled(
            LTR,
            &[
                "    IDLE --> BUSY[جاري تنفيذ المهمة المطلوبة]",
                "    DB[قاعدة البيانات الرئيسية] --- API",
                "    A->>B: طلب المصادقة من الخادم",
                "    actor K as مدير النظام الرئيسي",
                "  label: عنوان الصفحة الرئيسية",
                "\tlabel: عنوان الصفحة الرئيسية",
                "  \"label\": \"عنوان الصفحة الرئيسية للموقع\",",
                "    print(\"تمت العملية بنجاح\")",
                "    <p>مرحبا بكم في الموقع</p>",
                "    # بدء تشغيل الخادم",
                "    // بدء تشغيل الخادم",
                // A block, by the lines of it that have Arabic in them.
                "{\n  \"title\": \"تقرير الأداء السنوي للعام الحالي\"\n}",
                "def main():\n    # بدء التشغيل\n    print(\"تمت العملية بنجاح\")",
                "# إعداد الخادم\nserver:\n  name: الخادم الرئيسي\n  port: 8080",
                "sequenceDiagram\n    U->>S: تسجيل الدخول\n    Note over U,S: تم التحقق من الهوية",
            ],
        );
    }

    #[test]
    fn a_label_in_front_of_arabic_settles_nothing() {
        // The first two are one shape, and one of them is code. Mostly Arabic,
        // so that is the way they lean.
        all_open(
            RTL,
            &[
                "label: عنوان الصفحة الرئيسية",
                "firewall: جدار الحماية",
                "x = 5  # عدد المحاولات القصوى",
                "A->>B: طلب المصادقة من الخادم",
                "Settings -> Privacy: اضغط على زر التفعيل",
                "# بدء تشغيل الخادم",
                // Indented, and still not certainly code.
                "    GPS: نظام تحديد المواقع العالمي",
                "  - kubernetes: منصة لإدارة الحاويات",
            ],
        );
        all_open(LTR, &["npm run build: البناء"]);
    }

    #[test]
    fn arabic_inside_what_looks_like_code_settles_nothing_and_leans_left_to_right() {
        all_open(
            LTR,
            &[
                "print(\"تمت العملية بنجاح\")",
                "<p>مرحبا بكم في الموقع</p>",
                "title = \"لوحة المتابعة اليومية\"",
                "DB[قاعدة البيانات الرئيسية] --- API",
                "A[بداية العملية] --> B[نهاية العملية]",
                "\\section{المقدمة والأهداف العامة}",
                "km(كيلومتر واحد)",
            ],
        );
    }

    #[test]
    fn names_or_commands_beside_a_little_arabic_settle_nothing() {
        all_open(
            LTR,
            &[
                "Microsoft Teams للاجتماعات",
                "npm run build للبناء",
                "Grafana وPrometheus",
                "Quarterly Revenue Report for قطاع الطاقة",
                "Ministry of Economy (وزارة الاقتصاد)",
                "Full Name الاسم",
            ],
        );
        // The same, opening on the Arabic, so that is the way they lean.
        all_open(
            RTL,
            &[
                "دليل Visual Studio Code",
                "شغّل docker compose up",
                "مبدأ separation of duties",
                "المعالجة (natural language processing)",
                "المبلغ Total Amount",
            ],
        );
    }

    #[test]
    fn english_that_arabic_introduces_does_not_make_the_arabic_english() {
        all_open(
            RTL,
            &[
                "رسالة الخطأ: the connection was refused",
                "وزارة الاقتصاد (the Ministry of Economy)",
                "قال المدير \"the project is on track\"",
            ],
        );
    }

    #[test]
    fn text_with_no_arabic_in_it_is_left_to_right() {
        all_settled(LTR, &["Performance rose", "2026", "", "  ", "—"]);
    }

    fn table(cells: &[&str]) -> Reading {
        of_unit(&TextUnit::new("t", cells.join("\n")).with_kind(UnitKind::Table))
    }

    #[test]
    fn a_table_is_not_english_for_the_identifiers_in_it() {
        assert_eq!(
            table(&[
                "الحقل",
                "الوصف",
                "customer_reference_number",
                "رقم مرجع العميل",
                "transaction_timestamp",
                "وقت العملية",
            ]),
            Reading::settled(RTL)
        );
        // Mostly Arabic, under a first heading that is not.
        assert_eq!(
            table(&["KPI", "الربع الثالث", "الربع الرابع"]),
            Reading::settled(RTL)
        );
        // Four amounts to a row, each with a currency.
        assert_eq!(
            table(&[
                "البند",
                "Q1",
                "Q2",
                "Q3",
                "إجمالي الإيرادات",
                "AED 10 M",
                "AED 12 M",
                "AED 14 M",
            ]),
            Reading::settled(RTL)
        );
    }

    #[test]
    fn a_table_is_english_only_where_no_cell_of_it_is_arabic() {
        assert_eq!(
            table(&["Metric", "Third quarter", "Revenue (قطاع الطاقة)"]),
            Reading::settled(LTR)
        );
        for mixed in [
            &["Tool", "الاستخدام", "Microsoft Teams", "الاجتماعات"][..],
            &["المعيار", "Azure", "Google Cloud", "Oracle Cloud"],
            &["English", "العربية", "Thank you", "شكرا"],
        ] {
            assert_eq!(table(mixed), Reading::open(LTR), "{mixed:?}");
            // Nothing makes a table right to left but somebody deciding to.
            let stated = TextUnit::new("t", mixed.join("\n"))
                .with_kind(UnitKind::Table)
                .with_props(Properties {
                    direction: Resolved::Explicit(RTL),
                    ..Default::default()
                });
            assert_eq!(of_unit(&stated), Reading::open(RTL), "{mixed:?}");
        }
    }

    fn unit(text: &str, direction: Resolved<Direction>) -> Reading {
        of_unit(&TextUnit::new("u", text).with_props(Properties {
            direction,
            ..Default::default()
        }))
    }

    fn inherited(direction: Direction) -> Resolved<Direction> {
        Resolved::Inherited(direction, Origin::new("word/styles.xml", "style[Normal]"))
    }

    #[test]
    fn what_the_document_says_decides_only_what_the_words_leave_open() {
        let settled = "وحدة Kubernetes";
        for stated in [
            Resolved::Explicit(LTR),
            Resolved::Explicit(RTL),
            inherited(LTR),
            inherited(RTL),
            Resolved::Unset,
        ] {
            assert_eq!(unit(settled, stated), Reading::settled(RTL));
        }

        for open in ["Microsoft Teams للاجتماعات", "دليل Visual Studio Code"] {
            for direction in [LTR, RTL] {
                assert_eq!(
                    unit(open, Resolved::Explicit(direction)),
                    Reading::open(direction),
                    "{open}"
                );
            }
            assert_eq!(unit(open, inherited(RTL)), Reading::open(RTL), "{open}");
            // Nothing is said, or nothing but what every template says.
            for silent in [Resolved::Unset, inherited(LTR)] {
                assert_eq!(unit(open, silent), of_text(open), "{open}");
            }
        }
    }
}
