import SwiftUI
import ZhermexCore

private struct SchedulePreset: Identifiable {
  let label: String
  let expression: String
  var id: String { expression }
}

private let schedulePresets: [SchedulePreset] = [
  SchedulePreset(label: "Every 15 min", expression: "*/15 * * * *"),
  SchedulePreset(label: "Hourly", expression: "0 * * * *"),
  SchedulePreset(label: "Daily 08:00", expression: "0 8 * * *"),
  SchedulePreset(label: "Daily 09:00", expression: "0 9 * * *"),
  SchedulePreset(label: "Weekdays 09:00", expression: "0 9 * * 1-5"),
  SchedulePreset(label: "Weekly Mon 09:00", expression: "0 9 * * 1")
]

struct CronEditorSheet: View {
  let editing: CronRecord?
  var onSaved: ((CronRecord) -> Void)? = nil

  @Environment(AppRouter.self) private var router
  @Environment(AuthStore.self) private var auth
  @Environment(\.dismiss) private var dismiss
  @Environment(\.colorScheme) private var colorScheme

  @State private var name: String
  @State private var enabled: Bool
  @State private var schedule: String
  @State private var timezone: String
  @State private var kind: CronKind

  // Prompt payload fields
  @State private var promptText: String
  @State private var skillsText: String
  @State private var preflight: String
  @State private var modelOverride: String

  // Script payload fields
  @State private var command: String
  @State private var cwd: String

  // Code payload fields
  @State private var codeDryRun: Bool
  @State private var codeNoCleanup: Bool
  @State private var codeMaxPerRun: String

  // Notification fields
  @State private var notifyPolicy: CronNotifyPolicy
  @State private var notifierName: String
  @State private var notifyGroup: String
  @State private var hideFromSessions: Bool

  // Loaded metadata options
  @State private var availableSkills: [SkillInfo] = []
  @State private var availableNotifiers: [String] = []
  @State private var isSaving = false
  @State private var errorMessage: String?

  init(editing: CronRecord?, onSaved: ((CronRecord) -> Void)? = nil) {
    self.editing = editing
    self.onSaved = onSaved

    _name = State(initialValue: editing?.name ?? "")
    _enabled = State(initialValue: editing?.enabled ?? true)
    _schedule = State(initialValue: editing?.schedule ?? "0 9 * * *")
    _timezone = State(initialValue: editing?.timezone ?? TimeZone.current.identifier)
    _kind = State(initialValue: editing?.kind ?? .prompt)
    _notifyPolicy = State(initialValue: editing?.notifyPolicy ?? .onError)
    _notifierName = State(initialValue: editing?.notifierName ?? "")
    _notifyGroup = State(initialValue: editing?.notifyGroup ?? "")
    _hideFromSessions = State(initialValue: editing?.hideFromSessions ?? false)
    _codeDryRun = State(initialValue: false)
    _codeNoCleanup = State(initialValue: false)
    _codeMaxPerRun = State(initialValue: "")

    switch editing?.payload {
    case .prompt(let prompt, let skills, let preflight, let modelOverride):
      _promptText = State(initialValue: prompt)
      _skillsText = State(initialValue: skills.joined(separator: ", "))
      _preflight = State(initialValue: preflight ?? "")
      _modelOverride = State(initialValue: modelOverride ?? "")
      _command = State(initialValue: "")
      _cwd = State(initialValue: "")
    case .script(let command, let cwd):
      _promptText = State(initialValue: "")
      _skillsText = State(initialValue: "")
      _preflight = State(initialValue: "")
      _modelOverride = State(initialValue: "")
      _command = State(initialValue: command)
      _cwd = State(initialValue: cwd ?? "")
    case .code(let dryRun, let noCleanup, let maxPerRun):
      _promptText = State(initialValue: "")
      _skillsText = State(initialValue: "")
      _preflight = State(initialValue: "")
      _modelOverride = State(initialValue: "")
      _command = State(initialValue: "")
      _cwd = State(initialValue: "")
      _codeDryRun = State(initialValue: dryRun)
      _codeNoCleanup = State(initialValue: noCleanup)
      _codeMaxPerRun = State(initialValue: maxPerRun.map(String.init) ?? "")
    case nil:
      _promptText = State(initialValue: "")
      _skillsText = State(initialValue: "")
      _preflight = State(initialValue: "")
      _modelOverride = State(initialValue: "")
      _command = State(initialValue: "")
      _cwd = State(initialValue: "")
    }
  }

  var body: some View {
    let palette = ZhermexPalette.forScheme(colorScheme)

    NavigationStack {
      Form {
        if let errorMessage {
          Section {
            Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
              .font(.subheadline)
              .foregroundStyle(palette.error)
          }
        }

        Section {
          TextField("Name (e.g. Morning digest)", text: $name)
            .textInputAutocapitalization(.sentences)

          Toggle("Enabled", isOn: $enabled)
          Toggle("Hide from sessions", isOn: $hideFromSessions)

          Picker("Kind", selection: $kind) {
            Text("Prompt").tag(CronKind.prompt)
            Text("Script").tag(CronKind.script)
            // An existing code cron stays editable even if Code has since been disabled.
            if auth.codeEnabled || kind == .code || editing?.kind == .code {
              Text("Code").tag(CronKind.code)
            }
          }
          .pickerStyle(.segmented)
        } header: {
          Text("General")
        } footer: {
          Text(
            "Prompt runs the agent. Script runs a shell command (0 token). Code launches eligible GitHub issues on T3 Code (0 token)."
          )
        }

        Section {
          HStack {
            TextField("0 9 * * *", text: $schedule)
              .font(.body.monospaced())
              .textInputAutocapitalization(.never)
              .autocorrectionDisabled()

            Menu {
              ForEach(schedulePresets) { preset in
                Button {
                  schedule = preset.expression
                } label: {
                  Text("\(preset.label) (\(preset.expression))")
                }
              }
            } label: {
              Label("Presets", systemImage: "clock.arrow.circlepath")
                .font(.caption.weight(.medium))
            }
          }

          ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
              ForEach(schedulePresets) { preset in
                let isSelected = schedule.trimmingCharacters(in: .whitespacesAndNewlines) == preset.expression
                Button(preset.label) {
                  schedule = preset.expression
                }
                .font(.caption.weight(.medium))
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .foregroundStyle(isSelected ? palette.accentText : palette.textMuted)
                .background(
                  isSelected ? palette.accent : palette.surfaceMuted,
                  in: Capsule()
                )
                .buttonStyle(.plain)
              }
            }
            .padding(.vertical, 2)
          }

          TextField("Timezone (e.g. Europe/Paris)", text: $timezone)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
        } header: {
          Text("Schedule")
        } footer: {
          Text("5-field cron expression evaluated in the specified IANA timezone.")
        }

        if kind == .prompt {
          Section("Prompt Payload") {
            ZStack(alignment: .topLeading) {
              if promptText.isEmpty {
                Text("Summarize today's priorities and open pull requests…")
                  .foregroundStyle(.tertiary)
                  .padding(.top, 8)
                  .padding(.leading, 4)
                  .allowsHitTesting(false)
              }
              TextEditor(text: $promptText)
                .frame(minHeight: 110)
            }

            VStack(alignment: .leading, spacing: 8) {
              TextField("Skills (comma-separated slugs, optional)", text: $skillsText)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()

              if !availableSkills.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                  HStack(spacing: 8) {
                    ForEach(availableSkills) { skill in
                      let selected = parsedSkills.contains(skill.slug)
                      Button {
                        toggleSkill(skill.slug)
                      } label: {
                        HStack(spacing: 4) {
                          Image(systemName: selected ? "checkmark.circle.fill" : "plus.circle")
                            .font(.caption2)
                          Text(skill.slug)
                            .font(.caption.weight(.medium))
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .foregroundStyle(selected ? palette.accentText : palette.textMuted)
                        .background(
                          selected ? palette.accent : palette.surfaceMuted,
                          in: Capsule()
                        )
                      }
                      .buttonStyle(.plain)
                    }
                  }
                  .padding(.vertical, 2)
                }
              }
            }

            TextField("Preflight command (optional)", text: $preflight)
              .font(.body.monospaced())
              .textInputAutocapitalization(.never)
              .autocorrectionDisabled()

            TextField("Model override (optional)", text: $modelOverride)
              .font(.body.monospaced())
              .textInputAutocapitalization(.never)
              .autocorrectionDisabled()
          }
        } else if kind == .script {
          Section("Script Payload") {
            ZStack(alignment: .topLeading) {
              if command.isEmpty {
                Text("echo 'hello'")
                  .font(.body.monospaced())
                  .foregroundStyle(.tertiary)
                  .padding(.top, 8)
                  .padding(.leading, 4)
                  .allowsHitTesting(false)
              }
              TextEditor(text: $command)
                .font(.body.monospaced())
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .frame(minHeight: 100)
            }

            TextField("Working directory (optional)", text: $cwd)
              .font(.body.monospaced())
              .textInputAutocapitalization(.never)
              .autocorrectionDisabled()
          }
        } else {
          Section {
            Toggle("Dry run", isOn: $codeDryRun)
            Toggle("Skip branch cleanup", isOn: $codeNoCleanup)

            LabeledContent("Max issues per run") {
              TextField("Profile default", text: $codeMaxPerRun)
                .keyboardType(.numberPad)
                .multilineTextAlignment(.trailing)
            }
          } header: {
            Text("Code Payload")
          } footer: {
            Text(
              "Scans the profile's Code repositories on GitHub and launches eligible issues on T3 Code. Leave the cap empty to use the profile's max_per_run."
            )
          }
        }

        Section("Notifications") {
          Picker("Notify Policy", selection: $notifyPolicy) {
            ForEach(CronNotifyPolicy.allCases) { policy in
              Text(CronFormatters.notifyPolicyLabel(policy)).tag(policy)
            }
          }

          if availableNotifiers.isEmpty {
            TextField("Notifier name (optional)", text: $notifierName)
              .textInputAutocapitalization(.never)
              .autocorrectionDisabled()
          } else {
            Picker("Notifier", selection: $notifierName) {
              Text("Default").tag("")
              ForEach(availableNotifiers, id: \.self) { name in
                Text(name).tag(name)
              }
              if !notifierName.isEmpty && !availableNotifiers.contains(notifierName) {
                Text(notifierName).tag(notifierName)
              }
            }
          }

          TextField("Notification group (optional)", text: $notifyGroup)
            .textInputAutocapitalization(.sentences)
        }
      }
      .navigationTitle(editing == nil ? "New Cron" : "Edit Cron")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Cancel") {
            dismiss()
          }
          .disabled(isSaving)
        }
        ToolbarItem(placement: .confirmationAction) {
          Button {
            Task { await save() }
          } label: {
            if isSaving {
              ProgressView()
            } else {
              Text(editing == nil ? "Create" : "Save")
                .fontWeight(.semibold)
            }
          }
          .disabled(isSaving || !isFormValid)
        }
      }
      .task {
        await loadMetadataOptions()
      }
    }
  }

  private var isFormValid: Bool {
    let cleanName = name.trimmingCharacters(in: .whitespacesAndNewlines)
    let cleanSchedule = schedule.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !cleanName.isEmpty, !cleanSchedule.isEmpty else { return false }
    switch kind {
    case .prompt:
      return !promptText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    case .script:
      return !command.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    case .code:
      return true
    }
  }

  private var parsedSkills: [String] {
    var seen = Set<String>()
    var result: [String] = []
    for raw in skillsText.split(separator: ",") {
      let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
      if !trimmed.isEmpty && seen.insert(trimmed).inserted {
        result.append(trimmed)
      }
    }
    return result
  }

  private func toggleSkill(_ slug: String) {
    var current = parsedSkills
    if let idx = current.firstIndex(of: slug) {
      current.remove(at: idx)
    } else {
      current.append(slug)
    }
    skillsText = current.joined(separator: ", ")
  }

  private func loadMetadataOptions() async {
    async let skillsTask: [SkillInfo]? = try? ZhermexAPIClient.shared.listSkills()
    async let configTask: ConfigFullResponse? = try? ZhermexAPIClient.shared.getConfig()
    let (skills, config) = await (skillsTask, configTask)
    if let skills {
      availableSkills = skills
    }
    if let config {
      availableNotifiers = config.notifiers
    }
  }

  private func save() async {
    let cleanName = name.trimmingCharacters(in: .whitespacesAndNewlines)
    let cleanSchedule = schedule.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !cleanName.isEmpty, !cleanSchedule.isEmpty else {
      errorMessage = "Name and cron schedule are required."
      return
    }

    let cleanTimezone = timezone.trimmingCharacters(in: .whitespacesAndNewlines)
    let resolvedTimezone = cleanTimezone.isEmpty ? "UTC" : cleanTimezone

    let payload: CronPayload
    switch kind {
    case .prompt:
      let cleanPrompt = promptText.trimmingCharacters(in: .whitespacesAndNewlines)
      guard !cleanPrompt.isEmpty else {
        errorMessage = "Prompt text is required."
        return
      }
      let cleanPreflight = preflight.trimmingCharacters(in: .whitespacesAndNewlines)
      let cleanModel = modelOverride.trimmingCharacters(in: .whitespacesAndNewlines)
      payload = .prompt(
        prompt: cleanPrompt,
        skills: parsedSkills,
        preflight: cleanPreflight.isEmpty ? nil : cleanPreflight,
        modelOverride: cleanModel.isEmpty ? nil : cleanModel
      )
    case .script:
      let cleanCommand = command.trimmingCharacters(in: .whitespacesAndNewlines)
      guard !cleanCommand.isEmpty else {
        errorMessage = "Shell command is required."
        return
      }
      let cleanCwd = cwd.trimmingCharacters(in: .whitespacesAndNewlines)
      payload = .script(
        command: cleanCommand,
        cwd: cleanCwd.isEmpty ? nil : cleanCwd
      )
    case .code:
      let cleanMaxPerRun = codeMaxPerRun.trimmingCharacters(in: .whitespacesAndNewlines)
      let maxPerRun = Int(cleanMaxPerRun).flatMap { $0 > 0 ? $0 : nil }
      if !cleanMaxPerRun.isEmpty, maxPerRun == nil {
        errorMessage = "Max issues per run must be a positive whole number."
        return
      }
      payload = .code(dryRun: codeDryRun, noCleanup: codeNoCleanup, maxPerRun: maxPerRun)
    }

    let cleanNotifier = notifierName.trimmingCharacters(in: .whitespacesAndNewlines)
    let cleanGroup = notifyGroup.trimmingCharacters(in: .whitespacesAndNewlines)

    isSaving = true
    errorMessage = nil

    do {
      let saved: CronRecord
      if let editing {
        let request = UpdateCronRequest(
          name: cleanName,
          enabled: enabled,
          schedule: cleanSchedule,
          timezone: resolvedTimezone,
          payload: payload,
          notifyPolicy: notifyPolicy,
          notifierName: cleanNotifier.isEmpty ? .null : .value(cleanNotifier),
          notifyGroup: cleanGroup.isEmpty ? .null : .value(cleanGroup),
          hideFromSessions: hideFromSessions
        )
        saved = try await ZhermexAPIClient.shared.updateCron(id: editing.id, request)
      } else {
        let request = CreateCronRequest(
          name: cleanName,
          enabled: enabled,
          schedule: cleanSchedule,
          timezone: resolvedTimezone,
          payload: payload,
          notifyPolicy: notifyPolicy,
          notifierName: cleanNotifier.isEmpty ? nil : cleanNotifier,
          notifyGroup: cleanGroup.isEmpty ? nil : cleanGroup,
          hideFromSessions: hideFromSessions
        )
        saved = try await ZhermexAPIClient.shared.createCron(request)
      }
      onSaved?(saved)
      router.notifyCronsChanged()
      dismiss()
    } catch {
      errorMessage = formatNetworkError(error)
      isSaving = false
    }
  }
}
