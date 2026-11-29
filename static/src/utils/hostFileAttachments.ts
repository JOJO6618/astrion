declare global {
  interface Window {
    astrionFileAttachments?: { pathForFile: (file: File) => string };
  }
}

export function isHostFileAttachment(path: string): boolean {
  // Existing uploaded attachments use workspace-relative paths.
  return /^(?:\/|[a-z]:[/\\]|\\\\)/i.test(path);
}

export function hostFileAttachments(files: string[]): string[] | undefined {
  const paths = files.filter(isHostFileAttachment);
  return paths.length ? paths : undefined;
}
