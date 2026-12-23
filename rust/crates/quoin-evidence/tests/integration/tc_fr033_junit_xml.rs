// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A `JUnit` report is read as XML, all or nothing (FR-033-AC-18 to AC-20).

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::Outcome;
use quoin_evidence::adapters::parse_junit;

/// `(symbol, outcome)` of every entry stored for `xml`.
fn read(xml: &str) -> Vec<(String, Outcome)> {
    parse_junit(xml)
        .unwrap_or_else(|error| panic!("{error}\n{xml}"))
        .entries
        .into_iter()
        .map(|entry| (entry.symbol.to_string(), entry.outcome))
        .collect()
}

fn refusal(xml: &str) -> String {
    match parse_junit(xml) {
        Ok(result) => panic!("read {} entries from {xml}", result.entries.len()),
        Err(error) => error.to_string(),
    }
}

fn case(symbol: &str, outcome: Outcome) -> (String, Outcome) {
    (symbol.to_owned(), outcome)
}

#[trace("FR-033-AC-18", "FR-120-AC-5")]
#[test]
fn a_greater_than_sign_in_a_title_loses_no_case_in_either_order() {
    let plain = r#"<testcase name="stops"/>"#;
    let gt = r#"<testcase name="speed > 3"/>"#;
    let failed = r#"<testcase name="stops twice"><failure/></testcase>"#;

    assert_eq!(
        read(&format!("<testsuite>{plain}{gt}{failed}</testsuite>")),
        [
            case("stops", Outcome::Pass),
            case("speed > 3", Outcome::Pass),
            case("stops twice", Outcome::Fail),
        ]
    );
    assert_eq!(
        read(&format!("<testsuite>{gt}{failed}{plain}</testsuite>")),
        [
            case("speed > 3", Outcome::Pass),
            case("stops twice", Outcome::Fail),
            case("stops", Outcome::Pass),
        ]
    );
    let in_message = r#"<testsuite><testcase name="a" failure="x > y"><failure message="x > y"/></testcase><testcase name="b"/></testsuite>"#;
    assert_eq!(
        read(in_message),
        [case("a", Outcome::Fail), case("b", Outcome::Pass)]
    );
}

#[trace("FR-033-AC-18")]
#[test]
fn structure_decides_and_text_does_not() {
    let xml = concat!(
        "<testsuite>",
        "<testcase name='cdata'><system-out><![CDATA[ </testcase><failure/> ]]></system-out></testcase>",
        "<testcase name='comment'><!-- <error/> --></testcase>",
        "<testcase name='text'><system-out>&lt;failure/&gt;</system-out></testcase>",
        "<testcase name='&lt;failure/&gt;'/>",
        "<!-- <testcase name='ghost'/> -->",
        "<properties><property name='n' value='&lt;testcase name=&quot;ghost&quot;/&gt;'/></properties>",
        "<testcase name='last'><error/></testcase>",
        "</testsuite>",
    );
    assert_eq!(
        read(xml),
        [
            case("cdata", Outcome::Pass),
            case("comment", Outcome::Pass),
            case("text", Outcome::Pass),
            case("<failure/>", Outcome::Pass),
            case("last", Outcome::Error),
        ]
    );
}

#[trace("FR-033-AC-18")]
#[test]
fn nesting_prefixes_quotes_references_bom_and_crlf_are_read() {
    let xml = concat!(
        "\u{feff}<?xml version='1.0' encoding='UTF-8'?>\r\n",
        "<!DOCTYPE testsuites SYSTEM 'junit.dtd'>\r\n",
        "<j:testsuites xmlns:j='urn:j'>\r\n",
        "  <j:testsuite name='outer'>\r\n",
        "    <j:testsuite name='inner'>\r\n",
        "      <j:testcase file='a.rs' name='x&#39;y&#x3E;z &amp;amp;' classname='k'/>\r\n",
        "    </j:testsuite>\r\n",
        "    <j:testcase\r\n name='second'\r\n classname='k'><j:failure/></j:testcase >\r\n",
        "  </j:testsuite>\r\n",
        "</j:testsuites>\r\n",
    );
    assert_eq!(
        read(xml),
        [
            case("k::x'y>z &amp;", Outcome::Pass),
            case("k::second", Outcome::Fail),
        ]
    );
}

#[trace("FR-033-AC-18", "FR-120-AC-1")]
#[test]
fn a_property_value_is_read_from_the_attribute_or_from_element_text() {
    let xml = concat!(
        "<testsuite><testcase name='attribute'><properties>",
        "<property name='trace' value='FR-1-AC-1&#44;FR-1-AC-2'/>",
        "</properties></testcase>",
        "<testcase name='element'><properties>",
        "<property name='trace'>FR-2-AC-1<![CDATA[,FR-2-AC-2]]>&#32;FR-2&lt;&gt;&amp;</property>",
        "</properties></testcase>",
        "<testcase name='other'><system-out><property name='trace' value='FR-9-AC-9'/></system-out></testcase>",
        "</testsuite>",
    );
    let ids: Vec<Option<Vec<String>>> = parse_junit(xml)
        .expect("the report reads")
        .entries
        .into_iter()
        .map(|entry| entry.trace_ids)
        .collect();
    let expected = |ids: &[&str]| Some(ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>());
    assert_eq!(
        ids,
        [
            expected(&["FR-1-AC-1", "FR-1-AC-2"]),
            expected(&["FR-2-AC-1", "FR-2-AC-2", "FR-2<>&"]),
            None,
        ]
    );
}

#[trace("FR-033-AC-20", "FR-120-AC-5")]
#[test]
fn a_case_the_report_marks_as_not_run_never_passes() {
    // The attributes GoogleTest and CTest put on a case they did not run.
    let xml = concat!(
        "<testsuite tests='6' failures='0' disabled='1'>",
        "<testcase name='DISABLED_a' status='notrun' result='suppressed'/>",
        "<testcase name='b' status='run' result='skipped'/>",
        "<testcase name='c' status='disabled'/>",
        "<testcase name='d' status='fail'/>",
        "<testcase name='e' status='run' result='completed'/>",
        "<testcase name='f' status='notrun'><failure/></testcase>",
        "</testsuite>",
    );
    assert_eq!(
        read(xml),
        [
            case("DISABLED_a", Outcome::Skip),
            case("b", Outcome::Skip),
            case("c", Outcome::Skip),
            case("d", Outcome::Fail),
            case("e", Outcome::Pass),
            case("f", Outcome::Fail),
        ]
    );
}

#[trace("FR-033-AC-20", "FR-120-AC-6")]
#[test]
fn surefire_rerun_elements_keep_the_final_attempt() {
    let xml = concat!(
        "<testsuite tests='3' failures='1' errors='0'>",
        "<testcase name='flaky'><flakyFailure><stackTrace>x</stackTrace></flakyFailure></testcase>",
        "<testcase name='flaky-error'><flakyError/></testcase>",
        "<testcase name='failed'><failure/><rerunFailure/></testcase>",
        "</testsuite>",
    );
    assert_eq!(
        read(xml),
        [
            case("flaky", Outcome::Pass),
            case("flaky-error", Outcome::Pass),
            case("failed", Outcome::Fail),
        ]
    );
}

#[trace("FR-033-AC-20")]
#[test]
fn a_failure_that_no_entry_would_carry_is_refused() {
    let outside = refusal("<testsuite><error message='setup'/><testcase name='a'/></testsuite>");
    assert!(outside.contains("outside every <testcase>"), "{outside}");

    let nameless =
        refusal("<testsuite><testcase><failure/></testcase><testcase name='a'/></testsuite>");
    assert!(nameless.contains("no classname and no name"), "{nameless}");

    let nested =
        refusal("<testsuite><testcase name='a'><testcase name='b'/></testcase></testsuite>");
    assert!(nested.contains("inside another"), "{nested}");
}

/// Every refusal names where and says that nothing was recorded.
fn assert_refused(xml: &str, reason: &str) {
    let message = refusal(xml);
    assert!(message.starts_with("junit: line "), "{message}");
    assert!(message.contains(", column "), "{message}");
    assert!(message.contains(reason), "{reason:?} not in {message}");
    assert!(message.ends_with("; nothing was recorded"), "{message}");
}

#[trace("FR-033-AC-19")]
#[test]
fn a_report_that_is_not_well_formed_or_is_cut_off_is_refused_whole() {
    let whole =
        "<testsuite><testcase name='a'/><testcase name='b'><failure/></testcase></testsuite>";
    // Every proper prefix is a cut-off report.
    for end in 1..whole.len() {
        let cut = whole.get(..end).expect("ascii");
        assert_refused(cut, "");
    }
    for (xml, reason) in [
        (
            "<testsuite><testcase name='a'/>",
            "ends before <testsuite> is closed",
        ),
        ("<testsuite><testcase name='a'></testsuite>", "XML"),
        (
            "<testsuite><testcase name='a'/></testsuite></testsuite>",
            "XML",
        ),
        (
            "<testsuite><testcase name='a'/></testsuite><testsuite/>",
            "second root",
        ),
        (
            "<testsuite><testcase name='a'/></testsuite>tail",
            "outside the root",
        ),
        (
            "<testsuite><testcase name='a' name='b'/></testsuite>",
            "attribute",
        ),
        ("<testsuite><testcase name=a/></testsuite>", "attribute"),
        ("<testsuite><testcase name='a<b'/></testsuite>", "`<`"),
        ("<testsuite><testcase name='a & b'/></testsuite>", ""),
        (
            "<testsuite><testcase name='a'>x < y</testcase></testsuite>",
            "",
        ),
        (
            "<testsuite><testcase name='a'>x & y</testcase></testsuite>",
            "",
        ),
        (
            "<testsuite><testcase name='a'>&nbsp;</testcase></testsuite>",
            "nbsp",
        ),
        ("<testsuite><testcase name='&nbsp;'/></testsuite>", "nbsp"),
        (
            "<testsuite><testcase name='a'>]]></testcase></testsuite>",
            "]]>",
        ),
        (
            "<testsuite><testcase name='a'>&#27;</testcase></testsuite>",
            "U+001B",
        ),
        ("<testsuite><testcase name='&#0;'/></testsuite>", ""),
    ] {
        assert_refused(xml, reason);
    }
}

#[trace("FR-033-AC-19")]
#[test]
fn a_raw_terminal_colour_code_is_refused_with_its_position_and_a_remedy() {
    let message = refusal("<testsuite>\n<testcase name='a \u{1b}[31m'/>\n</testsuite>");
    assert!(
        message.starts_with("junit: line 2, column 19: "),
        "{message}"
    );
    assert!(message.contains("U+001B"), "{message}");
    assert!(message.contains("NO_COLOR=1"), "{message}");
}

#[trace("FR-033-AC-19")]
#[test]
fn an_encoding_that_cannot_be_read_is_refused() {
    for declared in ["UTF-16", "Shift_JIS"] {
        let xml = format!(
            "<?xml version='1.0' encoding='{declared}'?><testsuite><testcase name='a'/></testsuite>"
        );
        assert_refused(&xml, declared);
    }
    assert_refused(
        "<?xml version='1.0' encoding='ISO-8859-1'?><testsuite><testcase name='é'/></testsuite>",
        "ISO-8859-1",
    );
    // ASCII bytes mean the same in these, so nothing can be misread.
    for declared in ["ISO-8859-1", "US-ASCII", "utf-8"] {
        let xml = format!(
            "<?xml version='1.0' encoding='{declared}'?><testsuite><testcase name='a'/></testsuite>"
        );
        assert_eq!(read(&xml), [case("a", Outcome::Pass)], "{declared}");
    }
}

#[trace("FR-033-AC-19")]
#[test]
fn entity_definitions_are_refused_and_nothing_external_is_read() {
    for doctype in [
        "<!DOCTYPE t [<!ENTITY a 'b'>]>",
        "<!DOCTYPE t [<!ENTITY x SYSTEM 'file:///etc/hostname'>]>",
        "<!DOCTYPE t [<!ENTITY a 'aaaaaaaaaa'><!ENTITY b '&a;&a;&a;&a;&a;&a;&a;&a;'>]>",
    ] {
        let xml = format!("{doctype}<testsuite><testcase name='a'/></testsuite>");
        assert_refused(&xml, "DOCTYPE");
    }
}

#[trace("FR-033-AC-19")]
#[test]
fn the_depth_and_size_limits_refuse_without_a_crash() {
    let nested = |depth: usize| {
        format!(
            "{}<testcase name='a'/>{}",
            "<testsuite>".repeat(depth),
            "</testsuite>".repeat(depth)
        )
    };
    // 63 suites and the case are 64 elements deep.
    assert_eq!(read(&nested(63)), [case("a", Outcome::Pass)]);
    assert_refused(&nested(64), "more than 64 deep");
    assert_refused(&nested(200_000), "more than 64 deep");

    let oversized = format!(
        "<testsuite><testcase name='a'/><!--{}--></testsuite>",
        "x".repeat(64 * 1024 * 1024)
    );
    assert_refused(&oversized, "larger than 64 MiB");
}

#[trace("FR-033-AC-18", "FR-120-AC-5")]
#[test]
fn a_failing_case_is_never_lost_or_stored_as_a_pass() {
    let one = "<testcase name='one'/>";
    for two in [
        "<testcase name='two'><failure>x</failure></testcase>",
        "<testcase classname='' file='a>b' name='two'><failure>x</failure></testcase>",
        "<testcase name='two'><system-out><![CDATA[expected </testcase>]]></system-out><failure>x</failure></testcase>",
        r#"<testcase name="tw&#111;"><failure>x</failure></testcase>"#,
    ] {
        let xml = format!("<testsuite tests='2' failures='1'>{one}{two}</testsuite>");
        assert_eq!(
            read(&xml),
            [case("one", Outcome::Pass), case("two", Outcome::Fail)],
            "{xml}"
        );
    }
    // A case that only the output or a comment mentions is no case.
    assert_eq!(
        read(
            r#"<testsuite tests='1' failures='1'><testcase name='one'><failure><![CDATA[got: <testcase name="two"/>]]></failure></testcase></testsuite>"#
        ),
        [case("one", Outcome::Fail)]
    );
    assert_eq!(
        read(
            "<testsuite tests='1'><testcase name='one'/><!-- <testcase name='two'/> --></testsuite>"
        ),
        [case("one", Outcome::Pass)]
    );
    assert_refused(
        "<testsuite tests='2' errors='1'><testcase name='one'/><error message='crashed'/></testsuite>",
        "outside every <testcase>",
    );
}

/// Every construct a cut could fall in.
const WHOLE: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<!DOCTYPE testsuites>\n",
    "<testsuites tests=\"4\" failures=\"1\" errors=\"0\">\n",
    "  <!-- a comment with <testcase name='ghost'/> -->\n",
    "  <testsuite name=\"s\" tests=\"4\" failures=\"1\">\n",
    "    <testcase classname=\"k\" name=\"é &gt; 3\"><properties><property name=\"trace\">FR-1-AC-1</property></properties></testcase>\n",
    "    <testcase classname=\"k\" name=\"b\"><system-out><![CDATA[</testsuite></testsuites>]]></system-out></testcase>\n",
    "    <testcase classname=\"k\" name=\"c\"><failure message=\"x > y\">&lt;&#38;</failure></testcase>\n",
    "    <?pi data?><testcase classname=\"k\" name=\"d\"/>\n",
    "  </testsuite>\n",
    "</testsuites>\n",
);

#[trace("FR-033-AC-19")]
#[test]
fn a_cut_at_every_byte_is_refused_or_reads_the_whole_report() {
    let full = parse_junit(WHOLE).expect("the whole report reads").entries;
    assert_eq!(full.len(), 4);
    let mut refused = 0;
    for end in 0..WHOLE.len() {
        // A cut inside a character is not UTF-8, which the command refuses.
        let Some(cut) = WHOLE.get(..end) else {
            continue;
        };
        match parse_junit(cut) {
            Ok(result) => assert_eq!(result.entries, full, "cut at byte {end}"),
            Err(_) => refused += 1,
        }
    }
    // Only the last line end can be missing from a whole report.
    assert!(refused >= WHOLE.len() - 3, "{refused} of {}", WHOLE.len());
}
