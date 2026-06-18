import { Handle, Position, type NodeProps } from '@xyflow/react'
import type { TwinNode } from '../graph/adapter'
import { severityColor } from '../graph/severity'
import { diffStatusColor } from '../graph/diff'

const PROVIDER_COLORS: Record<string, string> = {
  aws: 'var(--provider-aws)', floci: 'var(--provider-floci)',
  gcp: 'var(--provider-gcp)', azure: 'var(--provider-azure)', oci: 'var(--provider-oci)',
}

export function TwinMapNode({ data }: NodeProps<TwinNode>) {
  const accent = data.diffStatus
    ? diffStatusColor(data.diffStatus)
    : data.severity
      ? severityColor(data.severity)
      : data.tint
  const border = data.diffStatus || data.severity ? `1px solid ${accent}` : '1px solid var(--border)'
  return (
    <div style={{
      display: 'flex', alignItems: 'center', gap: 8, minWidth: 150, padding: '6px 10px',
      background: 'var(--panel)', border, borderLeft: `3px solid ${accent}`,
      borderRadius: 6, color: 'var(--text)', fontSize: 12, opacity: data.dimmed ? 0.35 : 1,
    }}>
      <Handle type="target" position={Position.Top} style={{ opacity: 0 }} />
      <img src={data.iconUrl} alt="" width={16} height={16} />
      <span style={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{data.label}</span>
      <span style={{ marginLeft: 'auto', fontSize: 9, background: 'var(--bg)', borderRadius: 3, padding: '1px 5px', color: PROVIDER_COLORS[data.provider] ?? 'var(--provider-aws)' }}>
        {data.provider}
      </span>
      <Handle type="source" position={Position.Bottom} style={{ opacity: 0 }} />
    </div>
  )
}
