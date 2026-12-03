import AppIntents
import Foundation

struct OpenSessionIntent: AppIntent {
  static let title: LocalizedStringResource = "Ouvrir une session Zhermex"
  static let description = IntentDescription(
    "Ouvre une conversation Zhermex existante directement dans l'application."
  )
  static let openAppWhenRun: Bool = true

  @Parameter(
    title: "Session",
    requestValueDialog: IntentDialog("Quelle session Zhermex ouvrir ?")
  )
  var session: ZhermexSessionEntity

  @Parameter(
    title: "Profil",
    description: "Profil contenant cette session"
  )
  var profile: ZhermexProfileEntity?

  static var parameterSummary: some ParameterSummary {
    Summary("Ouvrir la session \(\.$session)") {
      \.$profile
    }
  }

  func perform() async throws -> some IntentResult {
    if let url = ZhermexDeepLinkDispatcher.buildSessionURL(
      sessionId: session.id,
      title: session.title,
      profileSlug: profile?.id
    ) {
      ZhermexDeepLinkDispatcher.dispatch(url: url)
    }
    return .result()
  }
}
