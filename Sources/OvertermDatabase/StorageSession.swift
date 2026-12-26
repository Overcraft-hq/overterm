import Foundation

/// A storage connection, open: its buckets, each folder's listing as far
/// as it has been read (a page at a time), and the uploads under way.
@MainActor
package final class StorageSession: ObservableObject {
    package enum State: Equatable {
        case closed, connecting, open
        case failed(String)
    }

    package struct Transfer: Identifiable, Equatable {
        package enum Direction: Equatable { case up, down }

        package let id = UUID()
        package var name: String
        package var direction = Direction.up
        /// A download's file on this Mac: Show in Finder's.
        package var file: URL?
        package var progress: Double = 0
        package var error: String?
        package var done = false
        package var cancelled = false

        /// Under way: neither finished, failed nor cancelled.
        package var running: Bool { !done && error == nil && !cancelled }
    }

    /// Each transfer's own Task: its Cancel cancels it alone (DB-U14).
    private var running: [UUID: Task<Void, Error>] = [:]

    package let connection: DatabaseConnection
    /// The client at `address`; made again when its origin moved.
    package private(set) var client: any StorageClient
    /// The connection at the address it was last opened at (`DatabaseOrigin`).
    @Published package private(set) var address: DatabaseConnection
    /// What can be done where its origin gave no address, beside Retry.
    @Published package private(set) var steps: [DatabaseOriginStep] = []
    private let secrets: DatabaseSecrets
    private let isStandIn: Bool
    @Published package private(set) var state = State.closed
    @Published package private(set) var buckets: [StorageBucket] = []
    /// By `bucket/prefix`.
    @Published package private(set) var listings: [String: StorageListing] = [:]
    @Published package private(set) var loading: Set<String> = []
    /// The folders whose page couldn't be read, as `listings`' keys: never
    /// kept as an empty listing, which said "Empty".
    @Published package private(set) var gaps: [String: CatalogGap] = [:]
    /// Why the bucket list couldn't be read again: the old one still shows.
    @Published package private(set) var bucketsGap: CatalogGap?
    @Published package private(set) var transfers: [Transfer] = []
    private var opening: Task<Void, Never>?
    private var openingByPerson = false

    package init(_ connection: DatabaseConnection, secrets: DatabaseSecrets, client standIn: (any StorageClient)? = nil) {
        self.connection = connection
        self.secrets = secrets
        address = connection
        isStandIn = standIn != nil
        client = standIn ?? Self.client(connection, secrets)
    }

    private static func client(_ connection: DatabaseConnection, _ secrets: DatabaseSecrets) -> any StorageClient {
        StorageClients.make(
            connection, secret: secrets.value(.password, for: connection.id), serviceAccount: secrets.value(.serviceAccount, for: connection.id))
    }

    /// Its origin's address now, and a client there when it moved: one kept
    /// open would ask whatever took the old port.
    package func locate(byPerson: Bool = false) async throws {
        guard connection.origin != nil else { return }
        let now = try await DatabaseOrigin.resolved(connection, byPerson: byPerson)
        guard now != address else { return }
        address = now
        if !isStandIn { client = Self.client(now, secrets) }
    }

    package var isOpen: Bool { state == .open }

    package static func key(_ bucket: String, _ prefix: String) -> String { "\(bucket)/\(prefix)" }

    package func open(byPerson: Bool = false) async {
        while let current = opening {
            let wasPersons = openingByPerson
            await current.value
            if opening == current { opening = nil }
            guard byPerson, !wasPersons, connection.origin != nil, case .failed = state else { return }
        }
        guard state != .open else { return }
        let task = Task {
            state = .connecting
            steps = []
            do {
                try await locate(byPerson: byPerson)
                try await client.connect()
                buckets = try await client.buckets()
                bucketsGap = nil
                state = .open
            } catch {
                steps = (error as? DatabaseOriginRefusal)?.steps ?? []
                state = .failed(DatabaseSession.said(error))
            }
        }
        opening = task
        openingByPerson = byPerson
        await task.value
        if opening == task { opening = nil }
    }

    package func close() {
        state = .closed
        buckets = []
        listings = [:]
        gaps = [:]
        bucketsGap = nil
    }

    package func listing(_ bucket: String, _ prefix: String) -> StorageListing? { listings[Self.key(bucket, prefix)] }

    /// A folder's first page — or, `more`, its next.
    package func load(_ bucket: String, _ prefix: String, more: Bool = false) async {
        let key = Self.key(bucket, prefix)
        guard !loading.contains(key), more || listings[key] == nil else { return }
        let token = more ? listings[key]?.next : nil
        if more, token == nil { return }
        loading.insert(key)
        defer { loading.remove(key) }
        do {
            let page = try await client.list(bucket: bucket, prefix: prefix, after: token)
            var listing = more ? (listings[key] ?? StorageListing()) : StorageListing()
            listing.folders += page.folders
            listing.objects += page.objects
            listing.next = page.next
            listings[key] = listing
            gaps[key] = nil
        } catch {
            // What was read stays; the page that failed is asked for again.
            gaps[key] = Self.gap(error)
        }
    }

    /// What is shown again from the server: a folder (and the buckets).
    package func refresh(_ bucket: String? = nil, _ prefix: String = "") async {
        if let bucket {
            listings = listings.filter { !$0.key.hasPrefix(Self.key(bucket, prefix)) }
            gaps = gaps.filter { !$0.key.hasPrefix(Self.key(bucket, prefix)) }
            await load(bucket, prefix)
        } else {
            listings = [:]
            gaps = [:]
            await readBuckets()
        }
    }

    /// The bucket list again; one that fails keeps the list as it was, said.
    package func readBuckets() async {
        do {
            buckets = try await client.buckets()
            bucketsGap = nil
        } catch {
            bucketsGap = Self.gap(error)
        }
    }

    private static func gap(_ error: Error) -> CatalogGap {
        CatalogGap(words: DatabaseSession.isCancelled(error) ? nil : DatabaseSession.said(error))
    }

    @Published package var lastError: String?

    private func report(_ error: Error) {
        lastError = DatabaseSession.said(error)
    }

    private func refuseIfReadOnly() -> Bool {
        guard connection.readOnly else { return false }
        lastError = "This connection only reads."
        return true
    }

    // MARK: Writing

    /// Files and folders from Finder into `bucket/prefix`, a folder's
    /// files under its name — one at a time, each with its progress.
    package func upload(_ urls: [URL], to bucket: String, prefix: String) async {
        guard !refuseIfReadOnly() else { return }
        var files: [(URL, String)] = []
        for url in urls {
            var isFolder: ObjCBool = false
            FileManager.default.fileExists(atPath: url.path, isDirectory: &isFolder)
            if isFolder.boolValue {
                // Both resolved: the walker answers /private/var for /var,
                // and a key cut at the wrong length lands in the wrong folder.
                let base = url.deletingLastPathComponent().resolvingSymlinksInPath().path
                let walker = FileManager.default.enumerator(at: url, includingPropertiesForKeys: [.isRegularFileKey], options: [.skipsHiddenFiles])
                while let file = walker?.nextObject() as? URL {
                    guard (try? file.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true else { continue }
                    let path = file.resolvingSymlinksInPath().path
                    guard path.hasPrefix(base + "/") else { continue }
                    files.append((file, prefix + String(path.dropFirst(base.count + 1))))
                }
            } else {
                files.append((url, prefix + url.lastPathComponent))
            }
        }
        for (file, key) in files {
            let transfer = Transfer(name: key)
            transfers.append(transfer)
            let id = transfer.id
            let client = self.client
            let report = reporter(id)
            await runTransfer(id) {
                try await client.upload(bucket: bucket, key: key, file: file, contentType: FilePreview.contentType(of: key), progress: report)
            }
        }
        await refresh(bucket, prefix)
        // Finished uploads go a moment later; failed and cancelled ones stay to be read.
        try? await Task.sleep(nanoseconds: 3_000_000_000)
        transfers.removeAll { $0.done && $0.direction == .up }
    }

    /// A file to this Mac, through the transfers' list (DB-U14): its
    /// progress, Cancel while it runs, Show in Finder once done. True when
    /// the whole file is there.
    @discardableResult
    package func download(_ object: StorageObject, in bucket: String, to destination: URL) async -> Bool {
        let transfer = Transfer(name: object.name, direction: .down, file: destination)
        transfers.append(transfer)
        let id = transfer.id
        let client = self.client
        let report = reporter(id)
        await runTransfer(id) {
            try await client.download(bucket: bucket, key: object.key, to: destination, progress: report)
        }
        return transfers.first { $0.id == id }?.done == true
    }

    /// Cancel: the transfer's Task, and with it its URLSession task.
    package func cancel(_ id: UUID) {
        running[id]?.cancel()
    }

    /// One transfer run as a Task of its own, its end written in the list.
    private func runTransfer(_ id: UUID, _ work: @escaping @Sendable () async throws -> Void) async {
        let task = Task { try await work() }
        running[id] = task
        defer { running[id] = nil }
        do {
            try await task.value
            update(id) {
                $0.progress = 1
                $0.done = true
            }
        } catch {
            if task.isCancelled {
                update(id) { $0.cancelled = true }
            } else {
                update(id) { $0.error = error.localizedDescription }
            }
        }
    }

    /// A transfer's progress, from URLSession's queue to the list.
    private func reporter(_ id: UUID) -> @Sendable (Double) -> Void {
        { progress in Task { @MainActor [weak self] in self?.update(id) { $0.progress = progress } } }
    }

    private func update(_ id: UUID, _ change: (inout Transfer) -> Void) {
        guard let index = transfers.firstIndex(where: { $0.id == id }) else { return }
        change(&transfers[index])
    }

    package func dismissTransfers() { transfers.removeAll { !$0.running } }

    /// One finished, failed or cancelled transfer out of the list.
    package func dismiss(_ id: UUID) { transfers.removeAll { $0.id == id && !$0.running } }

    /// An empty folder: S3 has none, so a `name/` marker stands for it.
    package func newFolder(_ name: String, in bucket: String, prefix: String) async {
        guard !refuseIfReadOnly() else { return }
        let clean = name.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        guard !clean.isEmpty else { return }
        do {
            try await client.put(bucket: bucket, key: prefix + clean + "/", data: Data(), contentType: "application/x-directory")
        } catch {
            report(error)
        }
        await refresh(bucket, prefix)
    }

    package func newBucket(_ name: String) async {
        guard !refuseIfReadOnly() else { return }
        do {
            try await client.createBucket(name.lowercased())
            await readBuckets()
        } catch {
            report(error)
        }
    }

    /// The keys a delete would take: a file's own, a folder's every one —
    /// nil, and said, when they couldn't be read: nothing is asked then.
    package func keys(for key: String, in bucket: String) async -> [String]? {
        guard key.hasSuffix("/") else { return [key] }
        do {
            return try await client.keys(bucket: bucket, prefix: key)
        } catch {
            report(error)
            return nil
        }
    }

    package func delete(_ keys: [String], in bucket: String, refreshing prefix: String) async {
        guard !refuseIfReadOnly(), !keys.isEmpty else { return }
        do {
            try await client.delete(bucket: bucket, keys: keys)
        } catch {
            report(error)
        }
        await refresh(bucket, prefix)
    }

    /// Whether a file is at `key`; nil when the store wouldn't say (a
    /// refusal, a failure) — asked as though one were.
    package func exists(_ key: String, in bucket: String) async -> Bool? {
        try? await client.exists(bucket: bucket, key: key)
    }

    /// A file copied — or, `move`, copied then its old key deleted, only
    /// once the copy is there (DB-G11). True when it was done.
    @discardableResult
    package func copy(_ key: String, in bucket: String, to newKey: String, move: Bool, refreshing prefix: String) async -> Bool {
        guard !refuseIfReadOnly(), key != newKey, !newKey.isEmpty else { return false }
        do {
            try await client.copy(bucket: bucket, key: key, toBucket: bucket, key: newKey)
            if move {
                // The copy read back before the old one goes.
                _ = try await client.head(bucket: bucket, key: newKey)
                try await client.delete(bucket: bucket, keys: [key])
            }
        } catch {
            report(error)
            await refresh(bucket, prefix)
            return false
        }
        await refresh(bucket, prefix)
        let landed = StorageCopy.folder(of: newKey)
        if landed != prefix { await refresh(bucket, landed) }
        return true
    }
}

extension DatabaseModel {
    /// A storage connection's session — one an id, made on first need.
    package func storage(_ connection: DatabaseConnection) -> StorageSession {
        if let session = storageSessions[connection.id], session.connection == connection { return session }
        let session = StorageSession(connection, secrets: secrets(for: connection.id))
        storageSessions[connection.id] = session
        return session
    }
}
