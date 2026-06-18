import { describe, it, expect, vi, afterEach } from 'vitest'
import { getSnapshotResources, getDiff } from './client'

afterEach(() => vi.restoreAllMocks())
function mockFetch(status: number, body: unknown) {
  return vi.spyOn(globalThis, 'fetch').mockResolvedValue(
    new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } }),
  )
}

describe('history api client', () => {
  it('getSnapshotResources fetches a snapshot', async () => {
    const spy = mockFetch(200, { snapshot_id: 's1', discovered_at: 't', provenance: { covered_account_ids: [], skipped_account_ids: [] }, resources: [], edges: [] })
    const c = await getSnapshotResources('s1')
    expect(c.snapshot_id).toBe('s1')
    expect(spy.mock.calls[0][0]).toBe('/api/snapshots/s1/resources')
  })

  it('getDiff passes from/to query params', async () => {
    const spy = mockFetch(200, { from: {}, to: {}, added: [], removed: [], changed: [], edges: { added: [], removed: [] } })
    await getDiff('s1', 's2')
    expect(spy.mock.calls[0][0]).toBe('/api/snapshots/diff?from=s1&to=s2')
  })

  it('maps 404 to ApiError', async () => {
    mockFetch(404, { error: 'snapshot not found' })
    await expect(getSnapshotResources('nope')).rejects.toMatchObject({ status: 404 })
  })
})
