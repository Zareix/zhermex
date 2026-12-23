import BotAvatarsKit
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers
import ZhermexCore

struct ChatView: View {
  let route: ChatRoute

  @Environment(AuthStore.self) private var auth
  @Environment(AppRouter.self) private var router
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.scenePhase) private var scenePhase
  @Environment(\.dismiss) private var dismiss

  @State private var controller = ChatSessionController()

  @State private var showSessionActions = false
  @State private var showModelPicker = false
  @State private var showSendChoice = false
  @State private var showPhotosPicker = false
  @State private var selectedPhotoItems: [PhotosPickerItem] = []
  @State private var showFileImporter = false
  @State private var showCamera = false
  @State private var previewAttachment: AttachmentPreviewItem?
  @State private var cronViewOverride: CronViewMode?
  @State private var isFollowingBottom = true
  @State private var isNearBottom = true
  @State private var isUserScrolling = false
  @State private var viewportWidth: CGFloat = 0

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)
    let navTitle = controller.resolvedTitle(fallback: route.title)
    let isCron = isCronSession(controller.session)
    let effectiveCronMode: CronViewMode =
      isCron
      ? (cronViewOverride
        ?? defaultCronViewMode(session: controller.session, messages: controller.messages))
      : .thread
    let isSimplifiedCron = isCron && effectiveCronMode == .simplified
    let cronOutputMessage = isSimplifiedCron ? selectCronOutputMessage(from: controller.messages) : nil

    Group {
      if route.sessionId != nil && controller.session == nil && controller.error == nil {
        VStack(spacing: 8) {
          ProgressView()
          Text("Syncing messages from Zhermex…")
            .font(.footnote)
            .foregroundStyle(palette.textMuted)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
      } else if controller.showGreeting {
        greetingView(palette: palette)
      } else if isSimplifiedCron, let cronSession = controller.session {
        CronResultView(
          session: cronSession,
          outputMessage: cronOutputMessage,
          isRunning: controller.isRunActive,
          streamText: controller.streamStore.text,
          activeError: controller.error ?? controller.streamStore.error,
          durationLabel: cronOutputMessage.flatMap { controller.durationLabels[$0.id] },
          onPreviewAttachment: { item in
            previewAttachment = item
          },
          onSwitchToThread: {
            cronViewOverride = .thread
          }
        )
      } else {
        timelineView(palette: palette)
      }
    }
    .background(palette.background.ignoresSafeArea())
    .background(InteractivePopGestureEnabler())
    .onGeometryChange(for: CGFloat.self) {
      $0.size.width
    } action: {
      viewportWidth = $0
    }
    .navigationTitle("")
    .navigationBarTitleDisplayMode(.inline)
    .navigationBarBackButtonHidden(true)
    .toolbar(.hidden, for: .tabBar)
    .toolbar {
      ToolbarItem(placement: .topBarLeading) {
        let trailingReserve: CGFloat = (isCron ? 144 : 92) + (controller.sessionId == nil ? -48 : 0)
        let headerWidth = viewportWidth > 0 ? max(160, viewportWidth - trailingReserve) : nil
        headerIdentityView(
          title: isSimplifiedCron ? cleanCronTitle(controller.session?.title ?? navTitle) : navTitle,
          palette: palette
        )
        .frame(width: headerWidth, alignment: .leading)
      }
      .sharedBackgroundVisibility(.hidden)

      if isCron {
        ToolbarItem(placement: .topBarTrailing) {
          Button {
            cronViewOverride = isSimplifiedCron ? .thread : .simplified
          } label: {
            Image(
              systemName: isSimplifiedCron
                ? "bubble.left.and.text.bubble.right"
                : "doc.plaintext"
            )
          }
          .accessibilityLabel(
            isSimplifiedCron ? "Switch to full thread" : "Switch to simplified view"
          )
        }
      }

      if controller.sessionId != nil {
        ToolbarItem(placement: .topBarTrailing) {
          Button {
            showSessionActions = true
          } label: {
            Image(systemName: "ellipsis")
          }
          .accessibilityLabel("Session options")
        }
      }
    }
    .safeAreaInset(edge: .bottom, spacing: 0) {
      if !isSimplifiedCron {
        composerDock(palette: palette)
      }
    }
    .task(id: route.nonce) {
      cronViewOverride = nil
      await controller.configure(
        route: route,
        router: router,
        profileAvatar: auth.activeProfile?.avatar,
        onSessionDeleted: { dismiss() }
      )
    }
    .onChange(of: auth.profileVersion) { _, _ in
      Task { await controller.refreshSkills() }
    }
    .onChange(of: scenePhase) { _, phase in
      if phase == .active {
        controller.handleForegroundResume()
      }
    }
    .onDisappear {
      controller.cleanup()
    }
    .sheet(isPresented: $showSessionActions) {
      if let sid = controller.sessionId {
        SessionActionsSheet(
          sessionId: sid,
          initialTitle: controller.resolvedTitle(fallback: "Chat"),
          currentModelOverride: controller.activeModel,
          onTitleChanged: { nextTitle in
            controller.applyLocalTitleUpdate(nextTitle)
          },
          onModelChanged: { nextModel in
            controller.applyLocalModelUpdate(nextModel)
          },
          onCompacted: {
            Task { await controller.refreshMessages() }
          },
          onDeleted: {
            dismiss()
          }
        )
      }
    }
    .sheet(isPresented: $showModelPicker) {
      ModelPickerSheet(
        sessionId: controller.sessionId,
        currentModel: controller.activeModel
      ) { selectedModel in
        controller.applyLocalModelUpdate(selectedModel)
      }
    }
    .sheet(isPresented: $showSendChoice) {
      SendChoiceSheet { choice in
        Task {
          switch choice {
          case .steer:
            await controller.sendDraft(steerIfRunning: true)
          case .queue:
            await controller.queueDraft()
          }
        }
      }
    }
    .photosPicker(
      isPresented: $showPhotosPicker,
      selection: $selectedPhotoItems,
      maxSelectionCount: max(1, controller.remainingAttachmentSlots),
      matching: .images
    )
    .onChange(of: selectedPhotoItems) { _, items in
      guard !items.isEmpty else { return }
      selectedPhotoItems = []
      Task { await controller.handlePickedPhotos(items) }
    }
    .fileImporter(
      isPresented: $showFileImporter,
      allowedContentTypes: [.item],
      allowsMultipleSelection: true
    ) { result in
      switch result {
      case .success(let urls):
        Task { await controller.handleImportedFiles(urls) }
      case .failure(let err):
        controller.attachmentNotice = formatNetworkError(err)
      }
    }
    .fullScreenCover(isPresented: $showCamera) {
      CameraCaptureView { image in
        if let image {
          controller.handleCapturedImage(image)
        }
      }
      .ignoresSafeArea()
    }
    .sheet(item: $previewAttachment) { item in
      AttachmentPreviewSheet(item: item)
    }
  }

  // MARK: - Subviews

  @ViewBuilder
  private func headerIdentityView(title: String, palette: ZhermexPalette) -> some View {
    let profileName = auth.activeProfile?.displayName ?? "Zhermex"
    let avatarState: BotAvatarState =
      (controller.isRunActive || controller.streamStore.isRunning || controller.isSending)
      ? .working
      : .default

    HStack(spacing: 10) {
      ZhermexBotAvatar(
        profile: auth.activeProfile,
        size: 30,
        state: avatarState,
        paused: false
      )

      VStack(alignment: .leading, spacing: 1) {
        Text(title)
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(palette.text)
          .lineLimit(1)
          .truncationMode(.tail)
        Text(profileName)
          .font(.caption)
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
          .truncationMode(.tail)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .accessibilityElement(children: .combine)
    .accessibilityLabel("\(title), \(profileName)")
  }

  @ViewBuilder
  private func greetingView(palette: ZhermexPalette) -> some View {
    VStack(spacing: 12) {
      ZhermexBotAvatar(profile: auth.activeProfile, size: 72)
      Text("Zhermex")
        .font(.largeTitle.weight(.semibold))
        .foregroundStyle(palette.text)
      Text("Ask anything and zhermex will get it done.")
        .font(.subheadline)
        .foregroundStyle(palette.textMuted)
        .multilineTextAlignment(.center)
    }
    .padding(.horizontal, 28)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .contentShape(Rectangle())
    .onTapGesture {
      dismissKeyboard()
    }
  }

  @ViewBuilder
  private func timelineView(palette: ZhermexPalette) -> some View {
    ScrollViewReader { proxy in
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 14) {
          if let summary = controller.session?.summary, !summary.isEmpty {
            LocalCollapsibleBlock(
              title: "Compacted conversation summary",
              subtitle: "context",
              statusColor: palette.accent
            ) {
              Image(systemName: "text.justify.left")
                .font(.caption.weight(.medium))
                .foregroundStyle(palette.textMuted)
            } content: {
              Text(summary)
                .font(.footnote)
                .foregroundStyle(palette.textMuted)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
          }

          let uncommittedLiveTools = filterUncommittedLiveToolCalls(
            controller.streamStore.toolCalls,
            committedToolCallIds: controller.committedToolCallIds
          )
          let timeline = buildChatTimeline(
            messages: controller.messages,
            liveUncommittedTools: uncommittedLiveTools,
            liveThinking: controller.streamStore.hasThinking && controller.streamStore.thinkingDone
              ? controller.streamStore.fullThinkingText
              : "",
            includeLiveTools: controller.showLiveAssistant && controller.streamStore.text.isEmpty
          )

          if timeline.items.isEmpty && !controller.showLiveAssistant {
            VStack(spacing: 6) {
              Text(
                controller.sessionId != nil
                  ? "Send a message to start this conversation."
                  : "Ask anything — detached agent runs stream live over SSE."
              )
              .font(.subheadline)
              .foregroundStyle(palette.textMuted)
              .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 48)
          } else {
            ForEach(timeline.items) { item in
              switch item {
              case .message(_, let msg, let omitToolCalls, let omitThinking):
                ChatMessageRow(
                  message: msg,
                  toolResults: controller.toolResults,
                  streamStore: controller.streamStore,
                  durationLabel: controller.durationLabels[msg.id],
                  omitToolCalls: omitToolCalls,
                  omitThinking: omitThinking,
                  animateEntry: controller.messageAnimationIds.contains(msg.id),
                  onPreviewAttachment: { previewItem in
                    previewAttachment = previewItem
                  }
                )
              case .toolGroup(_, let steps, _, let lastMessageId):
                VStack(alignment: .leading, spacing: 6) {
                  ToolCallGroupView(
                    steps: steps,
                    toolResults: controller.toolResults,
                    streamStore: controller.streamStore
                  )
                  if let lastMessageId,
                    let durationLabel = controller.durationLabels[lastMessageId],
                    !durationLabel.isEmpty
                  {
                    Text(durationLabel)
                      .font(.caption.monospacedDigit())
                      .foregroundStyle(palette.textMuted)
                      .padding(.top, 2)
                  }
                }
              }
            }
          }

          if controller.showLiveAssistant {
            ChatLiveTurnView(
              store: controller.streamStore,
              committedToolCallIds: controller.committedToolCallIds,
              skipUncommittedTools: timeline.consumedLiveTools,
              skipThinking: timeline.consumedLiveThinking
            )
          }

          if let activeError = controller.error ?? controller.streamStore.error, !activeError.isEmpty {
            Text(activeError)
              .font(.footnote)
              .foregroundStyle(palette.error)
              .textSelection(.enabled)
              .padding(12)
              .frame(maxWidth: .infinity, alignment: .leading)
              .background(palette.surface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
              .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                  .strokeBorder(palette.error, lineWidth: 1)
              )
          }

          Color.clear
            .frame(height: 4)
            .id("bottom-anchor")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
      }
      .defaultScrollAnchor(.bottom)
      .scrollDismissesKeyboard(.interactively)
      .scrollEdgeEffectStyle(.soft, for: .top)
      .onScrollPhaseChange { _, newPhase in
        let userActive = newPhase == .interacting || newPhase == .decelerating
        isUserScrolling = userActive
        if userActive && !isNearBottom {
          isFollowingBottom = false
        }
      }
      .onScrollGeometryChange(for: Bool.self) { geo in
        let distanceFromBottom = geo.contentSize.height - geo.visibleRect.maxY
        return geo.contentSize.height <= geo.visibleRect.height + 24 || distanceFromBottom <= 64
      } action: { _, nearBottom in
        isNearBottom = nearBottom
        if nearBottom {
          isFollowingBottom = true
        } else if isUserScrolling {
          isFollowingBottom = false
        }
      }
      .onChange(of: controller.forceScrollTrigger) { _, _ in
        isFollowingBottom = true
        isNearBottom = true
        withAnimation(.easeOut(duration: 0.2)) {
          proxy.scrollTo("bottom-anchor", anchor: .bottom)
        }
      }
      .onChange(of: controller.scrollTrigger) { _, _ in
        guard isFollowingBottom else { return }
        withAnimation(.easeOut(duration: 0.2)) {
          proxy.scrollTo("bottom-anchor", anchor: .bottom)
        }
      }
      .onChange(of: controller.streamStore.text.count) { _, _ in
        guard isFollowingBottom else { return }
        proxy.scrollTo("bottom-anchor", anchor: .bottom)
      }
      .onChange(of: controller.streamStore.toolCalls.count) { _, _ in
        guard isFollowingBottom else { return }
        withAnimation(.easeOut(duration: 0.15)) {
          proxy.scrollTo("bottom-anchor", anchor: .bottom)
        }
      }
      .onChange(of: controller.streamStore.hasThinking) { _, _ in
        guard isFollowingBottom else { return }
        withAnimation(.easeOut(duration: 0.15)) {
          proxy.scrollTo("bottom-anchor", anchor: .bottom)
        }
      }
      .overlay(alignment: .bottom) {
        if !isNearBottom {
          followBottomButton(palette: palette) {
            isFollowingBottom = true
            isNearBottom = true
            withAnimation(.snappy(duration: 0.25)) {
              proxy.scrollTo("bottom-anchor", anchor: .bottom)
            }
          }
          .padding(.bottom, 10)
          .transition(.scale(scale: 0.85).combined(with: .opacity))
        }
      }
      .animation(.snappy(duration: 0.2), value: isNearBottom)
    }
  }

  @ViewBuilder
  private func followBottomButton(palette: ZhermexPalette, action: @escaping () -> Void) -> some View {
    let isStreaming = controller.streamStore.isRunning
    Button(action: action) {
      if isStreaming {
        HStack(spacing: 6) {
          Image(systemName: "arrow.down")
            .font(.footnote.weight(.semibold))
          Text("Follow")
            .font(.footnote.weight(.semibold))
        }
        .foregroundStyle(palette.text)
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
        .glassEffect(.regular.interactive(), in: .capsule)
      } else {
        Image(systemName: "arrow.down")
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(palette.text)
          .frame(width: 38, height: 38)
          .glassEffect(.regular.interactive(), in: .circle)
      }
    }
    .buttonStyle(.plain)
    .accessibilityLabel(isStreaming ? "Resume following thread" : "Scroll to bottom")
  }

  @ViewBuilder
  private func composerDock(palette: ZhermexPalette) -> some View {
    VStack(spacing: 8) {
      if let runId = controller.streamStore.activeRunId,
        !controller.streamStore.pendingSecrets.isEmpty
      {
        ForEach(controller.streamStore.pendingSecrets) { secretReq in
          SecretPromptCard(
            runId: runId,
            request: secretReq,
            palette: palette,
            onResolved: { requestId in
              controller.streamStore.markSecretResolved(requestId)
            }
          )
        }
      }

      if !controller.queuedMessages.isEmpty {
        queuedBar(palette: palette)
      }

      if let notice = controller.attachmentNotice, !notice.isEmpty {
        HStack(spacing: 8) {
          Text(notice)
            .font(.caption)
            .foregroundStyle(palette.error)
            .frame(maxWidth: .infinity, alignment: .leading)
          Button {
            controller.attachmentNotice = nil
          } label: {
            Image(systemName: "xmark")
              .font(.caption.weight(.semibold))
              .foregroundStyle(palette.textMuted)
          }
          .buttonStyle(.plain)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(palette.surface, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(
          RoundedRectangle(cornerRadius: 12, style: .continuous)
            .strokeBorder(palette.error, lineWidth: 1)
        )
      }

      ChatComposerView(
        text: $controller.draftText,
        draftAttachments: controller.draftAttachments,
        availableSkills: controller.availableSkills,
        modelLabel: controller.activeModel ?? controller.defaultModelLabel,
        statusColor: statusDotColor(palette: palette),
        isRunning: controller.isRunActive,
        isSending: controller.isSending,
        canSend: controller.canSend,
        visionBlocked: controller.supportsVision == false && !controller.hasVisionFallback,
        onSelectAttachment: { action in
          switch action {
          case .photoLibrary:
            dismissKeyboard()
            showPhotosPicker = true
          case .camera:
            dismissKeyboard()
            showCamera = true
          case .files:
            dismissKeyboard()
            showFileImporter = true
          case .pasteClipboard:
            controller.pasteFromClipboard()
          }
        },
        onTapModel: {
          dismissKeyboard()
          showModelPicker = true
        },
        onRemoveAttachment: { localId in
          controller.removeDraftAttachment(localId: localId)
        },
        onPreviewAttachment: { item in
          previewAttachment = AttachmentPreviewItem(
            id: item.localId,
            remoteId: item.uploadedRecord?.id,
            localData: item.data,
            filename: item.filename,
            mimeType: item.mimeType,
            sizeBytes: item.sizeBytes,
            isImage: item.isImage
          )
        },
        onSend: {
          if controller.isRunActive {
            showSendChoice = true
          } else {
            Task { await controller.sendDraft(steerIfRunning: false) }
          }
        },
        onStop: {
          Task { await controller.cancelActiveRun() }
        }
      )
    }
    .padding(.horizontal, 12)
    .padding(.top, 4)
    .padding(.bottom, 8)
  }

  @ViewBuilder
  private func queuedBar(palette: ZhermexPalette) -> some View {
    VStack(alignment: .leading, spacing: 6) {
      HStack {
        Label("Queued (\(controller.queuedMessages.count))", systemImage: "tray.full")
          .font(.caption.weight(.semibold))
          .foregroundStyle(palette.textMuted)
        Spacer()
        if !controller.streamStore.isRunning {
          Button("Send now") {
            Task { await controller.drainQueue() }
          }
          .font(.caption.weight(.semibold))
        }
      }

      ScrollView(.horizontal, showsIndicators: false) {
        HStack(spacing: 6) {
          ForEach(controller.queuedMessages) { item in
            HStack(spacing: 6) {
              Text(queuedPreview(item))
                .font(.caption)
                .foregroundStyle(palette.text)
                .lineLimit(1)
                .frame(maxWidth: 160)
              Button {
                Task { await controller.removeQueuedMessage(item.id) }
              } label: {
                Image(systemName: "xmark")
                  .font(.caption2.weight(.semibold))
                  .foregroundStyle(palette.textMuted)
              }
              .buttonStyle(.plain)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(palette.surfaceMuted, in: Capsule())
          }
        }
      }
    }
    .padding(.horizontal, 12)
    .padding(.vertical, 8)
    .background(palette.surface.opacity(0.95), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 16, style: .continuous)
        .strokeBorder(palette.border, lineWidth: 1)
    )
  }

  private func statusDotColor(palette: ZhermexPalette) -> Color {
    if controller.sessionId == nil { return palette.textMuted }
    if controller.streamStore.isRunning { return palette.warning }
    if controller.streamStore.connected { return palette.success }
    return palette.textMuted
  }

  private func queuedPreview(_ q: QueuedMessageRecord) -> String {
    let text = q.parts.compactMap { part in
      if case .text(let s) = part { return s }
      return nil
    }
    .joined(separator: " ")
    .trimmingCharacters(in: .whitespacesAndNewlines)

    let attCount = q.parts.filter {
      if case .attachment = $0 { return true }
      return false
    }.count

    var segments: [String] = []
    if attCount > 0 { segments.append("📎 \(attCount)") }
    if !text.isEmpty { segments.append(text) }
    return segments.isEmpty ? "(empty)" : segments.joined(separator: " · ")
  }

  private func dismissKeyboard() {
    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
  }
}

// MARK: - Controller

@Observable
final class ChatSessionController {
  var sessionId: String?
  var session: SessionRecord?
  var messages: [MessageRecord] = []
  var runs: [RunRecord] = []
  var queuedMessages: [QueuedMessageRecord] = []

  var draftText = ""
  var draftAttachments: [DraftAttachment] = []
  var availableSkills: [SkillInfo] = []
  var attachmentNotice: String?

  var defaultModelLabel = "Default model"
  var pendingModelOverride: String?
  var supportsVision: Bool?
  var hasVisionFallback = false

  var isLoading = false
  var isSending = false
  var error: String?
  var scrollTrigger = 0
  var forceScrollTrigger = 0
  var messageAnimationIds: Set<String> = []

  let streamStore = SessionStreamStore()
  private var streamClient: SessionStreamClient?
  private var router: AppRouter?
  private var onSessionDeleted: (() -> Void)?
  private var profileAvatar: ProfileAvatar?
  private var handledNonce: String?
  private var refetchTask: Task<Void, Never>?

  private var maxFileBytes = AttachmentDefaults.maxFileBytes
  private var maxFilesPerMessage = AttachmentDefaults.maxFilesPerMessage
  private var maxMessageTotalBytes = AttachmentDefaults.maxMessageTotalBytes

  var activeModel: String? {
    session?.modelOverride ?? pendingModelOverride
  }

  var isRunActive: Bool {
    streamStore.isRunning && streamStore.activeRunId != nil
  }

  var showLiveAssistant: Bool {
    streamStore.isRunning || streamStore.hasLiveContent
  }

  var showGreeting: Bool {
    sessionId == nil
      && !isLoading
      && messages.isEmpty
      && !showLiveAssistant
      && (error ?? streamStore.error) == nil
  }

  var canSend: Bool {
    let hasText = !draftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    let hasReadyAttachment = draftAttachments.contains { $0.uploadedRecord != nil }
    let isUploading = draftAttachments.contains(where: \.isUploading)
    return !isSending && !isUploading && (hasText || hasReadyAttachment)
  }

  var remainingAttachmentSlots: Int {
    max(0, maxFilesPerMessage - draftAttachments.count)
  }

  var committedToolCallIds: Set<String> {
    collectCommittedToolCallIds(messages)
  }

  var toolResults: [String: ToolResultEntry] {
    var map: [String: ToolResultEntry] = [:]
    for msg in messages where msg.role == .tool {
      for part in msg.parts {
        if case .toolResult(let callId, let content, let isError) = part {
          map[callId] = ToolResultEntry(content: content, isError: isError)
        }
      }
    }
    return map
  }

  var durationLabels: [String: String] {
    turnDurationLabelsByMessage(
      runs: runs,
      messages: messages,
      activeRunId: streamStore.isRunning ? streamStore.activeRunId : nil,
      lastCompletion: streamStore.lastCompletion
    )
  }

  private func markEntryAnimation(_ ids: Set<String>) {
    guard !ids.isEmpty else { return }
    messageAnimationIds.formUnion(ids)
    Task { [weak self] in
      try? await Task.sleep(for: .milliseconds(700))
      self?.messageAnimationIds.subtract(ids)
    }
  }

  func resolvedTitle(fallback: String) -> String {
    if let title = session?.title, !title.isEmpty {
      return title
    }
    return fallback
  }

  // MARK: - Lifecycle & Configuration

  func configure(
    route: ChatRoute,
    router: AppRouter,
    profileAvatar: ProfileAvatar? = nil,
    onSessionDeleted: @escaping () -> Void
  ) async {
    self.router = router
    self.profileAvatar = profileAvatar
    self.onSessionDeleted = onSessionDeleted

    guard handledNonce != route.nonce else { return }
    handledNonce = route.nonce

    cleanupStreamOnly()

    sessionId = route.sessionId
    session = nil
    messages = []
    runs = []
    queuedMessages = []
    messageAnimationIds = []
    error = nil
    pendingModelOverride = route.modelOverride
    isLoading = route.sessionId != nil

    if let sid = route.sessionId {
      async let configTask: Void = loadConfig()
      async let sessionTask: Void = loadSessionDetail(id: sid)
      _ = await (configTask, sessionTask)
    } else {
      await loadConfig()
      let prompt = route.initialPrompt?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      if !prompt.isEmpty {
        if route.autoSend {
          draftText = ""
          await sendContent(rawText: prompt, attachments: [], steerIfRunning: false)
        } else {
          draftText = prompt
        }
      } else {
        draftText = ""
      }
    }
  }

  func handleForegroundResume() {
    streamClient?.reconnectNow()
    if sessionId != nil {
      Task { await refreshMessages() }
    }
  }

  func cleanup() {
    cleanupStreamOnly()
    for draft in draftAttachments {
      if let record = draft.uploadedRecord {
        Task { try? await ZhermexAPIClient.shared.deleteAttachment(id: record.id) }
      }
    }
    draftAttachments.removeAll()
  }

  private func cleanupStreamOnly() {
    refetchTask?.cancel()
    refetchTask = nil
    streamClient?.disconnect()
    streamClient = nil
    streamStore.dispose()
    streamStore.reset()
  }

  // MARK: - Session Loading & Stream

  private func loadConfig() async {
    async let skillsTask: [SkillInfo]? = try? ZhermexAPIClient.shared.listSkills()
    do {
      let cfg = try await ZhermexAPIClient.shared.getConfig()
      defaultModelLabel = cfg.profile.model.name
      if let uploads = cfg.global?.uploads {
        maxFileBytes = uploads.maxFileBytes
        maxFilesPerMessage = uploads.maxFilesPerMessage
        maxMessageTotalBytes = uploads.maxMessageTotalBytes
      }
      hasVisionFallback = cfg.profile.visionModel != nil
      await refreshVisionCapability(cfg: cfg, modelOverride: activeModel)
    } catch {
      // Non-fatal
    }
    if let fetchedSkills = await skillsTask {
      availableSkills = fetchedSkills
    }
  }

  func refreshSkills() async {
    if let fetchedSkills = try? await ZhermexAPIClient.shared.listSkills() {
      availableSkills = fetchedSkills
    }
  }

  private func refreshVisionCapability(cfg: ConfigFullResponse? = nil, modelOverride: String?) async {
    do {
      let resolvedCfg: ConfigFullResponse
      if let cfg {
        resolvedCfg = cfg
      } else {
        resolvedCfg = try await ZhermexAPIClient.shared.getConfig()
      }
      let model = modelOverride ?? resolvedCfg.profile.model.name
      guard !model.isEmpty else {
        supportsVision = nil
        return
      }
      let modelsRes = try await ZhermexAPIClient.shared.listProviderModels(
        provider: resolvedCfg.profile.model.provider)
      if modelsRes.supported {
        supportsVision = modelsRes.models.first(where: { $0.id == model })?.supportsVision
      } else {
        supportsVision = nil
      }
    } catch {
      // Non-fatal
    }
  }

  private func loadSessionDetail(id: String) async {
    isLoading = true
    defer { isLoading = false }

    do {
      async let detailTask = ZhermexAPIClient.shared.getSession(id: id)
      async let queueTask = fetchQueue(for: id)
      let detail = try await detailTask
      _ = await queueTask

      session = detail.session
      pendingModelOverride = detail.session.modelOverride
      messages = detail.messages
      runs = detail.runs ?? []
      SettingsStore.shared.setSessionLastSeq(id, seq: detail.latestSeq)
      streamStore.syncFromActiveRun(detail.activeRun)
      streamStore.syncPendingSecrets(detail.pendingSecrets ?? [])
      streamStore.acknowledgeCommittedMessages(Set(detail.messages.map(\.id)))
      await LiveActivityManager.shared.reconcileSession(
        sessionId: id,
        activeRun: detail.activeRun,
        lastRunStatus: detail.runs?.last?.status,
        sessionTitle: detail.session.title,
        profileSlug: SettingsStore.shared.getProfileSlug() ?? "",
        profileAvatar: profileAvatar
      )
      error = nil

      ensureStreamConnected(sessionId: id, afterSeq: detail.latestSeq)
      await refreshVisionCapability(modelOverride: detail.session.modelOverride)
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  func refreshMessages() async {
    guard let id = sessionId else { return }
    await fetchQueue(for: id)
    do {
      let detail = try await ZhermexAPIClient.shared.getSession(id: id)
      session = detail.session
      pendingModelOverride = detail.session.modelOverride
      messages = detail.messages
      runs = detail.runs ?? []
      SettingsStore.shared.setSessionLastSeq(id, seq: detail.latestSeq)
      streamClient?.updateCursor(afterSeq: detail.latestSeq)
      streamStore.syncFromActiveRun(detail.activeRun)
      streamStore.syncPendingSecrets(detail.pendingSecrets ?? [])
      streamStore.acknowledgeCommittedMessages(Set(detail.messages.map(\.id)))
      await LiveActivityManager.shared.reconcileSession(
        sessionId: id,
        activeRun: detail.activeRun,
        lastRunStatus: detail.runs?.last?.status,
        sessionTitle: detail.session.title,
        profileSlug: SettingsStore.shared.getProfileSlug() ?? "",
        profileAvatar: profileAvatar
      )
    } catch {
      // Preserve current timeline on transient refresh failure.
    }
  }

  private func fetchQueue(for id: String) async {
    do {
      queuedMessages = try await ZhermexAPIClient.shared.getSessionQueue(sessionId: id)
    } catch {
      // Non-fatal
    }
  }

  private func ensureStreamConnected(sessionId id: String, afterSeq: Int) {
    if let existing = streamClient {
      existing.updateCursor(afterSeq: afterSeq)
      return
    }

    let initialCursor = max(SettingsStore.shared.getSessionLastSeq(id), afterSeq)
    let config = SessionStreamConfig(
      baseUrl: SettingsStore.shared.getServerUrl(),
      token: SettingsStore.shared.getToken(),
      profileSlug: SettingsStore.shared.getProfileSlug(),
      initialAfterSeq: initialCursor,
      onSeqAdvanced: { @Sendable seq in
        SettingsStore.shared.setSessionLastSeq(id, seq: seq)
      },
      onUnauthorized: { @Sendable in
        ZhermexAPIClient.shared.reportUnauthorized()
      },
      onApplyResult: { [weak self] result in
        self?.handleStreamEffects(result, for: id)
      },
      onEvent: { [weak self] event in
        guard let self else { return }
        let title = self.session?.title ?? self.resolvedTitle(fallback: "Chat")
        let profileSlug = SettingsStore.shared.getProfileSlug() ?? ""
        let profileAvatar = self.profileAvatar
        Task {
          await LiveActivityManager.shared.handle(
            event: event,
            sessionId: id,
            sessionTitle: title,
            profileSlug: profileSlug,
            profileAvatar: profileAvatar
          )
        }
      }
    )

    let client = SessionStreamClient(sessionId: id, store: streamStore, config: config)
    streamClient = client
    client.connect()
  }

  private func handleStreamEffects(_ result: SessionEventApplyResult, for sid: String) {
    if result.onMessageCommitted {
      scheduleDebouncedRefresh()
    }
    if result.onQueueChanged {
      Task { await fetchQueue(for: sid) }
    }
    if let updated = result.sessionUpdated, updated.targetSessionId == sid {
      if let title = updated.title {
        session?.title = title
      }
      if updated.hasModelOverride {
        session?.modelOverride = updated.modelOverride
        pendingModelOverride = updated.modelOverride
      }
      router?.notifySessionsChanged()
    }
    if let deletedId = result.sessionDeleted, deletedId == sid {
      router?.notifySessionsChanged()
      onSessionDeleted?()
    }
    if result.onRunSettled {
      refetchTask?.cancel()
      refetchTask = nil
      Task {
        await refreshMessages()
        streamStore.clearSettledLive()
        router?.notifySessionsChanged()
      }
    }
  }

  private func scheduleDebouncedRefresh() {
    refetchTask?.cancel()
    refetchTask = Task { [weak self] in
      try? await Task.sleep(for: .milliseconds(250))
      guard !Task.isCancelled else { return }
      await self?.refreshMessages()
      self?.scrollTrigger += 1
    }
  }

  // MARK: - Sending, Steering, Queueing, Cancelling

  func sendDraft(steerIfRunning: Bool) async {
    let ready = draftAttachments.filter { $0.uploadedRecord != nil }
    await sendContent(rawText: draftText, attachments: ready, steerIfRunning: steerIfRunning)
  }

  private func sendContent(
    rawText: String,
    attachments: [DraftAttachment],
    steerIfRunning: Bool
  ) async {
    let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
    let uploaded = attachments.compactMap(\.uploadedRecord)
    guard !trimmed.isEmpty || !uploaded.isEmpty, !isSending else { return }

    let parts = buildContentParts(text: trimmed, records: uploaded)
    let previousDraft = draftText
    let sentLocalIds = Set(attachments.map(\.localId))

    isSending = true
    error = nil
    draftText = ""

    var optimisticId: String?
    do {
      let targetSessionId: String
      if let existing = sessionId {
        targetSessionId = existing
      } else {
        let created = try await ZhermexAPIClient.shared.createSession(
          title: nil,
          modelOverride: pendingModelOverride
        )
        targetSessionId = created.id
        session = created
        sessionId = created.id
        router?.notifySessionsChanged()
        ensureStreamConnected(sessionId: created.id, afterSeq: 0)
      }

      let tempId = "optimistic-\(UUID().uuidString)"
      optimisticId = tempId
      markEntryAnimation([tempId])
      messages.append(
        MessageRecord(
          id: tempId,
          sessionId: targetSessionId,
          runId: nil,
          role: .user,
          parts: parts,
          usage: nil,
          createdAt: ISO8601DateFormatter().string(from: Date())
        )
      )
      forceScrollTrigger += 1

      if steerIfRunning && isRunActive {
        _ = try await ZhermexAPIClient.shared.steerSession(
          sessionId: targetSessionId,
          content: .parts(parts)
        )
      } else {
        let sent = try await ZhermexAPIClient.shared.sendMessage(
          sessionId: targetSessionId,
          content: .parts(parts)
        )
        let now = Date()
        let nowIso = now.ISO8601Format(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
        streamStore.seedActiveRun(sent.runId, startedAt: nowIso)
        streamClient?.setTrackedRunId(sent.runId)
        await LiveActivityManager.shared.startRun(
          runId: sent.runId,
          sessionId: targetSessionId,
          sessionTitle: session?.title ?? "New chat",
          profileSlug: SettingsStore.shared.getProfileSlug() ?? "",
          profileAvatar: profileAvatar,
          startedAt: now
        )
        router?.notifySessionsChanged()
      }

      draftAttachments.removeAll { sentLocalIds.contains($0.localId) }
    } catch {
      if let optimisticId {
        messages.removeAll { $0.id == optimisticId }
        messageAnimationIds.remove(optimisticId)
      }
      self.error = formatNetworkError(error)
      draftText = previousDraft
    }

    isSending = false
  }

  func queueDraft() async {
    guard let sid = sessionId else { return }
    let trimmed = draftText.trimmingCharacters(in: .whitespacesAndNewlines)
    let ready = draftAttachments.filter { $0.uploadedRecord != nil }
    let uploaded = ready.compactMap(\.uploadedRecord)
    guard !trimmed.isEmpty || !uploaded.isEmpty else { return }

    let parts = buildContentParts(text: trimmed, records: uploaded)
    let previousDraft = draftText
    let sentLocalIds = Set(ready.map(\.localId))

    draftText = ""
    error = nil

    do {
      _ = try await ZhermexAPIClient.shared.sendMessage(
        sessionId: sid,
        content: .parts(parts),
        queue: true
      )
      draftAttachments.removeAll { sentLocalIds.contains($0.localId) }
      await fetchQueue(for: sid)
    } catch {
      self.error = formatNetworkError(error)
      draftText = previousDraft
    }
  }

  func removeQueuedMessage(_ messageId: String) async {
    guard let sid = sessionId else { return }
    do {
      try await ZhermexAPIClient.shared.deleteQueuedMessage(sessionId: sid, messageId: messageId)
      await fetchQueue(for: sid)
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  func drainQueue() async {
    guard let sid = sessionId else { return }
    do {
      _ = try await ZhermexAPIClient.shared.drainSessionQueue(sessionId: sid)
      await fetchQueue(for: sid)
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  func cancelActiveRun() async {
    guard let runId = streamStore.activeRunId else { return }
    do {
      _ = try await ZhermexAPIClient.shared.cancelRun(runId: runId)
    } catch {
      self.error = formatNetworkError(error)
    }
  }

  private func parseISO8601Date(_ raw: String) -> Date? {
    if let date = try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) {
      return date
    }
    return try? Date(raw, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: false))
  }

  func applyLocalTitleUpdate(_ title: String) {
    session?.title = title
    guard let sessionId else { return }
    Task {
      await LiveActivityManager.shared.updateSessionTitle(sessionId: sessionId, title: title)
    }
  }

  func applyLocalModelUpdate(_ model: String?) {
    pendingModelOverride = model
    session?.modelOverride = model
    Task { await refreshVisionCapability(modelOverride: model) }
  }

  // MARK: - Attachments

  func hasClipboardAttachmentContent() -> Bool {
    UIPasteboard.general.hasImages || UIPasteboard.general.hasStrings
  }

  func pasteFromClipboard() {
    if let image = UIPasteboard.general.image {
      handleCapturedImage(image, prefix: "clipboard")
      return
    }
    if let str = UIPasteboard.general.string, !str.isEmpty {
      draftText += str
      return
    }
    attachmentNotice = "Nothing in clipboard to attach."
  }

  func handleCapturedImage(_ image: UIImage, prefix: String = "photo") {
    let pixelCount = Int(image.size.width * image.scale * image.size.height * image.scale)
    if pixelCount <= 2_500_000, let png = image.pngData() {
      enqueueAttachment(
        data: png, filename: "\(prefix)-\(timestampLabel()).png", mimeType: "image/png", isImage: true)
    } else if let jpeg = image.jpegData(compressionQuality: 0.9) {
      enqueueAttachment(
        data: jpeg, filename: "\(prefix)-\(timestampLabel()).jpg", mimeType: "image/jpeg", isImage: true)
    } else {
      attachmentNotice = "Unable to encode image."
    }
  }

  func handlePickedPhotos(_ items: [PhotosPickerItem]) async {
    for item in items {
      do {
        guard let rawData = try await item.loadTransferable(type: Data.self) else { continue }
        let contentType = item.supportedContentTypes.first
        let rawMime = contentType?.preferredMIMEType ?? "image/jpeg"
        let ext = contentType?.preferredFilenameExtension ?? "jpg"

        if isSafeInlineImageMime(rawMime) {
          enqueueAttachment(
            data: rawData,
            filename: "photo-\(timestampLabel()).\(ext)",
            mimeType: rawMime,
            isImage: true
          )
        } else if let uiImage = UIImage(data: rawData), let jpeg = uiImage.jpegData(compressionQuality: 0.9) {
          enqueueAttachment(
            data: jpeg,
            filename: "photo-\(timestampLabel()).jpg",
            mimeType: "image/jpeg",
            isImage: true
          )
        }
      } catch {
        attachmentNotice = formatNetworkError(error)
      }
    }
  }

  func handleImportedFiles(_ urls: [URL]) async {
    for url in urls {
      let didAccess = url.startAccessingSecurityScopedResource()
      defer {
        if didAccess { url.stopAccessingSecurityScopedResource() }
      }
      do {
        let data = try Data(contentsOf: url)
        let filename = url.lastPathComponent
        let ext = url.pathExtension.lowercased()
        let mime = UTType(filenameExtension: ext)?.preferredMIMEType ?? "application/octet-stream"

        if mime.hasPrefix("image/") && !isSafeInlineImageMime(mime),
          let image = UIImage(data: data),
          let jpeg = image.jpegData(compressionQuality: 0.9)
        {
          let base = (filename as NSString).deletingPathExtension
          enqueueAttachment(data: jpeg, filename: "\(base).jpg", mimeType: "image/jpeg", isImage: true)
        } else {
          enqueueAttachment(
            data: data,
            filename: filename,
            mimeType: mime,
            isImage: isSafeInlineImageMime(mime)
          )
        }
      } catch {
        attachmentNotice = formatNetworkError(error)
      }
    }
  }

  func removeDraftAttachment(localId: String) {
    guard let idx = draftAttachments.firstIndex(where: { $0.localId == localId }) else { return }
    let removed = draftAttachments.remove(at: idx)
    attachmentNotice = nil
    if let record = removed.uploadedRecord {
      Task { try? await ZhermexAPIClient.shared.deleteAttachment(id: record.id) }
    }
  }

  private func enqueueAttachment(data: Data, filename: String, mimeType: String, isImage: Bool) {
    let visionBlocked = supportsVision == false && !hasVisionFallback
    if draftAttachments.count >= maxFilesPerMessage {
      attachmentNotice = "Maximum \(maxFilesPerMessage) attachments per message"
      return
    }
    if data.count > maxFileBytes {
      attachmentNotice = "\"\(filename)\" exceeds the \(formatBytes(maxFileBytes)) limit"
      return
    }
    let currentBytes = draftAttachments.reduce(0) { $0 + $1.sizeBytes }
    if currentBytes + data.count > maxMessageTotalBytes {
      attachmentNotice = "Total attachments exceed \(formatBytes(maxMessageTotalBytes))"
      return
    }
    if isImage && visionBlocked {
      attachmentNotice = "Current model does not support images"
      return
    }

    attachmentNotice = nil
    let localId = UUID().uuidString
    draftAttachments.append(
      DraftAttachment(
        localId: localId,
        data: data,
        filename: filename,
        mimeType: mimeType,
        sizeBytes: data.count,
        isImage: isImage,
        status: .uploading
      )
    )

    Task {
      do {
        let record = try await ZhermexAPIClient.shared.uploadAttachment(
          data: data,
          filename: filename,
          mimeType: mimeType,
          sessionId: sessionId
        )
        if let idx = draftAttachments.firstIndex(where: { $0.localId == localId }) {
          draftAttachments[idx].status = .ready(record)
        } else {
          // Removed while uploading: clean up orphan on server.
          try? await ZhermexAPIClient.shared.deleteAttachment(id: record.id)
        }
      } catch {
        draftAttachments.removeAll { $0.localId == localId }
        attachmentNotice = formatNetworkError(error)
      }
    }
  }

  private func buildContentParts(text: String, records: [AttachmentUploadResponse]) -> [ContentPart] {
    var parts: [ContentPart] = []
    if !text.isEmpty {
      parts.append(.text(text))
    }
    for record in records {
      parts.append(
        .attachment(
          id: record.id,
          filename: record.filename,
          mimeType: record.mimeType,
          sizeBytes: record.sizeBytes
        )
      )
    }
    return parts
  }

  private func timestampLabel() -> String {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyyMMdd-HHmmss"
    return f.string(from: Date())
  }
}

private struct SecretPromptCard: View {
  let runId: String
  let request: PendingSecretRequest
  let palette: ZhermexPalette
  let onResolved: (String) -> Void

  @State private var value = ""
  @State private var isSubmitting = false
  @State private var errorMessage: String?

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      HStack(spacing: 6) {
        Image(systemName: "lock.shield.fill")
          .foregroundStyle(.orange)
        Text(request.label)
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(palette.text)
        Spacer()
        Text("$\(request.name)")
          .font(.caption2.monospaced())
          .foregroundStyle(palette.textMuted)
          .lineLimit(1)
      }

      Text(request.description)
        .font(.caption)
        .foregroundStyle(palette.textMuted)

      SecureField("Enter \(request.label)", text: $value)
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .textContentType(.oneTimeCode)
        .font(.callout.monospaced())
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(palette.background, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .disabled(isSubmitting)

      HStack(spacing: 8) {
        Text("Delivered server-side only; never sent to the LLM.")
          .font(.caption2)
          .foregroundStyle(palette.textMuted)
        Spacer()
        Button("Cancel", role: .cancel) {
          Task { await submit(cancel: true) }
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .disabled(isSubmitting)

        Button("Provide") {
          Task { await submit(cancel: false) }
        }
        .buttonStyle(.borderedProminent)
        .controlSize(.small)
        .disabled(isSubmitting || value.isEmpty)
      }

      if let errorMessage {
        Text(errorMessage)
          .font(.caption2)
          .foregroundStyle(palette.error)
      }
    }
    .padding(12)
    .background(palette.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    .overlay(
      RoundedRectangle(cornerRadius: 14, style: .continuous)
        .strokeBorder(.orange.opacity(0.45), lineWidth: 1)
    )
  }

  private func submit(cancel: Bool) async {
    guard !isSubmitting else { return }
    isSubmitting = true
    errorMessage = nil
    defer { isSubmitting = false }
    do {
      _ = try await ZhermexAPIClient.shared.submitRunSecret(
        runId: runId,
        requestId: request.requestId,
        value: cancel ? nil : value,
        cancel: cancel
      )
      value = ""
      onResolved(request.requestId)
    } catch {
      errorMessage = formatNetworkError(error)
    }
  }
}

// MARK: - Interactive Swipe-Back Enabler

/// Re-enables UIKit's interactive pop gestures when SwiftUI hides the navigation back button.
private struct InteractivePopGestureEnabler: UIViewControllerRepresentable {
  func makeCoordinator() -> Coordinator {
    Coordinator()
  }

  func makeUIViewController(context: Context) -> EnablerViewController {
    let controller = EnablerViewController()
    controller.coordinator = context.coordinator
    return controller
  }

  func updateUIViewController(_ uiViewController: EnablerViewController, context: Context) {
    uiViewController.attachIfNeeded()
  }

  static func dismantleUIViewController(_ uiViewController: EnablerViewController, coordinator: Coordinator) {
    coordinator.restore()
  }

  final class EnablerViewController: UIViewController {
    weak var coordinator: Coordinator?

    override func viewDidAppear(_ animated: Bool) {
      super.viewDidAppear(animated)
      attachIfNeeded()
    }

    override func didMove(toParent parent: UIViewController?) {
      super.didMove(toParent: parent)
      attachIfNeeded()
    }

    func attachIfNeeded() {
      guard let nav = navigationController else { return }
      coordinator?.attach(to: nav)
    }
  }

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    private weak var navigationController: UINavigationController?
    private weak var originalEdgeDelegate: (any UIGestureRecognizerDelegate)?
    private weak var originalContentDelegate: (any UIGestureRecognizerDelegate)?

    func attach(to nav: UINavigationController) {
      if navigationController !== nav {
        restore()
        navigationController = nav
        originalEdgeDelegate = nav.interactivePopGestureRecognizer?.delegate
        originalContentDelegate = nav.interactiveContentPopGestureRecognizer?.delegate
      }
      nav.interactivePopGestureRecognizer?.isEnabled = true
      nav.interactivePopGestureRecognizer?.delegate = self
      nav.interactiveContentPopGestureRecognizer?.isEnabled = true
      nav.interactiveContentPopGestureRecognizer?.delegate = self
    }

    func restore() {
      guard let nav = navigationController else { return }
      if nav.interactivePopGestureRecognizer?.delegate === self {
        nav.interactivePopGestureRecognizer?.delegate = originalEdgeDelegate
      }
      if nav.interactiveContentPopGestureRecognizer?.delegate === self {
        nav.interactiveContentPopGestureRecognizer?.delegate = originalContentDelegate
      }
      navigationController = nil
      originalEdgeDelegate = nil
      originalContentDelegate = nil
    }

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
      guard let nav = navigationController else { return false }
      return nav.viewControllers.count > 1
    }
  }
}
