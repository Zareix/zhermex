import SwiftUI
import ZhermexCore

struct SessionActionsSheet: View {
  let sessionId: String
  let initialTitle: String
  let currentModelOverride: String?
  var onTitleChanged: ((String) -> Void)? = nil
  var onModelChanged: ((String?) -> Void)? = nil
  var onCompacted: (() -> Void)? = nil
  var onDeleted: (() -> Void)? = nil

  @Environment(AppRouter.self) private var router
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss

  @State private var title: String
  @State private var modelOverride: String?
  @State private var isSavingTitle = false
  @State private var isCompacting = false
  @State private var isDeleting = false
  @State private var showDeleteConfirm = false
  @State private var showModelPicker = false
  @State private var feedback: String?
  @State private var error: String?

  init(
    sessionId: String,
    initialTitle: String,
    currentModelOverride: String?,
    onTitleChanged: ((String) -> Void)? = nil,
    onModelChanged: ((String?) -> Void)? = nil,
    onCompacted: (() -> Void)? = nil,
    onDeleted: (() -> Void)? = nil
  ) {
    self.sessionId = sessionId
    self.initialTitle = initialTitle
    self.currentModelOverride = currentModelOverride
    self.onTitleChanged = onTitleChanged
    self.onModelChanged = onModelChanged
    self.onCompacted = onCompacted
    self.onDeleted = onDeleted
    _title = State(initialValue: initialTitle)
    _modelOverride = State(initialValue: currentModelOverride)
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      Form {
        Section("Rename session") {
          TextField("Session title", text: $title)
            .font(.body)
            .submitLabel(.done)
            .onSubmit {
              Task { await renameSession() }
            }

          Button {
            Task { await renameSession() }
          } label: {
            HStack {
              Text(isSavingTitle ? "Saving…" : "Save title")
              Spacer()
              if isSavingTitle {
                ProgressView().controlSize(.small)
              }
            }
          }
          .disabled(isSavingTitle)
        }

        Section("Model") {
          Button {
            showModelPicker = true
          } label: {
            HStack {
              Label("Change model", systemImage: "cpu")
              Spacer()
              Text(modelOverride ?? "Profile default")
                .font(.subheadline)
                .foregroundStyle(palette.textMuted)
                .lineLimit(1)
              Image(systemName: "chevron.right")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.textMuted)
            }
          }
          .foregroundStyle(palette.text)
        }

        Section("Maintenance") {
          Button {
            Task { await compactSession() }
          } label: {
            HStack {
              Label(
                isCompacting ? "Compacting context…" : "Compact old messages",
                systemImage: "arrow.trianglehead.2.clockwise.rotate.90"
              )
              Spacer()
              if isCompacting {
                ProgressView().controlSize(.small)
              }
            }
          }
          .disabled(isCompacting)

          Button(role: .destructive) {
            showDeleteConfirm = true
          } label: {
            HStack {
              Label(isDeleting ? "Deleting…" : "Delete session", systemImage: "trash")
              Spacer()
              if isDeleting {
                ProgressView().controlSize(.small)
              }
            }
          }
          .disabled(isDeleting)
        }

        if let feedback, !feedback.isEmpty {
          Section {
            Text(feedback)
              .font(.footnote)
              .foregroundStyle(palette.success)
          }
        }

        if let error, !error.isEmpty {
          Section {
            Text(error)
              .font(.footnote)
              .foregroundStyle(palette.error)
          }
        }
      }
      .navigationTitle("Session Options")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarTrailing) {
          Button("Done") {
            dismiss()
          }
        }
      }
      .confirmationDialog(
        "Delete this conversation?",
        isPresented: $showDeleteConfirm,
        titleVisibility: .visible
      ) {
        Button("Delete Session", role: .destructive) {
          Task { await deleteSession() }
        }
        Button("Cancel", role: .cancel) {}
      } message: {
        Text("All messages and history in this session will be permanently removed.")
      }
      .sheet(isPresented: $showModelPicker) {
        ModelPickerSheet(sessionId: sessionId, currentModel: modelOverride) { nextModel in
          modelOverride = nextModel
          onModelChanged?(nextModel)
          router.notifySessionsChanged()
        }
      }
    }
    .presentationDetents([.medium, .large])
  }

  private func renameSession() async {
    let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else {
      error = "Title cannot be empty."
      return
    }
    isSavingTitle = true
    error = nil
    feedback = nil
    defer { isSavingTitle = false }

    do {
      _ = try await ZhermexAPIClient.shared.updateSession(id: sessionId, title: trimmed)
      onTitleChanged?(trimmed)
      router.notifySessionsChanged()
      dismiss()
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  private func compactSession() async {
    isCompacting = true
    error = nil
    feedback = nil
    defer { isCompacting = false }

    do {
      let res = try await ZhermexAPIClient.shared.compactSession(id: sessionId)
      if res.compacted {
        feedback = "Compacted \(res.compactedMessages) messages into summary."
      } else {
        feedback = "Session is already concise — nothing to compact."
      }
      onCompacted?()
      router.notifySessionsChanged()
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  private func deleteSession() async {
    isDeleting = true
    error = nil
    feedback = nil
    do {
      try await ZhermexAPIClient.shared.deleteSession(id: sessionId)
      SettingsStore.shared.clearSessionSeq(sessionId)
      router.notifySessionsChanged()
      dismiss()
      onDeleted?()
    } catch {
      self.error = formatNetworkError(error)
      isDeleting = false
    }
  }
}
