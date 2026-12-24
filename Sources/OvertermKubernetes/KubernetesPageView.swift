import SwiftUI

/// The Kubernetes page (⌥⌘J): over the body like Docker's, in its turn.
/// The contexts, the namespace and the sections down the left — the one
/// showing open on its kinds — the kind's list in the middle as the server
/// formats it, how the context's proxy stands along the bottom. On a
/// production context a red band runs across the top of everything on the
/// page. Single letters act while the list has the keyboard
/// (`KubernetesKey`; `?` lists them); `n` and `c` pick a namespace or a
/// context over the page (`KubePicker`), `:` names a kind (`KubeCommandBar`).
/// Its writes (stage 2a) are verbs like any other — only on a writable
/// context, each through the page's guard path; production's each asked
/// in red.
package struct KubernetesPageView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var model: KubernetesModel
    @ObservedObject package var theme: ChromeTheme

    /// The filter field's focus. The list's is the window's to give
    /// (`giveListTheKeyboard`, `focusPageList`): a `FocusState` no view is
    /// bound to takes the keyboard from the table and leaves it with the window.
    package enum Focus: Hashable { case filter, kinds }
    @FocusState private var focus: Focus?
    /// The sidebar's row under the pointer: its star shows.
    @State private var hoveredKind: String?

    package init(page: KubernetesPageModel, model: KubernetesModel, theme: ChromeTheme) {
        self._page = ObservedObject(wrappedValue: page)
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    /// Production's colour: the band, the context's dot, its card's edge.
    package static let production = ProductionColor.color

    package var body: some View {
        VStack(spacing: 0) {
            if let band = page.band, model.enabled {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.octagon.fill")
                    Text(verbatim: band).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 0)
                }
                .font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                .foregroundStyle(.white)
                .padding(.horizontal, 16)
                .frame(height: 28)
                .background(Self.production)
                .accessibilityIdentifier("kubernetes.productionBand")
            }
            HStack(spacing: 0) {
                sidebar.frame(width: 230).background(theme.strip)
                Rectangle().fill(theme.border).frame(width: 1)
                main
            }
        }
        .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
        .overlay { if page.cheatSheet { KubeKeySheetView(page: page, theme: theme) } }
        .overlay(alignment: .top) {
            if page.picker != nil { KubePickerView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.command != nil { KubeCommandBarView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.forwardDraft != nil { KubeForwardSheetView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.scaleDraft != nil { KubeScaleSheetView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.resizeDraft != nil { KubeResizeSheetView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.namespaceDraft != nil { KubeNamespaceSheetView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.contextSettingsDraft != nil { KubeContextSettingsSheetView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.myAccess != nil { KubeMyAccessView(page: page, theme: theme).padding(.top, 70) }
        }
        .overlay(alignment: .top) {
            if page.namespaceCompare != nil { KubeNamespaceCompareView(page: page, theme: theme).padding(.top, 70) }
        }
        .onChange(of: page.focusFilter) { _, _ in focus = .filter }
        // A table with no columns refuses the keyboard: given it while the
        // pods are asked for (the page opened, a namespace or a context
        // picked), the window keeps it. Once the server's columns come the
        // list takes it — if nothing else has it.
        .onChange(of: model.rows.columns.isEmpty) { _, empty in
            guard !empty, focus != .filter, page.picker == nil, page.command == nil, page.scaleDraft == nil, page.namespaceDraft == nil,
                page.forwardDraft == nil, page.resizeDraft == nil, page.contextSettingsDraft == nil, page.myAccess == nil, page.namespaceCompare == nil
            else { return }
            DispatchQueue.main.async { page.offerListTheKeyboard() }
        }
    }

    // MARK: The left

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 2) {
            if model.enabled, !model.contexts.contexts.isEmpty {
                caption("Contexts")
                contextList
                caption("Resources").padding(.top, 10)
                kindFilterField
                ScrollView {
                    VStack(alignment: .leading, spacing: 1) {
                        if let found = page.foundKinds {
                            foundRows(found)
                        } else {
                            favoriteRows
                            // GitOps where Argo CD or Flux is served, or the rows showed Argo CD's marks (gitops.md 2.1, 14.2.1).
                            ForEach(KubeSection.allCases.filter { $0 != .gitops || page.gitOpsListed }) { section in
                                sectionRow(section)
                            }
                        }
                    }
                }
            }
            Spacer(minLength: 8)
            if model.enabled, let context = model.selected { contextCard(context) }
        }
        .padding(12)
    }

    /// Pinned first, then by class, each group headed when there is more
    /// than one (`KubeContextGroups`); hidden ones counted at the foot, a
    /// press away. Up to 320 pt before it scrolls: grouped, the list is
    /// read more than it is scrolled.
    private var contextList: some View {
        let listing = page.contextListing
        return VStack(alignment: .leading, spacing: 1) {
            ScrollView {
                VStack(alignment: .leading, spacing: 1) {
                    ForEach(listing.groups) { group in
                        if listing.headed {
                            Text(verbatim: group.heading.title)
                                .font(.system(size: ChromeMetrics.text(10), weight: .medium))
                                .foregroundStyle(theme.text3)
                                .padding(.leading, 10)
                                .padding(.top, group.id == listing.groups.first?.id ? 0 : 6)
                                .padding(.bottom, 1)
                                .accessibilityIdentifier("kubernetes.contextGroup.\(group.id)")
                        }
                        ForEach(group.contexts) { context in contextRow(context) }
                    }
                }
            }
            .frame(maxHeight: 320)
            .fixedSize(horizontal: false, vertical: true)
            if !listing.hidden.isEmpty {
                Button {
                    page.showHiddenContexts.toggle()
                } label: {
                    Text(verbatim: page.showHiddenContexts ? "Hide \(listing.hidden.count) Hidden" : "Show \(listing.hidden.count) Hidden")
                        .font(.system(size: ChromeMetrics.text(10.5)))
                        .foregroundStyle(theme.text3)
                        .padding(.horizontal, 10)
                        .frame(height: 20)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Contexts hidden from this list (their menu's Hide Context; kubernetes.contexts' hidden)")
                .accessibilityIdentifier("kubernetes.contexts.hidden")
            }
        }
    }

    private func sectionRow(_ section: KubeSection) -> some View {
        let shown = page.section == section
        let open = page.isOpen(section)
        let kinds = model.catalog.kinds(in: section)
        return VStack(alignment: .leading, spacing: 1) {
            Button {
                page.showSection(section)
                page.giveListTheKeyboard()
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: section.symbol).frame(width: 18)
                    // One gap after the name, not a spacer's two: "Custom Resources" is whole beside a three-digit count.
                    Text(section.title).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                    HStack(spacing: 6) {
                        if section == .helm {
                            KubeHelmCount(helm: page.helm, theme: theme)
                        } else if section == .overview {
                            KubeOverviewCount(session: page.clusterOverview)
                        } else if section == .gitops {
                            // No count: one would live only while the section shows.
                            EmptyView()
                        } else if !section.listsKinds {
                            KubeForwardsCount(forwards: page.forwards, theme: theme)
                        } else if !model.catalog.isEmpty {
                            Text(verbatim: "\(kinds.count)").foregroundStyle(theme.text3).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                        }
                        Text(verbatim: section.key).foregroundStyle(theme.text3).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                    }
                }
                .font(.system(size: ChromeMetrics.text(12.5)))
                .foregroundStyle(shown ? theme.text : theme.text2)
                // Before the symbol, the chevron's place: after the name it cut "Custom Resources" short.
                .padding(.leading, 16)
                .padding(.trailing, 10)
                .frame(height: 28)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("kubernetes.section.\(section.rawValue)")
            .overlay(alignment: .leading) {
                if section.listsKinds {
                    Button {
                        page.toggleSection(section)
                    } label: {
                        Image(systemName: open ? "chevron.down" : "chevron.right")
                            .font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                            .foregroundStyle(theme.text3)
                            .frame(width: 16, height: 28)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(open ? "Fold \(section.title)" : "Unfold \(section.title), staying where you are" as String)
                    .accessibilityLabel(open ? "Fold \(section.title)" : "Unfold \(section.title)" as String)
                    .accessibilityIdentifier("kubernetes.section.\(section.rawValue).fold")
                }
            }
            if open, section.listsKinds {
                ForEach(Array(kinds.enumerated()), id: \.element.fullName) { offset, kind in
                    // Custom resources by API group, each named once.
                    if section == .custom, offset == 0 || kinds[offset - 1].group != kind.group {
                        Text(verbatim: kind.group).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).padding(.leading, 42).padding(.top, 4)
                    }
                    kindRow(kind)
                }
                if kinds.isEmpty {
                    Text(verbatim: model.catalog.isEmpty ? (model.discoveryProblem ?? "Reading what the cluster serves…") : "None here.")
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).padding(.leading, 42).padding(.vertical, 4)
                }
            }
        }
    }

    /// Every kind by its title, full name or short name: ↩ shows the first, Esc empties it.
    private var kindFilterField: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass").foregroundStyle(theme.text3)
            TextField("Find a kind", text: $page.kindFilter)
                .textFieldStyle(.plain)
                .focused($focus, equals: .kinds)
                .onSubmit { page.submitKindFilter() }
                .onExitCommand {
                    page.kindFilter = ""
                    page.giveListTheKeyboard()
                }
                .accessibilityIdentifier("kubernetes.kindFilter")
            if !page.kindFilter.isEmpty {
                Button {
                    page.kindFilter = ""
                } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(theme.text3)
                }
                .buttonStyle(.plain)
                .help("Clear")
                .accessibilityLabel("Clear the kinds' filter")
            }
        }
        .font(.system(size: ChromeMetrics.text(12)))
        .padding(.horizontal, 8)
        .frame(height: 26)
        .background(RoundedRectangle(cornerRadius: 7).fill(theme.selected.opacity(0.5)))
        .padding(.bottom, 4)
    }

    @ViewBuilder
    private func foundRows(_ found: [KubeResourceKind]) -> some View {
        if found.isEmpty {
            Text(verbatim: "No kind matches \"\(page.kindFilter)\".")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).padding(.horizontal, 10).padding(.vertical, 4)
        }
        ForEach(found, id: \.fullName) { kind in
            kindRow(kind, indent: 10, beside: kind.group.isEmpty ? "core" : kind.group, from: "found")
        }
    }

    @ViewBuilder
    private var favoriteRows: some View {
        let favorites = page.favoriteKinds
        if !favorites.isEmpty {
            HStack(spacing: 8) {
                Image(systemName: "star").frame(width: 18)
                Text("Favourites")
            }
            .font(.system(size: ChromeMetrics.text(12.5)))
            .foregroundStyle(theme.text2)
            .padding(.leading, 16)
            .frame(height: 28)
            ForEach(favorites, id: \.fullName) { kind in kindRow(kind, from: "favorite") }
        }
    }

    /// `beside`: what tells a found kind from another of its name. `from`:
    /// the list the row is in, as a kind may be in two at once.
    private func kindRow(_ kind: KubeResourceKind, indent: CGFloat = 42, beside: String? = nil, from list: String = "kind") -> some View {
        let shown = model.kind.fullName == kind.fullName && page.showsSection
        let favorite = page.isFavorite(kind)
        let row = "\(list).\(kind.fullName)"
        let title = KubeKindCatalog.title(of: kind)
        return Button {
            page.kindFilter = ""
            page.showKind(kind)
            page.giveListTheKeyboard()
        } label: {
            HStack(spacing: 6) {
                Text(verbatim: title).lineLimit(1).truncationMode(.middle).layoutPriority(1)
                if let beside {
                    Text(verbatim: beside).foregroundStyle(theme.text3).font(.system(size: ChromeMetrics.text(10.5))).lineLimit(1).truncationMode(.middle)
                }
                Spacer(minLength: 4)
                if shown, model.listState == .live {
                    Text(verbatim: "\(model.rows.count)").foregroundStyle(theme.text3).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                }
            }
            .font(.system(size: ChromeMetrics.text(12)))
            .foregroundStyle(shown ? theme.text : theme.text2)
            .padding(.leading, indent)
            .padding(.trailing, 28)
            .frame(height: 24)
            .background(RoundedRectangle(cornerRadius: 7).fill(shown ? theme.selected : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("\(kind.fullName) · \(kind.groupVersion)\(kind.shortNames.isEmpty ? "" : " · :" + kind.shortNames.joined(separator: ", :"))" as String)
        .accessibilityIdentifier("kubernetes.\(row)")
        .overlay(alignment: .trailing) {
            // Always there for VoiceOver; drawn for a favourite, or under the pointer.
            Button {
                page.setFavorite(kind, !favorite)
            } label: {
                Image(systemName: favorite ? "star.fill" : "star")
                    .font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(theme.text3)
                    .opacity(favorite || hoveredKind == row ? 1 : 0)
                    .frame(width: 24, height: 24)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(favorite ? "Remove from Favourites" : "Add to Favourites")
            .accessibilityLabel(favorite ? "Remove \(title) from Favourites" : "Add \(title) to Favourites" as String)
            .accessibilityIdentifier("kubernetes.\(row).star")
        }
        .onHover { inside in
            if inside { hoveredKind = row } else if hoveredKind == row { hoveredKind = nil }
        }
        .contextMenu {
            Button(favorite ? "Remove from Favourites" : "Add to Favourites") { page.setFavorite(kind, !favorite) }
        }
    }

    private func caption(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3).padding(.horizontal, 10)
            .padding(.bottom, 2)
    }

    private func classWord(_ context: KubeContext) -> String {
        switch context.contextClass {
        case .production: "Production"
        case .remote: "Remote"
        case .local: "Local"
        }
    }

    private func classColor(_ context: KubeContext) -> Color {
        switch context.contextClass {
        case .production: Self.production
        case .remote: TabStatusStyle.waiting
        case .local: TabStatusStyle.done
        }
    }

    private func contextRow(_ context: KubeContext) -> some View {
        let picked = model.selectedName == context.name
        let hidden = context.settings.hidden == true
        return Button {
            model.select(context.name)
            page.giveListTheKeyboard()
        } label: {
            HStack(spacing: 8) {
                DockerStatusDot(kind: .idle, color: classColor(context), label: classWord(context))
                Text(verbatim: context.displayName).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 4)
                if hidden {
                    Text("hidden").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                }
                if context.name == model.contexts.current {
                    Text("current").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                }
            }
            .font(.system(size: ChromeMetrics.text(12)))
            .foregroundStyle(picked ? theme.text : hidden ? theme.text3 : theme.text2)
            .padding(.horizontal, 10)
            .frame(height: 26)
            .background(RoundedRectangle(cornerRadius: 7).fill(picked ? theme.selected : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("\(context.name) — \(context.contextClass.title)\(context.isWritable ? "" : ", read-only")" as String)
        .contextMenu {
            Button("Terminal in This Context") { page.openTerminal(in: context) }
            Button("Context Settings…") { page.openContextSettings(context) }
            Button(page.isPinned(context.name) ? "Unpin Context" : "Pin Context") { page.setPinned(context.name, !page.isPinned(context.name)) }
            Button(hidden ? "Show Context in List" : "Hide Context") { page.setHidden(context.name, !hidden) }
            Button("My Access…") { page.openMyAccess(context) }
        }
        .accessibilityIdentifier("kubernetes.context.\(context.name)")
    }

    /// Beside the filter: the namespaces shown — `All namespaces`, one,
    /// or `acme-api +2` — opening the picker (`n`), where several are ticked.
    private var namespaceChip: some View {
        let note = [page.scopeNote, model.namespacesRefused].compactMap { $0 }.joined(separator: " ")
        return Button {
            page.openPicker(.namespace)
        } label: {
            HStack(spacing: 5) {
                Image(systemName: "square.dashed").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                Text(verbatim: page.scopeLabel).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                if page.scopeNote != nil {
                    Image(systemName: "exclamationmark.circle").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                }
                Image(systemName: "chevron.down").font(.system(size: ChromeMetrics.text(8), weight: .semibold)).foregroundStyle(theme.text3)
            }
            .padding(.horizontal, 8)
            .frame(maxWidth: 200, minHeight: 26, maxHeight: 26)
            .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .fixedSize()
        .disabled(model.selected == nil || !model.kind.namespaced)
        .help("Namespaces (\(KubernetesKey.namespace.key)) — tick several; 0 is all of them" as String + (note.isEmpty ? "" : ". " + note))
        .accessibilityIdentifier("kubernetes.namespaceChip")
    }

    /// The context: its class, how it signs in, its server, whether it can be written to.
    private func contextCard(_ context: KubeContext) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                DockerStatusDot(kind: .idle, color: classColor(context), label: classWord(context))
                Text(verbatim: page.classLabel ?? "").font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text)
            }
            Text(verbatim: context.name).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2).lineLimit(2)
                .truncationMode(.middle).textSelection(.enabled)
            Text(verbatim: [context.auth.map { "\($0)" }, context.server].compactMap { $0 }.joined(separator: " · "))
                .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(2).truncationMode(.middle)
            // The user's own kubectl, pinned to this context: not read-only.
            Button {
                page.openTerminal()
            } label: {
                Label("Terminal in This Context", systemImage: "helm").font(.system(size: ChromeMetrics.text(11)))
            }
            .buttonStyle(.link)
            .foregroundStyle(context.isProduction ? Self.production : theme.accentText)
            .padding(.top, 4)
            .help("A tab whose plain kubectl, helm or k9s goes to \(context.name) — with your own rights. Your current context is unchanged." as String)
            .accessibilityIdentifier("kubernetes.terminal")
            // Its settings, in one place: written to settings.json.
            Button {
                page.openContextSettings(context)
            } label: {
                Label("Context Settings…", systemImage: "gearshape").font(.system(size: ChromeMetrics.text(11)))
            }
            .buttonStyle(.link)
            .foregroundStyle(theme.accentText)
            .help("Its class, writes, usage's source, the node shell, the default namespace and what agents may do — saved to settings.json.")
            .accessibilityIdentifier("kubernetes.contextSettings.open")
            // What this user may do here, and who holds which role (K8S-G7).
            Button {
                page.openMyAccess(context)
            } label: {
                Label("My Access…", systemImage: "person.badge.key").font(.system(size: ChromeMetrics.text(11)))
            }
            .buttonStyle(.link)
            .foregroundStyle(theme.accentText)
            .help("What you may do here, kind by kind in the namespaces shown, and who holds which role — read from the cluster's RBAC.")
            .accessibilityIdentifier("kubernetes.myAccess.open")
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.rowHover.opacity(0.6)))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(context.isProduction ? Self.production : .clear, lineWidth: 1.5))
        .accessibilityIdentifier("kubernetes.contextCard")
    }

    // MARK: The middle

    private var main: some View {
        VStack(spacing: 0) {
            if !model.enabled {
                empty(
                    "Kubernetes is off", "Settings ▸ Kubernetes turns it on. Nothing reads a kubeconfig or reaches a cluster while it is off.",
                    button: "Kubernetes Settings…", id: "kubernetes.off"
                ) { page.actions?.settings("kubernetes.enabled") }
            } else if !model.contextsRead {
                VStack { ProgressView().controlSize(.small) }.frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if model.contexts.contexts.isEmpty {
                empty("No kubeconfig", noKubeconfigDetail, button: "Kubernetes Settings…", id: "kubernetes.noKubeconfig") { page.actions?.settings("kubernetes.kubeconfigs") }
            } else {
                header
                metricsNoteBar
                Rectangle().fill(theme.border).frame(height: 1)
                content
                Rectangle().fill(theme.border).frame(height: 1)
                contextBar
            }
        }
    }

    private var noKubeconfigDetail: String {
        var lines =
            AppEnvironment.guardsKubeconfig
            ? ["This run reads no kubeconfig of yours: only OVERTERM_KUBECONFIG's, and it names none."]
            : ["No context in KUBECONFIG's files (else ~/.kube/config), or in Settings ▸ Kubernetes ▸ More kubeconfig files."]
        lines += model.contexts.problems
        return lines.joined(separator: "\n")
    }

    /// Why the list's usage columns say nothing (no metrics-server, a
    /// refusal, shares that need Prometheus): a row of its own under the
    /// header, the page's width — in the header, beside the toolbar, a
    /// 1400-point window cut the sentence before its point ("turn
    /// Prometheus on…").
    @ViewBuilder private var metricsNoteBar: some View {
        if let note = page.metricsNote {
            HStack(spacing: 10) {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(2).truncationMode(.tail)
                    .fixedSize(horizontal: false, vertical: true).help(note)
                    .accessibilityIdentifier("kubernetes.metricsNote")
                if page.metricsNoteIsRefusal {
                    // After an RBAC grant (no new credentials): asked again.
                    Button("Try Again") { model.retry() }.buttonStyle(.plain).foregroundStyle(theme.accentText).font(.system(size: ChromeMetrics.text(11)))
                        .help("Ask metrics-server again: access may have been granted since")
                        .accessibilityIdentifier("kubernetes.metricsNote.retry")
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 8)
        }
    }

    private var header: some View {
        HStack(spacing: 10) {
            Text(verbatim: page.title).font(.system(size: ChromeMetrics.text(20), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1).fixedSize()
                .accessibilityIdentifier("kubernetes.title")
            if page.allPinnedShows {
                KubeAllPinnedCount(page: page, read: page.allPinnedRead, theme: theme)
            } else if page.showsSection, model.listState == .live || model.rows.count > 0 {
                Text(verbatim: "\(model.rows.count) · \(model.kind.namespaced ? page.scopeLabel : "cluster-wide")")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    .accessibilityIdentifier("kubernetes.counts")
                let failing = page.wrongCount
                let only = page.filter == KubernetesPageModel.failingFilter
                if failing > 0 || only {
                    Button {
                        page.showFailing()
                    } label: {
                        Text(verbatim: "\(failing) \(page.isPods ? "failing" : "not ready")")
                            .font(.system(size: ChromeMetrics.text(11.5), weight: .medium)).foregroundStyle(TabStatusStyle.failed).lineLimit(1).fixedSize()
                            .padding(.horizontal, 8).padding(.vertical, 2)
                            .background(Capsule().fill(TabStatusStyle.failed.opacity(only ? 0.28 : 0.14)))
                            .contentShape(Capsule())
                    }
                    .buttonStyle(.plain)
                    .help(only ? "Show every row again" : "Show only these (\(KubernetesPageModel.failingFilter))")
                    .accessibilityIdentifier("kubernetes.failing")
                }
            }
            if page.detail == nil, let problem = page.commandProblem {
                // Two lines before it is cut: a refusal's reason is the point of it.
                Text(verbatim: problem).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(TabStatusStyle.failed).lineLimit(2).truncationMode(.tail)
                    .fixedSize(horizontal: false, vertical: true).help(problem).accessibilityIdentifier("kubernetes.commandProblem")
            } else if page.detail == nil, let status = page.writeStatus {
                Text(verbatim: status.text).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(status.isFailure ? TabStatusStyle.failed : theme.text2)
                    .lineLimit(1).truncationMode(.tail).help(status.text).accessibilityIdentifier("kubernetes.writeStatus")
            } else if page.detail == nil, let status = page.compareStatus {
                // Compare with… from a row's menu, no detail open: said here.
                Text(verbatim: status.text).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .lineLimit(1).truncationMode(.tail).help(status.text).accessibilityIdentifier("kubernetes.compareStatus")
            }
            Spacer(minLength: 12)
            if page.allPinnedOffered {
                Toggle("All Pinned", isOn: $page.allPinned).toggleStyle(.checkbox).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).fixedSize()
                    .help("This kind in every pinned context at once, a Context column first — read-only; ↩ shows a row in its context")
                    .accessibilityIdentifier("kubernetes.allPinned.toggle")
            }
            Toggle("Wide", isOn: $page.wide).toggleStyle(.checkbox).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).fixedSize()
                .help("What kubectl get -o wide adds (\(KubernetesKey.wide.key))" as String)
            namespaceChip
            HStack(spacing: 4) {
                filterMenu
                TextField(page.section == .gitops ? "Filter  is: kind: tool: repo:  /" : "Filter  /", text: $page.filter)
                    .textFieldStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .focused($focus, equals: .filter)
                    .onSubmit {
                        page.submitFilter()
                    }
                    .onExitCommand {
                        page.filter = ""
                        page.giveListTheKeyboard()
                    }
                    .accessibilityIdentifier("kubernetes.filter")
                if !page.filter.isEmpty {
                    Button {
                        page.clearFilter()
                    } label: {
                        Image(systemName: "xmark.circle.fill").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    }
                    .buttonStyle(.plain).help("Clear the filter").accessibilityLabel("Clear the filter")
                    .accessibilityIdentifier("kubernetes.filter.clear")
                }
            }
            .padding(.horizontal, 8)
            .frame(width: 240, height: 26)
            .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
            .help(ResourceFilterWord.tooltip(page.filterWords, example: ResourceKeys.filterExample(KubernetesKey.filter.title)))
            KubeSavedFilterMenu(page: page, theme: theme)
            KubeNewMenu(page: page, theme: theme)
            Button {
                page.copyKubectl()
            } label: {
                Image(systemName: "terminal").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            .buttonStyle(.plain)
            .help("Copy as kubectl (\(KubernetesKey.copyKubectl.key)) — \(page.listKubectl ?? "")" as String)
            .accessibilityIdentifier("kubernetes.copyKubectl")
            Button {
                page.exportCSV()
            } label: {
                Image(systemName: "square.and.arrow.up").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            .buttonStyle(.plain)
            .disabled(!page.canExport)
            .help("Export the list as CSV — its columns and the rows the filter shows")
            .accessibilityIdentifier("kubernetes.exportCSV")
            Button {
                page.cheatSheet.toggle()
            } label: {
                Image(systemName: "keyboard").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            .buttonStyle(.plain)
            .help("Keys (?)")
        }
        .padding(.horizontal, 20)
        .frame(height: 56)
    }

    /// The field's own menu: what was filtered by before, and the keys it
    /// reads — one picked is typed, the field left waiting for its value.
    private var filterMenu: some View {
        Menu {
            if !page.recentFilters.isEmpty {
                Section("Recent") {
                    ForEach(page.recentFilters, id: \.self) { text in Button(action: { page.useFilter(text) }) { Text(verbatim: text) } }
                }
            }
            Section("Filter by") {
                ForEach(page.filterWords) { word in
                    Button {
                        page.addFilterWord(word.name)
                        focus = .filter
                    } label: {
                        Text(verbatim: "\(word.name)  \(word.takes)")
                    }
                }
            }
        } label: {
            Image(systemName: "line.3.horizontal.decrease").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("Recent filters, and the keys the filter reads")
        .accessibilityLabel("Filter keys")
        .accessibilityIdentifier("kubernetes.filter.menu")
    }

    /// The list keeps its place in the view tree whatever it shows — loading,
    /// empty, failed — so the keyboard given to it (`n`, `c`, a context
    /// picked) finds it, and its selection and scroll survive a new list:
    /// the Docker page's lesson. What it says instead lies over it.
    private var content: some View {
        let rows = page.rows
        let failedOutright: (String, KubeProxyProblem?)? =
            if case .failed(let reason, let problem) = model.listState, model.rows.count == 0 { (reason, problem) } else { nil }
        return VStack(spacing: 0) {
            if failedOutright == nil {
                if case .failed(let reason, _) = model.listState { banner(reason) }
                if case .retrying(let reason) = model.listState { banner("Trying again: \(reason)") }
                if let unlisted = model.unlistedNote { banner(unlisted) }
            }
            selectorLine
            // The list keeps its place whether or not the detail is beside
            // it (the Docker page's lesson): first in the stack, always.
            ResourceDetailSplit(page: "kubernetes") {
                if page.section == .gitops {
                    // Its table stands in for the list's: the page's first, the one given the keyboard.
                    KubeGitOpsSectionView(page: page, gitOps: page.gitOps, marked: page.gitOps.marked, model: model, theme: theme)
                } else if page.allPinnedShows {
                    // One kind across the pinned contexts (K8S-G9): its table the page's first, the one given the keyboard.
                    KubeAllPinnedView(page: page, read: page.allPinnedRead, theme: theme)
                } else {
                    list(rows, failedOutright: failedOutright)
                }
                if let detail = page.detail {
                    ResourceDetailPane(theme: theme) {
                        KubeDetailView(page: page, session: detail, theme: theme)
                            .id(detail.id)
                    }
                } else if page.section == .gitops, let marked = page.markedDetail {
                    // An app read from marks: its detail in the same slot (gitops.md 14.2.3).
                    ResourceDetailPane(theme: theme) {
                        KubeMarkedAppDetailView(
                            page: page, ref: marked, selected: page.markedNode, gitOps: page.gitOps, marked: page.gitOps.marked, read: page.markedRead, theme: theme
                        )
                    }
                }
            }
        }
    }

    private func list(_ rows: [KubeListRow], failedOutright: (String, KubeProxyProblem?)?) -> some View {
        ZStack(alignment: .topLeading) {
            ResourceTable(
                rows: rows, selection: $page.selection, columns: page.columns, sort: $page.sort, cell: { row, column in cell(row, column) },
                verbs: { page.verbs(for: $0) },
                copy: {
                    let names = page.selectedNames
                    if !names.isEmpty { page.actions?.copy(names.joined(separator: "\n")) }
                }, accessibilityIdentifier: KubernetesPageModel.kindTable, pressed: { page.pressed($0) },
                accessibilityLabel: { [kind = model.kind.kind, columns = model.rows.columns, anchors = model.anchors] row in
                    KubeRowLabel.said(row, kind: kind, columns: columns, age: anchors[row.row.id]?.age(at: Date()))
                }
            )
            .with {
                $0.export = page.listExport
                $0.columnChoices = page.columnChoices
                $0.toggleColumn = { [weak page] id in page?.toggleColumn(id) }
                $0.columnsChanged = { [weak page] columns in page?.columnsChanged(columns) }
                $0.resetColumns = page.hasDraggedColumns ? { [weak page] in page?.resetColumns() } : nil
            }
            if page.section == .overview {
                KubeClusterOverviewView(page: page, session: page.clusterOverview, model: model, theme: theme)
            } else if page.section == .helm {
                KubeHelmSection(page: page, helm: page.helm, theme: theme)
            } else if !page.section.listsKinds {
                KubeForwardsSection(page: page, forwards: page.forwards, theme: theme)
            } else if !page.showsSection {
                Text(verbatim: sectionNote).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    .frame(maxWidth: .infinity, maxHeight: .infinity).background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
                    .accessibilityIdentifier("kubernetes.sectionNote")
            } else if let (reason, problem) = failedOutright {
                failed(reason, problem).background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
            } else if model.rows.columns.isEmpty {
                VStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    if let reason = model.proxyStatus.reason {
                        Text(verbatim: reason).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .allowsHitTesting(false)
            } else if rows.isEmpty {
                HStack(spacing: 12) {
                    Text(verbatim: page.filter.isEmpty ? emptyNote : "Nothing matches “\(page.filter)”.")
                        .foregroundStyle(theme.text3).allowsHitTesting(false)
                        .accessibilityIdentifier("kubernetes.empty")
                    if !page.filter.isEmpty {
                        Button("Clear Filter") { page.clearFilter() }.buttonStyle(.plain).foregroundStyle(theme.accentText)
                            .accessibilityIdentifier("kubernetes.empty.clear")
                    }
                    if model.kind.namespaced, model.scope != .all {
                        Button("All Namespaces") { model.setScope(.all) }.buttonStyle(.plain).foregroundStyle(theme.accentText)
                            .help("The same list across every namespace (\(KubernetesKey.allNamespaces.key))" as String)
                            .accessibilityIdentifier("kubernetes.empty.all")
                    }
                }
                .font(.system(size: ChromeMetrics.text(12)))
                .padding(.horizontal, 20).padding(.top, 34)
            }
            if let quickLook = page.quickLook {
                KubeQuickLookView(page: page, session: quickLook, theme: theme).id(ObjectIdentifier(quickLook))
            }
        }
    }

    private var emptyNote: String {
        let title = KubeKindCatalog.title(of: model.kind).lowercased()
        return model.kind.namespaced ? "No \(title) in \(page.scopeLabel)." : "No \(title)."
    }

    /// Why a section shows no list.
    private var sectionNote: String {
        if model.catalog.isEmpty { return model.discoveryProblem.map { "What the cluster serves couldn't be read: \($0)" } ?? "Reading what the cluster serves…" }
        return page.section == .custom ? "No custom resources: this cluster serves no CRD that can be listed." : "This cluster serves none of \(page.section.title)' kinds."
    }

    /// What `label:` and `field:` ask the server for, or why a word of them
    /// can't be — or that the list is another window's, asked with its own
    /// filter.
    @ViewBuilder private var selectorLine: some View {
        let reading = page.selectorReading
        let ours = page.listIsOurs
        if !reading.selectors.isEmpty || !reading.refused.isEmpty || !ours {
            HStack(spacing: 6) {
                Image(systemName: reading.refused.isEmpty && ours ? "server.rack" : "exclamationmark.triangle").font(.system(size: ChromeMetrics.text(10)))
                if !ours {
                    Text(verbatim: "Another window's list (\(model.selectors.said ?? "every row")) — ↩ in the filter asks for this one's")
                        .foregroundStyle(TabStatusStyle.failed)
                } else if let said = model.selectors.said {
                    Text(verbatim: "Asked of the server: \(said)")
                }
                if !reading.refused.isEmpty {
                    Text(verbatim: "Not a selector: \(reading.refused.joined(separator: " "))").foregroundStyle(TabStatusStyle.failed)
                }
                Spacer(minLength: 0)
            }
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.text3)
            .padding(.horizontal, 20)
            .frame(height: 22)
            .accessibilityIdentifier("kubernetes.selector")
        }
    }

    /// A cell as the server wrote it — a failing pod's Status in red with
    /// its reason, an age kept moving.
    private func cell(_ row: KubeListRow, _ column: ResourceColumn?) -> AnyView {
        let view: AnyView
        if column?.id == KubernetesPageModel.namespaceColumn {
            view = AnyView(Text(verbatim: row.row.id.namespace ?? "").foregroundStyle(theme.text2))
        } else if let column, let measure = KubernetesPageModel.measure(of: column.id) {
            let usage = page.usage(measure, of: row)
            let text = Text(verbatim: usage.text).font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                .foregroundStyle(usage.sort == nil ? theme.text3 : theme.text2)
            if let strip = page.heatStrip(measure, of: row) {
                // A node's: its last 15 minutes beside the number (metrics.md 2.1).
                view = AnyView(
                    HStack(spacing: 6) {
                        KubeHeatStripView(
                            strip: strip, identifier: KubernetesPageModel.heatStripIdentifier(row.row.id.name, measure), dark: theme.isDark,
                            track: theme.text3, window: ObjectIdentifier(theme))
                        text
                    }
                    .help(strip.summary()))
            } else {
                view = AnyView(text.help(usage.help ?? ""))
            }
        } else if let column, let share = KubePodShares.Column(rawValue: column.id) {
            // A share of request or limit; a limit's warmer from 80%, red from 100%.
            let cell = page.share(share, of: row)
            let color: Color =
                switch KubePodShares.level(share, cell) {
                case .over: TabStatusStyle.failed
                case .near: TabStatusStyle.waiting
                case .normal: cell.sort == nil ? theme.text3 : theme.text2
                }
            view = AnyView(
                Text(verbatim: cell.text).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(color)
                    .help(cell.help ?? share.help))
        } else if column?.id == KubernetesPageModel.volumeColumn {
            let usage = page.volumeUsage(of: row)
            view = AnyView(
                Text(verbatim: usage.text).font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .foregroundStyle(usage.sort == nil ? theme.text3 : theme.text2)
                    .help(usage.help ?? ""))
        } else if column?.id == KubeDeploymentHint.column {
            let hint = row.hint
            view = AnyView(
                Text(verbatim: hint?.text ?? "")
                    .foregroundStyle(hint?.isBad == true ? TabStatusStyle.failed : hint?.isDone == true ? theme.text : TabStatusStyle.waiting))
        } else if let column, let (index, server) = page.column(column.id) {
            let text = index < row.row.cells.count ? row.row.cells[index].text : ""
            switch server.name.lowercased() {
            case "age", "created at":
                let anchor = model.anchors[row.row.id]
                view = AnyView(
                    TimelineView(.periodic(from: .now, by: 1)) { context in
                        Text(verbatim: anchor?.age(at: context.date).map(KubeAge.format) ?? text).foregroundStyle(theme.text2)
                    })
            case "status" where row.summary?.isFailing == true:
                view = AnyView(
                    HStack(spacing: 4) {
                        Image(systemName: "exclamationmark.triangle.fill").font(.system(size: ChromeMetrics.text(10)))
                        Text(verbatim: row.summary?.exitReason ?? text).layoutPriority(1)
                            .help("\(row.row.id.name): \(row.summary?.exitReason ?? text)" as String)
                        Spacer(minLength: 4)
                        askWhyButton(row).fixedSize()
                    }
                    .foregroundStyle(TabStatusStyle.failed))
            case "status" where row.summary != nil:
                let done = row.summary?.isReady == true || row.summary?.isCompleted == true
                view = AnyView(Text(verbatim: text).foregroundStyle(done ? theme.text : TabStatusStyle.waiting).help(text))
            case "status":
                // A node's (Ready,SchedulingDisabled), anything without a summary: whole on hover too.
                view = AnyView(Text(verbatim: text).foregroundStyle(theme.text2).help(text))
            case "name":
                view = AnyView(Text(verbatim: text).foregroundStyle(theme.text))
            default:
                view = AnyView(Text(verbatim: text).foregroundStyle(theme.text2))
            }
        } else {
            view = AnyView(EmptyView())
        }
        return AnyView(
            view
                .font(.system(size: ChromeMetrics.text(12)))
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                .padding(.horizontal, 6)
                .environment(\.colorScheme, theme.isDark ? .dark : .light))
    }

    /// A failing pod's Ask Why, in its row — Docker's Ask Why button, as
    /// the detail's and the menu's verb (`askWhyVerb`) is.
    private func askWhyButton(_ row: KubeListRow) -> some View {
        Button {
            page.askWhy(row: row.id)
        } label: {
            HStack(spacing: 2) {
                Image(systemName: "sparkles").font(.system(size: ChromeMetrics.text(9)))
                Text("Why").font(.system(size: ChromeMetrics.text(11)))
            }
            .padding(.horizontal, 5)
            .frame(height: 18)
            .background(Capsule().fill(TabColor.purple.color.opacity(0.18)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .foregroundStyle(TabColor.purple.color)
        .help("Ask Why (\(KubernetesKey.askWhy.key)) — the brief shown, scrubbed, before it is sent" as String)
        .accessibilityIdentifier("kubernetes.askWhy")
    }

    private func banner(_ text: String) -> some View {
        ResourceBanner(
            text, actions: [ResourceStateAction("Try Again") { model.retry() }], identifier: "kubernetes.error", copy: page.actions.map { $0.copy }, theme: theme)
    }

    private func failed(_ reason: String, _ problem: KubeProxyProblem?) -> some View {
        var buttons: [ResourceStateAction] = []
        if let command = problem?.command {
            buttons.append(ResourceStateAction("Run \(command)", help: "In a terminal tab; then Try Again") { page.actions?.run(command) })
        }
        buttons.append(ResourceStateAction("Try Again", isDefault: true) { model.retry() })
        return ResourceStateView(
            symbol: "exclamationmark.triangle", title: "\(KubeKindCatalog.title(of: model.kind)) couldn't be read", detail: reason, selectable: true,
            actions: buttons, identifier: "kubernetes.failed", theme: theme)
    }

    // MARK: The bottom

    private var proxyStatus: (kind: StatusDotKind, word: String) {
        switch model.proxyStatus {
        case .open: (.good, "Connected")
        case .signingIn, .waitingForSignIn: (.pending, "Signing in")
        case .signInNeeded: (.pending, "Sign-in needed")
        case .stopped: (.failed, "Proxy stopped")
        case .closed: (.idle, "Not connected")
        }
    }

    private var proxyText: String {
        switch model.proxyStatus {
        case .open:
            return ["Connected through kubectl proxy", model.version.map { "Kubernetes \($0.gitVersion)" }].compactMap { $0 }.joined(separator: " · ")
        case .closed:
            return model.listState == .loading ? "Connecting…" : "Not connected"
        default:
            return model.proxyStatus.reason ?? ""
        }
    }

    private var contextBar: some View {
        HStack(spacing: 8) {
            DockerStatusDot(proxyStatus, idle: theme.text3)
            Text(verbatim: proxyText).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.tail)
            Spacer(minLength: 8)
            if case .signInNeeded(let context) = model.proxyStatus {
                let command = KubeProxies.signInCommand(context)
                Button("Run \(command)" as String) {
                    page.actions?.run(command)
                    model.signInAtTerminal()
                }
                .font(.system(size: ChromeMetrics.text(11)))
            }
            if case .stopped(let problem) = model.proxyStatus {
                if let command = problem.command {
                    Button("Run \(command)" as String) { page.actions?.run(command) }.font(.system(size: ChromeMetrics.text(11)))
                }
                Button("Try Again") { model.retry() }.font(.system(size: ChromeMetrics.text(11)))
            }
            if let label = page.classLabel {
                Text(verbatim: label).font(.system(size: ChromeMetrics.text(11), weight: .medium))
                    .foregroundStyle(model.selected?.isProduction == true ? Self.production : theme.text3)
            }
        }
        .padding(.horizontal, 16)
        .frame(height: 30)
        .accessibilityIdentifier("kubernetes.contextBar")
    }

    private func empty(_ title: String, _ detail: String, button: String, id: String, _ action: @escaping () -> Void) -> some View {
        ResourceStateView(symbol: "steeringwheel", title: title, detail: detail, actions: [ResourceStateAction(button, perform: action)], identifier: id, theme: theme)
    }
}


/// How many things the Overview says fail, beside its section's name.
package struct KubeOverviewCount: View {
    @ObservedObject package var session: KubeClusterOverviewSession

    package var body: some View {
        if session.state != .idle, session.overview.problems > 0 {
            Text(verbatim: "\(session.overview.problems)").foregroundStyle(TabStatusStyle.failed).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
        }
    }
}

/// `+`: a new object from a template (`KubeTemplates`), as ⌘K's New
/// Kubernetes rows make it — a copy in the editor, applied from there.
package struct KubeNewMenu: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var theme: ChromeTheme
    /// Read as the page appears, not at each redraw: files.
    @State private var templates: [KubeTemplate] = []

    package var body: some View {
        Menu {
            Section("New in \(page.templateNamespace)" as String) {
                ForEach(templates) { template in
                    Button(template.isUsers ? "\(template.kind) — \(template.name)" : template.kind) { page.newFromTemplate(template) }
                }
            }
        } label: {
            Image(systemName: "plus").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .disabled(templates.isEmpty || page.model.selected == nil)
        .help("New from a template: opens in the editor, nothing sent until Apply…")
        .accessibilityLabel("New from a template")
        .accessibilityIdentifier("kubernetes.new")
        .onAppear { templates = KubeTemplates.list() }
    }
}

/// The filter's saved ones, for the context shown (`KubeSavedFilters`):
/// Save This Filter, each saved filter shown again, each removed.
package struct KubeSavedFilterMenu: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    @ObservedObject package var store: KubeSavedFilters = .shared

    package var body: some View {
        let saved = page.model.selectedName.map { store.filters(on: $0) } ?? []
        Menu {
            Button("Save This Filter") { page.saveFilter() }
                .disabled(page.filter.trimmingCharacters(in: .whitespaces).isEmpty)
            if !saved.isEmpty {
                Divider()
                ForEach(saved) { filter in
                    Button(filter.name + " — " + filter.said) { page.applySavedFilter(filter) }
                }
                Divider()
                Menu("Remove") {
                    ForEach(saved) { filter in Button(filter.name) { store.remove(filter.id) } }
                }
            }
        } label: {
            Image(systemName: saved.isEmpty ? "bookmark" : "bookmark.fill").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help(KeyHints.help("Saved filters for this context — also in the palette", command: "palette.show", keys: keys))
        .accessibilityIdentifier("kubernetes.savedFilters")
    }
}
