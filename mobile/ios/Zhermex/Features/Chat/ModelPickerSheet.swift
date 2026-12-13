import SwiftUI
import ZhermexCore

struct ModelPickerSheet: View {
  let sessionId: String?
  let currentModel: String?
  let onSelect: (String?) -> Void

  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.dismiss) private var dismiss

  @State private var defaultLabel = "Profile default"
  @State private var providerName = ""
  @State private var models: [ProviderModelInfo] = []
  @State private var filter = ""
  @State private var isLoading = true
  @State private var isSaving = false
  @State private var error: String?

  private var filteredModels: [ProviderModelInfo] {
    let query = filter.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    guard !query.isEmpty else { return models }
    return models.filter { model in
      let haystack = "\(model.id) \(model.name ?? "") \(model.ownedBy ?? "")".lowercased()
      return haystack.contains(query)
    }
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let isDefaultSelected = currentModel == nil || currentModel?.isEmpty == true
    let query = filter.trimmingCharacters(in: .whitespacesAndNewlines)

    NavigationStack {
      Group {
        if isLoading && models.isEmpty {
          ProgressView("Loading models…")
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
          List {
            if let error, !error.isEmpty {
              Section {
                Text(error)
                  .font(.footnote)
                  .foregroundStyle(palette.error)
              }
            }

            if query.isEmpty {
              Section {
                modelRow(
                  title: "Profile default",
                  subtitle: defaultLabel,
                  supportsVision: nil,
                  isSelected: isDefaultSelected
                ) {
                  await selectModel(nil)
                }
              }
            }

            Section {
              if filteredModels.isEmpty {
                Text("No matching models found.")
                  .font(.subheadline)
                  .foregroundStyle(palette.textMuted)
              } else {
                ForEach(filteredModels) { model in
                  let title = model.name.flatMap { $0.isEmpty ? nil : $0 } ?? model.id
                  let subtitle = (model.name != nil && model.name != model.id) ? model.id : providerName
                  modelRow(
                    title: title,
                    subtitle: subtitle,
                    supportsVision: model.supportsVision,
                    isSelected: currentModel == model.id
                  ) {
                    await selectModel(model.id)
                  }
                }
              }
            }
          }
        }
      }
      .searchable(text: $filter, prompt: "Filter models…")
      .navigationTitle("Select Model")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .topBarTrailing) {
          Button("Close") {
            dismiss()
          }
        }
      }
      .task {
        await loadModels()
      }
    }
    .presentationDetents([.medium, .large])
  }

  @ViewBuilder
  private func modelRow(
    title: String,
    subtitle: String,
    supportsVision: Bool?,
    isSelected: Bool,
    action: @escaping @MainActor () async -> Void
  ) -> some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    Button {
      Task { await action() }
    } label: {
      HStack(spacing: 10) {
        VStack(alignment: .leading, spacing: 2) {
          Text(title)
            .font(.body.weight(.medium))
            .foregroundStyle(palette.text)
            .lineLimit(1)
          if !subtitle.isEmpty {
            Text(subtitle)
              .font(.caption)
              .foregroundStyle(palette.textMuted)
              .lineLimit(1)
          }
        }
        Spacer()
        if supportsVision == true {
          Image(systemName: "eye")
            .font(.caption)
            .foregroundStyle(palette.textMuted)
        }
        if isSelected {
          Image(systemName: "checkmark.circle.fill")
            .foregroundStyle(palette.success)
        }
      }
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .disabled(isSaving)
  }

  private func loadModels() async {
    isLoading = true
    defer { isLoading = false }
    do {
      let config = try await ZhermexAPIClient.shared.getConfig()
      let provider = config.profile.model.provider
      let defaultName = config.profile.model.name
      providerName = provider
      defaultLabel = "\(provider) · \(defaultName)"

      let discovered = try await ZhermexAPIClient.shared.listProviderModels(provider: provider)
      if let err = discovered.error, !err.isEmpty {
        error = err
      }
      models = discovered.models
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  private func selectModel(_ modelId: String?) async {
    guard !isSaving else { return }
    isSaving = true
    error = nil
    do {
      if let sessionId {
        let overrideValue: NullableField<String> = modelId.map { .value($0) } ?? .null
        _ = try await ZhermexAPIClient.shared.updateSession(
          id: sessionId,
          modelOverride: overrideValue
        )
      }
      onSelect(modelId)
      dismiss()
    } catch {
      self.error = formatNetworkError(error)
      isSaving = false
    }
  }
}
