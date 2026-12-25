import AppKit
import SwiftUI

/// New Connection… and Edit Connection…: what a connection is, by its kind,
/// tried before it is saved. A password left empty while editing keeps the
/// one in the keychain.
package struct DatabaseConnectionForm: View {
    @State package var connection: DatabaseConnection
    package let isNew: Bool
    package let store: DatabaseStore
    package let done: (DatabaseConnection?) -> Void
    /// Filled in from elsewhere (a container's env): shown masked, kept
    /// only if the connection is saved — then in the keychain.
    package var suggestedPassword = ""

    @State private var password = ""
    @State private var serviceAccount = ""
    @State private var sshSecret = ""
    @State private var registryPassword = ""
    /// mTLS: a key or bundle just chosen (its text, or base64), and its
    /// passphrase — empty keeps the keychain's.
    @State private var clientKey = ""
    @State private var clientKeyName = ""
    @State private var clientPassphrase = ""
    @State private var testing = false
    @State private var tested: Result<String, Error>?
    @State private var problem: String?
    /// A pasted URL changed the kind: its port is kept, not the kind's default.
    @State private var keepPort = false
    /// What a pasted URL needed said (ClickHouse's native port).
    @State private var urlNote: String?

    /// The connection as the form opened it: a lowering already saved isn't asked again.
    private let original: DatabaseConnection

    package init(connection: DatabaseConnection, isNew: Bool, store: DatabaseStore, done: @escaping (DatabaseConnection?) -> Void, suggestedPassword: String = "") {
        self._connection = State(initialValue: connection)
        self.original = connection
        self.isNew = isNew
        self.store = store
        self.done = done
        self.suggestedPassword = suggestedPassword
    }

    private var hasSavedPassword: Bool { !isNew && store.secrets.value(.password, for: connection.id) != nil }
    private var hasSavedKey: Bool { !isNew && store.secrets.value(.serviceAccount, for: connection.id) != nil }
    private var hasSavedRegistry: Bool { !isNew && store.secrets.value(.registry, for: connection.id) != nil }
    private var hasSavedClientKey: Bool { !isNew && store.secrets.value(.clientKey, for: connection.id) != nil }
    private var hasSavedClientPassphrase: Bool { !isNew && store.secrets.value(.clientPassphrase, for: connection.id) != nil }
    private var hasSavedSSH: Bool { !isNew && store.secrets.value(.ssh, for: connection.id) != nil }

    package var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(isNew ? "New Connection" : "Edit Connection").font(.system(size: ChromeMetrics.text(15), weight: .semibold))
                .onAppear { if password.isEmpty { password = suggestedPassword } }
            Form {
                TextField("Name", text: $connection.name)
                Picker("Database", selection: $connection.kind) {
                    ForEach(DatabaseKind.allCases) { Text($0.title).tag($0) }
                }
                .onChange(of: connection.kind) { _, kind in
                    // A pasted URL's port stays: it changed the kind with it.
                    if keepPort { keepPort = false } else { connection.port = kind.defaultPort }
                    // Redis doesn't negotiate TLS: Prefer would be plain, said as Off.
                    if (kind == .redis || kind.isObservability || kind.isSearch || kind.consoleText != nil || kind == .mongodb), connection.sslMode == .prefer { connection.sslMode = .disable }
                    // DocumentDB's clusters want TLS, checked against Amazon's bundle.
                    if kind == .documentdb { connection.sslMode = .verifyFull }
                    if kind == .s3 { connection.apply(connection.provider) }
                    if kind == .gcs { connection.bigQueryAuth = .gcloud }
                    tested = nil
                }
                switch connection.kind {
                case .sqlite, .duckdb: fileFields
                case .bigquery: bigQueryFields
                case .s3: s3Fields
                case .gcs: gcsFields
                case .redis: redisFields
                case .mongodb, .documentdb: mongoFields
                case .prometheus, .loki, .tempo: observabilityFields
                case .elasticsearch, .opensearch: searchFields
                case .oracle: oracleFields
                case .kafka: kafkaFields
                case .dynamodb, .influxdb, .neo4j, .rabbitmq, .kafkaConnect, .ksqldb:
                    HTTPKindFields(connection: $connection, password: $password, hasSavedPassword: hasSavedPassword) { tested = nil }
                    // AWS's DynamoDB is signed for its own host: no tunnel.
                    if !(connection.kind == .dynamodb && DynamoItems.isAWS(connection.host)) {
                        Toggle("Through an SSH tunnel", isOn: $connection.sshEnabled)
                        if connection.sshEnabled { sshFields }
                    }
                default: serverFields
                }
                Toggle("Read-only — refuse anything that writes", isOn: $connection.readOnly)
                TextField("Group", text: $connection.group, prompt: Text(verbatim: "none — the panel lists it under this name"))
                    .accessibilityIdentifier("databaseFormGroup")
                productionField
                agentFields
            }
            .formStyle(.grouped)
            .frame(minHeight: 300)
            status
            HStack {
                Button(testing ? "Testing…" : "Test Connection", action: test).disabled(testing)
                Spacer()
                Button("Cancel") { done(nil) }.keyboardShortcut(.cancelAction)
                Button(isNew ? "Add" : "Save", action: save).keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 500)
    }

    /// Production (DB-G2), for every kind: Automatic — what its names
    /// suggest, said with why — or set by hand either way; the choice wins.
    /// Lowering one its names make production is asked once, at Save.
    @ViewBuilder private var productionField: some View {
        Picker("Production", selection: $connection.productionClass) {
            Text(verbatim: connection.automaticProductionTitle).tag(DatabaseProductionClass.automatic)
            Text(verbatim: DatabaseProductionClass.production.title).tag(DatabaseProductionClass.production)
            Text(verbatim: DatabaseProductionClass.notProduction.title).tag(DatabaseProductionClass.notProduction)
        }
        .accessibilityIdentifier("connectionProduction")
        Text(verbatim: productionNote).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier("connectionProductionNote")
    }

    /// What its class does, under the picker.
    private var productionNote: String {
        if connection.isLoweredByHand, let suggested = connection.suggestedProduction {
            return "Its \(suggested) says production; set Not production here, it isn't labelled, and destructive statements don't ask for its name."
        }
        return connection.isProduction
            ? "Labelled production, listed under Production, and asked with its name typed before what destroys."
            : "Not production: no label, and destructive statements are asked without its name."
    }

    /// What agents may do here (DB-G3), under Settings ▸ Database's switches.
    @ViewBuilder private var agentFields: some View {
        Picker("Agents", selection: $connection.agentAccess) {
            Text(verbatim: "As its class — \(DatabaseAgentAccess.standard(production: connection.isProduction).title)").tag(DatabaseAgentAccess?.none)
            ForEach(DatabaseAgentAccess.allCases) { access in Text(verbatim: access.title).tag(DatabaseAgentAccess?.some(access)) }
        }
        .accessibilityIdentifier("databaseFormAgents")
        if [.read, .ask].contains(connection.effectiveAgentAccess) {
            Toggle(isOn: $connection.agentSeesSecrets) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Agents see columns named like secrets")
                    Text(verbatim: "Off, a column named like password, token or secret is masked in an agent's rows — a guess by name: a column under another name isn't.")
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(.secondary)
                }
            }
        }
        if !Settings.shared.databaseAgentAccess {
            Text(verbatim: "Settings ▸ Database keeps agents off every connection.").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(.secondary)
        }
    }

    @ViewBuilder private var serverFields: some View {
        // A connection string pasted fills the fields; its password only the password's (DB-U5).
        TextField(
            "URL", text: Binding(get: { "" }, set: { fillServer(from: $0) }),
            prompt: Text(verbatim: "Paste postgres://, mysql://, mariadb://, clickhouse:// or jdbc:…"))
        if let urlNote {
            Text(verbatim: urlNote).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(.secondary)
        }
        TextField("Host", text: $connection.host)
        TextField(
            "Port",
            text: Binding(
                get: { connection.port.map(String.init) ?? "" },
                set: { connection.port = Int($0.filter(\.isNumber)) }))
        TextField("User", text: $connection.user)
        SecureField(hasSavedPassword ? "Password (saved — empty keeps it)" : "Password", text: $password)
        TextField(connection.kind == .clickhouse ? "Database (default)" : "Database", text: $connection.database)
        Picker("SSL", selection: $connection.sslMode) {
            ForEach(DatabaseSSLMode.allCases) { Text($0.title).tag($0) }
        }
        // A private CA's bundle, for Verify Full (DB-G10).
        if connection.sslMode == .verifyFull, DatabaseTLSFiles.kinds.contains(connection.kind) {
            HStack {
                TextField("CA bundle (optional — else the system's)", text: $connection.caFile)
                Button("Choose…") {
                    let panel = NSOpenPanel()
                    panel.canChooseFiles = true
                    panel.allowsOtherFileTypes = true
                    if panel.runModal() == .OK, let url = panel.url { connection.caFile = (url.path as NSString).abbreviatingWithTildeInPath }
                }
            }
            .accessibilityIdentifier("databaseFormCAFile")
        }
        Toggle("Through an SSH tunnel", isOn: $connection.sshEnabled)
        if connection.sshEnabled { sshFields }
    }

    /// Redis's: a URL pasted fills them all; the database is a number; TLS is
    /// on from the first byte or off — rediss:// is on.
    @ViewBuilder private var redisFields: some View {
        TextField(
            "URL", text: Binding(get: { "" }, set: { fill(from: $0) }),
            prompt: Text(verbatim: "Paste redis://user:password@host:6379/0 or rediss://…"))
        TextField("Host", text: $connection.host)
        TextField(
            "Port",
            text: Binding(
                get: { connection.port.map(String.init) ?? "" },
                set: { connection.port = Int($0.filter(\.isNumber)) }))
        TextField("Username (ACL — optional)", text: $connection.user)
        SecureField(hasSavedPassword ? "Password (saved — empty keeps it)" : "Password (optional)", text: $password)
        TextField("Database", text: $connection.database, prompt: Text(verbatim: "0"))
        Picker("TLS", selection: $connection.sslMode) {
            Text("Off").tag(DatabaseSSLMode.disable)
            Text("On — don't check the certificate").tag(DatabaseSSLMode.require)
            Text("On — verify the certificate").tag(DatabaseSSLMode.verifyFull)
        }
        .onAppear { if connection.sslMode == .prefer { connection.sslMode = .disable } }
        Toggle("Through an SSH tunnel", isOn: $connection.sshEnabled)
        if connection.sshEnabled { sshFields }
    }

    /// Prometheus's, Loki's, Tempo's: an address pasted fills them all (its
    /// path is where the API is behind a proxy); a user for Basic auth, or a
    /// token alone for Bearer; a tenant for multi-tenant Loki, Tempo, Mimir.
    @ViewBuilder private var observabilityFields: some View {
        TextField(
            "URL", text: Binding(get: { "" }, set: { fillAddress(from: $0) }),
            prompt: Text(verbatim: "Paste https://\(connection.kind.rawValue).example.com or http://localhost:\(connection.kind.defaultPort ?? 80)"))
        TextField("Host", text: $connection.host)
        TextField(
            "Port",
            text: Binding(
                get: { connection.port.map(String.init) ?? "" },
                set: { connection.port = Int($0.filter(\.isNumber)) }))
        TextField("Path", text: $connection.basePath, prompt: Text(verbatim: "/ — or where a proxy serves it, /\(connection.kind.rawValue)"))
        TextField("User (optional — Basic auth)", text: $connection.user)
        SecureField(
            hasSavedPassword
                ? "Password or token (saved — empty keeps it)" : connection.user.isEmpty ? "Token (optional — Bearer)" : "Password",
            text: $password)
        TextField("Tenant", text: $connection.database, prompt: Text(verbatim: "X-Scope-OrgID — optional, for multi-tenant servers"))
        Picker("TLS", selection: $connection.sslMode) {
            Text("Off — http").tag(DatabaseSSLMode.disable)
            Text("On — don't check the certificate").tag(DatabaseSSLMode.require)
            Text("On — verify the certificate").tag(DatabaseSSLMode.verifyFull)
        }
        .onAppear { if connection.sslMode == .prefer { connection.sslMode = .disable } }
        Toggle("Through an SSH tunnel", isOn: $connection.sshEnabled)
        if connection.sshEnabled { sshFields }
    }

    /// Elasticsearch's and OpenSearch's: an address or an Elastic Cloud ID
    /// pasted fills them; a user for Basic auth, or without one an API key
    /// (or `Bearer …`) in the password's place; OpenSearch on AWS signed by
    /// an AWS profile instead.
    @ViewBuilder private var searchFields: some View {
        TextField(
            "URL", text: Binding(get: { "" }, set: { fillSearch(from: $0) }),
            prompt: Text(verbatim: "Paste https://elastic:password@host:9200, or a Cloud ID"))
        TextField("Host", text: $connection.host)
        TextField(
            "Port",
            text: Binding(
                get: { connection.port.map(String.init) ?? "" },
                set: { connection.port = Int($0.filter(\.isNumber)) }))
        TextField("Path", text: $connection.basePath, prompt: Text(verbatim: "/ — or where a proxy serves it"))
        let profiles = connection.kind == .opensearch ? AWSProfile.names() : []
        if !profiles.isEmpty || !connection.awsProfile.isEmpty {
            Picker("Sign in with", selection: $connection.awsProfile) {
                Text("User, API key or token").tag("")
                ForEach(profiles, id: \.self) { Text(verbatim: "AWS profile: \($0) (SigV4)").tag($0) }
            }
        }
        if connection.awsProfile.isEmpty {
            TextField("User (optional — Basic auth)", text: $connection.user)
            SecureField(
                hasSavedPassword
                    ? "Password or key (saved — empty keeps it)" : connection.user.isEmpty ? "API key, or Bearer <token> (optional)" : "Password",
                text: $password)
        } else {
            TextField("Region", text: $connection.location, prompt: Text(verbatim: "from the endpoint's name, else the profile's"))
        }
        Picker("TLS", selection: $connection.sslMode) {
            Text("Off — http").tag(DatabaseSSLMode.disable)
            Text("On — don't check the certificate").tag(DatabaseSSLMode.require)
            Text("On — verify the certificate").tag(DatabaseSSLMode.verifyFull)
        }
        .onAppear { if connection.sslMode == .prefer { connection.sslMode = .disable } }
        Toggle("Through an SSH tunnel", isOn: $connection.sshEnabled)
        if connection.sshEnabled { sshFields }
    }

    /// An address or a Cloud ID, spread over the fields; its password typed
    /// in, kept only if the connection is saved — then in the keychain.
    private func fillSearch(from text: String) {
        guard let address = SearchAddress(text) else { return }
        connection.host = address.host
        connection.port = address.port
        connection.basePath = address.path
        connection.sslMode = address.tls ? .verifyFull : .disable
        if !address.user.isEmpty { connection.user = address.user }
        if let secret = address.password { password = secret }
        if connection.name.isEmpty || connection.name == connection.kind.title { connection.name = address.host }
        tested = nil
    }

    /// `https://user:token@host:port/path`, spread over the fields.
    private func fillAddress(from text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let components = URLComponents(string: text.contains("://") ? text : "http://" + text), let host = components.host, !host.isEmpty
        else { return }
        let tls = components.scheme?.lowercased() == "https"
        connection.host = host
        connection.port = components.port ?? (tls ? 443 : connection.kind.defaultPort)
        connection.basePath = components.path == "/" ? "" : components.path
        connection.sslMode = tls ? .verifyFull : .disable
        if let user = components.user, !user.isEmpty { connection.user = user.removingPercentEncoding ?? user }
        if let secret = components.password { password = secret.removingPercentEncoding ?? secret }
        if connection.name.isEmpty || connection.name == connection.kind.title { connection.name = host }
        tested = nil
    }

    /// A server's URL, spread over the fields — the kind too, among the
    /// server kinds; its password into the password field alone, which
    /// goes to the keychain on Save, never into the connection.
    private func fillServer(from text: String) {
        guard let url = ServerURL(text) else { return }
        if url.kind != connection.kind {
            let wasDefault = connection.name == connection.kind.title
            keepPort = true
            connection.kind = url.kind
            if wasDefault { connection.name = url.kind.title }
        }
        connection.host = url.host
        connection.port = url.port ?? url.kind.defaultPort
        if !url.user.isEmpty { connection.user = url.user }
        connection.database = url.database
        if let ssl = url.sslMode { connection.sslMode = ssl }
        if let secret = url.password { password = secret }
        if connection.name.isEmpty || connection.name == url.kind.title { connection.name = url.database.isEmpty ? url.host : url.database }
        urlNote = url.note
        tested = nil
    }

    /// A redis:// URL, spread over the fields; its password typed in, kept
    /// only if the connection is saved — then in the keychain.
    private func fill(from text: String) {
        guard let url = RedisURL(text) else { return }
        connection.host = url.host
        connection.port = url.port ?? 6379
        connection.user = url.user
        connection.database = url.database
        // rediss:// is TLS; a managed server's certificate is checked.
        connection.sslMode = url.tls ? .verifyFull : .disable
        if let secret = url.password { password = secret }
        if connection.name.isEmpty || connection.name == "Redis" { connection.name = url.host }
        tested = nil
    }

    /// MongoDB's and DocumentDB's: a connection string pasted fills them
    /// all; a replica set's hosts are a list, an srv name is looked up at
    /// each connect; the user is defined in the auth database; TLS is on
    /// from the first byte or off, a CA bundle of its own to verify with.
    @ViewBuilder private var mongoFields: some View {
        TextField(
            "URL", text: Binding(get: { "" }, set: { fillMongo(from: $0) }),
            prompt: Text(
                verbatim: connection.kind == .documentdb
                    ? "Paste mongodb://user:password@….docdb.amazonaws.com:27017/?tls=true&replicaSet=rs0"
                    : "Paste mongodb://user:password@host:27017/db or mongodb+srv://…"))
        Toggle("SRV name — its hosts from DNS (mongodb+srv://)", isOn: $connection.srv)
        TextField(connection.srv ? "SRV name" : "Host (a replica set's: a,b:27018,c)", text: $connection.host)
        if !connection.srv {
            TextField(
                "Port",
                text: Binding(
                    get: { connection.port.map(String.init) ?? "" },
                    set: { connection.port = Int($0.filter(\.isNumber)) }))
        }
        TextField("User (optional)", text: $connection.user)
        SecureField(hasSavedPassword ? "Password (saved — empty keeps it)" : "Password", text: $password)
        TextField("Database", text: $connection.database, prompt: Text(verbatim: "test"))
        TextField("Auth database", text: $connection.authSource, prompt: Text(verbatim: "admin — where the user is defined"))
        Picker("TLS", selection: $connection.sslMode) {
            Text("Off").tag(DatabaseSSLMode.disable)
            Text("On — don't check the certificate").tag(DatabaseSSLMode.require)
            Text("On — verify the certificate").tag(DatabaseSSLMode.verifyFull)
        }
        .onAppear { if connection.sslMode == .prefer { connection.sslMode = .disable } }
        if connection.sslMode == .verifyFull {
            HStack {
                TextField(
                    connection.kind == .documentdb ? "CA bundle (Amazon's global-bundle.pem)" : "CA bundle (optional — else the system's)",
                    text: $connection.caFile)
                Button("Choose…") {
                    let panel = NSOpenPanel()
                    panel.canChooseFiles = true
                    panel.allowsOtherFileTypes = true
                    if panel.runModal() == .OK, let url = panel.url { connection.caFile = (url.path as NSString).abbreviatingWithTildeInPath }
                }
            }
        }
        if connection.kind == .documentdb {
            Text(
                "DocumentDB: TLS with Amazon's CA bundle (truststore.pki.rds.amazonaws.com/global/global-bundle.pem). Overterm never retries a write, as DocumentDB's retryWrites=false asks. Outside its VPC, reach it through an SSH tunnel to the cluster's endpoint."
            )
            .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(.secondary)
        }
    }

    /// Kafka's: the bootstrap servers (several: `a:9092,b:9092`), SASL —
    /// PLAIN or SCRAM, its mechanism kept in `authSource` — and TLS from the
    /// first byte or off. Through a tunnel, one broker.
    @ViewBuilder private var kafkaFields: some View {
        TextField("Bootstrap servers (several: a:9092,b:9092)", text: $connection.host)
        TextField(
            "Port",
            text: Binding(
                get: { connection.port.map(String.init) ?? "" },
                set: { connection.port = Int($0.filter(\.isNumber)) }))
        Picker("Sign in", selection: $connection.authSource) {
            Text("No SASL").tag("")
            ForEach(KafkaDriver.mechanisms, id: \.self) { Text(verbatim: "SASL \($0)").tag($0) }
        }
        switch connection.kafkaMechanism {
        case "": EmptyView()
        case "OAUTHBEARER":
            TextField("Token URL", text: $connection.tokenURL, prompt: Text(verbatim: "https://login.example.com/oauth2/token"))
            TextField("Client ID", text: $connection.user)
            SecureField(hasSavedPassword ? "Client secret (saved — empty keeps it)" : "Client secret", text: $password)
            TextField("Scope (optional)", text: $connection.oauthScope)
        case "GSSAPI":
            TextField("Principal (optional — else kinit's default)", text: $connection.user, prompt: Text(verbatim: "me@EXAMPLE.COM"))
            TextField("Service name (optional — else kafka)", text: $connection.kerberosService)
        default:
            TextField("User", text: $connection.user)
            SecureField(hasSavedPassword ? "Password (saved — empty keeps it)" : "Password", text: $password)
        }
        Picker("TLS", selection: $connection.sslMode) {
            Text("Off").tag(DatabaseSSLMode.disable)
            Text("On — don't check the certificate").tag(DatabaseSSLMode.require)
            Text("On — verify the certificate").tag(DatabaseSSLMode.verifyFull)
        }
        .onAppear { if connection.sslMode == .prefer { connection.sslMode = .disable } }
        if connection.sslMode == .verifyFull {
            HStack {
                TextField("CA bundle (optional — else the system's)", text: $connection.caFile)
                Button("Choose…") {
                    let panel = NSOpenPanel()
                    panel.canChooseFiles = true
                    panel.allowsOtherFileTypes = true
                    if panel.runModal() == .OK, let url = panel.url { connection.caFile = (url.path as NSString).abbreviatingWithTildeInPath }
                }
            }
        }
        if connection.sslMode != .disable { kafkaClientCertificateFields }
        Toggle("Through an SSH tunnel (one broker)", isOn: $connection.sshEnabled)
        if connection.sshEnabled { sshFields }
        TextField("Schema Registry (optional)", text: $connection.schemaRegistry, prompt: Text(verbatim: "https://registry.example.com:8081"))
        if !connection.schemaRegistry.trimmingCharacters(in: .whitespaces).isEmpty {
            TextField("Registry user (optional — API key)", text: $connection.registryUser)
            SecureField(hasSavedRegistry ? "Registry password (saved — empty keeps it)" : "Registry password (API secret)", text: $registryPassword)
        }
        Text(
            "Reading never joins a consumer group: PEEK fetches by offset, so nobody's committed offset moves. Each partition is read from its leader, at the address the cluster advertises. With a Schema Registry, PEEK shows Avro, Protobuf and JSON Schema values as JSON — the registry is reached directly, never through the tunnel. OAUTHBEARER gets its token from the token URL with the client's ID and secret and fetches another before it ends; GSSAPI uses the Kerberos ticket kinit got on this Mac. A client certificate's key, a PKCS#12 bundle, passwords and secrets are kept in the keychain."
        )
        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(.secondary)
    }

    /// mTLS: the certificate Kafka's broker asks of its clients — a PEM
    /// chain (the file named) and its key, or a PKCS#12 bundle; the key or
    /// the bundle is read once, into the keychain, with its passphrase.
    @ViewBuilder private var kafkaClientCertificateFields: some View {
        Picker("Client certificate", selection: $connection.clientCertificate) {
            ForEach(DatabaseClientCertificate.allCases) { Text($0.title).tag($0) }
        }
        switch connection.clientCertificate {
        case .none: EmptyView()
        case .pem:
            HStack {
                TextField("Certificate (PEM)", text: $connection.clientCertificateFile)
                Button("Choose…") {
                    if let url = chooseFile() { connection.clientCertificateFile = (url.path as NSString).abbreviatingWithTildeInPath }
                }
            }
            keyChooser("Private key (PEM)")
        case .pkcs12:
            keyChooser("Bundle (.p12, .pfx)")
        }
        if connection.clientCertificate != .none {
            SecureField(
                hasSavedClientPassphrase ? "Passphrase (saved — empty keeps it)" : "Passphrase (if it has one)", text: $clientPassphrase)
        }
    }

    private func keyChooser(_ label: String) -> some View {
        HStack {
            Text(label)
            Spacer()
            Text(
                verbatim: !clientKeyName.isEmpty
                    ? "\(clientKeyName) — to the keychain on Save"
                    : hasSavedClientKey ? "In the keychain" : "None chosen"
            )
            .foregroundStyle(.secondary)
            Button("Choose…") {
                guard let url = chooseFile() else { return }
                do {
                    let data = try Data(contentsOf: url, options: .mappedIfSafe)
                    clientKey = try KafkaClientIdentity.stored(data, format: connection.clientCertificate)
                    clientKeyName = url.lastPathComponent
                    if connection.clientCertificate == .pkcs12 { connection.clientCertificateFile = url.lastPathComponent }
                    problem = nil
                } catch {
                    problem = error.localizedDescription
                }
            }
        }
    }

    private func chooseFile() -> URL? {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.allowsOtherFileTypes = true
        return panel.runModal() == .OK ? panel.url : nil
    }

    /// Oracle's: an Easy Connect string (or a JDBC URL, or SQL*Plus's
    /// `user/password@host/service`) pasted fills them; the Database field is
    /// the service name, or a SID; TLS is TCPS from the first byte or off.
    @ViewBuilder private var oracleFields: some View {
        TextField(
            "Connect", text: Binding(get: { "" }, set: { fillOracle(from: $0) }),
            prompt: Text(verbatim: "Paste host:1521/FREEPDB1, tcps://host:2484/service or user@host/service"))
        TextField("Host", text: $connection.host)
        TextField(
            "Port",
            text: Binding(
                get: { connection.port.map(String.init) ?? "" },
                set: { connection.port = Int($0.filter(\.isNumber)) }))
        TextField("User", text: $connection.user)
        SecureField(hasSavedPassword ? "Password (saved — empty keeps it)" : "Password", text: $password)
        Picker("Connect by", selection: $connection.location) {
            Text("Service name").tag("")
            Text("SID").tag(OracleDriver.sidMarker)
        }
        TextField(
            connection.location == OracleDriver.sidMarker ? "SID" : "Service name", text: $connection.database,
            prompt: Text(verbatim: connection.location == OracleDriver.sidMarker ? "ORCL, XE" : "FREEPDB1, XEPDB1, ORCLPDB1…"))
        Picker("TLS", selection: $connection.sslMode) {
            Text("Off — TCP").tag(DatabaseSSLMode.disable)
            Text("On (TCPS) — don't check the certificate").tag(DatabaseSSLMode.require)
            Text("On (TCPS) — verify the certificate").tag(DatabaseSSLMode.verifyFull)
        }
        .onAppear { if connection.sslMode == .prefer { connection.sslMode = .disable } }
        Toggle("Through an SSH tunnel", isOn: $connection.sshEnabled)
        if connection.sshEnabled { sshFields }
    }

    /// A mongodb:// or mongodb+srv:// string, spread over the fields; its
    /// password typed in, kept only if the connection is saved — then in
    /// the keychain.
    private func fillMongo(from text: String) {
        guard let url = MongoURL(text) else { return }
        connection.srv = url.srv
        if url.hosts.count == 1 {
            let (host, port) = MongoURL.split(url.hosts[0])
            connection.host = host
            connection.port = url.srv ? nil : port ?? 27017
        } else {
            connection.host = url.hosts.joined(separator: ",")
            connection.port = 27017
        }
        connection.user = url.user
        connection.database = url.database
        connection.authSource = url.authSource
        connection.sslMode = url.tls ? (url.insecure ? .require : .verifyFull) : .disable
        if !url.caFile.isEmpty { connection.caFile = url.caFile }
        if let secret = url.password { password = secret }
        if connection.name.isEmpty || connection.name == connection.kind.title {
            connection.name = MongoURL.split(url.hosts[0]).host.split(separator: ".").first.map(String.init) ?? url.hosts[0]
        }
    }

    /// An Easy Connect string, spread over the fields; its password typed
    /// in, kept only if the connection is saved — then in the keychain.
    private func fillOracle(from text: String) {
        guard let address = OracleAddress.parse(text) else { return }
        connection.host = address.host
        connection.port = address.port ?? (address.tls ? 2484 : 1521)
        if !address.service.isEmpty { connection.database = address.service }
        connection.location = address.sid ? OracleDriver.sidMarker : ""
        connection.sslMode = address.tls ? .verifyFull : .disable
        if let user = address.user, !user.isEmpty { connection.user = user }
        if let secret = address.password { password = secret }
        if connection.name.isEmpty || connection.name == connection.kind.title { connection.name = address.host }
        tested = nil
    }

    /// The bastion: Host and Port above are the database as the bastion sees it.
    @ViewBuilder private var sshFields: some View {
        TextField("SSH host (a name from ~/.ssh/config works)", text: $connection.sshHost)
        TextField(
            "SSH port",
            text: Binding(
                get: { connection.sshPort.map(String.init) ?? "" },
                set: { connection.sshPort = Int($0.filter(\.isNumber)) }))
        TextField("SSH user (optional)", text: $connection.sshUser)
        HStack {
            TextField("Private key (optional — else ~/.ssh and your agent)", text: $connection.sshKeyFile)
            Button("Choose…") {
                let panel = NSOpenPanel()
                panel.canChooseFiles = true
                panel.showsHiddenFiles = true
                panel.directoryURL = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".ssh")
                if panel.runModal() == .OK, let url = panel.url {
                    connection.sshKeyFile = (url.path as NSString).abbreviatingWithTildeInPath
                }
            }
        }
        SecureField(
            hasSavedSSH ? "SSH password or key passphrase (saved — empty keeps it)" : "SSH password or key passphrase (optional)",
            text: $sshSecret)
    }

    /// SQLite's and DuckDB's: a file — DuckDB's may be in memory instead,
    /// nothing kept when it closes.
    @ViewBuilder private var fileFields: some View {
        let inMemory = connection.kind == .duckdb && DuckDBDriver.inMemory(connection.filePath)
        if connection.kind == .duckdb {
            Toggle(
                "In memory — nothing is kept when it closes",
                isOn: Binding(get: { inMemory }, set: { connection.filePath = $0 ? DuckDBDriver.memory : "" }))
        }
        if !inMemory {
            HStack {
                TextField("File", text: $connection.filePath)
                Button("Choose…") {
                    let panel = NSOpenPanel()
                    panel.canChooseFiles = true
                    panel.allowsOtherFileTypes = true
                    if panel.runModal() == .OK, let url = panel.url { connection.filePath = url.path }
                }
            }
            if connection.kind == .duckdb {
                Text(verbatim: "A file that isn't there yet is made — unless the connection is read-only.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
    }

    // MARK: Storage

    @ViewBuilder private var s3Fields: some View {
        Picker("Provider", selection: $connection.provider) {
            ForEach(StorageProvider.allCases) { Text($0.title).tag($0) }
        }
        .onChange(of: connection.provider) { _, provider in connection.apply(provider) }
        TextField("Region", text: $connection.location)
            .onChange(of: connection.location) { _, region in
                // A region names the endpoint for these.
                if [.aws, .digitalocean, .backblaze, .wasabi].contains(connection.provider) {
                    connection.host = connection.provider.endpoint(region: region)
                }
            }
        TextField(connection.provider == .r2 ? "Endpoint (your account's id in place of ACCOUNT_ID)" : "Endpoint", text: $connection.host)
        TextField(
            "Port (optional)",
            text: Binding(
                get: { connection.port.map(String.init) ?? "" },
                set: { connection.port = Int($0.filter(\.isNumber)) }))
        Toggle(
            "HTTPS",
            isOn: Binding(get: { connection.sslMode != .disable }, set: { connection.sslMode = $0 ? .require : .disable }))
        Toggle("Bucket name in the path (path-style — MinIO and most self-hosted)", isOn: $connection.pathStyle)
        let profiles = AWSProfile.names()
        if !profiles.isEmpty {
            Picker("Credentials", selection: $connection.awsProfile) {
                Text("Access key").tag("")
                ForEach(profiles, id: \.self) { Text(verbatim: "AWS profile: \($0)").tag($0) }
            }
        }
        if connection.awsProfile.isEmpty {
            TextField("Access key ID", text: $connection.user)
            SecureField(hasSavedPassword ? "Secret access key (saved — empty keeps it)" : "Secret access key", text: $password)
        }
        TextField("Bucket (optional — when the key may list only it)", text: $connection.database)
    }

    @ViewBuilder private var gcsFields: some View {
        TextField("Project", text: $connection.project)
        TextField("Bucket (optional)", text: $connection.database)
        TextField("Location for new buckets (optional — US, EU, europe-west1…)", text: $connection.location)
        googleSignIn
    }

    @ViewBuilder private var bigQueryFields: some View {
        TextField("Project", text: $connection.project)
        TextField("Default dataset (optional)", text: $connection.database)
        TextField("Location (optional — US, EU, europe-west1…)", text: $connection.location)
        googleSignIn
    }

    /// A service account's key, or gcloud on this Mac — BigQuery's and GCS's.
    @ViewBuilder private var googleSignIn: some View {
        Picker("Sign in with", selection: $connection.bigQueryAuth) {
            ForEach(BigQueryAuth.allCases) { Text($0.title).tag($0) }
        }
        if connection.bigQueryAuth == .serviceAccount {
            HStack {
                Text(serviceAccount.isEmpty ? (hasSavedKey ? "Key saved in the keychain" : "No key yet") : "Key read — saved on Save")
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Choose JSON Key…") {
                    let panel = NSOpenPanel()
                    panel.allowedContentTypes = [.json]
                    if panel.runModal() == .OK, let url = panel.url, let text = try? String(contentsOf: url, encoding: .utf8) {
                        serviceAccount = text
                        if connection.project.isEmpty,
                            let json = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any],
                            let project = json["project_id"] as? String
                        {
                            connection.project = project
                        }
                    }
                }
            }
        } else {
            Text("Whoever `gcloud auth login` signed in on this Mac.").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(.secondary)
        }
    }

    @ViewBuilder private var status: some View {
        if let problem {
            Text(verbatim: problem).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(.red)
        } else if let tested {
            switch tested {
            case .success(let text): Label(text, systemImage: "checkmark.circle.fill").foregroundStyle(.green).font(.system(size: ChromeMetrics.text(12)))
            case .failure(let error):
                Label(error.localizedDescription, systemImage: "xmark.octagon.fill").foregroundStyle(.red).font(.system(size: ChromeMetrics.text(12)))
                    .lineLimit(4).textSelection(.enabled)
            }
        }
    }

    /// The secret as it would be saved: what was typed, else the keychain's.
    private var effectivePassword: String? { password.isEmpty ? store.secrets.value(.password, for: connection.id) : password }
    private var effectiveKey: String? { serviceAccount.isEmpty ? store.secrets.value(.serviceAccount, for: connection.id) : serviceAccount }
    private var effectiveSSH: String? { sshSecret.isEmpty ? store.secrets.value(.ssh, for: connection.id) : sshSecret }
    /// The secrets beyond those three, as they would be saved.
    private var effectiveOthers: [DatabaseSecretKind: String] {
        var out = DatabaseSession.otherSecrets(connection, store.secrets)
        if !registryPassword.isEmpty { out[.registry] = registryPassword }
        out.merge(kafkaCertificateSecrets) { _, typed in typed }
        return out
    }

    /// The client certificate's secrets as Save writes them: what was
    /// chosen or typed; a connection that presents none has them removed.
    private var kafkaCertificateSecrets: [DatabaseSecretKind: String] {
        guard connection.kind == .kafka else { return [:] }
        guard connection.clientCertificate != .none else { return [.clientKey: "", .clientPassphrase: ""] }
        var out: [DatabaseSecretKind: String] = [:]
        if !clientKey.isEmpty { out[.clientKey] = clientKey }
        if !clientPassphrase.isEmpty { out[.clientPassphrase] = clientPassphrase }
        return out
    }

    private func test() {
        if let problem = connection.problem {
            self.problem = problem
            return
        }
        problem = nil
        testing = true
        tested = nil
        let connection = self.connection
        let password = effectivePassword
        let key = effectiveKey
        let ssh = effectiveSSH
        let others = effectiveOthers
        Task { @MainActor in
            do {
                let started = Date()
                if connection.kind.isStorage {
                    let client = StorageClients.make(connection, secret: password, serviceAccount: key)
                    try await client.connect()
                    let buckets = (try? await client.buckets())?.count ?? 0
                    tested = .success("Connected in \(Int(Date().timeIntervalSince(started) * 1000)) ms — \(buckets) bucket\(buckets == 1 ? "" : "s")")
                } else {
                    let (driver, tunnel) = try await DatabaseDrivers.open(
                        connection, password: password, serviceAccount: key, sshSecret: ssh, secrets: others)
                    defer { tunnel?.close() }
                    do {
                        try await driver.connect()
                    } catch {
                        await driver.close()
                        throw error
                    }
                    let schemas = (try? await driver.schemas())?.count ?? 0
                    var registry = ""
                    if let kafka = driver as? KafkaDriver, let client = kafka.registry {
                        do {
                            let subjects = try await client.subjects()
                            registry = " — Schema Registry: \(subjects) subject\(subjects == 1 ? "" : "s")"
                        } catch {
                            registry = " — Schema Registry: \((error as? KafkaDecodeFailure)?.message ?? error.localizedDescription)"
                        }
                    }
                    await driver.close()
                    let through = tunnel == nil ? "" : " through \(connection.sshHost)"
                    let noun =
                        connection.kind.isRedis || connection.kind.isMongo || connection.kind == .influxdb || connection.kind == .neo4j
                        ? "database"
                        : connection.kind == .dynamodb
                            ? "region"
                            : connection.kind == .rabbitmq
                                ? "vhost" : connection.kind.isObservability || connection.kind.isSearch || connection.kind == .kafkaConnect || connection.kind == .ksqldb ? "folder" : "schema"
                    tested = .success(
                        "Connected\(through) in \(Int(Date().timeIntervalSince(started) * 1000)) ms — \(schemas) \(noun)\(schemas == 1 ? "" : "s")\(registry)")
                }
            } catch {
                tested = .failure(
                    ExplainedError(
                        message: DatabaseSession.explain(
                            error, passwordGiven: password != nil, readProblem: store.secrets.readProblem(.password, for: connection.id))))
            }
            testing = false
        }
    }

    private func save() {
        if let problem = connection.problem {
            self.problem = problem
            return
        }
        // Lowered from what its names say: asked once, over this sheet.
        if let question = DatabaseProduction.loweringQuestion(connection, saved: isNew ? nil : original) {
            Task {
                let answer: String?
                if let lowerOverride = Self.lowerOverride { answer = lowerOverride(question) } else { answer = await question.ask(on: NSApp.keyWindow) }
                if answer != nil { commit() }
            }
            return
        }
        commit()
    }

    /// Set by the E2E runner: answers the lowering question instead of the
    /// sheet — nil for Cancel.
    @MainActor package static var lowerOverride: ((WriteConfirmation) -> String?)?

    private func commit() {
        do {
            try store.save(
                connection, password: password.isEmpty ? nil : password, serviceAccount: serviceAccount.isEmpty ? nil : serviceAccount,
                sshSecret: sshSecret.isEmpty ? nil : sshSecret,
                secrets: (registryPassword.isEmpty ? [:] : [.registry: registryPassword]).merging(kafkaCertificateSecrets) { _, new in new })
            done(connection)
        } catch {
            problem = error.localizedDescription
        }
    }
}

/// A failure said in Overterm's words (DatabaseSession.explain).
package struct ExplainedError: LocalizedError {
    package let message: String
    package var errorDescription: String? { message }
}
