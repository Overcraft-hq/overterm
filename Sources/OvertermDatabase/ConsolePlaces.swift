import Foundation

/// Where the statements a console ran are in its text, and where in them
/// their servers said they failed. An edit before one moves it, an edit in
/// it lets it go — its error is then about a text that is gone. Pure.
package struct ConsolePlaces: Equatable {
    package struct Place: Equatable {
        /// The statement, in the console's text.
        package var statement: NSRange
        /// It ends with a `;`: what is typed after it isn't part of it.
        var isClosed: Bool
        /// Where it failed, from the statement's start.
        var failed: NSRange?
        var message = ""

        /// Where it failed, in the console's text.
        package var error: NSRange? { failed.map { NSRange(location: statement.location + $0.location, length: $0.length) } }
    }

    package private(set) var places: [UUID: Place] = [:]

    package init() {}

    /// A statement about to run: marks of what ran there before go.
    package mutating func add(_ id: UUID, at start: Int, text: String) {
        let range = NSRange(location: start, length: text.utf16.count)
        places = places.filter { NSIntersectionRange($0.value.statement, range).length == 0 }
        places[id] = Place(statement: range, isClosed: text.hasSuffix(";"))
    }

    /// Where it failed; none, and it isn't followed any more.
    package mutating func fail(_ id: UUID, at range: NSRange?, message: String) {
        guard let place = places[id] else { return }
        guard let range, range.length > 0, NSMaxRange(range) <= place.statement.length else { return remove(id) }
        places[id]?.failed = range
        places[id]?.message = message
    }

    package mutating func remove(_ id: UUID) { places[id] = nil }

    package mutating func removeAll() { places = [:] }

    /// `oldLength` characters at `location` became `newLength`.
    package mutating func edited(at location: Int, oldLength: Int, newLength: Int) {
        for (id, place) in places {
            if location + oldLength <= place.statement.location {
                // Written against its first letter, it may be part of it.
                if location + oldLength == place.statement.location, oldLength == 0 {
                    places[id] = nil
                } else {
                    places[id]?.statement.location += newLength - oldLength
                }
            } else if location < NSMaxRange(place.statement) || (location == NSMaxRange(place.statement) && !place.isClosed) {
                places[id] = nil
            }
        }
    }

    /// Those that failed at a known place, in the text's order.
    package var errors: [(id: UUID, range: NSRange, message: String)] {
        places.compactMap { id, place in place.error.map { (id, $0, place.message) } }.sorted { $0.range.location < $1.range.location }
    }
}
