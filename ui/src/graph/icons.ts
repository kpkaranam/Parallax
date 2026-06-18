import type { CanonicalType } from '../model/types'
import fallback from '../assets/icons/_fallback.svg'

// Vite resolves these glob imports to asset URLs at build time. import.meta.glob
// needs literal patterns, so each provider directory is declared explicitly.
const sets: Record<string, Record<string, string>> = {
  aws: import.meta.glob<string>('../assets/icons/aws/*.svg', { eager: true, import: 'default', query: '?url' }),
  gcp: import.meta.glob<string>('../assets/icons/gcp/*.svg', { eager: true, import: 'default', query: '?url' }),
  azure: import.meta.glob<string>('../assets/icons/azure/*.svg', { eager: true, import: 'default', query: '?url' }),
  oci: import.meta.glob<string>('../assets/icons/oci/*.svg', { eager: true, import: 'default', query: '?url' }),
}

function lookup(provider: string, t: CanonicalType): string | undefined {
  return sets[provider]?.[`../assets/icons/${provider}/${t}.svg`]
}

// provider-specific icon -> AWS (most complete) -> generic fallback.
export function iconFor(t: CanonicalType, provider?: string): string {
  return (provider ? lookup(provider, t) : undefined) ?? lookup('aws', t) ?? fallback
}
