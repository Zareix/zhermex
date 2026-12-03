import AppIntents
import Foundation

struct AskZhermexIntent: AppIntent {
  static let title: LocalizedStringResource = "Demander à Zhermex"
  static let description = IntentDescription(
    "Envoie un message à Zhermex en arrière-plan et retourne la réponse texte."
  )
  static let openAppWhenRun: Bool = false

  @Parameter(
    title: "Message",
    requestValueDialog: IntentDialog("Que voulez-vous demander à Zhermex ?")
  )
  var prompt: String

  @Parameter(
    title: "Session",
    description: "Continuer une conversation existante (laisser vide pour une nouvelle conversation)"
  )
  var session: ZhermexSessionEntity?

  @Parameter(
    title: "Profil",
    description: "Profil Zhermex à utiliser (défaut : profil actif)"
  )
  var profile: ZhermexProfileEntity?

  @Parameter(
    title: "Modèle",
    description: "Modèle IA optionnel pour cette demande"
  )
  var model: String?

  static var parameterSummary: some ParameterSummary {
    Summary("Demander \(\.$prompt) à Zhermex") {
      \.$session
      \.$profile
      \.$model
    }
  }

  func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
    let client = try ZhermexIntentClient()
    let result = try await client.ask(
      prompt: prompt,
      sessionId: session?.id,
      profileSlug: profile?.id,
      modelOverride: model
    )
    return .result(
      value: result.reply,
      dialog: IntentDialog(stringLiteral: result.reply)
    )
  }
}
