import Foundation

/// Top-level settings scope, aligned with `SettingsScope` in `web/src/lib/settings-tabs.ts`.
public enum SettingsScope: String, CaseIterable, Codable, Hashable, Identifiable, Sendable {
  case global
  case profile

  public var id: String { rawValue }

  public var displayLabel: String {
    switch self {
    case .global:
      return "Global"
    case .profile:
      return "Profile"
    }
  }

  public var configScope: ConfigScope {
    switch self {
    case .global:
      return .global
    case .profile:
      return .profile
    }
  }

  public var sourceFileLabel: String {
    switch self {
    case .global:
      return "config.yaml"
    case .profile:
      return "profile.yaml"
    }
  }
}

/// Backing storage category for a settings section, mirroring `sourceFile` in `settings-tabs.ts`.
public enum SettingsSourceFile: String, Codable, Hashable, Sendable {
  case configYaml = "config.yaml"
  case profileYaml = "profile.yaml"
  case profileWorkspace = "workspace"
  case account = "account"
}

/// Canonical iOS settings sections, aligned with `GLOBAL_SETTINGS_TABS` and `PROFILE_SETTINGS_TABS`
/// in `web/src/lib/settings-tabs.ts`.
public enum SettingsSectionId: String, CaseIterable, Codable, Hashable, Identifiable, Sendable {
  // Global instance (`config.yaml` & account)
  case systemHealth
  case notifiers
  case integrations
  case profiles
  case tokens
  case globalYaml

  // Profile (`profiles/<slug>/profile.yaml` & workspace)
  case agentWeb
  case memory
  case skills
  case mcp
  case code
  case profileUsage
  case profileYaml

  public var id: String { rawValue }
}

/// Metadata describing a single iOS settings section and its scope.
public struct SettingsSectionMeta: Equatable, Hashable, Identifiable, Sendable {
  public let id: SettingsSectionId
  public let scope: SettingsScope
  public let title: String
  public let subtitle: String
  public let systemImage: String
  public let sourceFile: SettingsSourceFile
  /// Matching tab id in `web/src/lib/settings-tabs.ts`, when a direct web tab exists.
  public let webTabId: String?

  public init(
    id: SettingsSectionId,
    scope: SettingsScope,
    title: String,
    subtitle: String,
    systemImage: String,
    sourceFile: SettingsSourceFile,
    webTabId: String?
  ) {
    self.id = id
    self.scope = scope
    self.title = title
    self.subtitle = subtitle
    self.systemImage = systemImage
    self.sourceFile = sourceFile
    self.webTabId = webTabId
  }
}

/// Catalog of all iOS settings sections partitioned into Global and Profile scopes.
public enum SettingsCatalog {
  public static let allSections: [SettingsSectionMeta] = [
    // Global instance (`config.yaml`)
    SettingsSectionMeta(
      id: .systemHealth,
      scope: .global,
      title: "Server, Providers & OTLP",
      subtitle: "LLM providers, uploads, storage & OTLP",
      systemImage: "server.rack",
      sourceFile: .configYaml,
      webTabId: "observability"
    ),
    SettingsSectionMeta(
      id: .notifiers,
      scope: .global,
      title: "Notifiers & Push",
      subtitle: "APNs push, Live Activities & test notify",
      systemImage: "bell.badge",
      sourceFile: .configYaml,
      webTabId: "notifiers"
    ),
    SettingsSectionMeta(
      id: .integrations,
      scope: .global,
      title: "Integrations",
      subtitle: "T3 Code & GitHub credentials",
      systemImage: "cable.connector",
      sourceFile: .configYaml,
      webTabId: "integrations"
    ),
    SettingsSectionMeta(
      id: .globalYaml,
      scope: .global,
      title: "config.yaml",
      subtitle: "Validated global instance YAML",
      systemImage: "chevron.left.forwardslash.chevron.right",
      sourceFile: .configYaml,
      webTabId: "global-yaml"
    ),
    // Account-wide (`global.db`)
    SettingsSectionMeta(
      id: .profiles,
      scope: .global,
      title: "Profiles",
      subtitle: "Isolated workspaces & avatars",
      systemImage: "person.2",
      sourceFile: .account,
      webTabId: nil
    ),
    SettingsSectionMeta(
      id: .tokens,
      scope: .global,
      title: "API Tokens",
      subtitle: "Manage Bearer tokens for mobile & CLI",
      systemImage: "key.horizontal",
      sourceFile: .account,
      webTabId: "tokens"
    ),
    // Profile (`profile.yaml` & workspace)
    SettingsSectionMeta(
      id: .agentWeb,
      scope: .profile,
      title: "Agent, Alerts & Web",
      subtitle: "Model, notification rules & web tools",
      systemImage: "slider.horizontal.3",
      sourceFile: .profileYaml,
      webTabId: "profile"
    ),
    SettingsSectionMeta(
      id: .memory,
      scope: .profile,
      title: "Memory & Soul",
      subtitle: "MEMORY.md, USER.md, SOUL.md",
      systemImage: "doc.text",
      sourceFile: .profileWorkspace,
      webTabId: nil
    ),
    SettingsSectionMeta(
      id: .skills,
      scope: .profile,
      title: "Skills",
      subtitle: "View, edit and create agent skills",
      systemImage: "sparkles",
      sourceFile: .profileWorkspace,
      webTabId: nil
    ),
    SettingsSectionMeta(
      id: .mcp,
      scope: .profile,
      title: "MCP Servers",
      subtitle: "Connected tools & hot-reload",
      systemImage: "puzzlepiece.extension",
      sourceFile: .profileYaml,
      webTabId: "mcp"
    ),
    SettingsSectionMeta(
      id: .code,
      scope: .profile,
      title: "Code",
      subtitle: "Tracked repos, issue rules & models",
      systemImage: "arrow.triangle.branch",
      sourceFile: .profileYaml,
      webTabId: "code"
    ),
    SettingsSectionMeta(
      id: .profileUsage,
      scope: .profile,
      title: "Usage & Storage",
      subtitle: "Tokens, cost, tools & profile health",
      systemImage: "chart.bar.xaxis",
      sourceFile: .profileWorkspace,
      webTabId: nil
    ),
    SettingsSectionMeta(
      id: .profileYaml,
      scope: .profile,
      title: "profile.yaml",
      subtitle: "Validated YAML for this profile",
      systemImage: "chevron.left.forwardslash.chevron.right",
      sourceFile: .profileYaml,
      webTabId: "profile-yaml"
    )
  ]

  public static let globalSections: [SettingsSectionMeta] = allSections.filter { $0.scope == .global }
  public static let profileSections: [SettingsSectionMeta] = allSections.filter { $0.scope == .profile }

  public static func meta(for id: SettingsSectionId) -> SettingsSectionMeta {
    guard let entry = allSections.first(where: { $0.id == id }) else {
      preconditionFailure("Missing SettingsCatalog metadata for \(id.rawValue)")
    }
    return entry
  }
}

/// Resolves which profile Settings should read and write, matching `targetProfile` in `SettingsPage.tsx`.
/// Prefers `selectedSlug` if present in `profiles`; otherwise falls back to `activeProfile` or the first one.
public func resolveSettingsTargetProfile(
  selectedSlug: String?,
  activeProfile: ProfileRecord?,
  profiles: [ProfileRecord]
) -> ProfileRecord? {
  if let selectedSlug, !selectedSlug.isEmpty,
    let selected = profiles.first(where: { $0.slug == selectedSlug })
  {
    return selected
  }
  if let activeSlug = activeProfile?.slug,
    let matchedActive = profiles.first(where: { $0.slug == activeSlug })
  {
    return matchedActive
  }
  return activeProfile ?? profiles.first
}
