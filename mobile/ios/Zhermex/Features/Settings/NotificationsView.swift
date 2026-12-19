import SwiftUI
import UIKit
import UserNotifications
import ZhermexCore

struct NotificationsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(PushNotificationManager.self) private var pushManager
  @Environment(LiveActivityManager.self) private var liveActivities
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.openURL) private var openURL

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
      apnsSection(palette: palette)
      liveActivitiesSection

      if isLoading && config == nil {
        Section {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading configuration…")
              .foregroundStyle(palette.textMuted)
          }
        }
      } else if let config {
        Section("Server Notifiers (APNs / Webhook)") {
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
      await pushManager.syncAuthenticationState(isAuthenticated: auth.status == .authenticated)
      await loadConfig()
    }
    .task(id: auth.profileVersion) {
      await pushManager.syncAuthenticationState(isAuthenticated: auth.status == .authenticated)
      await loadConfig()
    }
  }

  @ViewBuilder
  private func apnsSection(palette: ZhermexPalette) -> some View {
    Section {
      LabeledContent("Permission") {
        Text(permissionLabel)
          .foregroundStyle(permissionColor(palette: palette))
      }

      if pushManager.authorizationStatus == .notDetermined {
        Button {
          Task {
            await pushManager.requestAuthorizationAndRegister()
          }
        } label: {
          Label("Enable Push Notifications", systemImage: "bell.badge.fill")
        }
      } else if pushManager.authorizationStatus == .denied {
        Button {
          if let settingsUrl = URL(string: UIApplication.openSettingsURLString) {
            openURL(settingsUrl)
          }
        } label: {
          Label("Open iOS Settings", systemImage: "gear")
        }
      } else {
        Toggle(
          "Receive Push Notifications",
          isOn: Binding(
            get: { pushManager.isEnabled },
            set: { newValue in
              Task {
                await pushManager.setEnabled(newValue)
              }
            }
          )
        )
        .disabled(pushManager.isSyncing)
      }

      LabeledContent("Device Status") {
        if pushManager.isSyncing {
          ProgressView()
            .controlSize(.small)
        } else if let reg = pushManager.registeredDevice {
          let envLabel = reg.environment == .sandbox ? "Sandbox" : "Production"
          Text("Registered · \(envLabel)")
            .foregroundStyle(palette.success)
        } else if PushNotificationManager.isSimulator {
          Text("Simulator (APNs unavailable)")
            .foregroundStyle(palette.textMuted)
        } else if !pushManager.isEnabled {
          Text("Disabled")
            .foregroundStyle(palette.textMuted)
        } else {
          Text("Not registered")
            .foregroundStyle(palette.textMuted)
        }
      }

      if !pushManager.registeredDevices.isEmpty {
        LabeledContent("Registered Devices") {
          Text("\(pushManager.registeredDevices.count)")
            .foregroundStyle(palette.textMuted)
        }
      }

      if let pushError = pushManager.lastError {
        Text(pushError)
          .font(.caption)
          .foregroundStyle(palette.error)
      }
    } header: {
      Text("iOS Push Notifications (APNs)")
    } footer: {
      Text("Configure an `apns` notifier in config.yaml with your Apple .p8 key to send native pushes.")
    }
  }

  private var liveActivitiesSection: some View {
    Section {
      Toggle(
        "Enable Live Activities",
        isOn: Binding(
          get: { liveActivities.isEnabled },
          set: { newValue in
            Task {
              await liveActivities.setEnabled(newValue)
            }
          }
        )
      )
    } header: {
      Text("Live Activities")
    } footer: {
      Text(
        "Show active agent runs on the Lock Screen and Dynamic Island with live phase, tool and elapsed time."
      )
    }
  }

  private var permissionLabel: String {
    switch pushManager.authorizationStatus {
    case .authorized, .provisional, .ephemeral:
      return "Allowed"
    case .denied:
      return "Denied"
    case .notDetermined:
      return "Not requested"
    @unknown default:
      return "Unknown"
    }
  }

  private func permissionColor(palette: ZhermexPalette) -> Color {
    switch pushManager.authorizationStatus {
    case .authorized, .provisional, .ephemeral:
      return palette.success
    case .denied:
      return palette.error
    case .notDetermined:
      return palette.textMuted
    @unknown default:
      return palette.textMuted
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
