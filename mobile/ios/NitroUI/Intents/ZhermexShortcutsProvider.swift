import AppIntents

struct ZhermexShortcutsProvider: AppShortcutsProvider {
  static var appShortcuts: [AppShortcut] {
    AppShortcut(
      intent: AskZhermexIntent(),
      phrases: [
        "Demander à \(.applicationName)",
        "Poser une question à \(.applicationName)",
        "Ask \(.applicationName)",
      ],
      shortTitle: "Demander à Zhermex",
      systemImageName: "brain.head.profile"
    )

    AppShortcut(
      intent: OpenNewChatIntent(),
      phrases: [
        "Nouveau chat dans \(.applicationName)",
        "Ouvrir \(.applicationName)",
        "New chat in \(.applicationName)",
      ],
      shortTitle: "Nouveau chat",
      systemImageName: "square.and.pencil"
    )

    AppShortcut(
      intent: OpenSessionIntent(),
      phrases: [
        "Ouvrir une session dans \(.applicationName)",
        "Reprendre un chat dans \(.applicationName)",
        "Open session in \(.applicationName)",
      ],
      shortTitle: "Ouvrir une session",
      systemImageName: "bubble.left.and.bubble.right"
    )
  }
}
