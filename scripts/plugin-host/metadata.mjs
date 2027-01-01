// Check TurboPaseo extensions before staging a release or compiling a client.
// Paseo validates its own SDK fields and version ranges when loading the plugin.
const record = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const text = (v) => typeof v === "string" && v.trim().length > 0;

export function validatePluginMetadata(manifest, path) {
  const fail = (field) => { throw new Error(`Invalid ${field} in ${path}`); };
  if (!record(manifest)) fail("plugin manifest");
  const { optional, bundleVersion, managerSummary, managerActions } = manifest;
  if (optional !== undefined && typeof optional !== "boolean") fail("optional");
  if (bundleVersion !== undefined && (!Number.isSafeInteger(bundleVersion) || bundleVersion < 0)) {
    fail("bundleVersion");
  }
  if (managerSummary !== undefined) {
    if (!record(managerSummary) || !text(managerSummary.id) || managerSummary.id !== manifest.id ||
        managerSummary.id.length > 120) fail("managerSummary.id");
    if (!text(managerSummary.description) || managerSummary.description.trim().length > 240) {
      fail("managerSummary.description");
    }
  }
  if (managerActions === undefined) return;
  if (!record(managerActions)) fail("managerActions");
  for (const [id, action] of Object.entries(managerActions)) {
    const key = `managerActions.${id}`;
    if (!text(id) || id.length > 300 || id.trim() !== id || !record(action)) fail(key);
    const { title, description, hidden, effect, route, input } = action;
    if (title !== undefined && !text(title)) fail(key + ".title");
    if (description !== undefined && !text(description)) fail(key + ".description");
    if (hidden !== undefined && typeof hidden !== "boolean") fail(key + ".hidden");
    if (effect !== undefined && effect !== "read" && effect !== "change") fail(key + ".effect");
    if (input !== undefined && !record(input)) fail(key + ".input");
    if (route !== undefined) {
      if (typeof route !== "string" || !/^(GET|POST|PUT|PATCH|DELETE) \/(?!\/)\S*$/.test(route)) {
        fail(key + ".route");
      }
      if (effect === "read" && !route.startsWith("GET ")) fail(key + ".effect");
    }
  }
}
