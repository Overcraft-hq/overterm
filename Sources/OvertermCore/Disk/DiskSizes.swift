import Foundation

/// What a walk saw shared with something else (design 7.3): files with
/// more than one name, and clones, by where each name or member lies.
/// Only shared files enter it; past `cap` entries it stops and says so
/// (`overflow`), and Frees is not said from it.
package struct DiskSharedTable: Sendable, Equatable {
    /// A file with several names: its bytes, how many names it has, and
    /// the folder of each name seen — the first is where Size counted it.
    package struct Links: Sendable, Equatable {
        package var bytes: Int64
        package var count: Int
        package var folders: [String]

        package init(bytes: Int64, count: Int, folders: [String]) {
            self.bytes = bytes
            self.count = count
            self.folders = folders
        }
    }

    /// One member of a clone family, as the file system says it.
    package struct Clone: Sendable, Equatable {
        package var folder: String
        /// Allocated bytes (Size counts every member in full).
        package var bytes: Int64
        /// What removing this member alone frees (`ATTR_CMNEXT_PRIVATESIZE`).
        package var privateBytes: Int64
        /// It shares every block with the family (`EF_SHARES_ALL_BLOCKS`).
        package var whole: Bool

        package init(folder: String, bytes: Int64, privateBytes: Int64, whole: Bool) {
            self.folder = folder
            self.bytes = bytes
            self.privateBytes = privateBytes
            self.whole = whole
        }
    }

    /// The members of one clone id seen, and how many the file system
    /// counts (`ATTR_CMNEXT_CLONE_REFCNT`).
    package struct Family: Sendable, Equatable {
        package var count: Int
        package var members: [Clone]

        package init(count: Int, members: [Clone]) {
            self.count = count
            self.members = members
        }
    }

    package struct InodeKey: Hashable, Sendable {
        package var device: Int64
        package var inode: UInt64

        package init(device: Int64, inode: UInt64) {
            self.device = device
            self.inode = inode
        }
    }

    package var links: [InodeKey: Links] = [:]
    package var families: [UInt64: Family] = [:]
    /// Entries past `cap` weren't kept: Frees is "not known".
    package var overflow = false
    package private(set) var entries = 0
    package static let cap = 200_000

    package init() {}

    package var isEmpty: Bool { links.isEmpty && families.isEmpty }

    /// A name of a file with `count` names, in `folder`. True when it is
    /// the first name seen: Size counts it there.
    @discardableResult
    package mutating func link(_ key: InodeKey, bytes: Int64, count: Int, folder: String) -> Bool {
        if var known = links[key] {
            known.folders.append(folder)
            links[key] = known
            return false
        }
        guard entries < Self.cap else {
            overflow = true
            return true
        }
        entries += 1
        links[key] = Links(bytes: bytes, count: count, folders: [folder])
        return true
    }

    /// A member of clone family `id`, which has `count` members on the volume.
    package mutating func clone(_ id: UInt64, count: Int, member: Clone) {
        if var family = families[id] {
            family.members.append(member)
            family.count = max(family.count, count)
            families[id] = family
            return
        }
        guard entries < Self.cap else {
            overflow = true
            return
        }
        entries += 1
        families[id] = Family(count: count, members: [member])
    }
}

/// Size, Frees and Shared without counting anything twice (design 7.4).
/// Pure.
///
/// - **Size(R)**: allocated bytes under R, a hard-linked file once, a clone
///   in full — what the walk adds up.
/// - **Frees(R)**: what removing exactly R gives back, at least: a file of
///   one name, its bytes; of several, its bytes only when every name is in
///   R; a clone family's shared bytes once only when every member is in R
///   and each shares all its blocks, plus each member's private bytes. A
///   member that changed since it was cloned has a family of its own and
///   still shares blocks with the rest: only its private bytes count
///   (measured, 3.13) — the error is always towards promising less.
/// - **Shared(R)** = Size(R) − Frees(R).
package enum DiskSizes {
    /// Of R's Size, what removing R would not give back. `roots` are
    /// folders, R their union.
    package static func unfreed(_ roots: [String], in table: DiskSharedTable) -> Int64 {
        let roots = roots.map { ($0 as NSString).pathComponents }
        func inside(_ folder: String) -> Bool {
            let parts = (folder as NSString).pathComponents
            return roots.contains { root in parts.count >= root.count && Array(parts.prefix(root.count)) == root }
        }
        var unfreed: Int64 = 0
        for links in table.links.values {
            guard let first = links.folders.first, inside(first) else { continue }
            let all = links.folders.count >= links.count && links.folders.allSatisfy(inside)
            if !all { unfreed += links.bytes }
        }
        for family in table.families.values {
            var held: Int64 = 0
            for member in family.members where inside(member.folder) { held += max(0, member.bytes - member.privateBytes) }
            guard held > 0 else { continue }
            if let shared = released(family), family.members.allSatisfy({ inside($0.folder) }) { held -= shared }
            unfreed += max(0, held)
        }
        return unfreed
    }

    /// Size, Frees and Shared of `roots` together — the review's total is
    /// Frees of the union, never the sum of the rows' Frees.
    package static func of(_ roots: [String], size: Int64, in table: DiskSharedTable) -> (size: Int64, frees: Int64, shared: Int64) {
        let frees = max(0, size - unfreed(roots, in: table))
        return (size, frees, size - frees)
    }

    /// What a whole family frees once, when every member is here and each
    /// shares all its blocks; nil otherwise.
    static func released(_ family: DiskSharedTable.Family) -> Int64? {
        guard family.members.count >= family.count, family.count > 1, family.members.allSatisfy(\.whole) else { return nil }
        return family.members.map { max(0, $0.bytes - $0.privateBytes) }.min()
    }

    /// Every kept folder's `unfreed`, from the table, in one pass: an
    /// item's held bytes on every folder from the root down to where it
    /// was counted, taken off again from the root down to the lowest folder
    /// holding all of it — the same answer `unfreed(_:in:)` gives a single
    /// folder. Folded folders answer at the nearest kept one above.
    package static func annotate(_ root: DiskFolder, with table: DiskSharedTable) {
        root.forEach { $0.unfreed = 0 }
        func add(_ bytes: Int64, along path: String) {
            for folder in root.chain(to: path) { folder.unfreed += bytes }
        }
        for links in table.links.values {
            guard let first = links.folders.first else { continue }
            add(links.bytes, along: first)
            if links.folders.count >= links.count { add(-links.bytes, along: common(links.folders)) }
        }
        for family in table.families.values {
            for member in family.members { add(max(0, member.bytes - member.privateBytes), along: member.folder) }
            if let shared = released(family) { add(-shared, along: common(family.members.map(\.folder))) }
        }
        root.forEach { $0.unfreed = max(0, min($0.unfreed, $0.size)) }
    }

    /// The deepest folder holding every one of `paths`, by components.
    package static func common(_ paths: [String]) -> String {
        guard var shared = paths.first.map({ ($0 as NSString).pathComponents }) else { return "/" }
        for path in paths.dropFirst() {
            let parts = (path as NSString).pathComponents
            var count = 0
            while count < shared.count, count < parts.count, shared[count] == parts[count] { count += 1 }
            shared = Array(shared.prefix(count))
        }
        return shared.isEmpty ? "/" : NSString.path(withComponents: shared)
    }
}
