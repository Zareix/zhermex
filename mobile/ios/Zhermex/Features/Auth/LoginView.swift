import SwiftUI
import ZhermexCore

struct LoginView: View {
  private enum LoginMode: String, CaseIterable, Identifiable {
    case password = "Password"
    case token = "API Token"
    var id: String { rawValue }
  }

  @Environment(AuthStore.self) private var auth
  @Environment(\.colorScheme) private var colorScheme

  @State private var mode: LoginMode = .password
  @State private var serverUrl: String = SettingsStore.shared.getServerUrl()
  // Local dev defaults: debug builds seed this account on the server.
  @State private var username: String = "admin"
  @State private var password: String = "password"
  @State private var apiToken: String = ""

  @State private var healthText: String?
  @State private var healthOk: Bool?
  @State private var isCheckingHealth = false
  @State private var isSubmitting = false
  @State private var localError: String?

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let insecureTransport = isInsecureServerUrl(serverUrl)
    let displayError = localError ?? auth.bootError

    ScrollView {
      VStack(alignment: .leading, spacing: 20) {
        VStack(alignment: .leading, spacing: 6) {
          HStack(spacing: 10) {
            Image(systemName: "brain.head.profile")
              .font(.system(size: 30, weight: .semibold))
              .foregroundStyle(palette.text)
            Text("Zhermex")
              .font(.largeTitle.bold())
              .foregroundStyle(palette.text)
          }

          Text("Sign in to your Zhermex server. Your Bearer token is stored in the iOS Keychain.")
            .font(.subheadline)
            .foregroundStyle(palette.textMuted)
        }
        .padding(.top, 16)

        // Server URL card
        VStack(alignment: .leading, spacing: 10) {
          Text("SERVER URL")
            .font(.caption.weight(.semibold))
            .foregroundStyle(palette.textMuted)

          TextField("http://localhost:8787", text: $serverUrl)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .keyboardType(.URL)
            .textContentType(.URL)
            .font(.body)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
              RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(palette.border, lineWidth: 1)
            )
            .disabled(isSubmitting)

          if insecureTransport {
            Label(
              "Plain HTTP sends your password and token unencrypted. Use an https:// URL.",
              systemImage: "exclamationmark.triangle.fill"
            )
            .font(.caption)
            .foregroundStyle(palette.warning)
          }

          HStack(spacing: 10) {
            GlassActionButton(
              title: "Check",
              systemImage: "network",
              compact: true,
              isLoading: isCheckingHealth,
              isDisabled: isSubmitting
            ) {
              Task { await checkServer() }
            }

            if let healthText {
              Text(healthText)
                .font(.footnote)
                .foregroundStyle(
                  healthOk == true
                    ? palette.success
                    : healthOk == false
                      ? palette.error
                      : palette.textMuted
                )
                .lineLimit(2)
            }
            Spacer(minLength: 0)
          }
        }
        .padding(16)
        .background(palette.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
          RoundedRectangle(cornerRadius: 16, style: .continuous)
            .strokeBorder(palette.border, lineWidth: 1)
        )

        Picker("Sign in method", selection: $mode) {
          ForEach(LoginMode.allCases) { option in
            Text(option.rawValue).tag(option)
          }
        }
        .pickerStyle(.segmented)
        .disabled(isSubmitting)
        .onChange(of: mode) { _, _ in
          localError = nil
        }

        // Credentials card
        VStack(alignment: .leading, spacing: 14) {
          if mode == .password {
            VStack(alignment: .leading, spacing: 6) {
              Text("USERNAME")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.textMuted)
              TextField("admin", text: $username)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .textContentType(.username)
                .font(.body)
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(
                  RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(palette.border, lineWidth: 1)
                )
                .disabled(isSubmitting)
            }

            VStack(alignment: .leading, spacing: 6) {
              Text("PASSWORD")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.textMuted)
              SecureField("••••••••", text: $password)
                .textContentType(.password)
                .font(.body)
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(
                  RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(palette.border, lineWidth: 1)
                )
                .disabled(isSubmitting)
                .submitLabel(.go)
                .onSubmit {
                  Task { await submit() }
                }
            }
          } else {
            VStack(alignment: .leading, spacing: 6) {
              Text("PERSONAL BEARER TOKEN")
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.textMuted)
              SecureField("zmx_...", text: $apiToken)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .font(.body)
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .background(palette.surfaceMuted, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(
                  RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(palette.border, lineWidth: 1)
                )
                .disabled(isSubmitting)
                .submitLabel(.go)
                .onSubmit {
                  Task { await submit() }
                }
              Text("Generate a long-lived token in Zhermex Web under Settings → API Tokens.")
                .font(.caption)
                .foregroundStyle(palette.textMuted)
            }
          }

          if let displayError, !displayError.isEmpty {
            Text(displayError)
              .font(.footnote)
              .foregroundStyle(palette.error)
              .fixedSize(horizontal: false, vertical: true)
          }

          Button {
            Task { await submit() }
          } label: {
            HStack(spacing: 8) {
              if isSubmitting {
                ProgressView()
                  .controlSize(.small)
              }
              Text(isSubmitting ? "Signing in…" : "Sign in")
                .font(.subheadline.weight(.semibold))
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 10)
          }
          .buttonStyle(.glassProminent)
          .disabled(isSubmitting)
          .padding(.top, 4)
        }
        .padding(16)
        .background(palette.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
          RoundedRectangle(cornerRadius: 16, style: .continuous)
            .strokeBorder(palette.border, lineWidth: 1)
        )
      }
      .padding(.horizontal, 20)
      .padding(.bottom, 32)
    }
    .scrollDismissesKeyboard(.interactively)
    .background(palette.background.ignoresSafeArea())
  }

  private func checkServer() async {
    isCheckingHealth = true
    healthText = "Checking server…"
    healthOk = nil
    defer { isCheckingHealth = false }

    do {
      let normalized = normalizeServerUrl(serverUrl)
      SettingsStore.shared.setServerUrl(normalized)
      let health = try await ZhermexAPIClient.shared.health(serverUrl: normalized)
      healthOk = true
      healthText = "Reachable · Zhermex v\(health.version)"
    } catch {
      healthOk = false
      healthText = "Unreachable (\(formatNetworkError(error)))"
    }
  }

  private func submit() async {
    guard !isSubmitting else { return }
    localError = nil
    isSubmitting = true
    defer { isSubmitting = false }

    do {
      switch mode {
      case .password:
        guard !username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
          !password.isEmpty
        else {
          localError = "Username and password are required."
          return
        }
        try await auth.loginWithPassword(serverUrl: serverUrl, username: username, password: password)
      case .token:
        try await auth.loginWithToken(serverUrl: serverUrl, token: apiToken)
      }
    } catch {
      localError = formatNetworkError(error)
    }
  }
}
