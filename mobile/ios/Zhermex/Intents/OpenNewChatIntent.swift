import AppIntents
import Foundation

struct OpenNewChatIntent: AppIntent {
  static let title: LocalizedStringResource = "Nouveau chat Zhermex"
  static let description = IntentDescription(
    "Ouvre Zhermex directement sur un nouveau chat, avec un message pré-rempli optionnel."
  )
  static let openAppWhenRun: Bool = true

  @Parameter(
    title: "Message",
    description: "Message pré-rempli optionnel dans le champ de saisie"
  )
  var prompt: String?

  @Parameter(
    title: "Envoyer immédiatement",
    default: false
  )
  var autoSend: Bool

  @Parameter(
    title: "Profil",
    description: "Profil Zhermex à ouvrir"
  )
  var profile: ZhermexProfileEntity?

  @Parameter(
    title: "Modèle",
    description: "Modèle IA optionnel pour ce chat"
  )
  var model: String?

  static var parameterSummary: some ParameterSummary {
    Summary("Ouvrir un nouveau chat Zhermex") {
      \.$prompt
      \.$autoSend
      \.$profile
      \.$model
    }
  }

  func perform() async throws -> some IntentResult {
    if let url = ZhermexDeepLinkDispatcher.buildNewChatURL(
      prompt: prompt,
      autoSend: autoSend,
      profileSlug: profile?.id,
      model: model
    ) {
      ZhermexDeepLinkDispatcher.dispatch(url: url)
    }
    return .result()
  }
}
