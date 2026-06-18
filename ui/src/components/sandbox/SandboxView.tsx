import { EmulatorStatusBanner } from './EmulatorStatusBanner'
import { SandboxSeedButton } from './SandboxSeedButton'
import { MaterializeWizard } from './MaterializeWizard'

export function SandboxView() {
  return (
    <div style={{ flex: 1, overflowY: 'auto', padding: 16 }}>
      <h3 style={{ marginTop: 0 }}>Sandbox</h3>
      <EmulatorStatusBanner />
      <SandboxSeedButton />
      <div style={{ fontSize: 12, color: 'var(--muted)', marginBottom: 8 }}>Materialize the current graph onto the emulator:</div>
      <MaterializeWizard />
    </div>
  )
}
