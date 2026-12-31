import {
  createPluginContext,
  Platform,
  useTheme,
  __renderElement,
  __beginFrame,
  __currentRun,
  __beginSurface,
  __endSurface,
  __withPopover,
  __openPopover,
  __letSleep,
  __runEffects,
  __takeComboboxDirty,
  __takeStateChanged,
  __sendEffects,
  __hasUnsentEffects,
  __screens,
  __panels,
  __settingsScreens,
  __themes,
  __listCommands,
  __badges,
  __chatFooters,
  __sidebarItems,
  __footerIcons,
  __composerItems,
  __attachmentSources,
  __subscriptions,
  __hostEffects,
  __reportUncaught,
} from "plugin-sdk";
import contribute from "plugin-entry";

let __contributed = false;
let __contributeError = null;

function ensureContributed() {
  if (__contributed) return;
  __contributed = true;
  const ctx = createPluginContext();
  try {
    if (typeof contribute === "function") {
      contribute(ctx);
    }
  } catch (e) {
    __contributeError = "" + e;
  }
}

function renderComponent(surfaceKey, Comp, props) {
  if (typeof Comp !== "function") return null;
  try {
    let tree = null;
    for (let pass = 0; pass < 3; pass++) {
      __beginSurface(surfaceKey, pass > 0, props.layout && props.layout.width ? props.layout : undefined);
      tree = __renderElement(Comp(props));
      if (Array.isArray(tree)) tree = { kind: "vstack", children: tree };
      __runEffects();
      if (!__takeStateChanged()) break;
    }
    __endSurface(surfaceKey);
    return tree || null;
  } catch (e) {
    return { kind: "text", text: "Plugin render error: " + e, muted: true };
  }
}

function resolveTitle(t, fallback) {
  if (typeof t === "function") {
    try { return "" + (t() || fallback); } catch { return fallback; }
  }
  return t ? "" + t : fallback;
}

let __lastParsedInput = {};

export function __paseo_prepare_frame(rawInput) {
  try {
    let parsedInput = {};
    try { parsedInput = JSON.parse(rawInput || "{}"); } catch {}
    __lastParsedInput = parsedInput;
    __beginFrame(parsedInput);
    ensureContributed();
  } catch (e) {
    __contributeError = "" + e;
  }
}

export function __paseo_render_frame() {
  try {
    const parsedInput = __lastParsedInput || {};

    const commonProps = {
      workspaceId: parsedInput.workspaceId || "ws_1",
      agentId: parsedInput.agentId || "ag_1",
      params: parsedInput.params || {},
      theme: useTheme(),
      host: parsedInput.host || { id: "local", label: "Local Daemon", status: "online" },
      layout: { compact: !!(parsedInput.layout && parsedInput.layout.compact), platform: Platform.OS },
      currentScreen: parsedInput.currentScreen || null,
      openScreen(opts) {
        if (opts && opts.screenId) {
          __hostEffects.push({ kind: "openScreen", screenId: "" + opts.screenId });
        }
      },
      openSettings() {
        const settings = __settingsScreens[0];
        if (settings) __hostEffects.push({ kind: "openScreen", screenId: "" + settings.id });
      },
      // Not part of the Paseo SDK, whose navigation prop also promises actions that the app lacks.
      openBrowser(url) { __hostEffects.push({ kind: "openBrowser", url: "" + (url || "") }); },
      close() {},
    };

    const renderedScreens = [];
    if (__contributeError) {
      renderedScreens.push({
        id: "error",
        title: "Plugin error",
        tree: { kind: "text", text: "Contribute error: " + __contributeError, muted: true },
      });
    }
    const mainCount = __screens.length + __panels.length;
    const allSurfaces = [
      ...__screens,
      ...__panels,
      ...__settingsScreens,
    ];
    for (let i = 0; i < allSurfaces.length; i++) {
      const s = allSurfaces[i];
      const Comp = s.Component || s.component;
      const asleep = __letSleep("screen:" + i, s.id || "main");
      const workspaceScoped = s.workspaceScope === "sortie";
      const explorer = workspaceScoped ? parsedInput.sortieExplorer : null;
      const props = explorer ? Object.assign({}, commonProps, {
        workspaceId: explorer.workspaceId,
        params: { workspaceId: explorer.workspaceId },
        layout: { width: explorer.width, compact: true, platform: Platform.OS },
      }) : commonProps;
      const tree = asleep ? undefined : renderComponent("screen:" + i, Comp, props);
      if (asleep || tree) {
        const entry = {
          id: s.id || "main",
          title: resolveTitle(s.title, "Plugin"),
          tree,
          asleep,
        };
        if (workspaceScoped) entry.workspaceScoped = true;
        if (explorer) entry.workspaceId = explorer.workspaceId;
        if (typeof s.icon === "string" && s.icon) entry.icon = s.icon;
        if (i >= mainCount) entry.isSettings = true;
        renderedScreens.push(entry);
      }
    }

    const renderedBadges = [];
    for (let i = 0; i < __badges.length; i++) {
      const b = __badges[i];
      const tree = renderComponent("badge:" + i, b.Component || b.component, commonProps);
      if (tree) {
        renderedBadges.push({ id: b.id || "badge", title: b.title || "Badge", tree });
      }
    }

    const renderedFooters = [];
    for (let i = 0; i < __chatFooters.length; i++) {
      const f = __chatFooters[i];
      const tree = renderComponent("footer:" + i, f.Component || f.component, commonProps);
      if (tree) {
        renderedFooters.push({ id: f.id || "footer", title: f.title || "Footer", tree });
      }
    }

    const renderedSidebar = [];
    for (let i = 0; i < __sidebarItems.length; i++) {
      const item = __sidebarItems[i];
      const tree = renderComponent("sidebar:" + i, item.Component || item.component, commonProps);
      if (tree) {
        const entry = { id: item.id || "item", title: resolveTitle(item.title, "Item"), tree };
        if (typeof item.icon === "string" && item.icon) entry.icon = item.icon;
        renderedSidebar.push(entry);
      }
    }

    const renderWithPopovers = (surface, items, title) => {
      const rendered = [];
      for (let i = 0; i < items.length; i++) {
        const item = items[i];
        const key = surface + ":" + i + ":" + (item.id || "");
        const tree = renderComponent(key, item.Component || item.component, __withPopover(key, commonProps));
        if (!tree) continue;
        const entry = { id: item.id || surface, title: resolveTitle(item.title, title), tree };
        const open = __openPopover(key);
        if (open) {
          const props = Object.assign({}, commonProps, { close: open.close });
          entry.popover = renderComponent(open.key, open.Content, props);
          entry.closeId = open.closeId;
        }
        rendered.push(entry);
      }
      return rendered;
    };
    const renderedFooterIcons = renderWithPopovers("footer-icon", __footerIcons, "");
    const renderedComposer = renderWithPopovers("composer", __composerItems, "Composer");

    // From here on a change comes from an answer, and shows only with another round.
    __takeStateChanged();
    return JSON.stringify({
      screens: renderedScreens,
      badges: renderedBadges,
      chatFooters: renderedFooters,
      sidebarItems: renderedSidebar,
      footerIcons: renderedFooterIcons,
      composerItems: renderedComposer,
      themes: __themes,
      commands: __listCommands(),
      attachmentSources: __attachmentSources,
      subscriptions: __subscriptions(),
      effects: __sendEffects(),
      gen: __currentRun(),
      wakeMs: globalThis.__paseoNextTimer(),
    });
  } catch (e) {
    return JSON.stringify({
      screens: [{ id: "error", title: "Plugin error", tree: { kind: "text", text: "Eval error: " + e, muted: true } }],
    });
  }
}

export function __paseo_needs_rerender() {
  const changed = __takeStateChanged() || __hasUnsentEffects();
  return __takeComboboxDirty() || (changed ? 1 : 0);
}

export function __paseo_uncaught(error) {
  __reportUncaught(error);
}

export function __paseo_eval_entry(rawInput) {
  __paseo_prepare_frame(rawInput);
  return __paseo_render_frame();
}

globalThis.__paseo_keep = __paseo_eval_entry;
globalThis.__paseo_keep_prepare = __paseo_prepare_frame;
globalThis.__paseo_keep_render = __paseo_render_frame;
globalThis.__paseo_keep_dirty = __paseo_needs_rerender;
globalThis.__paseo_keep_uncaught = __paseo_uncaught;
