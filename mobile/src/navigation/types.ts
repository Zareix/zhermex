export type ChatStackParamList = {
  Sessions: undefined
  Chat: {
    sessionId?: string
    title?: string
    initialPrompt?: string
    autoSend?: boolean
    modelOverride?: string
    nonce?: string
  }
  SessionActions: {
    sessionId: string
    title: string
    fromChat?: boolean
  }
  SendChoice: undefined
  ModelPicker: {
    sessionId?: string
    currentModel?: string | null
  }
  ProfileSwitcher: undefined
  AttachmentPicker: {
    supportsVision?: boolean | null
    hasVisionFallback?: boolean
  }
  AttachmentPreview: {
    id?: string
    localPath?: string
    filename: string
    mimeType: string
    sizeBytes: number
  }
}

export type CronsStackParamList = {
  CronsList: undefined
  CronDetail: {
    cronId: string
    name: string
  }
  CronEditor: {
    cronId?: string
  }
}

export type SettingsStackParamList = {
  SettingsHome: undefined
  Memory: undefined
  SkillsList: undefined
  SkillEditor: {
    slug?: string
    name?: string
  }
  Mcp: undefined
  Observability: undefined
  Notifications: undefined
  ConfigYaml: undefined
  Profiles: undefined
  Tokens: undefined
}
