import '@testing-library/jest-dom'

// jsdom lacks ResizeObserver, which React Flow requires. Provide a no-op stub
// so the canvas can smoke-render in component tests.
class ResizeObserverStub {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver = globalThis.ResizeObserver ?? (ResizeObserverStub as unknown as typeof ResizeObserver)
