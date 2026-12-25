import SwiftUI
import UIKit
import UserNotifications
import ZhermexCore

/// Global notification channels (`config.yaml` notifiers), device APNs registration,
/// Live Activities toggle, and test notification sender.
/// Per-profile alert rules and web tools live in `ProfileAgentWebView`.
struct NotificationsView: View {
  @Environment(AuthStore.self) private var auth
  @Environment(PushNotificationManager.self) private var pushManager
  @Environment(LiveActivityManager.self) private var liveActivities
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.openURL) private var openURL

  @State private var notifiers: [String] = []
  @State private var isLoaded = false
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
      Section {
        GlobalScopeBanner(fileLabel: "config.yaml")
      }

      apnsSection(palette: palette)
      liveActivitiesSection

      if isLoading && !isLoaded {
        Section {
          HStack(spacing: 10) {
            ProgressView()
            Text("Loading notifiers…")
              .foregroundStyle(palette.textMuted)
          }
        }
      } else {
        Section {
          if notifiers.isEmpty {
            Text("No server notifiers configured in config.yaml.")
              .font(.subheadline)
              .foregroundStyle(palette.textMuted)
          } else {
            ForEach(notifiers, id: \.self) { name in
              Label(name, systemImage: "bell")
                .font(.subheadline.monospaced())
                .foregroundStyle(palette.text)
            }
          }
        } header: {
          Text("Configured Notifiers (APNs / Webhook)")
        } footer: {
          Text(
            "Shared across all profiles (config.yaml). Per-profile default notifier and alert triggers live under Profile → Agent, Alerts & Web."
          )
        }

        Section("Send Test Notification") {
          if !notifiers.isEmpty {
            Picker("Notifier", selection: $selectedNotifier) {
              Text("Default").tag("")
              ForEach(notifiers, id: \.self) { notifier in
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
          .disabled(isSending || notifiers.isEmpty)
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
    .navigationTitle("Notifiers & Push")
    .navigationBarTitleDisplayMode(.inline)
    .refreshable {
      await pushManager.syncAuthenticationState(isAuthenticated: auth.status == .authenticated)
      await loadConfig()
    }
    .task {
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
      notifiers = res.notifiers.sorted()
      isLoaded = true
      if !selectedNotifier.isEmpty && !notifiers.contains(selectedNotifier) {
        selectedNotifier = ""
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
