import type {
  GraphSnapshot, DiscoverRequest, DiscoverAccepted, DiscoveryStatus,
  SimulationInput, SimulationResult, MaterializeRequest, MaterializationReport,
  SandboxReport, EmulatorStatus, SnapshotSummary,
  SnapshotContents, SnapshotDiff, CanonicalTypeMeta,
} from '../model/types'

export class ApiError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.name = 'ApiError'
    this.status = status
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  // Only advertise a JSON body when there actually is one (avoids sending
  // content-type on bodyless GETs).
  const headers: Record<string, string> = { ...(init?.headers as Record<string, string> | undefined) }
  if (init?.body) headers['content-type'] = 'application/json'
  const res = await fetch(path, { ...init, headers })
  if (!res.ok) {
    let message = res.statusText
    try {
      const body = await res.json()
      if (body && typeof body.error === 'string') message = body.error
    } catch { /* non-JSON error body */ }
    throw new ApiError(res.status, message)
  }
  return (await res.json()) as T
}

export function getGraph(): Promise<GraphSnapshot> {
  return request<GraphSnapshot>('/api/graph')
}

export function getCanonicalTypes(): Promise<{ types: CanonicalTypeMeta[] }> {
  return request<{ types: CanonicalTypeMeta[] }>('/api/canonical-types')
}

export function postDiscover(body: DiscoverRequest): Promise<DiscoverAccepted> {
  return request<DiscoverAccepted>('/api/discover', { method: 'POST', body: JSON.stringify(body) })
}

export function getDiscovery(runId: string): Promise<DiscoveryStatus> {
  return request<DiscoveryStatus>(`/api/discoveries/${encodeURIComponent(runId)}`)
}

export function postSimulate(input: SimulationInput): Promise<SimulationResult> {
  return request<SimulationResult>('/api/simulate', { method: 'POST', body: JSON.stringify(input) })
}

export function postMaterialize(req: MaterializeRequest): Promise<MaterializationReport> {
  return request<MaterializationReport>('/api/materialize', { method: 'POST', body: JSON.stringify(req) })
}

export function postSandboxSeed(): Promise<SandboxReport> {
  return request<SandboxReport>('/api/sandbox/seed', { method: 'POST' })
}

export function getEmulatorStatus(): Promise<EmulatorStatus> {
  return request<EmulatorStatus>('/api/emulator/status')
}

export function getSnapshots(): Promise<{ snapshots: SnapshotSummary[] }> {
  return request<{ snapshots: SnapshotSummary[] }>('/api/snapshots')
}

export function getSnapshotResources(id: string): Promise<SnapshotContents> {
  return request<SnapshotContents>(`/api/snapshots/${encodeURIComponent(id)}/resources`)
}

export function getDiff(from: string, to: string): Promise<SnapshotDiff> {
  return request<SnapshotDiff>(
    `/api/snapshots/diff?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`,
  )
}
