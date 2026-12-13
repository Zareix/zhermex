import SwiftUI
import ZhermexCore

struct NotificationsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var config: ConfigFullResponse?
  @State private var isLoading = true
  @State private var isSending = false
  @State private var selectedNotifier: String = ""
  @State private var testTitle: String = "Zhermex iOS"
  @State private var testBody: String = "Test notification triggered from Zhermex iOS."
  @State private var flashMessage: String?
  @State private var errorMessage: String?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    List {
      if isLoading && config == nil {
        Section {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading configuration…")
              .foregroundStyle(palette.textMuted)
          }
        }
      } else if let config {
        Section("Notifications (Bark / Webhook)") {
          LabeledContent("Default Notifier") {
            Text(config.profile.notifications.defaultNotifier ?? "None")
              .foregroundStyle(palette.text)
          }
          LabeledContent("Configured Notifiers") {
            Text(config.notifiers.isEmpty ? "None" : config.notifiers.joined(separator: ", "))
              .foregroundStyle(palette.textMuted)
          }
          LabeledContent("Long Run Alert") {
            if let secs = config.profile.notifications.onLongRunSecs, secs > 0 {
              Text("\(secs)s")
                .foregroundStyle(palette.textMuted)
            } else {
              Text("Off")
                .foregroundStyle(palette.textMuted)
            }
          }
          LabeledContent("Cron Failure Alert") {
            Text(config.profile.notifications.onCronFailure ? "On" : "Off")
              .foregroundStyle(
                config.profile.notifications.onCronFailure ? palette.success : palette.textMuted)
          }
        }

        Section("Send Test Notification") {
          if !config.notifiers.isEmpty {
            Picker("Notifier", selection: $selectedNotifier) {
              Text("Default").tag("")
              ForEach(config.notifiers, id: \.self) { notifier in
                Text(notifier).tag(notifier)
              }
            }
          }

          TextField("Title", text: $testTitle)
          TextField("Body", text: $testBody, axis: .vertical)
            .lineLimit(2...4)

          Button {
            Task {
              await sendTestNotification()
            }
          } label: {
            HStack {
              Spacer()
              if isSending {
                ProgressView()
                  .controlSize(.small)
              } else {
                Label("Send Test Notification", systemImage: "paperplane.fill")
                  .font(.body.weight(.semibold))
              }
              Spacer()
            }
          }
          .disabled(isSending || config.notifiers.isEmpty)
        }

        Section {
          LabeledContent("web_fetch") {
            VStack(alignment: .trailing, spacing: 2) {
              Text(config.profile.tools.webFetch.provider)
                .foregroundStyle(palette.text)
              if !config.profile.tools.webFetch.command.isEmpty {
                Text(config.profile.tools.webFetch.command)
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.textMuted)
              }
            }
          }

          LabeledContent("web_search") {
            VStack(alignment: .trailing, spacing: 2) {
              Text(config.profile.tools.webSearch.provider)
                .foregroundStyle(palette.text)
              if !config.profile.tools.webSearch.url.isEmpty {
                Text(config.profile.tools.webSearch.url)
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.textMuted)
              } else if !config.profile.tools.webSearch.command.isEmpty {
                Text(config.profile.tools.webSearch.command)
                  .font(.caption.monospaced())
                  .foregroundStyle(palette.textMuted)
              }
            }
          }
        } header: {
          Text("Web Tools")
        } footer: {
          Text("Edit providers, notifiers, or web backends in Config YAML.")
        }
      }

      if let flashMessage {
        Section {
          Text(flashMessage)
            .font(.caption)
            .foregroundStyle(palette.success)
        }
      }

      if let errorMessage {
        Section {
          Text(errorMessage)
            .font(.caption)
            .foregroundStyle(palette.error)
        }
      }
    }
    .navigationTitle("Notifications & Web")
    .refreshable {
      await loadConfig()
    }
    .task(id: auth.profileVersion) {
      await loadConfig()
    }
  }

  private func loadConfig() async {
    do {
      let res = try await ZhermexAPIClient.shared.getConfig()
      if Task.isCancelled { return }
      config = res
      if selectedNotifier.isEmpty,
        let defaultNotifier = res.profile.notifications.defaultNotifier,
        res.notifiers.contains(defaultNotifier)
      {
        selectedNotifier = defaultNotifier
      }
      errorMessage = nil
    } catch {
      if Task.isCancelled { return }
      errorMessage = formatNetworkError(error)
    }
    if !Task.isCancelled {
      isLoading = false
    }
  }

  private func sendTestNotification() async {
    isSending = true
    flashMessage = nil
    errorMessage = nil
    let chosenNotifier = selectedNotifier.isEmpty ? nil : selectedNotifier
    let cleanTitle = testTitle.trimmingCharacters(in: .whitespacesAndNewlines)
    let cleanBody = testBody.trimmingCharacters(in: .whitespacesAndNewlines)
    do {
      let res = try await ZhermexAPIClient.shared.testNotify(
        notifier: chosenNotifier,
        title: cleanTitle.isEmpty ? nil : cleanTitle,
        body: cleanBody.isEmpty ? nil : cleanBody
      )
      flashMessage = "Notification sent via \"\(res.notifier)\"."
    } catch {
      errorMessage = formatNetworkError(error)
    }
    isSending = false
  }
}
