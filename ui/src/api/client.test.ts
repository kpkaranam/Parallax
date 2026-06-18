import { describe, it, expect, vi, afterEach } from 'vitest'
import { getGraph, postDiscover, getDiscovery, ApiError } from './client'

afterEach(() => vi.restoreAllMocks())

function mockFetch(status: number, body: unknown) {
  return vi.spyOn(globalThis, 'fetch').mockResolvedValue(
    new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } }),
  )
}

describe('api client', () => {
  it('getGraph returns parsed snapshot', async () => {
    mockFetch(200, { nodes: [], edges: [], org_nodes: [], account_edges: [] })
    const g = await getGraph()
    expect(g.nodes).toEqual([])
    expect(g.edges).toEqual([])
  })

  it('postDiscover posts the body and returns run info', async () => {
    const spy = mockFetch(202, { run_id: 'r1', accounts_included: 1, total_discovered: 1, capped: false })
    const res = await postDiscover({ accounts: [], region: 'us-east-1' })
    expect(res.run_id).toBe('r1')
    expect(spy).toHaveBeenCalledWith('/api/discover', expect.objectContaining({ method: 'POST' }))
  })

  it('getDiscovery returns run status', async () => {
    mockFetch(200, { state: 'completed', report: { snapshot_id: 's1' } })
    const s = await getDiscovery('r1')
    expect(s.state).toBe('completed')
  })

  it('throws ApiError with status on non-2xx', async () => {
    mockFetch(503, { error: 'graph backend unavailable' })
    await expect(getGraph()).rejects.toMatchObject({ status: 503 })
    await expect(getGraph()).rejects.toBeInstanceOf(ApiError)
  })
})
