use super::*;

const MILLION: u64 = 1_000_000;
const NONE: Tokens =
    Tokens { input: 0, output: 0, cache_read: 0, cache_write_5m: 0, cache_write_1h: 0 };

/// The lines of the list, each with the numbers of a page: the model, its
/// input, the two writes, the read and the output.
fn listed() -> Vec<(&'static str, Rates)> {
    let lines = include_str!("../../tests/data/prices.txt").lines();
    let lines = lines.filter(|line| !line.starts_with('#'));
    lines
        .map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let [model, input, write, longer, read, output] = words[..] else { panic!("{line}") };
            // Without a price of its own it is input like any other.
            let or_input = |word: &'static str| if word == "-" { input } else { word };
            let words = [input, output, or_input(read), or_input(write), or_input(longer)];
            (model, Rates::of(words.map(|word| word.parse().unwrap())))
        })
        .collect()
}

#[test]
fn every_model_costs_what_its_page_says() {
    let listed = listed();
    let mut count = 0;
    for (names, price) in PRICES {
        for name in *names {
            let pages: Vec<Rates> =
                listed.iter().filter(|(model, _)| model == name).map(|(_, rates)| *rates).collect();
            let long = price.long.map(|(_, rates)| rates);
            assert_eq!(pages, [Some(price.rates), long].into_iter().flatten().collect::<Vec<_>>());
            assert_eq!(of(name), Some(price), "{name} stands twice");
            count += pages.len();
        }
    }
    assert_eq!(count, listed.len(), "one is on a page and not in the table");
}

/// What an agent wrote into a cache is not in the input here.
#[test]
fn no_kind_of_token_is_free() {
    for (names, price) in PRICES {
        for rates in [Some(price.rates), price.long.map(|(_, rates)| rates)].into_iter().flatten() {
            let Rates { input, output, cache_read, cache_write_5m, cache_write_1h } = rates;
            assert!(0 < cache_read && cache_read <= input && input < output, "{names:?}");
            assert!(input <= cache_write_5m && cache_write_5m <= cache_write_1h, "{names:?}");
        }
    }
}

/// Claude Code writes into the cache that lives an hour, which costs twice what
/// the input does.
#[test]
fn each_kind_of_token_has_its_price() {
    let price = of("claude-opus-5").unwrap();
    let kind = |tokens| price.of_request(tokens).amount();
    assert_eq!(kind(Tokens { input: MILLION, ..NONE }), 5.0);
    assert_eq!(kind(Tokens { output: MILLION, ..NONE }), 25.0);
    assert_eq!(kind(Tokens { cache_read: MILLION, ..NONE }), 0.5);
    assert_eq!(kind(Tokens { cache_write_5m: MILLION, ..NONE }), 6.25);
    assert_eq!(kind(Tokens { cache_write_1h: MILLION, ..NONE }), 10.0);
    assert_eq!(kind(NONE), 0.0);
    // The smallest parts there are come out whole.
    let price = of("claude-haiku-5-5").unwrap();
    let tokens = Tokens { input: 1, output: 1, cache_read: 1, cache_write_5m: 1, ..NONE };
    assert_eq!(price.of_request(tokens), Dollars(100 + 500 + 10 + 125));
}

#[test]
fn a_long_request_costs_more_for_all_of_it() {
    let cost = |model: &str, tokens| of(model).unwrap().of_request(tokens).0;
    // What came out of a cache and what went into one is counted too.
    let up_to = Tokens { input: 1_000, cache_read: 98_000, cache_write_1h: 1_000, ..NONE };
    let up_to = Tokens { output: 1_000, ..up_to };
    assert_eq!(cost("claude-haiku-5-5", up_to), 100_000 + 980_000 + 200_000 + 500_000);
    let over = Tokens { input: 1_001, ..up_to };
    assert_eq!(cost("claude-haiku-5-5", over), 500_500 + 4_900_000 + 1_000_000 + 2_500_000);

    let up_to = Tokens { input: 72_000, cache_read: 200_000, output: 10_000, ..NONE };
    assert_eq!(cost("gpt-6.2-sol", up_to), 144_000_000 + 20_000_000 + 100_000_000);
    let over = Tokens { cache_read: 200_001, ..up_to };
    assert_eq!(cost("gpt-6.2-sol", over), 288_000_000 + 40_000_200 + 150_000_000);
    // However much an answer is, it doesn't make the request a long one.
    let answer = Tokens { input: 1, output: 300_000, ..NONE };
    assert_eq!(cost("gpt-6.2-sol", answer), 2_000 + 3_000_000_000);
    // The others have one price for any length.
    let million = Tokens { input: MILLION, ..NONE };
    assert_eq!(cost("claude-sonnet-5-6", million), 2 * Dollars::ONE);
    assert_eq!(cost("gpt-5.3-codex", million), 1_750_000_000);
}

#[test]
fn a_model_is_known_by_all_of_its_name() {
    let input = |model: &str| {
        let price = of(model)?;
        Some(price.of_request(Tokens { input: 100_000, ..NONE }).words())
    };
    for (model, expected) in [
        ("claude-opus-5", Some("$0.50")),
        ("Claude-Opus-5", Some("$0.50")),
        ("claude-opus-5-20261001", Some("$0.50")),
        ("claude-opus-5-6", Some("$0.40")),
        ("claude-opus-4-5-20251101", Some("$0.50")),
        ("claude-opus-4-1-20250805", Some("$1.50")),
        ("claude-opus-4-20250514", Some("$1.50")),
        ("claude-haiku-4-5-20251001", Some("$0.10")),
        ("gpt-5.6-sol", Some("$0.50")),
        ("gpt-5-2025-08-07", Some("$0.13")),
        ("o4-mini-2025-04-16", Some("$0.11")),
        // Its price may be any.
        ("claude-opus-5-9", None),
        ("claude-opus-5-fast", None),
        ("claude-opus", None),
        ("gpt-6", None),
        ("gpt-5.6-nova", None),
        ("gpt-5.61", None),
        // Another seller's, who has his own prices.
        ("us.anthropic.claude-opus-5-v1:0", None),
        ("claude-opus-5-2026100", None),
        ("claude-opus-5-2026-100", None),
        ("llama-9", None),
        ("-20261001", None),
        ("ışık-20261001", None),
        ("ışıkışık", None),
        ("", None),
    ] {
        assert_eq!(input(model).as_deref(), expected, "{model:?}");
    }
}

#[test]
fn money_is_written_as_money_is() {
    for (count, expected) in [
        (0, "$0.00"),
        (1, "<$0.01"),
        (9_999_999, "<$0.01"),
        (10_000_000, "$0.01"),
        (4_127_000_000, "$4.13"),
        (999_994_000_000, "$999.99"),
        (999_996_000_000, "$1,000"),
        (1_204_900_000_000, "$1,205"),
        (1_234_567_800_000_000, "$1,234,568"),
    ] {
        assert_eq!(Dollars(count).words(), expected, "{count}");
    }
}

#[test]
fn an_estimate_says_that_it_is_one_and_what_is_not_in_it() {
    let all = Estimate { dollars: Some(Dollars(4_120_000_000)), ..Estimate::default() };
    assert_eq!(all.words().as_deref(), Some("≈ $4.12"));
    let note = "An estimate at list API prices from the agents’ own logs, not your bill.";
    assert_eq!(all.note(), note);
    let part = Estimate { unpriced: 1_200_000, ..all };
    assert_eq!(part.words().as_deref(), Some("≈ $4.12 or more"));
    let more = " 1.2M tokens have no price here and aren’t counted.";
    assert_eq!(part.note(), format!("{note}{more}"));
    let unread = Estimate { is_at_least: true, ..all };
    assert_eq!(unread.words(), part.words());

    let little = Estimate { dollars: Some(Dollars(1)), ..Estimate::default() };
    assert_eq!(little.words().as_deref(), Some("<$0.01"));
    let more = Estimate { is_at_least: true, ..little };
    assert_eq!(more.words().as_deref(), Some("≈ $0.00 or more"));
    assert_eq!(Estimate { unpriced: 5, ..Estimate::default() }.words(), None);
}

#[test]
fn a_model_is_called_as_a_person_does() {
    for (model, expected) in [
        ("claude-opus-5", "opus 5"),
        ("claude-opus-5-5", "opus 5.5"),
        ("claude-haiku-4-5-20251001", "haiku 4.5"),
        ("claude-3-5-sonnet-20241022", "3.5 sonnet"),
        ("anthropic/claude-sonnet-5", "sonnet 5"),
        ("gpt-5.6-sol", "gpt 5.6 sol"),
        ("o4-mini", "o4 mini"),
        ("--", "  "),
    ] {
        assert_eq!(short_name(model), expected, "{model}");
    }
}
