import Foundation

/// What a million tokens cost, so the pane can put a number on a day's
/// work. An estimate and labelled as one: the rates below are the list
/// prices, and what you actually pay depends on your plan. Batch, flex,
/// fast and regional prices aren't in it.
///
/// Read off these two pages on 2026-12-27:
/// - https://platform.claude.com/docs/en/about-claude/pricing
/// - https://developers.openai.com/api/docs/pricing
///
/// A model nobody here knows has no price at all (`rate(for:) == nil`) —
/// the pane then shows its tokens and says so, rather than a confident
/// wrong number. It is never given the price of one its name is like:
/// GPT-5.6 stood here at GPT-5's, a quarter of its own.
package enum ModelPricing {
    /// Dollars per million tokens.
    package struct Rate: Equatable, Sendable {
        package let input: Double
        package let output: Double
        package let cacheRead: Double
        /// Writing into the five-minute cache, and into the hour-long one.
        /// OpenAI's live thirty minutes and twelve hours; Codex's log
        /// doesn't say which, so it is counted as the first.
        package let cacheWrite5m: Double
        package let cacheWrite1h: Double

        package func cost(_ tokens: UsageTokens) -> Double {
            (Double(tokens.input) * input + Double(tokens.output) * output + Double(tokens.cacheRead) * cacheRead
                + Double(tokens.cacheWrite5m) * cacheWrite5m + Double(tokens.cacheWrite1h) * cacheWrite1h) / 1_000_000
        }
    }

    /// A model's rate, and the one a request is charged at — all of it —
    /// once it sends more than `over` tokens, those from a cache too.
    private struct Price {
        let rate: Rate
        var long: (over: Int, rate: Rate)?

        init(_ input: Double, _ output: Double, _ cacheRead: Double, _ cacheWrite5m: Double, _ cacheWrite1h: Double) {
            rate = Rate(input: input, output: output, cacheRead: cacheRead, cacheWrite5m: cacheWrite5m, cacheWrite1h: cacheWrite1h)
        }

        func long(over: Int, _ long: Price) -> Price {
            var price = self
            price.long = (over, long.rate)
            return price
        }

        /// With OpenAI's rate for a long request: twice as much for what
        /// goes in, half as much again for what comes out.
        var andLong: Price {
            long(over: 272_000, Price(rate.input * 2, rate.output * 1.5, rate.cacheRead * 2, rate.cacheWrite5m * 2, rate.cacheWrite1h * 2))
        }
    }

    /// Input, output, cache read, and the two cache writes. A model whose
    /// page has no price for a cache pays the input's for it: what was
    /// written is taken out of the input (`CodexUsageSource.tokens`).
    private static let table: [(models: [String], price: Price)] = [
        (["claude-fable-5-2", "claude-mythos-5-2"], Price(8, 40, 0.20, 10, 16)),
        (["claude-fable-5-1", "claude-mythos-5-1"], Price(10, 50, 0.25, 12.50, 20)),
        (["claude-fable-5", "claude-mythos-5"], Price(10, 50, 1, 12.50, 20)),
        (["claude-opus-5-6", "claude-opus-5-5"], Price(4, 20, 0.20, 5, 8)),
        (["claude-opus-5", "claude-opus-4-8", "claude-opus-4-7", "claude-opus-4-6", "claude-opus-4-5"], Price(5, 25, 0.50, 6.25, 10)),
        (["claude-opus-4-1", "claude-opus-4"], Price(15, 75, 1.50, 18.75, 30)),
        (["claude-sonnet-5-6", "claude-sonnet-5-5"], Price(2, 10, 0.10, 2.50, 4)),
        (["claude-sonnet-5"], Price(2, 10, 0.20, 2.50, 4)),
        (["claude-sonnet-4-6", "claude-sonnet-4-5", "claude-sonnet-4"], Price(3, 15, 0.30, 3.75, 6)),
        (["claude-haiku-5-5"], Price(0.10, 0.50, 0.01, 0.125, 0.20).long(over: 100_000, Price(0.50, 2.50, 0.05, 0.625, 1))),
        (["claude-haiku-4-5"], Price(1, 5, 0.10, 1.25, 2)),
        (["gpt-6.3-astra", "gpt-6.2-astra"], Price(8, 40, 0.40, 10, 20).andLong),
        (["gpt-6-astra"], Price(10, 50, 1, 12.50, 25).andLong),
        (["gpt-6.2-sol", "gpt-6.1-sol"], Price(2, 10, 0.10, 2.50, 5).andLong),
        (["gpt-6-sol"], Price(2, 10, 0.20, 2.50, 5).andLong),
        (["gpt-6.1-terra"], Price(1, 5, 0.05, 1.25, 2.50).andLong),
        (["gpt-6-luna"], Price(0.10, 0.50, 0.01, 0.125, 0.25).andLong),
        (["gpt-6.2-cyber"], Price(40, 200, 2, 50, 100).andLong),
        (["gpt-6-cyber"], Price(20, 100, 2, 25, 50).andLong),
        // "gpt-5.6" is OpenAI's own other name for it.
        (["gpt-5.6-sol", "gpt-5.6"], Price(5, 30, 0.50, 6.25, 12.50).andLong),
        (["gpt-5.6-terra"], Price(2, 12, 0.20, 2.50, 5).andLong),
        (["gpt-5.6-luna"], Price(0.20, 1.20, 0.02, 0.25, 0.50).andLong),
        (["gpt-5.6-cyber"], Price(12.50, 75, 1.25, 15.625, 31.25)),
        (["gpt-5.5"], Price(5, 30, 0.50, 5, 5).andLong),
        (["gpt-5.5-pro", "gpt-5.4-pro"], Price(30, 180, 30, 30, 30).andLong),
        (["gpt-5.4"], Price(2.50, 15, 0.25, 2.50, 2.50).andLong),
        (["gpt-5.4-mini"], Price(0.75, 4.50, 0.075, 0.75, 0.75)),
        (["gpt-5.4-nano"], Price(0.20, 1.25, 0.02, 0.20, 0.20)),
        (["gpt-5.3-codex", "gpt-5.2"], Price(1.75, 14, 0.175, 1.75, 1.75)),
        (["gpt-5.1"], Price(1.25, 10, 0.125, 1.25, 1.25)),
        // Shut down and no longer on the page: as it stood on 2026-10-15.
        (["gpt-5"], Price(1.25, 10, 0.125, 1.25, 1.25)),
        (["o4-mini"], Price(1.10, 4.40, 0.275, 1.10, 1.10)),
    ]

    private static let prices = Dictionary(
        uniqueKeysWithValues: table.flatMap { row in row.models.map { ($0, row.price) } })

    /// Every model with a price, for the tests.
    package static var models: [String] { prices.keys.sorted() }

    private static func price(of model: String) -> Price? {
        prices[model] ?? prices[undated(model).lowercased()]
    }

    /// The rate for a model name as the logs write it, or nil for one this
    /// table has never heard of; nil too for the `long` rate of a model
    /// that has one price for any length.
    package static func rate(for model: String, isLong: Bool = false) -> Rate? {
        let price = price(of: model)
        return isLong ? price?.long?.rate : price?.rate
    }

    /// Whether one request's tokens are charged at the long rate. Only a
    /// request can be asked: many short ones added up are no long one.
    package static func isLong(_ request: UsageTokens, model: String) -> Bool {
        price(of: model)?.long.map { request.total - request.output > $0.over } ?? false
    }

    /// What `tokens` of `model` cost, or nil when the model has no rate.
    package static func cost(_ tokens: UsageTokens, model: String, isLong: Bool = false) -> Double? {
        rate(for: model, isLong: isLong)?.cost(tokens)
    }

    /// A dated name's family: "claude-opus-5-20261001" and
    /// "gpt-5-2025-08-07" are one day's of what stands before it.
    private static func undated(_ model: String) -> String {
        for shape in ["-00000000", "-0000-00-00"] {
            let end = model.utf8.suffix(shape.utf8.count)
            let isDate = zip(end, shape.utf8).allSatisfy { byte, of in
                of == UInt8(ascii: "0") ? (UInt8(ascii: "0")...UInt8(ascii: "9")).contains(byte) : byte == of
            }
            if isDate, end.count == shape.utf8.count { return String(model.dropLast(shape.count)) }
        }
        return model
    }

    /// The name a person reads: "opus 5", "sonnet 5", "gpt-5.6".
    package static func shortName(_ model: String) -> String {
        var name = undated(model)
        for prefix in ["claude-", "anthropic/"] where name.hasPrefix(prefix) {
            name = String(name.dropFirst(prefix.count))
        }
        return name.replacingOccurrences(of: "-", with: " ")
    }
}
