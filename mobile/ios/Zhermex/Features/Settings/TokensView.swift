import SwiftUI
import UIKit
import ZhermexCore

struct TokensView: View {
  @Environment(\.colorScheme) private var colorScheme

  @State private var tokens: [AuthTokenRecord] = []
  @State private var isLoading = true
  @State private var showCreateSheet = false
  @State private var createdRawToken: String?
  @State private var copiedToken = false
  @State private var pendingRevokeToken: AuthTokenRecord?
  @State private var errorMessage: String?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
      if let createdRawToken {
        Section {
          VStack(alignment: .leading, spacing: 10) {
            HStack {
              Label("Token Created (Shown Once)", systemImage: "checkmark.shield.fill")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.success)
              Spacer()
              Button {
                self.createdRawToken = nil
                copiedToken = false
              } label: {
                Image(systemName: "xmark.circle.fill")
                  .foregroundStyle(palette.textMuted)
              }
              .buttonStyle(.plain)
            }

            Text(createdRawToken)
              .font(.caption.monospaced())
              .foregroundStyle(palette.text)
              .textSelection(.enabled)
              .padding(10)
              .frame(maxWidth: .infinity, alignment: .leading)
              .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 8, style: .continuous))

            GlassActionButton(
              title: copiedToken ? "Copied to Clipboard" : "Copy Token",
              systemImage: copiedToken ? "checkmark" : "doc.on.doc",
              role: .primary,
              compact: true
            ) {
              UIPasteboard.general.string = createdRawToken
              copiedToken = true
            }
          }
          .padding(.vertical, 4)
        }
      }

      if let errorMessage {
        Section {
          Text(errorMessage)
            .font(.caption)
            .foregroundStyle(palette.error)
        }
      }

      Section {
        if isLoading && tokens.isEmpty {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading tokens…")
              .foregroundStyle(palette.textMuted)
          }
        } else if tokens.isEmpty {
          Text("No active API tokens.")
            .foregroundStyle(palette.textMuted)
        } else {
          ForEach(tokens) { token in
            HStack(spacing: 12) {
              VStack(alignment: .leading, spacing: 3) {
                Text(token.label.isEmpty ? "Session token" : token.label)
                  .font(.body.weight(.semibold))
                  .foregroundStyle(palette.text)

                Text(expirationText(for: token))
                  .font(.caption)
                  .foregroundStyle(palette.textMuted)

                if let lastUsed = token.lastUsedAt {
                  Text("Last used \(formattedDate(lastUsed))")
                    .font(.caption2)
                    .foregroundStyle(palette.textMuted)
                }
              }

              Spacer()

              Button(role: .destructive) {
                pendingRevokeToken = token
              } label: {
                Text("Revoke")
                  .font(.caption.weight(.semibold))
              }
              .buttonStyle(.bordered)
            }
            .padding(.vertical, 2)
            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
              Button(role: .destructive) {
                pendingRevokeToken = token
              } label: {
                Label("Revoke", systemImage: "trash")
              }
            }
          }
        }
      } header: {
        Text("Active Tokens (\(tokens.count))")
      }
    }
    .navigationTitle("API Tokens")
    .toolbar {
      ToolbarItem(placement: .primaryAction) {
        Button {
          showCreateSheet = true
        } label: {
          Image(systemName: "plus")
        }
        .accessibilityLabel("Create API Token")
      }
    }
    .refreshable {
      await loadTokens()
    }
    .task {
      await loadTokens()
    }
    .sheet(isPresented: $showCreateSheet) {
      CreateTokenSheet { response in
        createdRawToken = response.token
        copiedToken = false
        await loadTokens()
      }
    }
    .alert(
      "Revoke Token?",
      isPresented: Binding(
        get: { pendingRevokeToken != nil },
        set: { if !$0 { pendingRevokeToken = nil } }
      ),
      presenting: pendingRevokeToken
    ) { token in
      Button("Cancel", role: .cancel) {}
      Button("Revoke", role: .destructive) {
        Task {
          await revokeToken(token)
        }
      }
    } message: { token in
      Text(
        "Revoke \"\(token.label.isEmpty ? "Session token" : token.label)\"? Any client using it will immediately lose access."
      )
    }
  }

  private func expirationText(for token: AuthTokenRecord) -> String {
    guard let expiresAt = token.expiresAt, !expiresAt.isEmpty else {
      return "No expiration"
    }
    return "Expires \(formattedDate(expiresAt))"
  }

  private func formattedDate(_ iso: String) -> String {
    if let date = Self.fractionalIsoFormatter.date(from: iso) ?? Self.isoFormatter.date(from: iso) {
      return date.formatted(date: .abbreviated, time: .omitted)
    }
    return iso
  }

  private static let fractionalIsoFormatter: ISO8601DateFormatter = {
    let f = ISO8601DateFormatter()
    f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return f
  }()

  private static let isoFormatter: ISO8601DateFormatter = {
    let f = ISO8601DateFormatter()
    f.formatOptions = [.withInternetDateTime]
    return f
  }()

  private func loadTokens() async {
    do {
      let list = try await ZhermexAPIClient.shared.listTokens()
      if Task.isCancelled { return }
      tokens = list
      errorMessage = nil
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func revokeToken(_ token: AuthTokenRecord) async {
    errorMessage = nil
    do {
      try await ZhermexAPIClient.shared.revokeToken(id: token.id)
      tokens.removeAll { $0.id == token.id }
    } catch {
      errorMessage = formatNetworkError(error)
    }
  }
}

private struct CreateTokenSheet: View {
  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  let onCreated: @MainActor (CreatedTokenResponse) async -> Void

  private enum TtlPreset: String, CaseIterable, Identifiable {
    case days30 = "30"
    case days90 = "90"
    case days365 = "365"
    case never = "never"

    var id: String { rawValue }

    var label: String {
      switch self {
      case .days30: return "30 days"
      case .days90: return "90 days"
      case .days365: return "1 year (365 days)"
      case .never: return "No expiration"
      }
    }

    var days: Int? {
      switch self {
      case .days30: return 30
      case .days90: return 90
      case .days365: return 365
      case .never: return nil
      }
    }
  }

  @State private var label: String = ""
  @State private var ttlPreset: TtlPreset = .days365
  @State private var isCreating = false
  @State private var errorMessage: String?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      Form {
        Section {
          TextField("Label (e.g. iPad, CLI)", text: $label)
          Picker("Expiration", selection: $ttlPreset) {
            ForEach(TtlPreset.allCases) { preset in
              Text(preset.label).tag(preset)
            }
          }
        } footer: {
          Text("The raw Bearer token will be displayed once after creation.")
        }

        if let errorMessage {
          Section {
            Text(errorMessage)
              .font(.caption)
              .foregroundStyle(palette.error)
          }
        }
      }
      .navigationTitle("New API Token")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Cancel") {
            dismiss()
          }
          .disabled(isCreating)
        }
        ToolbarItem(placement: .confirmationAction) {
          Button {
            Task {
              await create()
            }
          } label: {
            if isCreating {
              ProgressView()
                .controlSize(.small)
            } else {
              Text("Generate")
                .fontWeight(.semibold)
            }
          }
          .disabled(isCreating || label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
      }
    }
  }

  private func create() async {
    let cleanLabel = label.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !cleanLabel.isEmpty else {
      errorMessage = "Enter a label for the new token."
      return
    }
    isCreating = true
    errorMessage = nil
    do {
      let response = try await ZhermexAPIClient.shared.createToken(label: cleanLabel, ttlDays: ttlPreset.days)
      await onCreated(response)
      dismiss()
    } catch {
      errorMessage = formatNetworkError(error)
      isCreating = false
    }
  }
}
