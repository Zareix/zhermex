type ModelPickedListener = (model: string | null) => void
type SendChoiceListener = (choice: 'steer' | 'queue') => void

const listeners = new Set<ModelPickedListener>()
const sendChoiceListeners = new Set<SendChoiceListener>()

export const chatBridge = {
  emitModelPicked(model: string | null): void {
    for (const listener of listeners) {
      listener(model)
    }
  },
  subscribeModelPicked(listener: ModelPickedListener): () => void {
    listeners.add(listener)
    return () => {
      listeners.delete(listener)
    }
  },
  emitSendChoice(choice: 'steer' | 'queue'): void {
    for (const listener of sendChoiceListeners) {
      listener(choice)
    }
  },
  subscribeSendChoice(listener: SendChoiceListener): () => void {
    sendChoiceListeners.add(listener)
    return () => {
      sendChoiceListeners.delete(listener)
    }
  },
}
