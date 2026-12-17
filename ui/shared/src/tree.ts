import type { Entry, Source } from './types'

export interface TreeNode {
  name: string
  files: Entry[]
  children: TreeNode[]
}

export type SortBy = 'name' | 'date'

export function sortEntries(entries: Entry[], sortBy: SortBy, ascending: boolean): Entry[] {
  return [...entries].sort((a, b) => {
    const cmp = sortBy === 'name' ? a.name.localeCompare(b.name) : a.mtime - b.mtime
    return ascending ? cmp : -cmp
  })
}

/** The entries as folder trees, one per source. */
export function buildTree(entries: Entry[], sources: Source[]): TreeNode[] {
  const roots: TreeNode[] = sources.map((source) => ({ name: source.path, files: [], children: [] }))
  const rootBySource = new Map(sources.map((source, index) => [source.id, roots[index]]))
  for (const entry of entries) {
    const root = rootBySource.get(entry.sourceId)
    if (!root) continue
    const dirs = entry.folder.split('/').filter((part) => part.length > 0)
    insert(root, dirs, entry)
  }
  return roots
}

function insert(node: TreeNode, dirs: string[], entry: Entry): void {
  if (dirs.length === 0) {
    node.files.push(entry)
    return
  }
  const [head, ...rest] = dirs
  let child = node.children.find((c) => c.name === head)
  if (!child) {
    child = { name: head, files: [], children: [] }
    node.children.push(child)
  }
  insert(child, rest, entry)
}
