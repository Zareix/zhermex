import BotAvatarsKit
import SwiftUI
import ZhermexCore

struct SessionsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(AppRouter.self) private var router
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.displayScale) private var displayScale
  @Environment(\.scenePhase) private var scenePhase

  @State private var sessions: [SessionListItem] = []
  @State private var searchResults: [SessionSearchResult] = []
  @State private var searchText = ""
  @AppStorage("zhermex.show_cron_sessions") private var includeCrons = false
  @State private var isLoading = true
  @State private var isSearchingLoading = false
  @State private var error: String?
  @State private var requestCounter = 0

  @State private var actionTargetSession: SessionListItem?

  private var trimmedQuery: String {
    searchText.trimmingCharacters(in: .whitespacesAndNewlines)
  }

  private var isSearching: Bool {
    !trimmedQuery.isEmpty
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    ZStack(alignment: .bottomTrailing) {
      Group {
        if isSearching {
          searchContent(palette: palette)
        } else {
          sessionsContent(palette: palette)
        }
      }

      floatingNewChatButton(palette: palette)
        .zIndex(1)
    }
    .background(palette.background.ignoresSafeArea())
    .navigationTitle("Chats")
    .searchable(text: $searchText, prompt: "Search conversations…")
    .toolbar {
      ToolbarItem(placement: .topBarLeading) {
        Menu {
          Picker(
            "Switch profile",
            selection: Binding(
              get: { auth.activeProfile?.slug ?? "" },
              set: { nextSlug in
                guard !nextSlug.isEmpty, nextSlug != auth.activeProfile?.slug else { return }
                Task {
                  await auth.switchProfile(slug: nextSlug)
                }
              }
            )
          ) {
            ForEach(auth.profiles) { profile in
              Group {
                if let icon = ZhermexBotAvatar.snapshotImage(
                  profile: profile,
                  size: 24,
                  colorScheme: colorScheme,
                  displayScale: displayScale
                ) {
                  Label {
                    Text(profile.displayName)
                  } icon: {
                    Image(uiImage: icon)
                  }
                } else {
                  Text(profile.displayName)
                }
              }
              .tag(profile.slug)
            }
          }
        } label: {
          HStack(spacing: 6) {
            ZhermexBotAvatar(profile: auth.activeProfile, size: 22)
            Text(auth.activeProfile?.displayName ?? "Profile")
              .font(.subheadline.weight(.medium))
              .lineLimit(1)
            Image(systemName: "chevron.down")
              .font(.caption2.weight(.semibold))
              .foregroundStyle(palette.textMuted)
          }
        }
        .menuOrder(.fixed)
        .accessibilityLabel("Switch profile")
      }

      ToolbarItem(placement: .topBarTrailing) {
        Button {
          includeCrons.toggle()
        } label: {
          Image(systemName: includeCrons ? "clock.fill" : "clock")
            .foregroundStyle(includeCrons ? palette.text : palette.textMuted)
            .opacity(includeCrons ? 1.0 : 0.65)
        }
        .accessibilityLabel(includeCrons ? "Hide cron sessions" : "Show cron sessions")
      }
    }
    .refreshable {
      if isSearching {
        await runSearch(query: trimmedQuery)
      } else {
        await loadSessions(silent: true)
      }
    }
    .task {
      await loadSessions(silent: false)
    }
    .task(id: searchText) {
      let query = trimmedQuery
      guard !query.isEmpty else {
        searchResults = []
        isSearchingLoading = false
        return
      }
      isSearchingLoading = true
      try? await Task.sleep(for: .milliseconds(220))
      guard !Task.isCancelled else { return }
      await runSearch(query: query)
    }
    .task(id: "\(auth.serverUrl)|\(auth.profileVersion)|\(scenePhase == .active)") {
      guard scenePhase == .active else { return }
      let stream = ActivityStreamClient.stream(
        baseUrl: auth.serverUrl,
        token: SettingsStore.shared.getToken(),
        profileSlug: auth.activeProfile?.slug
      )
      for await event in stream {
        guard !Task.isCancelled else { break }
        if let idx = sessions.firstIndex(where: { $0.id == event.sessionId }) {
          sessions[idx].isRunning = event.isRunning
        } else if event.isRunning {
          await loadSessions(silent: true)
        }
      }
    }
    .onChange(of: includeCrons) { _, _ in
      Task { await loadSessions(silent: false) }
    }
    .onChange(of: router.sessionsRefreshToken) { _, _ in
      Task {
        if isSearching {
          await runSearch(query: trimmedQuery)
        } else {
          await loadSessions(silent: true)
        }
      }
    }
    .onChange(of: auth.profileVersion) { _, _ in
      Task { await loadSessions(silent: false) }
    }
    .onChange(of: scenePhase) { _, phase in
      if phase == .active {
        Task { await loadSessions(silent: true) }
      }
    }
    .sheet(item: $actionTargetSession) { session in
      SessionActionsSheet(
        sessionId: session.id,
        initialTitle: session.title.isEmpty ? "Untitled session" : session.title,
        currentModelOverride: session.modelOverride,
        onTitleChanged: { _ in
          Task { await loadSessions(silent: true) }
        },
        onModelChanged: { _ in
          Task { await loadSessions(silent: true) }
        },
        onCompacted: {
          Task { await loadSessions(silent: true) }
        },
        onDeleted: {
          sessions.removeAll { $0.id == session.id }
        }
      )
    }
  }

  private func floatingNewChatButton(palette: ZhermexPalette) -> some View {
    Button {
      router.openNewChat()
    } label: {
      Image(systemName: "square.and.pencil")
        .font(.title3.weight(.semibold))
        .foregroundStyle(palette.text)
        .frame(width: 36, height: 36)
        .contentShape(Circle())
    }
    .buttonStyle(.glass)
    .buttonBorderShape(.circle)
    .contentShape(Circle())
    .accessibilityLabel("New chat")
    .padding(.trailing, 20)
    .padding(.bottom, 12)
  }

  @ViewBuilder
  private func sessionsContent(palette: ZhermexPalette) -> some View {
    if isLoading && sessions.isEmpty {
      ProgressView("Loading chats…")
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    } else if let error, sessions.isEmpty {
      ContentUnavailableView {
        Label("Unable to Load Chats", systemImage: "exclamationmark.triangle")
      } description: {
        Text(error)
      } actions: {
        GlassActionButton(title: "Retry", systemImage: "arrow.clockwise", role: .primary) {
          Task { await loadSessions(silent: false) }
        }
      }
    } else if sessions.isEmpty {
      ContentUnavailableView {
        Label("No conversations yet", systemImage: "bubble.left.and.bubble.right")
      } description: {
        Text("Tap the compose button to start a new chat.")
      } actions: {
        GlassActionButton(title: "New Chat", systemImage: "square.and.pencil", role: .primary) {
          router.openNewChat()
        }
      }
    } else {
      let groups = groupedSessions()
      List {
        if let error, !error.isEmpty {
          Section {
            Text(error)
              .font(.footnote)
              .foregroundStyle(palette.error)
          }
        }

        ForEach(groups, id: \.title) { group in
          Section(group.title) {
            ForEach(group.items) { session in
              sessionRow(session, palette: palette)
            }
          }
        }
      }
      .listStyle(.insetGrouped)
      .contentMargins(.bottom, 80, for: .scrollContent)
    }
  }

  @ViewBuilder
  private func searchContent(palette: ZhermexPalette) -> some View {
    if isSearchingLoading && searchResults.isEmpty {
      ProgressView("Searching…")
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    } else if searchResults.isEmpty {
      ContentUnavailableView.search(text: trimmedQuery)
    } else {
      List {
        Section("Results (\(searchResults.count))") {
          ForEach(searchResults) { result in
            Button {
              let title = result.sessionTitle.isEmpty ? "Chat" : result.sessionTitle
              router.openSession(id: result.sessionId, title: title)
            } label: {
              HStack(alignment: .top, spacing: 12) {
                Image(systemName: "magnifyingglass")
                  .font(.subheadline)
                  .foregroundStyle(palette.textMuted)
                  .frame(width: 28, height: 28)
                  .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 8, style: .continuous))

                VStack(alignment: .leading, spacing: 3) {
                  Text(result.sessionTitle.isEmpty ? "Untitled session" : result.sessionTitle)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(palette.text)
                    .lineLimit(1)
                  Text(cleanSnippet(result.snippet))
                    .font(.footnote)
                    .foregroundStyle(palette.textMuted)
                    .lineLimit(2)
                }
              }
              .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
          }
        }
      }
      .listStyle(.insetGrouped)
      .contentMargins(.bottom, 80, for: .scrollContent)
    }
  }

  @ViewBuilder
  private func sessionRow(_ session: SessionListItem, palette: ZhermexPalette) -> some View {
    let owningProfile = profileForSession(session)
    let profileName =
      owningProfile?.displayName ?? session.profileSlug ?? auth.activeProfile?.displayName ?? "Zhermex"
    let subtitle = sessionSubtitle(session, profileName: profileName)
    let title = session.title.isEmpty ? "Untitled session" : session.title
    let state = avatarState(for: session)

    Button {
      Task {
        if let slug = session.profileSlug, !slug.isEmpty, slug != auth.activeProfile?.slug {
          await auth.switchProfile(slug: slug)
        }
        router.openSession(id: session.id, title: session.title.isEmpty ? "Chat" : session.title)
      }
    } label: {
      HStack(spacing: 12) {
        ZhermexBotAvatar(
          slug: owningProfile?.slug ?? session.profileSlug ?? auth.activeProfile?.slug ?? "",
          avatar: owningProfile?.avatar,
          size: 32,
          state: state,
          paused: state == .sleeping
        )

        VStack(alignment: .leading, spacing: 2) {
          Text(title)
            .font(.body.weight(.semibold))
            .foregroundStyle(palette.text)
            .lineLimit(1)
          Text(subtitle)
            .font(.caption)
            .foregroundStyle(palette.textMuted)
            .lineLimit(1)
        }

        Spacer(minLength: 8)

        Text(formatRelativeTime(session.updatedAt))
          .font(.caption)
          .foregroundStyle(palette.textMuted)
      }
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .swipeActions(edge: .trailing, allowsFullSwipe: false) {
      Button(role: .destructive) {
        Task { await deleteSession(session) }
      } label: {
        Label("Delete", systemImage: "trash")
      }

      Button {
        actionTargetSession = session
      } label: {
        Label("Options", systemImage: "ellipsis.circle")
      }
      .tint(.blue)
    }
    .contextMenu {
      Button {
        actionTargetSession = session
      } label: {
        Label("Rename & Options", systemImage: "pencil")
      }

      Button {
        Task { await compactSession(session) }
      } label: {
        Label("Compact Context", systemImage: "arrow.trianglehead.2.clockwise.rotate.90")
      }

      Divider()

      Button(role: .destructive) {
        Task { await deleteSession(session) }
      } label: {
        Label("Delete", systemImage: "trash")
      }
    }
  }

  // MARK: - Actions & Loading

  private func loadSessions(silent: Bool) async {
    requestCounter += 1
    let currentRequest = requestCounter
    if !silent && sessions.isEmpty {
      isLoading = true
    }
    error = nil

    do {
      let items = try await ZhermexAPIClient.shared.listSessions(
        limit: 60,
        includeCrons: includeCrons,
        allProfiles: true
      )
      guard currentRequest == requestCounter else { return }
      sessions = items
    } catch {
      guard currentRequest == requestCounter else { return }
      self.error = formatNetworkError(error)
    }
    if currentRequest == requestCounter {
      isLoading = false
    }
  }

  private func runSearch(query: String) async {
    requestCounter += 1
    let currentRequest = requestCounter
    isSearchingLoading = true
    error = nil

    do {
      let results = try await ZhermexAPIClient.shared.searchSessions(query: query, limit: 25)
      guard currentRequest == requestCounter else { return }
      searchResults = results
    } catch {
      guard currentRequest == requestCounter else { return }
      self.error = formatNetworkError(error)
    }
    if currentRequest == requestCounter {
      isSearchingLoading = false
    }
  }

  private func compactSession(_ session: SessionListItem) async {
    do {
      _ = try await ZhermexAPIClient.shared.compactSession(id: session.id)
      await loadSessions(silent: true)
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  private func deleteSession(_ session: SessionListItem) async {
    do {
      try await ZhermexAPIClient.shared.deleteSession(id: session.id)
      SettingsStore.shared.clearSessionSeq(session.id)
      sessions.removeAll { $0.id == session.id }
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  // MARK: - Grouping & Formatting

  private struct SessionGroup {
    let title: String
    let items: [SessionListItem]
  }

  private func groupedSessions() -> [SessionGroup] {
    let order = ["Today", "Yesterday", "Previous 7 days", "Older"]
    var buckets: [String: [SessionListItem]] = [:]
    for item in sessions {
      let label = bucketLabel(for: item.updatedAt)
      buckets[label, default: []].append(item)
    }
    return order.compactMap { label in
      guard let items = buckets[label], !items.isEmpty else { return nil }
      return SessionGroup(title: label, items: items)
    }
  }

  private func bucketLabel(for iso: String) -> String {
    guard let date = parseSessionDate(iso) else { return "Older" }
    let calendar = Calendar.current
    let startOfToday = calendar.startOfDay(for: Date())
    if date >= startOfToday { return "Today" }
    if let yesterday = calendar.date(byAdding: .day, value: -1, to: startOfToday), date >= yesterday {
      return "Yesterday"
    }
    if let weekAgo = calendar.date(byAdding: .day, value: -7, to: startOfToday), date >= weekAgo {
      return "Previous 7 days"
    }
    return "Older"
  }

  private func profileForSession(_ session: SessionListItem) -> ProfileRecord? {
    if let slug = session.profileSlug, !slug.isEmpty,
      let matched = auth.profiles.first(where: { $0.slug == slug })
    {
      return matched
    }
    return auth.activeProfile
  }

  private func avatarState(for session: SessionListItem) -> BotAvatarState {
    if session.isRunning { return .working }
    if let updated = parseSessionDate(session.updatedAt),
      Date().timeIntervalSince(updated) > 24 * 60 * 60
    {
      return .sleeping
    }
    return .default
  }

  private func sessionSubtitle(_ session: SessionListItem, profileName: String) -> String {
    if session.isRunning { return "Running…" }
    if session.source == "cron" { return "Scheduled cron" }
    if let override = session.modelOverride, !override.isEmpty { return override }
    if session.summary != nil { return "\(profileName) · Compacted" }
    return profileName
  }

  private func formatRelativeTime(_ iso: String) -> String {
    guard let date = parseSessionDate(iso) else { return "" }
    let diffSec = max(0, Int(Date().timeIntervalSince(date)))
    if diffSec < 60 { return "now" }
    if diffSec < 3600 { return "\(diffSec / 60)m" }
    if diffSec < 86400 { return "\(diffSec / 3600)h" }
    return "\(diffSec / 86400)d"
  }

  private func cleanSnippet(_ raw: String) -> String {
    raw
      .replacingOccurrences(of: "<mark>", with: "")
      .replacingOccurrences(of: "</mark>", with: "")
      .trimmingCharacters(in: .whitespacesAndNewlines)
  }

  private func parseSessionDate(_ iso: String) -> Date? {
    if let date = try? Date(iso, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) {
      return date
    }
    return try? Date(iso, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: false))
  }
}
