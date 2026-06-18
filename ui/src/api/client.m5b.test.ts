import { describe, it, expect, vi, afterEach } from 'vitest'
import { postSimulate, postMaterialize, postSandboxSeed, getEmulatorStatus, getSnapshots } from './client'

afterEach(() => vi.restoreAllMocks())

function mockFetch(status: number, body: unknown) {
  return vi.spyOn(globalThis, 'fetch').mockResolvedValue(
    new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } }),
  )
}

describe('m5b api client', () => {
  it('postSimulate posts the tagged input and returns the result', async () => {
    const spy = mockFetch(200, { simulation: 'blast_radius', input: { kind: 'node', native_id: 'db' }, seed_count: 1, impacted: [], counts: { down: 0, degraded: 0, at_risk: 0 } })
    const r = await postSimulate({ kind: 'node', native_id: 'db' })
    expect(r.simulation).toBe('blast_radius')
    expect(spy).toHaveBeenCalledWith('/api/simulate', expect.objectContaining({ method: 'POST' }))
  })

  it('postMaterialize sends dry_run and returns a report', async () => {
    mockFetch(200, { dry_run: true, endpoint: 'http://x', counts: { mapped: 1, approximated: 0, stubbed: 0 }, outcomes: [] })
    const r = await postMaterialize({ dry_run: true })
    expect(r.dry_run).toBe(true)
    expect(r.counts.mapped).toBe(1)
  })

  it('postSandboxSeed returns a sandbox report', async () => {
    mockFetch(200, { materialization: { dry_run: false, endpoint: 'http://x', counts: { mapped: 0, approximated: 0, stubbed: 2 }, outcomes: [] }, stub_nodes_inserted: 2, discovered: true })
    const r = await postSandboxSeed()
    expect(r.stub_nodes_inserted).toBe(2)
  })

  it('getEmulatorStatus returns reachability and support', async () => {
    mockFetch(200, { endpoint: 'http://x', reachable: false, support: { object_storage: 'full' } })
    const r = await getEmulatorStatus()
    expect(r.reachable).toBe(false)
    expect(r.support.object_storage).toBe('full')
  })

  it('getSnapshots returns the list', async () => {
    mockFetch(200, { snapshots: [{ snapshot_id: 's1', resources: 5, active: 5, discovered_at: '2026-06-14T00:00:00Z' }] })
    const r = await getSnapshots()
    expect(r.snapshots[0].snapshot_id).toBe('s1')
  })

  it('maps a 502 to ApiError', async () => {
    mockFetch(502, { error: 'emulator not reachable' })
    await expect(postMaterialize({ dry_run: false })).rejects.toMatchObject({ status: 502 })
  })
})
