/** File references carry an opaque backend-generated checkout key. Decode
 * only for human-readable labels. The server validates every file operation. */
export function fileReference(path: string, origin?: string): string {
  const value = path.trim().replace(/^(?:\.\/)+/, '');
  if (
    !origin ||
    !value ||
    /^(?:\/|[a-z][\w+.-]*:|\\\\|@worktree\/|\.astrion\/(?:worktrees|user_upload|conversation_assets)\/)/i.test(
      value
    )
  ) {
    return value;
  }
  return `${origin}/${value}`;
}

export function nodeFileReference(node: Element, path: string): string {
  const container = node.closest<HTMLElement>('.markdown-renderer');
  return fileReference(path, container?.dataset.fileOrigin);
}

export function originDirectory(path: string): string {
  const token = /^@worktree\/[rx]([A-Za-z0-9_-]+)\//.exec(path)?.[1];
  if (!token) return '';
  try {
    const bytes = atob(token.replace(/-/g, '+').replace(/_/g, '/'));
    return new TextDecoder().decode(Uint8Array.from(bytes, (c) => c.charCodeAt(0)));
  } catch {
    return '';
  }
}

export function displayFilePath(path: string): string {
  const root = originDirectory(path);
  if (root) return path.replace(/^@worktree\/[^/]+\//, () => `${root}/`);
  return path.replace(/^@worktree\/main\//, '');
}

export function fileLabel(path: string): string {
  const root = originDirectory(path).split('/').pop();
  const name = path.split('/').pop() || path;
  return root ? `${name} · ${root}` : name;
}
