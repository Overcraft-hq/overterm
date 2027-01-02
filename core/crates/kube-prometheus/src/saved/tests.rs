use proptest::prelude::*;

use super::*;

const API: Of = Of { namespace: "shop", kind: "Deployment", name: "api.v2", window: 120 };

fn filled(query: &str) -> String {
    fill(query, &API).unwrap_or_else(|why| panic!("{query}: {why}"))
}

fn refused(query: &str) -> String {
    fill(query, &API).expect_err(query)
}

const MINE: &str = "namespace=\"$ns\",pod=~\"$pod\"";
const PODS: &str =
    "api\\\\.v2-[bcdfghjklmnpqrstvwxz2456789]{1,10}-[bcdfghjklmnpqrstvwxz2456789]{5}";

#[test]
fn the_names_are_filled_in() {
    assert_eq!(
        filled(&format!(" sum(rate(http_requests_total{{{MINE}}}[$w])) by (code) ")),
        format!(
            "sum(rate(http_requests_total{{namespace=\"shop\",pod=~\"{PODS}\"}}[2m])) by (code)"
        )
    );
    assert_eq!(
        filled("queue{namespace='$ns', app=`$name`, x!=\"$name-$ns-$other\"}"),
        "queue{namespace=\"shop\", app=\"api.v2\", x!=\"api.v2-shop-$other\"}"
    );
    let named = filled("{\"http.requests\",namespace=\"$ns\",\"app.name\"=~\"$name\"}");
    assert_eq!(named, "{\"http.requests\",namespace=\"shop\",\"app.name\"=~\"api\\\\.v2\"}");
    // Nothing in a name gets out of its quotes.
    let odd = Of { namespace: "a\"}) or (up{x=\"", ..API };
    let filled = fill(&format!("up{{{MINE}}}"), &odd).unwrap();
    assert!(filled.starts_with("up{namespace=\"a\\\"}) or (up{x=\\\"\",pod="), "{filled}");
}

#[test]
fn the_language_is_known_where_the_grammar_has_it() {
    for query in [
        "sum by (code) (a{M}) / on(code) group_left sum by (code) (b{M})",
        "a{M} * on(pod) group_left(node) b{M}",
        "a{M} or b{M} unless c{M} atan2 d{M}",
        "a{M} > bool 5 and b{M} == Inf",
        "rate(a{M}[5m] offset 1h30m) + a{M} offset -5m",
        "a{M} @ end() # up{} and more",
        "topk(5, a{M}) + count_values(\"version\", b{M})",
        "histogram_quantile(0.99, sum by (le) (rate(a_bucket{M}[$w])))",
        "quantile_over_time(.5, a{M}[1h])",
        "max without (pod) (sum{M})",
        "label_replace(a{M}, \"x\", \"$1\", \"y\", \"(.*)\")",
        "vector(1) + scalar(a{M}) ^ 1e3",
        "a:b:c{M}[3600]",
    ] {
        filled(&query.replace("{M}", &format!("{{{MINE}}}")));
    }
}

#[test]
fn what_reads_more_than_one_workload_is_refused() {
    let whose = "so it reads this workload's series alone.";
    for query in [
        "up{}",
        "{job=\"a\"}",
        "up{namespace=\"$ns\"}",
        "up{pod=~\"$pod\"}",
        "up{exported_namespace=\"$ns\",pod=~\"$pod\"}",
        "up{namespace=\"$ns\",pod=~\"$pod|.*\"}",
        "up{namespace=\"$ns\",app=~\"$name.*\"}",
        "up{namespace=~\"$ns\",pod=~\"$pod\"}",
        "up{namespace!=\"$ns\",pod=~\"$pod\"}",
        "up{namespace=\"$ns\",pod!~\"$pod\"}",
        "up{namespace=\"$ns\",__name__=~\"$name\"}",
        "up{namespace=\"$ns\",namespace=~\"$pod\"}",
    ] {
        assert!(refused(query).ends_with(whose), "{query}: {}", refused(query));
    }
    let bare = "has no label matchers";
    let whole = format!("a{{{MINE}}}");
    for query in [
        "up",
        "sum(up)",
        "or",
        "sum",
        "by",
        "offset",
        &format!("{whole} or or"),
        &format!("{whole} + and"),
        &format!("bool + {whole}"),
        &format!("group_left + {whole}"),
        &format!("{whole} offset up"),
    ] {
        assert!(refused(query).contains(bare), "{query}: {}", refused(query));
    }
}

#[test]
fn what_is_read_again_for_every_point_has_an_end() {
    let of = |range: &str| fill(&format!("rate(a{{{MINE}}}[{range}])"), &API);
    for range in ["1h", "60m", "3600", "59m60s", "$w", "1500ms"] {
        assert!(of(range).is_ok(), "{range}: {:?}", of(range));
    }
    for (range, why) in [
        ("61m", "it reads a range longer than 1h at every step"),
        ("1d", "it reads a range longer than 1h at every step"),
        ("1h $w", "it reads a range longer than 1h at every step"),
        ("1e999", "it reads a range longer than 1h at every step"),
        ("5m:", "it has a subquery"),
        ("5q", "5q isn't a duration."),
        ("5m3", "5m3 isn't a duration."),
        ("$ns", "$ns isn't filled in inside a range"),
        ("up", "its range […] isn't a duration."),
    ] {
        assert!(of(range).unwrap_err().starts_with(why), "{range}: {:?}", of(range));
    }
}

#[test]
fn what_cant_be_read_is_said() {
    let long = "a".repeat(2_001);
    for (query, why) in [
        (" ", "it is empty."),
        (&*long, "it is longer than 2000 characters."),
        ("a{b=\"", "a string isn't closed."),
        ("a{b=\"\\\"}", "a string isn't closed."),
        ("a{namespace=\"$ns\"", "a selector's {…} isn't closed."),
        ("a{b=\"\\q\"}", "\"\\q\" isn't a string Prometheus reads."),
        ("a{b=\"\\x4\"}", "\"\\x4\" isn't a string Prometheus reads."),
        ("a{b=\"\\uD800\"}", "\"\\uD800\" isn't a string Prometheus reads."),
        ("a{b}", "a selector's {…} holds something other than label matchers."),
        ("a{b=5}", "a selector's {…} holds something other than label matchers."),
        ("a{5}", "a selector's {…} holds something other than label matchers."),
        ("$w", "$w is filled in only inside a range's brackets"),
        ("$pod", "$pod is filled in only in a label matcher's value"),
        ("a{pod=\"$pod\"}", "$pod is a pattern of the workload's pods' names"),
        ("label_replace(1,\"$ns\")", "$ns, $pod and $name are filled in only in a label"),
        ("1[5m", "a range […] isn't closed."),
        ("sum by (up{}) (1)", "a list of labels (…) holds something other than names."),
        ("sum by (a", "a list of labels (…) holds something other than names."),
    ] {
        assert!(refused(query).starts_with(why), "{query}: {}", refused(query));
    }
    assert_eq!(
        unquoted(r#""\x24\u006e\U00000073\n\t\r\a\b\f\v\\\'\"""#).unwrap(),
        "$ns\n\t\r\u{7}\u{8}\u{c}\u{b}\\'\""
    );
    assert_eq!(unquoted("`a\\n`").unwrap(), "a\\n");
}

proptest! {
    /// Whatever is written: no panic, and what is sent has no hole left that is ours, and
    /// each selector says whose it is.
    #[test]
    fn anything_is_checked(query in prop::collection::vec(prop::sample::select(vec![
        "a", "{", "}", "namespace=\"$ns\"", "pod=~\"$pod\"", ",", "[", "]", "$w", "5m", ":", "(", ")",
        "by", "on", "or", "offset", "-", "\"", "'", "`", "\\", "$", "é", "#", "\n", " ", ".", "{namespace=\"$ns\",pod=~\"$pod\"}",
    ]), 0..14)) {
        if let Ok(filled) = fill(&query.concat(), &API) {
            let without_comments: Vec<_> = tokens(&filled).unwrap().iter().map(|token| format!("{:?}", token.kind)).collect();
            let opens = without_comments.iter().filter(|kind| *kind == "Mark(\"{\")").count();
            let whose = without_comments.iter().filter(|kind| *kind == "Text(\"\\\"shop\\\"\")").count();
            prop_assert!(whose >= opens, "{}", filled);
        }
    }
}
