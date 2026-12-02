type ModelPickedListener = (model: string | null) => void

const listeners = new Set<ModelPickedListener>()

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
}
