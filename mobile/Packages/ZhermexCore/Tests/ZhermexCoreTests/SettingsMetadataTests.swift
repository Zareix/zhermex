import Foundation
import Testing

@testable import ZhermexCore

@Suite("SettingsMetadata")
struct SettingsMetadataTests {
  private func makeProfile(slug: String, displayName: String) -> ProfileRecord {
    ProfileRecord(
      id: "prof-\(slug)",
      ownerUserId: "user-1",
      slug: slug,
      displayName: displayName,
      enabled: true,
      createdAt: "2026-12-01T00:00:00Z",
      avatar: nil
    )
  }

  @Test("Catalog covers every SettingsSectionId exactly once and partitions cleanly by scope")
  func catalogCoversAllSections() {
    let ids = SettingsCatalog.allSections.map(\.id)
    #expect(Set(ids).count == SettingsSectionId.allCases.count)
    #expect(ids.count == SettingsSectionId.allCases.count)

    let globalIds = Set(SettingsCatalog.globalSections.map(\.id))
    let profileIds = Set(SettingsCatalog.profileSections.map(\.id))
    #expect(globalIds.isDisjoint(with: profileIds))
    #expect(globalIds.union(profileIds) == Set(SettingsSectionId.allCases))
  }

  @Test("Global sections use config.yaml or account storage, matching web GLOBAL_SETTINGS_TABS")
  func globalSectionsAlignment() {
    for section in SettingsCatalog.globalSections {
      #expect(section.scope == .global)
      #expect(section.sourceFile == .configYaml || section.sourceFile == .account)
    }
    #expect(SettingsCatalog.meta(for: .integrations).webTabId == "integrations")
    #expect(SettingsCatalog.meta(for: .notifiers).webTabId == "notifiers")
    #expect(SettingsCatalog.meta(for: .systemHealth).webTabId == "observability")
    #expect(SettingsCatalog.meta(for: .tokens).webTabId == "tokens")
    #expect(SettingsCatalog.meta(for: .globalYaml).webTabId == "global-yaml")
    #expect(SettingsCatalog.meta(for: .profiles).scope == .global)
  }

  @Test("Profile sections use profile.yaml or workspace storage, matching web PROFILE_SETTINGS_TABS")
  func profileSectionsAlignment() {
    for section in SettingsCatalog.profileSections {
      #expect(section.scope == .profile)
      #expect(section.sourceFile == .profileYaml || section.sourceFile == .profileWorkspace)
    }
    #expect(SettingsCatalog.meta(for: .agentWeb).webTabId == "profile")
    #expect(SettingsCatalog.meta(for: .mcp).webTabId == "mcp")
    #expect(SettingsCatalog.meta(for: .code).webTabId == "code")
    #expect(SettingsCatalog.meta(for: .profileYaml).webTabId == "profile-yaml")
    #expect(SettingsCatalog.meta(for: .memory).scope == .profile)
    #expect(SettingsCatalog.meta(for: .skills).scope == .profile)
    #expect(SettingsCatalog.meta(for: .profileUsage).scope == .profile)
  }

  @Test("SettingsScope maps cleanly to ConfigScope and YAML file labels")
  func scopeMapping() {
    #expect(SettingsScope.global.configScope == .global)
    #expect(SettingsScope.global.sourceFileLabel == "config.yaml")
    #expect(SettingsScope.profile.configScope == .profile)
    #expect(SettingsScope.profile.sourceFileLabel == "profile.yaml")
  }

  @Test("Target profile resolver prefers selected slug, then active profile, then first profile")
  func targetProfileResolution() {
    let personal = makeProfile(slug: "personal", displayName: "Personal")
    let work = makeProfile(slug: "work", displayName: "Work")
    let profiles = [personal, work]

    #expect(
      resolveSettingsTargetProfile(selectedSlug: "work", activeProfile: personal, profiles: profiles)?.slug
        == "work"
    )
    #expect(
      resolveSettingsTargetProfile(selectedSlug: nil, activeProfile: personal, profiles: profiles)?.slug
        == "personal"
    )
    #expect(
      resolveSettingsTargetProfile(selectedSlug: "deleted", activeProfile: work, profiles: profiles)?.slug
        == "work"
    )
    #expect(
      resolveSettingsTargetProfile(selectedSlug: "", activeProfile: nil, profiles: profiles)?.slug
        == "personal"
    )
    #expect(
      resolveSettingsTargetProfile(selectedSlug: nil, activeProfile: personal, profiles: [])?.slug
        == "personal"
    )
    #expect(resolveSettingsTargetProfile(selectedSlug: nil, activeProfile: nil, profiles: []) == nil)
  }
}
