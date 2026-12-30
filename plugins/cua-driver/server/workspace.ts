interface WorkspaceLookup {
  workspaces: {
    ref(id: string): { refresh(): Promise<{ workspaceDirectory: string } | null> };
  };
}

export async function resolveWorkspaceCwd(
  paseo: WorkspaceLookup,
  workspaceId?: string,
): Promise<string | null> {
  if (!workspaceId) return null;
  try {
    const workspace = await paseo.workspaces.ref(workspaceId).refresh();
    return workspace?.workspaceDirectory ?? null;
  } catch {
    return null;
  }
}
