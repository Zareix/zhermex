import AppIntents
import Foundation

struct ZhermexProfileEntity: AppEntity, Sendable {
  static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Profil Zhermex")
  static let defaultQuery = ZhermexProfileQuery()

  let id: String
  let displayName: String

  var displayRepresentation: DisplayRepresentation {
    DisplayRepresentation(
      title: LocalizedStringResource(stringLiteral: displayName),
      subtitle: LocalizedStringResource(stringLiteral: id)
    )
  }
}

struct ZhermexProfileQuery: EntityQuery, Sendable {
  func entities(for identifiers: [String]) async throws -> [ZhermexProfileEntity] {
    let all = try await fetchAll()
    let idSet = Set(identifiers)
    return all.filter { idSet.contains($0.id) }
  }

  func suggestedEntities() async throws -> [ZhermexProfileEntity] {
    return try await fetchAll()
  }

  private func fetchAll() async throws -> [ZhermexProfileEntity] {
    guard let client = try? ZhermexIntentClient() else { return [] }
    let profiles = (try? await client.listProfiles()) ?? []
    return profiles.map {
      ZhermexProfileEntity(id: $0.slug, displayName: $0.displayName)
    }
  }
}

struct ZhermexSessionEntity: AppEntity, Sendable {
  static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Session Zhermex")
  static let defaultQuery = ZhermexSessionQuery()

  let id: String
  let title: String
  let subtitle: String?

  var displayRepresentation: DisplayRepresentation {
    if let subtitle, !subtitle.isEmpty {
      return DisplayRepresentation(
        title: LocalizedStringResource(stringLiteral: title),
        subtitle: LocalizedStringResource(stringLiteral: subtitle)
      )
    }
    return DisplayRepresentation(title: LocalizedStringResource(stringLiteral: title))
  }
}

struct ZhermexSessionQuery: EntityStringQuery, Sendable {
  func entities(for identifiers: [String]) async throws -> [ZhermexSessionEntity] {
    let sessions = try await fetchRecent(limit: 50)
    let idSet = Set(identifiers)
    return sessions.filter { idSet.contains($0.id) }
  }

  func entities(matching string: String) async throws -> [ZhermexSessionEntity] {
    let trimmed = string.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else {
      return try await suggestedEntities()
    }
    guard let client = try? ZhermexIntentClient() else { return [] }

    let recent = (try? await client.listSessions(limit: 40)) ?? []
    let lowered = trimmed.lowercased()
    var results =
      recent
      .filter { $0.title.lowercased().contains(lowered) }
      .map(Self.mapSession)

    if let searchHits = try? await client.searchSessions(query: trimmed, limit: 15) {
      let existingIds = Set(results.map(\.id))
      for hit in searchHits where !existingIds.contains(hit.sessionId) {
        results.append(
          ZhermexSessionEntity(
            id: hit.sessionId,
            title: hit.sessionTitle.isEmpty ? "Session" : hit.sessionTitle,
            subtitle: hit.snippet
          )
        )
      }
    }
    return results
  }

  func suggestedEntities() async throws -> [ZhermexSessionEntity] {
    return try await fetchRecent(limit: 20)
  }

  private func fetchRecent(limit: Int) async throws -> [ZhermexSessionEntity] {
    guard let client = try? ZhermexIntentClient() else { return [] }
    let sessions = (try? await client.listSessions(limit: limit)) ?? []
    return sessions.map(Self.mapSession)
  }

  private static func mapSession(_ session: ZhermexSessionDTO) -> ZhermexSessionEntity {
    let label = session.title.trimmingCharacters(in: .whitespacesAndNewlines)
    let subtitle: String?
    if session.source == "cron" {
      subtitle = "Cron"
    } else if let model = session.modelOverride, !model.isEmpty {
      subtitle = model
    } else {
      subtitle = nil
    }
    return ZhermexSessionEntity(
      id: session.id,
      title: label.isEmpty ? "Conversation" : label,
      subtitle: subtitle
    )
  }
}
