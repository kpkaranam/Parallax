import { useQuery } from '@tanstack/react-query'
import { getSnapshotResources } from '../api/client'

export function useSnapshotResources(id: string | null) {
  return useQuery({
    queryKey: ['snapshot-resources', id],
    queryFn: () => getSnapshotResources(id as string),
    enabled: id != null,
  })
}
