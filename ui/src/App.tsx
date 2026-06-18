import { useMemo, useState } from 'react'
import { useGraph } from './hooks/useGraph'
import { useCanonicalTypes } from './hooks/useCanonicalTypes'
import { useSnapshots } from './hooks/useSnapshots'
import { useSnapshotResources } from './hooks/useSnapshotResources'
import { useDiff } from './hooks/useDiff'
import { AppShell, type View } from './components/AppShell'
import { FilterRail } from './components/FilterRail'
import { NodeDetailPanel } from './components/NodeDetailPanel'
import { TwinMap } from './components/TwinMap'
import { DiscoverDialog } from './components/DiscoverDialog'
import { SimulateView } from './components/simulate/SimulateView'
import { SandboxView } from './components/sandbox/SandboxView'
import { SnapshotsView } from './components/snapshots/SnapshotsView'
import { SnapshotPicker } from './components/snapshots/SnapshotPicker'
import { DiffLegend } from './components/snapshots/DiffLegend'
import { applyFilters, emptyFilters, extractOptions, type FilterState } from './graph/filters'
import { contentsToGraph, diffOverlayGraph } from './graph/diff'
import type { CanonicalResource, GraphSnapshot } from './model/types'

const EMPTY: GraphSnapshot = { nodes: [], edges: [], org_nodes: [], account_edges: [] }

export function App() {
  const graph = useGraph()
  const snapshots = useSnapshots()
  useCanonicalTypes() // loads canonical-type metadata into the registry cache app-wide
  const [view, setView] = useState<View>('twin')
  const [filters, setFilters] = useState<FilterState>(emptyFilters())
  const [selected, setSelected] = useState<CanonicalResource | null>(null)
  const [showDiscover, setShowDiscover] = useState(false)
  const [staleOnly, setStaleOnly] = useState(false)
  const [viewSnapshotId, setViewSnapshotId] = useState<string | null>(null)
  const [diffOverlay, setDiffOverlay] = useState<{ from: string; to: string } | null>(null)

  // Historical snapshot resources (for view-as-of-T or as the diff-overlay base).
  const activeSnapId = diffOverlay?.to ?? viewSnapshotId
  const snapResources = useSnapshotResources(activeSnapId)
  const overlayDiff = useDiff(diffOverlay?.from ?? null, diffOverlay?.to ?? null)

  const liveSnapshot = useMemo(() => graph.data ?? EMPTY, [graph.data])

  // Which graph the Twin Map shows + any diff coloring.
  const { twinSnapshot, diffStatusById, historical } = useMemo(() => {
    if (diffOverlay && snapResources.data && overlayDiff.data) {
      const { graph: g, statusById } = diffOverlayGraph(snapResources.data, overlayDiff.data)
      return { twinSnapshot: g, diffStatusById: statusById, historical: false as const }
    }
    if (viewSnapshotId && snapResources.data) {
      return { twinSnapshot: contentsToGraph(snapResources.data), diffStatusById: undefined, historical: true as const }
    }
    return { twinSnapshot: liveSnapshot, diffStatusById: undefined, historical: false as const }
  }, [diffOverlay, viewSnapshotId, snapResources.data, overlayDiff.data, liveSnapshot])

  const options = useMemo(() => extractOptions(twinSnapshot), [twinSnapshot])
  const filtered = useMemo(() => {
    const base = applyFilters(twinSnapshot, filters)
    if (!staleOnly || diffOverlay || viewSnapshotId) return base
    return { ...base, nodes: base.nodes.filter((n) => n.state === 'stale') }
  }, [twinSnapshot, filters, staleOnly, diffOverlay, viewSnapshotId])

  const is503 = graph.isError && (graph.error as { status?: number })?.status === 503

  // Mutually-exclusive setters.
  const pickSnapshot = (id: string | null) => { setDiffOverlay(null); setViewSnapshotId(id) }
  const showDiffOnMap = (from: string, to: string) => { setViewSnapshotId(null); setStaleOnly(false); setDiffOverlay({ from, to }); setView('twin') }

  const twinContent = () => {
    const usingArchive = !!(diffOverlay || viewSnapshotId)
    if (!usingArchive && graph.isLoading) return <Centered text="Loading twin…" />
    if (!usingArchive && is503) return <Centered text="Graph backend unavailable. Is Neo4j running? Retry shortly." />
    if (!usingArchive && graph.isError) return <Centered text="Failed to load the graph." />
    if (usingArchive && snapResources.isLoading) return <Centered text="Loading snapshot…" />
    if (usingArchive && snapResources.isError) return <Centered text="Failed to load that snapshot." />
    if (!usingArchive && twinSnapshot.nodes.length === 0) return <Centered text="No resources yet. Run a discovery to populate your twin." />
    return (
      <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0 }}>
        {diffOverlay && (
          <div style={{ padding: '6px 12px', borderBottom: '1px solid var(--border)', fontSize: 12, color: 'var(--muted)', display: 'flex', gap: 12, alignItems: 'center' }}>
            <span>Diff overlay: {diffOverlay.from.slice(0, 8)} → {diffOverlay.to.slice(0, 8)}</span>
            <DiffLegend />
            <button onClick={() => setDiffOverlay(null)} style={linkBtn}>Clear</button>
          </div>
        )}
        {historical && (
          <div style={{ padding: '6px 12px', borderBottom: '1px solid var(--border)', fontSize: 12, color: 'var(--muted)' }}>
            Viewing snapshot {snapResources.data?.discovered_at?.slice(0, 16).replace('T', ' ')} (read-only).
            <button onClick={() => setViewSnapshotId(null)} style={linkBtn}>Back to latest</button>
          </div>
        )}
        {staleOnly && !diffOverlay && !viewSnapshotId && (
          <div style={{ padding: '6px 12px', borderBottom: '1px solid var(--border)', fontSize: 12, color: 'var(--muted)' }}>
            Showing stale resources. <button onClick={() => setStaleOnly(false)} style={linkBtn}>Clear</button>
          </div>
        )}
        <TwinMap snapshot={filtered} onSelect={setSelected} diffStatusById={diffStatusById} />
      </div>
    )
  }

  const content = () => {
    if (view === 'twin') return twinContent()
    if (view === 'simulate') return <SimulateView snapshot={liveSnapshot} />
    if (view === 'sandbox') return <SandboxView />
    return <SnapshotsView graph={liveSnapshot} onHighlightStale={() => { pickSnapshot(null); setStaleOnly(true); setView('twin') }} onViewDiffOnMap={showDiffOnMap} />
  }

  const showRail = view === 'twin' && twinSnapshot.nodes.length > 0
  const showDrawer = view === 'twin'

  return (
    <>
      <AppShell
        view={view}
        onView={setView}
        onDiscover={() => setShowDiscover(true)}
        picker={<SnapshotPicker snapshots={snapshots.data?.snapshots ?? []} value={viewSnapshotId} onChange={pickSnapshot} />}
        rail={showRail ? <FilterRail options={options} value={filters} onChange={setFilters} /> : undefined}
        drawer={showDrawer ? <NodeDetailPanel resource={selected} onClose={() => setSelected(null)} /> : undefined}
      >
        {content()}
      </AppShell>
      {showDiscover && <DiscoverDialog onClose={() => setShowDiscover(false)} />}
    </>
  )
}

const linkBtn: React.CSSProperties = { background: 'none', border: 'none', color: 'var(--accent)', cursor: 'pointer' }

function Centered({ text }: { text: string }) {
  return (
    <div style={{ flex: 1, display: 'flex', alignItems: 'center', justifyContent: 'center', color: 'var(--muted)', padding: 24, textAlign: 'center' }}>
      {text}
    </div>
  )
}
