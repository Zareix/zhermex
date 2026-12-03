import { useParams } from "@tanstack/react-router"

import { SessionChatView } from "@/components/chat/SessionChatView"

export function SessionPage() {
  const { sessionId } = useParams({ strict: false }) as { sessionId: string }
  return <SessionChatView key={sessionId} sessionId={sessionId} />
}
