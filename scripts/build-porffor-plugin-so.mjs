#!/usr/bin/env node
/**
 * Experimental: precompile a real Paseo client plugin (.tsx/.ts/.js) through Porffor
 * into a Linux shared library (.so) that `native/tpui` loads via `dlopen`
 * with zero embedded JS engine.
 *
 * Usage:
 *   node scripts/build-porffor-plugin-so.mjs <plugin/index.client.tsx> <output.so> [--portable]
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const startedAt = new Date();
const [, , inputPath, outputPath] = process.argv;
if (!inputPath || !outputPath) {
  console.error("Usage: node scripts/build-porffor-plugin-so.mjs <input.tsx> <output.so> [--portable]");
  process.exit(1);
}

const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");

function findPorfforEntry() {
  if (process.env.PORF_ENTRY && fs.existsSync(process.env.PORF_ENTRY)) {
    return process.env.PORF_ENTRY;
  }
  const base = path.join(repoRoot, ".scratch", "porffor");
  if (fs.existsSync(base)) {
    const dirs = fs
      .readdirSync(base)
      .map((name) => {
        const full = path.join(base, name, "runtime", "index.js");
        return fs.existsSync(full) ? { full, mtime: fs.statSync(full).mtimeMs } : null;
      })
      .filter(Boolean)
      .sort((a, b) => b.mtime - a.mtime);
    if (dirs.length > 0) return dirs[0].full;
  }
  throw new Error("Could not locate Porffor under .scratch/porffor/. Run `make porffor-compiler` first.");
}

function findEsbuild() {
  const candidates = [
    path.join(repoRoot, "paseo", "node_modules", ".bin", "esbuild"),
    path.join(repoRoot, "work", "paseo", "node_modules", ".bin", "esbuild"),
    "esbuild",
  ];
  for (const bin of candidates) {
    try {
      execFileSync(bin, ["--version"], { stdio: "ignore" });
      return bin;
    } catch {}
  }
  throw new Error("esbuild not found in PATH or paseo/node_modules/.bin/esbuild");
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "paseo-porf-so-"));

try {
  const shimPath = path.join(tmpDir, "shim.js");
  fs.writeFileSync(
    shimPath,
    `
// --- Runtime input state (updated on every paseo_plugin_eval call) ---
export let __hostInput = {};
// What the plugin listens to, by a number that the app sends each event with.
const __subs = {};
export const __hostEffects = [];
// How many of them the host has. A promise can add one once the output is written.
let __sentEffects = 0;
let __hookStore = {};
let __visitedPaths = {};
let __pathStack = [];
let __childCounters = [0];
let __activePath = "root";
let __hookCursor = 0;
let __pendingEffects = [];
let __pressCallbacks = {};
let __inputCallbacks = {};
let __cbSeq = 0;
let __surfaceActions = 0;
// The callbacks of the last runs. A click names the run that it was made in, as a later run may
// have given its id to another button.
const __KEPT_RUNS = 8;
const __DRAWN_ENOUGH = 20;
let __run = 0;
let __runs = [];
let __localSettings = {};
let __localRevisions = {};
// Requests to the daemon that wait for their answer. The IDs start at the time, so that the answer
// to an earlier library never settles a request of this one.
let __callSeq = Date.now();
const __calls = {};
const __lastAnswers = {};
const __settledSurfaces = {};
const __settingsSaves = {};
const __commandCallbacks = {};
let __stateChanged = false;
let __layoutWidths = {};
let __availWidthStack = [1000];
let __onLayoutSeq = 0;
let __inputCounts = {};
let __comboboxCache = {};
let __comboboxQueried = {};
let __comboboxDirty = false;

if (typeof globalThis.Intl === "undefined" || !globalThis.Intl || typeof globalThis.Intl.DateTimeFormat !== "function") {
  const __MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
  function DateTimeFormat(_locale, opts) {
    const o = opts || {};
    return {
      resolvedOptions() { return { locale: "en-US", timeZone: o.timeZone || "UTC" }; },
      format(d) {
        const dt = d instanceof Date ? d : new Date(d || 0);
        if (o.month === "long") return __MONTHS[dt.getUTCMonth()] || "January";
        return dt.toISOString ? dt.toISOString().slice(0, 16).replace("T", " ") : "";
      },
      formatToParts(d) {
        const dt = d instanceof Date ? d : new Date(d || 0);
        return [
          { type: "year", value: "" + dt.getUTCFullYear() },
          { type: "month", value: "" + (dt.getUTCMonth() + 1) },
          { type: "day", value: "" + dt.getUTCDate() },
          { type: "hour", value: "" + dt.getUTCHours() },
          { type: "minute", value: "" + dt.getUTCMinutes() },
        ];
      },
    };
  }
  function NumberFormat() {
    return { format(n) { return "" + n; } };
  }
  globalThis.Intl = { DateTimeFormat, NumberFormat };
}

export function __flushTimers() {
  if (typeof globalThis.__paseoFlushTimers === "function") {
    globalThis.__paseoFlushTimers();
  }
}

/**
 * A part of the input that is as it was keeps its identity, so that what depends on it is not done
 * again in each run.
 */
function __keepUnchanged(input, before) {
  const versions = input.versions || {};
  const known = before.versions || {};
  const keys = Object.keys(versions);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    if (known[k] === versions[k] && before[k] !== undefined) input[k] = before[k];
  }
  return input;
}

export function __beginFrame(input) {
  __hostInput = __keepUnchanged(input || {}, __hostInput);
  __hostEffects.splice(0, __sentEffects);
  __sentEffects = 0;
  __comboboxQueried = {};
  __comboboxDirty = false;
  const answers = __hostInput.answers || [];
  for (let i = 0; i < answers.length; i++) {
    if (answers[i].sub !== undefined) {
      __hear(answers[i]);
      continue;
    }
    const call = __calls[answers[i].call];
    if (!call) continue;
    delete __calls[answers[i].call];
    if (typeof answers[i].error === "string") {
      call.reject(new Error(answers[i].error));
      continue;
    }
    __lastAnswers[call.name] = answers[i].output;
    call.resolve(answers[i].output);
  }
  __flushTimers();
  if (__hostInput.event) {
    __lastUncaught = "";
    const ev = __hostInput.event;
    let press = __pressCallbacks;
    let input = __inputCallbacks;
    if (typeof ev.gen === "number" && ev.gen !== __run) {
      const run = __runs.find((r) => r.id === ev.gen);
      press = run ? run.press : {};
      input = run ? run.input : {};
    }
    try {
      if (ev.kind === "press" && ev.id && typeof press[ev.id] === "function") {
        press[ev.id]();
      } else if (ev.kind === "command" && ev.id && typeof __commandCallbacks[ev.id] === "function") {
        __runCommand(__commandCallbacks[ev.id], typeof ev.value === "string" ? ev.value : "");
      } else if (ev.kind === "input" && ev.id && typeof input[ev.id] === "function") {
        input[ev.id](typeof ev.value === "string" ? ev.value : "");
      }
    } catch (e) {
      __hostEffects.push({ kind: "toast", message: "Plugin action error: " + e });
    }
  }
  __pressCallbacks = {};
  __inputCallbacks = {};
  __cbSeq = 0;
  __run += 1;
  __runs.push({ id: __run, press: __pressCallbacks, input: __inputCallbacks });
  if (__runs.length > __KEPT_RUNS) __runs.shift();
}

/** Asks the daemon. The answer comes with the input of a later run. */
function __ask(name, effect) {
  return new Promise((resolve, reject) => {
    const call = ++__callSeq;
    __calls[call] = { name, resolve, reject };
    effect.call = call;
    __hostEffects.push(effect);
  });
}

function __call(name, input) {
  if (!name) return Promise.reject(new Error("The request has no name"));
  return __ask(name, { kind: "rpc", method: name, input: input || {} });
}

/** Listens to the plugin's server code until the returned function is called. */
function __subscribe(def, input, onEvent, options) {
  const id = ++__callSeq;
  let isLive = null;
  const ready = new Promise((resolve) => { isLive = resolve; });
  __subs[id] = {
    id,
    name: (def && def.name) || "",
    input: input || {},
    onEvent,
    onClosed: options && options.onClosed,
    isLive,
  };
  const release = () => {
    delete __subs[id];
  };
  release.ready = ready;
  release.release = () => {
    release();
    return Promise.resolve();
  };
  return release;
}

export function __subscriptions() {
  const ids = Object.keys(__subs);
  const list = [];
  for (let i = 0; i < ids.length; i++) {
    const sub = __subs[ids[i]];
    list.push({ id: sub.id, name: sub.name, input: sub.input });
  }
  return list;
}

function __hear(news) {
  const sub = __subs[news.sub];
  if (!sub) return;
  try {
    if (news.kind === "live") {
      sub.isLive();
    } else if (news.kind === "event") {
      sub.onEvent(news.event);
      __stateChanged = true;
    } else {
      delete __subs[news.sub];
      if (typeof sub.onClosed === "function") {
        sub.onClosed(typeof news.error === "string" ? { error: new Error(news.error) } : {});
      }
    }
  } catch (e) {
    __hostEffects.push({ kind: "toast", message: "Plugin event error: " + e });
  }
}

function __unsupported(name) {
  return Promise.reject(new Error(name + " is not available in tpui"));
}

function __openScreen(opts) {
  if (opts && opts.screenId) {
    __hostEffects.push({ kind: "openScreen", screenId: "" + opts.screenId });
  }
}

function __runCommand(run, args) {
  const agents = __hostInput.agents || {};
  const workspaces = __hostInput.workspaces || {};
  const done = run({
    args,
    paseo: usePaseo(),
    rpc: (def, input) => __call(typeof def === "string" ? def : ((def && def.name) || ""), input),
    openScreen: __openScreen,
    agent: agents[__hostInput.agentId] || null,
    workspace: workspaces[__hostInput.workspaceId] || null,
    toast: useToast(),
  });
  if (done && typeof done.then === "function") {
    done.then(undefined, (e) => {
      __hostEffects.push({ kind: "toast", message: (e && e.message) || "" + e });
    });
  }
}

let __lastUncaught = "";
/** Shows an error that nothing in the plugin handled. The same one shows again only after an action. */
export function __reportUncaught(error) {
  const message = "Plugin error: " + ((error && error.message) || "" + error);
  if (message === __lastUncaught) return;
  __lastUncaught = message;
  __hostEffects.push({ kind: "toast", variant: "error", message });
}

export function __takeStateChanged() {
  const changed = __stateChanged;
  __stateChanged = false;
  return changed;
}

export function __sendEffects() {
  __sentEffects = __hostEffects.length;
  return __hostEffects;
}

export function __hasUnsentEffects() {
  return __hostEffects.length > __sentEffects;
}

export function __currentRun() {
  return __run;
}

export function __beginSurface(surfaceKey, again, layout) {
  // An action has the same number however many passes its surface needs.
  if (again) __cbSeq = __surfaceActions;
  else __surfaceActions = __cbSeq;
  __visitedPaths = {};
  __pathStack = [surfaceKey];
  __childCounters = [0];
  __activePath = surfaceKey;
  __hookCursor = 0;
  __pendingEffects = [];
  const surfaceLayout = layout || __hostInput.layout;
  const baseW = (surfaceLayout && typeof surfaceLayout.width === "number" && surfaceLayout.width > 0)
    ? surfaceLayout.width
    : 1000;
  __availWidthStack = [baseW];
  __onLayoutSeq = 0;
  __inputCounts = {};
}

/** The name of the next text field of a component. It stays the same, and with it the focus, when the plugin draws again. */
function __nextInputId() {
  const count = (__inputCounts[__activePath] || 0) + 1;
  __inputCounts[__activePath] = count;
  return "i_" + __activePath + ":" + count;
}

export function __runEffects() {
  if (__pendingEffects.length === 0) return false;
  const list = __pendingEffects;
  __pendingEffects = [];
  for (let i = 0; i < list.length; i++) {
    const item = list[i];
    try {
      if (typeof item.slot.cleanup === "function") {
        item.slot.cleanup();
      }
      const res = item.fn();
      item.slot.cleanup = typeof res === "function" ? res : null;
    } catch {}
  }
  return true;
}

export function __endSurface(surfaceKey) {
  const prefix = surfaceKey + "/";
  const keys = Object.keys(__hookStore);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    if ((k === surfaceKey || k.indexOf(prefix) === 0) && !__visitedPaths[k]) {
      const hooks = __hookStore[k] || [];
      delete __hookStore[k];
      for (let j = 0; j < hooks.length; j++) {
        const cleanup = hooks[j] && hooks[j].cleanup;
        if (typeof cleanup === "function") {
          try { cleanup(); } catch {}
        }
      }
    }
  }
  // A component that comes back has a new state, and is told its width again.
  const widths = Object.keys(__layoutWidths);
  for (let i = 0; i < widths.length; i++) {
    const path = widths[i].slice(0, widths[i].lastIndexOf(":L"));
    if ((path === surfaceKey || path.indexOf(prefix) === 0) && !__visitedPaths[path]) delete __layoutWidths[widths[i]];
  }
}

// What the items above the message box opened with openPopover, by surface.
const __popovers = {};
let __popoverSeq = 0;

export function __withPopover(surfaceKey, props) {
  return Object.assign({}, props, {
    openPopover(Content) {
      __closePopover(surfaceKey);
      __popovers[surfaceKey] = { Content, key: surfaceKey + ":popover" + (++__popoverSeq) };
      __stateChanged = true;
    },
  });
}

function __closePopover(surfaceKey) {
  const open = __popovers[surfaceKey];
  if (!open) return;
  delete __popovers[surfaceKey];
  __visitedPaths = {};
  __endSurface(open.key);
  __stateChanged = true;
}

/** The open popover of a surface, with what closes it and the action for that. */
export function __openPopover(surfaceKey) {
  const open = __popovers[surfaceKey];
  if (!open) return null;
  const close = () => { if (__popovers[surfaceKey] === open) __closePopover(surfaceKey); };
  const closeId = "p_" + (__cbSeq++);
  __pressCallbacks[closeId] = close;
  return { key: open.key, Content: open.Content, close, closeId };
}

/**
 * Whether a screen that is not open keeps its last content instead of being drawn. It is drawn
 * until its first requests are answered, so that it opens with content.
 */
export function __letSleep(surfaceKey, id) {
  const settled = __settledSurfaces[surfaceKey] || 0;
  if (id === __hostInput.openScreen) return false;
  if (settled < __DRAWN_ENOUGH) {
    __settledSurfaces[surfaceKey] = settled + (Object.keys(__calls).length === 0 ? __DRAWN_ENOUGH / 2 : 1);
    return false;
  }
  __visitedPaths = {};
  __endSurface(surfaceKey);
  return true;
}

export function __takeComboboxDirty() {
  if (!__comboboxDirty) return 0;
  __comboboxDirty = false;
  return 1;
}

let __cidSeq = 1;
function __enterComponent(keyHint, comp) {
  const idx = __childCounters[__childCounters.length - 1]++;
  let cid = "";
  if (comp && (typeof comp === "function" || typeof comp === "object")) {
    if (!comp.__paseoCid) comp.__paseoCid = __cidSeq++;
    cid = "c" + comp.__paseoCid + ":";
  }
  const seg = cid + (keyHint !== undefined && keyHint !== null ? "k:" + keyHint : "i:" + idx);
  const nextPath = __activePath + "/" + seg;
  __pathStack.push(nextPath);
  __childCounters.push(0);
  const prevPath = __activePath;
  const prevCursor = __hookCursor;
  __activePath = nextPath;
  __hookCursor = 0;
  __visitedPaths[nextPath] = true;
  return { prevPath, prevCursor };
}

function __leaveComponent(saved) {
  __pathStack.pop();
  __childCounters.pop();
  __activePath = saved.prevPath;
  __hookCursor = saved.prevCursor;
}

function __currentHooks() {
  let arr = __hookStore[__activePath];
  if (!arr) {
    arr = [];
    __hookStore[__activePath] = arr;
  }
  __visitedPaths[__activePath] = true;
  return arr;
}

// --- Minimal React hooks (Porffor-safe, persistent across frames) ---
export function useState(initial) {
  const hooks = __currentHooks();
  const idx = __hookCursor++;
  if (hooks.length <= idx) {
    const slot = { value: typeof initial === "function" ? initial() : initial, set: null };
    slot.set = (next) => {
      const value = typeof next === "function" ? next(slot.value) : next;
      if (Object.is(value, slot.value)) return;
      slot.value = value;
      __stateChanged = true;
    };
    hooks.push(slot);
  }
  return [hooks[idx].value, hooks[idx].set];
}
export function useReducer(reducer, initialArg, init) {
  const [val, setVal] = useState(() => (typeof init === "function" ? init(initialArg) : initialArg));
  const latest = useRef(reducer);
  latest.current = reducer;
  const dispatch = useCallback((action) => setVal((prev) => latest.current(prev, action)), []);
  return [val, dispatch];
}
export function useMemo(fn, deps) {
  const hooks = __currentHooks();
  const idx = __hookCursor++;
  if (hooks.length > idx && !__depsChanged(hooks[idx].deps, deps)) return hooks[idx].value;
  const slot = { deps: deps ? deps.slice() : null, value: undefined };
  if (hooks.length <= idx) hooks.push(slot);
  else hooks[idx] = slot;
  try {
    slot.value = fn();
  } catch (e) {
    slot.deps = null;
    throw e;
  }
  return slot.value;
}
export function useCallback(fn, deps) { return useMemo(() => fn, deps); }
function __depsChanged(prev, next) {
  if (!prev || !next) return true;
  if (prev.length !== next.length) return true;
  for (let i = 0; i < prev.length; i++) {
    if (!Object.is(prev[i], next[i])) return true;
  }
  return false;
}
export function useEffect(fn, deps) {
  const hooks = __currentHooks();
  const idx = __hookCursor++;
  if (hooks.length <= idx) {
    const slot = { deps: deps ? deps.slice() : null, cleanup: null };
    hooks.push(slot);
    if (typeof fn === "function") __pendingEffects.push({ fn, slot });
    return;
  }
  const slot = hooks[idx];
  if (__depsChanged(slot.deps, deps)) {
    slot.deps = deps ? deps.slice() : null;
    if (typeof fn === "function") __pendingEffects.push({ fn, slot });
  }
}
export const useLayoutEffect = useEffect;
export function useRef(initial) {
  const hooks = __currentHooks();
  const idx = __hookCursor++;
  if (hooks.length <= idx) {
    hooks.push({ current: initial });
  }
  return hooks[idx];
}
export function useSyncExternalStore(_subscribe, getSnapshot, _getServerSnapshot) {
  return typeof getSnapshot === "function" ? getSnapshot() : undefined;
}
export function useId() {
  const hooks = __currentHooks();
  const idx = __hookCursor++;
  if (hooks.length <= idx) {
    hooks.push("r_" + __activePath + "_" + idx);
  }
  return hooks[idx];
}
export function useDeferredValue(v) { return v; }
export function useTransition() { return [false, (fn) => { if (typeof fn === "function") fn(); }]; }
export function startTransition(fn) { if (typeof fn === "function") fn(); }
export const useInsertionEffect = useEffect;
export function useImperativeHandle(ref, create) {
  if (ref && typeof create === "function") {
    const val = create();
    if (typeof ref === "function") ref(val);
    else ref.current = val;
  }
}
export function useDebugValue() {}
export function createContext(defaultValue) {
  const ctx = {
    _default: defaultValue,
    _stack: [],
    Provider: null,
  };
  function Provider(props) {
    return { kind: "vstack", children: (props && props.children) || [] };
  }
  Provider.__ctx = ctx;
  ctx.Provider = Provider;
  return ctx;
}
export function useContext(ctx) {
  if (!ctx) return undefined;
  return ctx._stack && ctx._stack.length > 0 ? ctx._stack[ctx._stack.length - 1] : ctx._default;
}
export function Component(props) {
  this.props = props || {};
  this.state = null;
}
Component.prototype.setState = function(next) {
  this.state = typeof next === "function" ? next(this.state, this.props) : Object.assign({}, this.state || {}, next || {});
};
Component.prototype.render = function() { return null; };
export const PureComponent = Component;
export const Children = {
  toArray(c) {
    if (c === null || c === undefined) return [];
    return Array.isArray(c) ? c : [c];
  },
  count(c) { return Children.toArray(c).length; },
  map(c, fn) { return Children.toArray(c).map(fn); },
  forEach(c, fn) { Children.toArray(c).forEach(fn); },
};
export function isValidElement(x) { return !!(x && typeof x === "object" && typeof x.kind === "string"); }
export function cloneElement(el, props) { return Object.assign({}, el || {}, props || {}); }
export function memo(c) { return c; }
export function forwardRef(fn) { return (props) => fn(props, null); }
export const createElement = h;

// --- Minimal @tanstack/react-query shim ---
const __queries = {};
/** How long a query follows the app's own lists after a change that the daemon has yet to confirm. */
const __QUERY_FOLLOW_MS = 15000;
function __listVersions() {
  const v = __hostInput.versions || {};
  return v.agents + "/" + v.workspaces + "/" + v.projects;
}
function __query(queryKey) {
  const id = JSON.stringify(queryKey === undefined ? [] : queryKey);
  if (!__queries[id]) {
    __queries[id] = {
      key: queryKey, fn: null, data: undefined, error: null, at: 0,
      running: null, observers: 0, lists: "", followUntil: 0,
    };
  }
  return __queries[id];
}
function __fetchQuery(query) {
  if (query.running) return query.running;
  query.lists = __listVersions();
  const settle = (data, error) => {
    query.running = null;
    query.at = Date.now();
    query.error = error;
    if (!error) query.data = data;
    __stateChanged = true;
    return { data: query.data, error, isError: !!error, isSuccess: !error, status: error ? "error" : "success" };
  };
  __stateChanged = true;
  query.running = Promise.resolve()
    .then(() => query.fn({ queryKey: query.key }))
    .then((data) => settle(data, null), (error) => settle(undefined, error || new Error("The query failed")));
  return query.running;
}
export function useQuery(opts) {
  const query = __query(opts && opts.queryKey);
  if (opts && typeof opts.queryFn === "function") query.fn = opts.queryFn;
  const enabled = !!query.fn && !(opts && opts.enabled === false);
  const staleTime = opts && typeof opts.staleTime === "number" ? opts.staleTime : 0;
  const every = enabled && typeof opts.refetchInterval === "number" ? opts.refetchInterval : 0;
  const lists = __listVersions();
  useEffect(() => {
    query.observers += 1;
    return () => { query.observers -= 1; };
  }, [query]);
  useEffect(() => {
    if (enabled && (!query.at || Date.now() - query.at >= staleTime)) __fetchQuery(query);
  }, [query, enabled]);
  useEffect(() => {
    if (every <= 0) return undefined;
    const timer = setInterval(() => __fetchQuery(query), every);
    return () => clearInterval(timer);
  }, [query, every]);
  useEffect(() => {
    // Also once a fetch that began with older lists is back.
    if (enabled && query.at && lists !== query.lists && Date.now() < query.followUntil) __fetchQuery(query);
  }, [query, enabled, lists, query.at]);
  const isError = !!query.error;
  const isPending = query.data === undefined && !isError;
  return {
    data: query.data,
    error: query.error,
    status: isError ? "error" : isPending ? "pending" : "success",
    isPending,
    isError,
    isSuccess: !isError && !isPending,
    isFetching: !!query.running,
    isLoading: isPending && !!query.running,
    dataUpdatedAt: query.at,
    refetch: (options) => __fetchQuery(query).then((result) => {
      if (options && options.throwOnError && result.error) throw result.error;
      return result;
    }),
  };
}
export function useMutation(opts) {
  const [state, setState] = useState({ status: "idle", data: undefined, error: null, variables: undefined });
  const latest = useRef(null);
  latest.current = opts || {};
  const last = useRef(0);
  const mutateAsync = useCallback((variables, extra) => {
    const id = last.current + 1;
    last.current = id;
    const show = (status, data, error) => {
      if (last.current === id) setState({ status, data, error, variables });
    };
    const tell = (name, first, second, third) => {
      if (typeof latest.current[name] === "function") latest.current[name](first, second, third);
      if (extra && typeof extra[name] === "function") extra[name](first, second, third);
    };
    show("pending", undefined, null);
    return Promise.resolve().then(() => latest.current.mutationFn(variables)).then(
      (data) => {
        show("success", data, null);
        tell("onSuccess", data, variables);
        tell("onSettled", data, null, variables);
        return data;
      },
      (error) => {
        show("error", undefined, error || new Error("The change failed"));
        tell("onError", error, variables);
        tell("onSettled", undefined, error, variables);
        throw error;
      },
    );
  }, []);
  return {
    mutate: (variables, extra) => { mutateAsync(variables, extra).catch(() => {}); },
    mutateAsync,
    status: state.status,
    isIdle: state.status === "idle",
    isPending: state.status === "pending",
    isError: state.status === "error",
    isSuccess: state.status === "success",
    data: state.data,
    error: state.error,
    variables: state.variables,
    reset() {
      last.current += 1;
      setState({ status: "idle", data: undefined, error: null, variables: undefined });
    },
  };
}
const __queryClient = {
  invalidateQueries(filter) {
    const prefix = filter && filter.queryKey ? JSON.stringify(filter.queryKey).slice(0, -1) : "[";
    const ids = Object.keys(__queries);
    const waits = [];
    for (let i = 0; i < ids.length; i++) {
      const query = __queries[ids[i]];
      const next = ids[i][prefix.length];
      if (ids[i].slice(0, prefix.length) !== prefix || (prefix !== "[" && next !== "," && next !== "]")) continue;
      query.followUntil = Date.now() + __QUERY_FOLLOW_MS;
      if (query.observers > 0 && query.fn) waits.push(__fetchQuery(query));
      else query.at = 0;
    }
    return Promise.all(waits).then(() => undefined);
  },
  setQueryData(queryKey, next) {
    const query = __query(queryKey);
    query.data = typeof next === "function" ? next(query.data) : next;
    query.at = Date.now();
    query.error = null;
    __stateChanged = true;
    return query.data;
  },
  getQueryData(queryKey) { return __query(queryKey).data; },
};
export function useQueryClient() { return __queryClient; }

// --- React Native style flattener ---
function mergeStyleInto(out, s) {
  if (!s) return;
  if (typeof s === "function") {
    try { s = s({ pressed: false, hovered: false, focused: false }); } catch { return; }
    if (!s) return;
  }
  if (Array.isArray(s)) {
    for (let i = 0; i < s.length; i++) mergeStyleInto(out, s[i]);
    return;
  }
  if (typeof s !== "object") return;
  if (s.flexDirection !== undefined) out.flexDirection = s.flexDirection;
  if (typeof s.flex === "number") out.flex = s.flex;
  if (typeof s.flexGrow === "number") out.flexGrow = s.flexGrow;
  if (typeof s.flexShrink === "number") out.flexShrink = s.flexShrink;
  if (s.flexWrap !== undefined) out.flexWrap = s.flexWrap;
  if (s.alignItems !== undefined) out.alignItems = s.alignItems;
  if (typeof s.alignSelf === "string") out.alignSelf = s.alignSelf;
  if (s.justifyContent !== undefined) out.justifyContent = s.justifyContent;
  if (s.display === "none") out.hidden = true;
  else if (s.display !== undefined) out.hidden = false;
  if (s.position === "absolute") out.absolute = true;
  else if (s.position !== undefined) out.absolute = false;
  if (typeof s.top === "number") out.top = s.top;
  if (typeof s.bottom === "number") out.bottom = s.bottom;
  if (typeof s.left === "number") out.left = s.left;
  if (typeof s.left === "string" && s.left.length > 1 && s.left[s.left.length - 1] === "%") {
    const pct = parseFloat(s.left);
    if (isFinite(pct)) out.leftPercent = pct;
  }
  if (typeof s.right === "number") out.right = s.right;
  if (s.overflow === "hidden") out.overflowHidden = true;
  if (typeof s.gap === "number") out.gap = s.gap;
  if (typeof s.rowGap === "number") out.rowGap = s.rowGap;
  if (typeof s.columnGap === "number") out.columnGap = s.columnGap;
  if (typeof s.padding === "number") {
    out.paddingTop = s.padding;
    out.paddingBottom = s.padding;
    out.paddingLeft = s.padding;
    out.paddingRight = s.padding;
  }
  if (typeof s.paddingHorizontal === "number") {
    out.paddingLeft = s.paddingHorizontal;
    out.paddingRight = s.paddingHorizontal;
  }
  if (typeof s.paddingVertical === "number") {
    out.paddingTop = s.paddingVertical;
    out.paddingBottom = s.paddingVertical;
  }
  if (typeof s.paddingTop === "number") out.paddingTop = s.paddingTop;
  if (typeof s.paddingBottom === "number") out.paddingBottom = s.paddingBottom;
  if (typeof s.paddingLeft === "number") out.paddingLeft = s.paddingLeft;
  if (typeof s.paddingRight === "number") out.paddingRight = s.paddingRight;
  if (typeof s.margin === "number") {
    out.marginTop = s.margin;
    out.marginBottom = s.margin;
    out.marginLeft = s.margin;
    out.marginRight = s.margin;
  }
  if (typeof s.marginHorizontal === "number") {
    out.marginLeft = s.marginHorizontal;
    out.marginRight = s.marginHorizontal;
  }
  if (typeof s.marginVertical === "number") {
    out.marginTop = s.marginVertical;
    out.marginBottom = s.marginVertical;
  }
  if (typeof s.marginTop === "number") out.marginTop = s.marginTop;
  if (s.marginTop === "auto") out.marginTopAuto = true;
  if (typeof s.marginBottom === "number") out.marginBottom = s.marginBottom;
  if (typeof s.marginLeft === "number") out.marginLeft = s.marginLeft;
  if (s.marginLeft === "auto") out.marginLeftAuto = true;
  if (typeof s.marginRight === "number") out.marginRight = s.marginRight;
  if (typeof s.width === "number") out.width = s.width;
  if (typeof s.width === "string" && s.width.length > 1 && s.width[s.width.length - 1] === "%") {
    const pct = parseFloat(s.width);
    if (isFinite(pct)) out.widthPercent = pct;
  }
  if (typeof s.height === "number") out.height = s.height;
  if (typeof s.minHeight === "number") out.minHeight = s.minHeight;
  if (typeof s.maxWidth === "number") out.maxWidth = s.maxWidth;
  if (typeof s.backgroundColor === "string") out.backgroundColor = s.backgroundColor;
  if (typeof s.borderColor === "string") out.borderColor = s.borderColor;
  if (typeof s.borderTopColor === "string") out.borderTopColor = s.borderTopColor;
  if (typeof s.borderBottomColor === "string") out.borderBottomColor = s.borderBottomColor;
  if (typeof s.borderWidth === "number") out.borderWidth = s.borderWidth;
  if (typeof s.borderTopWidth === "number") out.borderTopWidth = s.borderTopWidth;
  if (typeof s.borderBottomWidth === "number") out.borderBottomWidth = s.borderBottomWidth;
  if (typeof s.borderRadius === "number") out.borderRadius = s.borderRadius;
  if (typeof s.borderTopLeftRadius === "number") out.borderTopLeftRadius = s.borderTopLeftRadius;
  if (typeof s.borderTopRightRadius === "number") out.borderTopRightRadius = s.borderTopRightRadius;
  if (typeof s.borderBottomLeftRadius === "number") out.borderBottomLeftRadius = s.borderBottomLeftRadius;
  if (typeof s.borderBottomRightRadius === "number") out.borderBottomRightRadius = s.borderBottomRightRadius;
  if (typeof s.opacity === "number") out.opacity = s.opacity;
  if (typeof s.color === "string") out.color = s.color;
  if (typeof s.fontSize === "number") out.fontSize = s.fontSize;
  if (typeof s.lineHeight === "number") out.lineHeight = s.lineHeight;
  if (s.fontWeight !== undefined) out.fontWeight = "" + s.fontWeight;
  if (typeof s.textAlign === "string") out.textAlign = s.textAlign;
  if (typeof s.fontFamily === "string" && (s.fontFamily.indexOf("mono") >= 0 || s.fontFamily.indexOf("Mono") >= 0 || s.fontFamily.indexOf("Menlo") >= 0 || s.fontFamily.indexOf("Courier") >= 0)) {
    out.mono = true;
  }
}

function flattenStyle(style) {
  if (!style) return undefined;
  const out = {};
  mergeStyleInto(out, style);
  const keys = Object.keys(out);
  return keys.length > 0 ? out : undefined;
}

// --- Minimal JSX / Lazy Element Tree (top-down render so Context.Provider & hooks match real React) ---
export function h(tag, props, ...children) {
  return {
    __el: true,
    tag,
    props: props || {},
    key: props && props.key !== undefined ? props.key : undefined,
    children,
  };
}

export function jsx(tag, props, key) {
  const kids = props && props.children !== undefined
    ? (Array.isArray(props.children) ? props.children : [props.children])
    : [];
  const p = key !== undefined ? Object.assign({}, props || {}, { key }) : (props || {});
  return {
    __el: true,
    tag,
    props: p,
    key: p.key !== undefined ? p.key : undefined,
    children: kids,
  };
}
export const jsxs = jsx;
export const jsxDEV = jsx;

function resolveChildren(rawChildren) {
  const flat = [];
  if (!Array.isArray(rawChildren)) return flat;
  for (let i = 0; i < rawChildren.length; i++) {
    const c = rawChildren[i];
    if (c === null || c === undefined || c === false || c === true) continue;
    if (Array.isArray(c)) {
      const sub = resolveChildren(c);
      for (let j = 0; j < sub.length; j++) flat.push(sub[j]);
    } else if (typeof c === "string" || typeof c === "number") {
      flat.push({ kind: "text", text: "" + c });
    } else if (typeof c === "function") {
      let renderedFn = null;
      try { renderedFn = c({ pressed: false, hovered: false, focused: false }); } catch {}
      if (renderedFn !== null && renderedFn !== undefined && renderedFn !== false && renderedFn !== true) {
        const sub = resolveChildren([renderedFn]);
        for (let j = 0; j < sub.length; j++) flat.push(sub[j]);
      }
    } else if (c && c.__el) {
      const rendered = __renderElement(c);
      if (rendered !== null && rendered !== undefined && rendered !== false && rendered !== true) {
        if (Array.isArray(rendered)) {
          for (let j = 0; j < rendered.length; j++) {
            if (rendered[j]) flat.push(rendered[j]);
          }
        } else {
          flat.push(rendered);
        }
      }
    } else if (typeof c === "object") {
      flat.push(c);
    }
  }
  return flat;
}

export function __renderElement(node) {
  if (node === null || node === undefined || node === false || node === true) return null;
  if (typeof node === "string" || typeof node === "number") return { kind: "text", text: "" + node };
  if (Array.isArray(node)) return { kind: "vstack", children: resolveChildren(node) };
  if (!node.__el) return node;

  const tag = node.tag;
  const props = node.props || {};

  // Context.Provider: push value BEFORE resolving children!
  if (typeof tag === "function" && tag.__ctx) {
    const ctx = tag.__ctx;
    ctx._stack.push(props.value);
    try {
      const kids = resolveChildren(node.children);
      return kids.length === 1 ? kids[0] : { kind: "vstack", children: kids };
    } finally {
      ctx._stack.pop();
    }
  }

  // Primitive components that expect resolved UI-node children (View, Pressable, Text, etc.)
  if (typeof tag === "function" && tag.__primitive) {
    const preStyle = (tag === View || tag === ScrollView)
      ? flattenStyle(props && (props.contentContainerStyle || props.style))
      : undefined;
    let pushedWidth = false;
    if (preStyle) {
      const curW = __availWidthStack[__availWidthStack.length - 1] || 1000;
      let nextW = curW;
      if (typeof preStyle.maxWidth === "number" && preStyle.maxWidth < nextW) nextW = preStyle.maxWidth;
      if (typeof preStyle.width === "number" && preStyle.width < nextW) nextW = preStyle.width;
      if (tag === View) {
        const padX = (preStyle.paddingLeft || 0) + (preStyle.paddingRight || 0);
        if (padX > 0 && nextW - padX > 80) nextW -= padX;
      }
      if (nextW !== curW) {
        __availWidthStack.push(nextW);
        pushedWidth = true;
      }
    }
    try {
      const kids = resolveChildren(node.children);
      return tag(Object.assign({}, props, { children: kids }));
    } finally {
      if (pushedWidth) __availWidthStack.pop();
    }
  }

  // User React component (function or class): pass lazy children so the component controls mounting!
  if (typeof tag === "function") {
    const saved = __enterComponent(node.key, tag);
    try {
      const childProp = node.children.length === 0 ? props.children : (node.children.length === 1 ? node.children[0] : node.children);
      const merged = Object.assign({}, props, { children: childProp });
      let out;
      if (tag.prototype && typeof tag.prototype.render === "function") {
        const inst = new tag(merged);
        out = inst.render();
      } else {
        out = tag(merged);
      }
      return __renderElement(out);
    } finally {
      __leaveComponent(saved);
    }
  }

  // Map raw HTML tags (e.g. from React Native Web plugins like better-paseo) to valid PluginUiNode kinds.
  const tagName = typeof tag === "string" ? tag.toLowerCase() : "";
  const kids = resolveChildren(node.children);
  if (tagName === "hr") return { kind: "divider" };
  if (tagName === "input" || tagName === "textarea") {
    return TextInput(Object.assign({}, props, { multiline: tagName === "textarea" || !!(props && props.multiline) }));
  }
  if (tagName === "button") {
    return Pressable(Object.assign({}, props, { onPress: (props && (props.onPress || props.onClick)), children: kids }));
  }
  if (
    tagName === "span" || tagName === "code" || tagName === "pre" ||
    tagName === "strong" || tagName === "b" || tagName === "em" || tagName === "i" ||
    tagName === "p" || tagName === "a" || tagName === "label" ||
    tagName === "h1" || tagName === "h2" || tagName === "h3" || tagName === "h4" || tagName === "h5" || tagName === "h6"
  ) {
    const extraStyle = {};
    if (tagName === "code" || tagName === "pre") extraStyle.fontFamily = "monospace";
    if (tagName === "strong" || tagName === "b" || tagName === "h1" || tagName === "h2" || tagName === "h3" || tagName === "h4") {
      extraStyle.fontWeight = "600";
    }
    const mergedStyle = Object.keys(extraStyle).length > 0 ? [extraStyle, props && props.style] : (props && props.style);
    return Text(Object.assign({}, props, { style: mergedStyle, children: kids }));
  }
  return View(Object.assign({}, props, { children: kids }));
}

export function Fragment(props) {
  const kids = (props && props.children) || [];
  return kids.length === 1 ? kids[0] : kids;
}
Fragment.__primitive = true;

function displayString(v) {
  if (v === null || v === undefined || typeof v === "boolean") return "";
  if (typeof v === "string") return v;
  if (typeof v === "number") return "" + v;
  if (typeof v === "object") {
    if (typeof v.label === "string") return v.label;
    if (typeof v.title === "string") return v.title;
    if (typeof v.name === "string") return v.name;
    if (typeof v.text === "string") return v.text;
    if (typeof v.id === "string") return v.id;
    return "";
  }
  return "";
}

function extractText(children) {
  let out = "";
  if (!Array.isArray(children)) return out;
  for (let i = 0; i < children.length; i++) {
    const c = children[i];
    if (!c) continue;
    if (typeof c === "string" || typeof c === "number") out += "" + c;
    else if (typeof c.text === "string") out += c.text;
    else if (Array.isArray(c.children)) out += extractText(c.children);
  }
  return out;
}

/** Adds the parts of a text in the colours that the texts inside it set. */
function addTextRuns(runs, children, color) {
  if (!Array.isArray(children)) return runs;
  for (let i = 0; i < children.length; i++) {
    const c = children[i];
    if (!c) continue;
    const own = (c.style && c.style.color) || c.color || color;
    if (Array.isArray(c.runs) || Array.isArray(c.children)) {
      addTextRuns(runs, c.runs || c.children, own);
      continue;
    }
    const text = extractText([c]);
    const last = runs[runs.length - 1];
    if (!text) continue;
    if (last && last.color === own) last.text += text;
    else runs.push({ text, color: own });
  }
  return runs;
}

export function View(props) {
  const style = flattenStyle(props && props.style);
  if (props && typeof props.onLayout === "function") {
    const w = __availWidthStack[__availWidthStack.length - 1] || 1000;
    const layoutKey = __activePath + ":L" + (__onLayoutSeq++);
    if (__layoutWidths[layoutKey] !== w) {
      __layoutWidths[layoutKey] = w;
      const cb = props.onLayout;
      __pendingEffects.push({
        slot: { cleanup: null },
        fn: () => cb({ nativeEvent: { layout: { x: 0, y: 0, width: w, height: 800 } } }),
      });
    }
  }
  const kids = (props && props.children) || [];
  // The app has no dragging for plugins, so a handle for it would do nothing.
  const isGrip = kids.length === 1 && kids[0] && kids[0].kind === "icon" && kids[0].name === "GripVertical";
  if (isGrip && typeof props.onResponderMove === "function") {
    return { kind: "vstack", children: [], style: { hidden: true } };
  }
  const kind = style && style.flexDirection === "row" ? "hstack" : "vstack";
  // A node without a style is a fragment to the app, and takes the gap of the stack around it.
  return { kind, children: kids, style: style || {} };
}
View.__primitive = true;

export function ScrollView(props) {
  const style = flattenStyle(props && props.contentContainerStyle) || flattenStyle(props && props.style);
  const node = { kind: "vstack", children: (props && props.children) || [] };
  if (style) {
    // Host page() already supplies the screen background and outer margin.
    delete style.backgroundColor;
    delete style.paddingTop;
    delete style.paddingBottom;
    delete style.paddingLeft;
    delete style.paddingRight;
    if (Object.keys(style).length > 0) node.style = style;
  }
  return node;
}
ScrollView.__primitive = true;

export function FlatList(props) {
  const data = (props && props.data) || [];
  const renderItem = props && props.renderItem;
  const Separator = props && props.ItemSeparatorComponent;
  const children = [];
  if (props && props.ListHeaderComponent) {
    const hdr = typeof props.ListHeaderComponent === "function" ? __renderElement(props.ListHeaderComponent()) : __renderElement(props.ListHeaderComponent);
    const style = flattenStyle(props.ListHeaderComponentStyle);
    if (hdr) children.push(style ? { kind: "vstack", style, children: [hdr] } : hdr);
  }
  if (data.length === 0 && props && props.ListEmptyComponent) {
    const emp = typeof props.ListEmptyComponent === "function" ? __renderElement(props.ListEmptyComponent()) : __renderElement(props.ListEmptyComponent);
    if (emp) children.push(emp);
  }
  if (typeof renderItem === "function") {
    for (let i = 0; i < data.length; i++) {
      if (i > 0 && Separator) {
        const sep = typeof Separator === "function" ? __renderElement(Separator()) : __renderElement(Separator);
        if (sep) children.push(sep);
      }
      const key = typeof (props && props.keyExtractor) === "function" ? props.keyExtractor(data[i], i) : i;
      const saved = __enterComponent("item:" + key);
      let node = null;
      try {
        node = __renderElement(renderItem({ item: data[i], index: i }));
      } finally {
        __leaveComponent(saved);
      }
      if (node) children.push(node);
    }
  }
  if (props && props.ListFooterComponent) {
    const ftr = typeof props.ListFooterComponent === "function" ? __renderElement(props.ListFooterComponent()) : __renderElement(props.ListFooterComponent);
    const style = flattenStyle(props.ListFooterComponentStyle);
    if (ftr) children.push(style ? { kind: "vstack", style, children: [ftr] } : ftr);
  }
  const content = flattenStyle(props && props.contentContainerStyle);
  const gap = content && (content.rowGap !== undefined ? content.rowGap : content.gap);
  return gap === undefined ? { kind: "vstack", children } : { kind: "vstack", style: { gap }, children };
}
FlatList.__primitive = true;

const __BOX_STYLES = [
  "backgroundColor", "borderColor", "borderWidth", "borderRadius",
  "paddingTop", "paddingBottom", "paddingLeft", "paddingRight",
  "marginTop", "marginBottom", "marginLeft", "marginRight",
  "minHeight", "height", "width", "flex", "flexGrow", "opacity", "alignSelf",
];

export function Text(props) {
  const style = flattenStyle(props && props.style);
  const fw = style && style.fontWeight;
  const bold = !!(props && props.bold) || fw === "600" || fw === "700" || fw === "bold";
  const node = {
    kind: "text",
    text: extractText((props && props.children) || []),
    muted: !!(props && props.muted),
    bold,
  };
  if (style) node.style = style;
  const runs = addTextRuns([], props && props.children, style && style.color);
  if (runs.length > 1) node.runs = runs;
  if (typeof (props && props.numberOfLines) === "number") node.numberOfLines = props.numberOfLines;
  if (props && props.selectable) node.selectable = true;
  // The app draws no box for a text itself.
  if (style && (style.backgroundColor || style.borderWidth)) {
    const box = {};
    for (let i = 0; i < __BOX_STYLES.length; i++) {
      const key = __BOX_STYLES[i];
      if (style[key] === undefined) continue;
      box[key] = style[key];
      delete style[key];
    }
    return { kind: "vstack", style: box, children: [node] };
  }
  return node;
}
Text.__primitive = true;

export function Pressable(props) {
  const children = (props && props.children) || [];
  const style = flattenStyle(props && props.style);
  let actionId = (props && props.actionId) || "";
  if (typeof (props && props.onPress) === "function") {
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = props.onPress;
  }
  const disabled = !!(props && props.disabled);
  const tooltip = (props && props.accessibilityLabel) || "";
  // An entry is as wide as its menu, not as its label.
  if (style && props.accessibilityRole === "menuitem" && style.flex === undefined) style.flex = 1;
  // Nothing to press, such as an area with a tip: a button would pad it and cut off what it holds.
  if (!actionId && !disabled && children.length > 0) return View({ style: props.style, children });
  if (children.length > 0) {
    const node = { kind: "pressable", children, actionId, disabled };
    if (style) node.style = style;
    if (tooltip) node.tooltip = tooltip;
    return node;
  }
  const label = (props && (props.label || props.title || props.accessibilityLabel)) || "Action";
  const node = { kind: "button", label: "" + label, actionId, disabled };
  if (style) node.style = style;
  return node;
}
Pressable.__primitive = true;
export const TouchableOpacity = Pressable;
export const Button = Pressable;

export function TextInput(props) {
  const style = flattenStyle(props && props.style);
  const inputId = __nextInputId();
  if (typeof (props && props.onChangeText) === "function") {
    __inputCallbacks[inputId] = props.onChangeText;
  }
  const node = {
    kind: "input",
    inputId,
    value: (props && typeof props.value === "string") ? props.value : "",
    placeholder: (props && typeof props.placeholder === "string") ? props.placeholder : "",
    multiline: !!(props && props.multiline),
    editable: !(props && props.editable === false),
    autoFocus: !!(props && props.autoFocus),
  };
  if (style) node.style = style;
  return node;
}
TextInput.__primitive = true;

export function Switch(props) {
  let actionId = "";
  const on = !!(props && props.value);
  if (typeof (props && props.onValueChange) === "function") {
    const next = !on;
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = () => props.onValueChange(next);
  }
  return {
    kind: "switch",
    value: on,
    label: (props && (props.label || props.accessibilityLabel)) ? "" + (props.label || props.accessibilityLabel) : "",
    actionId,
    disabled: !!(props && props.disabled),
  };
}

export function ActivityIndicator(props) {
  const p = props || {};
  if (p.animating === false) return null;
  const size = typeof p.size === "number" ? p.size : p.size === "large" ? 28 : 16;
  return { kind: "spinner", size, color: p.color ? "" + p.color : undefined };
}

export function Badge(props) {
  const style = flattenStyle(props && props.style);
  const node = { kind: "badge", text: (props && (props.text || props.label)) || extractText((props && props.children) || "") || "" };
  if (style) node.style = style;
  return node;
}

export function WorkspaceRowBadge(props) {
  return { kind: "badge", text: (props && props.label) || "" };
}

/** The name of an icon that is given as a name or as a component. */
function __iconName(icon) {
  if (typeof icon === "string") return icon;
  if (typeof icon !== "function") return "";
  try {
    const rendered = __renderElement(icon({ size: 14 }));
    if (rendered && rendered.kind === "icon" && typeof rendered.name === "string") return rendered.name;
  } catch {}
  return "";
}

export function SidebarFooterIcon(props) {
  const icon = __iconName(props && props.icon);
  const label = (props && (props.label || props.accessibilityLabel)) ? "" + (props.label || props.accessibilityLabel) : "";
  const badge = props && props.badge && props.badge.text ? props.badge : null;
  let actionId = "";
  if (typeof (props && props.onPress) === "function") {
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = props.onPress;
  }
  const node = { kind: "pill", icon, label, tooltip: label, actionId, active: !!(props && props.active) };
  if (badge) {
    node.badge = "" + badge.text;
    node.tone = badge.tone || "accent";
    const spoken = badge.accessibilityLabel || node.badge;
    node.tooltip = label ? label + ", " + spoken : spoken;
  }
  return node;
}

export function SidebarRow(props) {
  const icon = props && props.icon ? "" + props.icon : "";
  const label = (props && (props.title || props.label)) ? "" + (props.title || props.label) : "";
  const trailing = props && props.trailing !== undefined ? extractText(resolveChildren([props.trailing])) : "";
  const children = [];
  if (icon) children.push({ kind: "icon", name: icon });
  if (label) children.push({ kind: "text", text: label });
  if (trailing) children.push({ kind: "badge", text: trailing });
  return { kind: "hstack", children };
}

export function Action(props) {
  const label = (props && (props.title || props.label)) || extractText((props && props.children) || []) || "Action";
  let actionId = (props && (props.actionId || props.id)) || "";
  if (typeof (props && props.onPress) === "function") {
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = props.onPress;
  }
  return { kind: "button", label: "" + label, actionId };
}

export function Toggle(props) {
  const c = useTheme().colors;
  const title = displayString(props && (props.title || props.label)) || "Toggle";
  const on = !!(props && props.value);
  let actionId = "";
  if (typeof (props && props.onValueChange) === "function") {
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = () => props.onValueChange({ value: !on });
  }
  const kids = [];
  const fg = on ? c.accent : c.foregroundMuted;
  if (props && typeof props.icon === "string" && props.icon) {
    kids.push({ kind: "icon", name: props.icon, size: 14, color: fg });
  }
  kids.push({ kind: "text", text: title, style: { fontSize: 12, fontWeight: on ? "600" : "500", color: on ? c.foreground : c.foregroundMuted } });
  return {
    kind: "pressable",
    actionId,
    tooltip: title + (on ? " (on)" : " (off)"),
    disabled: !!(props && props.disabled),
    style: {
      flexDirection: "row",
      alignItems: "center",
      gap: 6,
      paddingLeft: 10,
      paddingRight: 10,
      height: 28,
      borderRadius: 6,
      borderWidth: 1,
      borderColor: on ? c.accent : c.border,
      backgroundColor: on ? c.surface2 : c.surface1,
    },
    children: kids,
  };
}

export function ComposerPill(props) {
  const label = displayString(props && (props.label || props.text || props.title))
    || extractText((props && props.children) || "")
    || "";
  const tooltip = displayString(props && (props.accessibilityLabel || props.tooltip || props.title)) || label;
  const icon = __iconName(props && props.icon);
  let actionId = (props && (props.actionId || props.id)) || "";
  if (typeof (props && props.onPress) === "function") {
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = props.onPress;
  }
  if (!label && !icon) return null;
  const node = { kind: "pill", label, tooltip, actionId, disabled: !!(props && props.disabled) };
  if (icon) node.icon = icon;
  return node;
}

export function Icon(props) {
  if (!props || !props.name) return null;
  const node = { kind: "icon", name: "" + props.name };
  if (typeof props.size === "number") node.size = props.size;
  if (typeof props.color === "string") node.color = props.color;
  return node;
}

export function ProviderIcon(props) {
  const name = (props && (props.provider || props.family || props.name)) || "Bot";
  const node = { kind: "icon", name: "provider:" + name, size: (props && props.size) || 16 };
  if (props && typeof props.color === "string") node.color = props.color;
  return node;
}

export function Modal(props) {
  if (props && (props.visible === false || props.open === false)) return null;
  const node = { kind: "dialog", title: displayString(props && props.title), children: (props && props.children) || [] };
  if (props && (typeof props.onOpenChange === "function" || typeof props.onRequestClose === "function")) {
    node.closeId = "p_" + (__cbSeq++);
    __pressCallbacks[node.closeId] = () => {
      if (typeof props.onOpenChange === "function") props.onOpenChange(false);
      else props.onRequestClose();
    };
  }
  return node;
}
Modal.__primitive = true;
// Its parts are as far apart as those of the dialog.
Modal.Content = (props) => {
  const node = { kind: "vstack", children: (props && props.children) || [] };
  const style = flattenStyle(props && props.style);
  if (style) node.style = Object.assign({ gap: 16 }, style);
  return node;
};
Modal.Content.__primitive = true;
Modal.Header = View;
Modal.Footer = View;

export function Select(props) {
  const title = displayString(props && (props.title || props.label || props.placeholder)) || "Select";
  const rawVal = props && props.value !== undefined && props.value !== null ? props.value : "";
  const valueId = (rawVal && typeof rawVal === "object")
    ? (typeof rawVal.id === "string" ? rawVal.id : (typeof rawVal.value === "string" ? rawVal.value : ""))
    : (typeof rawVal === "string" || typeof rawVal === "number" ? "" + rawVal : "");
  const display = displayString(rawVal);
  const icon = (props && typeof props.icon === "string") ? props.icon : "";
  const rawOpts = (props && Array.isArray(props.options))
    ? props.options
    : ((props && Array.isArray(props.items)) ? props.items : []);
  const options = [];
  for (let i = 0; i < rawOpts.length; i++) {
    const opt = rawOpts[i];
    if (!opt) continue;
    const optVal = opt.value !== undefined && opt.value !== null
      ? "" + opt.value
      : (opt.id !== undefined ? "" + opt.id : "");
    const optLabel = displayString(opt) || optVal;
    let actionId = "";
    if (typeof (props && props.onValueChange) === "function") {
      actionId = "p_" + (__cbSeq++);
      const chosenVal = opt.value !== undefined ? opt.value : (opt.id !== undefined ? opt.id : optVal);
      __pressCallbacks[actionId] = () => props.onValueChange({ value: chosenVal });
    } else if (typeof (props && props.onSelect) === "function") {
      actionId = "p_" + (__cbSeq++);
      __pressCallbacks[actionId] = () => props.onSelect({ item: opt });
    } else if (typeof (props && props.onChange) === "function") {
      actionId = "p_" + (__cbSeq++);
      const chosenVal = opt.value !== undefined ? opt.value : optVal;
      __pressCallbacks[actionId] = () => props.onChange(chosenVal);
    }
    options.push({
      value: optVal,
      label: optLabel,
      detail: displayString(opt.description),
      actionId,
    });
  }
  if (options.length === 0 && props && typeof props.search === "function") {
    const ckey = __activePath + ":" + (__hostInput.agentId || "") + ":" + valueId;
    const cached = __comboboxCache[ckey];
    if (Array.isArray(cached)) {
      for (let i = 0; i < cached.length; i++) {
        const item = cached[i];
        if (!item) continue;
        const itemId = typeof item.id === "string" ? item.id : (item.value !== undefined ? "" + item.value : "" + i);
        const itemLabel = displayString(item) || itemId;
        let actionId = "";
        if (typeof props.onSelect === "function") {
          actionId = "p_" + (__cbSeq++);
          __pressCallbacks[actionId] = () => props.onSelect({ item });
        }
        options.push({
          value: itemId,
          label: itemLabel,
          detail: displayString(item.description),
          actionId,
        });
      }
    }
    if (!__comboboxQueried[ckey]) {
      __comboboxQueried[ckey] = true;
      try {
        const res = props.search({ query: "" });
        const store = (items) => {
          if (!Array.isArray(items)) return;
          const prev = __comboboxCache[ckey];
          __comboboxCache[ckey] = items;
          let changed = !prev || prev.length !== items.length;
          if (!changed) {
            for (let i = 0; i < items.length; i++) {
              const a = prev[i];
              const b = items[i];
              if (!a || !b || a.id !== b.id || a.label !== b.label || a.description !== b.description) {
                changed = true;
                break;
              }
            }
          }
          if (changed) {
            __comboboxDirty = true;
          }
        };
        if (Array.isArray(res)) {
          store(res);
          if (options.length === 0 && res.length > 0) {
            for (let i = 0; i < res.length; i++) {
              const item = res[i];
              if (!item) continue;
              const itemId = typeof item.id === "string" ? item.id : (item.value !== undefined ? "" + item.value : "" + i);
              const itemLabel = displayString(item) || itemId;
              let actionId = "";
              if (typeof props.onSelect === "function") {
                actionId = "p_" + (__cbSeq++);
                __pressCallbacks[actionId] = () => props.onSelect({ item });
              }
              options.push({
                value: itemId,
                label: itemLabel,
                detail: displayString(item.description),
                actionId,
              });
            }
          }
        } else if (res && typeof res.then === "function") {
          res.then(store);
        }
      } catch {}
    }
  }
  if (options.length === 0 && !display && !icon) return null;
  const node = {
    kind: "select",
    id: __activePath,
    label: title,
    value: valueId,
    display,
    options,
    disabled: !!(props && props.disabled),
  };
  if (icon) node.icon = icon;
  return node;
}

export const Combobox = Select;

function syncPromise(value, rejected) {
  return {
    then(onFulfilled, onRejected) {
      if (rejected) {
        if (typeof onRejected === "function") {
          try { return syncPromise(onRejected(value), false); } catch (e) { return syncPromise(e, true); }
        }
        return syncPromise(value, true);
      }
      if (typeof onFulfilled === "function") {
        try { return syncPromise(onFulfilled(value), false); } catch (e) { return syncPromise(e, true); }
      }
      return syncPromise(value, false);
    },
    catch(onRejected) {
      if (rejected && typeof onRejected === "function") {
        try { return syncPromise(onRejected(value), false); } catch (e) { return syncPromise(e, true); }
      }
      return this;
    },
    finally(cb) {
      if (typeof cb === "function") {
        try { cb(); } catch {}
      }
      return this;
    },
  };
}

export function copyText(text) {
  __hostEffects.push({ kind: "copy", text: "" + (text || "") });
  return syncPromise(true);
}

export function openExternalUrl(url) {
  __hostEffects.push({ kind: "openUrl", url: "" + (url || "") });
  return syncPromise(undefined);
}

function toast(msg, variant) {
  __hostEffects.push({ kind: "toast", message: "" + msg, variant: "" + (variant || "") });
}

const __toastApi = {
  show(msg, options) { toast(msg, options && options.variant); },
  success(msg) { toast(msg, "success"); },
  error(msg) { toast(msg, "error"); },
  info(msg) { toast(msg, "info"); },
};
export function useToast() { return __toastApi; }

export function useWindowDimensions() {
  const w = (__hostInput.layout && typeof __hostInput.layout.width === "number" && __hostInput.layout.width > 0)
    ? __hostInput.layout.width
    : 1280;
  return { width: w, height: 820, scale: 1, fontScale: 1 };
}

function AnimatedValue(v) {
  this._v = v || 0;
  this.interpolate = () => this._v;
  this.setValue = (n) => { this._v = n; };
  this.stopAnimation = (cb) => { if (typeof cb === "function") cb(this._v); };
}
function AnimatedValueXY(v) {
  this.x = new AnimatedValue((v && v.x) || 0);
  this.y = new AnimatedValue((v && v.y) || 0);
  this.setValue = (n) => { this.x._v = (n && n.x) || 0; this.y._v = (n && n.y) || 0; };
  this.getLayout = () => ({ left: this.x._v, top: this.y._v });
  this.getTranslateTransform = () => [];
}
export const Easing = {
  linear: (t) => t,
  cubic: (t) => t * t * t,
  out: (ease) => (t) => 1 - ease(1 - t),
};
export const Animated = {
  View,
  Text,
  ScrollView,
  FlatList,
  Image,
  Value: AnimatedValue,
  ValueXY: AnimatedValueXY,
  createAnimatedComponent: (Comp) => Comp || View,
  timing: () => ({ start(cb) { if (typeof cb === "function") cb({ finished: true }); }, stop() {} }),
  spring: () => ({ start(cb) { if (typeof cb === "function") cb({ finished: true }); }, stop() {} }),
  decay: () => ({ start(cb) { if (typeof cb === "function") cb({ finished: true }); }, stop() {} }),
  delay: () => ({ start(cb) { if (typeof cb === "function") cb({ finished: true }); }, stop() {} }),
  loop: () => ({ start() {}, stop() {} }),
  parallel: () => ({ start(cb) { if (typeof cb === "function") cb({ finished: true }); }, stop() {} }),
  sequence: () => ({ start(cb) { if (typeof cb === "function") cb({ finished: true }); }, stop() {} }),
  stagger: () => ({ start(cb) { if (typeof cb === "function") cb({ finished: true }); }, stop() {} }),
  event: () => () => {},
  add: (a) => a,
  subtract: (a) => a,
  multiply: (a) => a,
  divide: (a) => a,
  modulo: (a) => a,
  diffClamp: (a) => a,
};

export const SafeAreaView = View;
export const VirtualizedList = FlatList;
export function Image(_props) { return null; }
export const Dimensions = {
  get: () => {
    const w = (__hostInput.layout && typeof __hostInput.layout.width === "number" && __hostInput.layout.width > 0)
      ? __hostInput.layout.width
      : 1280;
    return { width: w, height: 820, scale: 1, fontScale: 1 };
  },
  addEventListener: () => ({ remove() {} }),
};
export const PixelRatio = { get: () => 1, getFontScale: () => 1, roundToNearestPixel: (n) => Math.round(n) };
export const Linking = { openURL: openExternalUrl, canOpenURL: () => syncPromise(true) };
export const StatusBar = { currentHeight: 0 };
export const PanResponder = { create: () => ({ panHandlers: {} }) };
export const AccessibilityInfo = { isReduceMotionEnabled: () => syncPromise(false), addEventListener: () => ({ remove() {} }) };
export const Keyboard = { metrics: () => undefined, addListener: () => ({ remove() {} }), dismiss() {} };
export const I18nManager = { isRTL: false, getConstants: () => ({ localeIdentifier: "en_US" }) };
export const NativeModules = {};
export const TurboModuleRegistry = { get: () => null };
export const UIManager = {};
export const Settings = { get: () => undefined };
export function Markdown(props) {
  const txt = (props && (props.children || props.content || props.markdown)) || "";
  return { kind: "text", text: typeof txt === "string" ? txt : extractText(Array.isArray(txt) ? txt : [txt]) };
}
export function HtmlFrame(props) {
  return { kind: "text", text: (props && props.title) || "HTML content", muted: true };
}
export function DocumentFrame(props) {
  return { kind: "vstack", children: (props && props.children) || [] };
}
DocumentFrame.__primitive = true;

export function Divider() {
  return { kind: "divider" };
}

export function SettingsSection(props) {
  const c = useTheme().colors;
  const kids = [];
  if (props && props.title) {
    kids.push({ kind: "text", text: "" + props.title, bold: true, style: { fontSize: 13, fontWeight: "600", color: c.foreground } });
  }
  if (props && props.description) {
    kids.push({ kind: "text", text: "" + props.description, muted: true, style: { fontSize: 12, color: c.foregroundMuted } });
  }
  if (props && Array.isArray(props.children)) {
    for (let i = 0; i < props.children.length; i++) kids.push(props.children[i]);
  }
  return { kind: "vstack", style: { gap: 8, marginBottom: 24 }, children: kids };
}
SettingsSection.__primitive = true;

export function SettingsCard(props) {
  const c = useTheme().colors;
  const raw = (props && props.children) || [];
  const kids = [];
  for (let i = 0; i < raw.length; i++) {
    if (i > 0) kids.push({ kind: "divider" });
    kids.push(raw[i]);
  }
  return {
    kind: "vstack",
    style: {
      gap: 0,
      paddingLeft: 12,
      paddingRight: 12,
      paddingTop: 4,
      paddingBottom: 4,
      borderRadius: 8,
      borderWidth: 1,
      borderColor: c.border,
      backgroundColor: c.surface1,
    },
    children: kids,
  };
}
SettingsCard.__primitive = true;

export function SettingsRow(props) {
  const c = useTheme().colors;
  const left = [];
  if (props && (props.title || props.label)) {
    left.push({ kind: "text", text: "" + (props.title || props.label), style: { fontSize: 13, color: c.foreground } });
  }
  if (props && (props.description || props.hint)) {
    left.push({ kind: "text", text: "" + (props.description || props.hint), muted: true, style: { fontSize: 12, color: c.foregroundMuted } });
  }
  const kids = [];
  if (left.length > 0) kids.push({ kind: "vstack", style: { flex: 1, gap: 2 }, children: left });
  if (props && Array.isArray(props.children)) {
    for (let i = 0; i < props.children.length; i++) kids.push(props.children[i]);
  }
  return { kind: "hstack", style: { flexDirection: "row", alignItems: "center", gap: 12, paddingTop: 8, paddingBottom: 8 }, children: kids };
}
SettingsRow.__primitive = true;

export function SettingsInput(props) {
  const c = useTheme().colors;
  const val = (props && (props.value !== undefined ? props.value : props.initialValue));
  const textVal = val !== undefined && val !== null ? "" + val : "";
  const inputId = __nextInputId();
  if (typeof (props && props.onChangeText) === "function") {
    __inputCallbacks[inputId] = props.onChangeText;
  }
  const kids = [];
  if (props && props.label) {
    kids.push({ kind: "text", text: "" + props.label, style: { fontSize: 13, color: c.foreground } });
  }
  if (props && props.hint) {
    kids.push({ kind: "text", text: "" + props.hint, muted: true, style: { fontSize: 12, color: c.foregroundMuted } });
  }
  kids.push({
    kind: "input",
    inputId,
    value: textVal,
    placeholder: (props && typeof props.placeholder === "string") ? props.placeholder : "",
    multiline: !!(props && props.multiline),
    editable: !(props && props.disabled),
    style: { borderWidth: 1, borderColor: c.border, backgroundColor: c.surface0, borderRadius: 6 },
  });
  if (props && props.error) {
    kids.push({ kind: "text", text: "" + props.error, style: { fontSize: 12, color: c.statusDanger } });
  }
  return { kind: "vstack", style: { gap: 4, paddingTop: 8, paddingBottom: 8 }, children: kids };
}

export function SettingsSwitch(props) {
  const c = useTheme().colors;
  const label = (props && props.label) || "Toggle";
  const on = !!(props && props.value);
  let actionId = "";
  if (typeof (props && props.onValueChange) === "function") {
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = () => props.onValueChange(!on);
  }
  const left = [{ kind: "text", text: "" + label, style: { fontSize: 13, color: c.foreground } }];
  if (props && props.hint) {
    left.push({ kind: "text", text: "" + props.hint, muted: true, style: { fontSize: 12, color: c.foregroundMuted } });
  }
  return {
    kind: "hstack",
    style: { flexDirection: "row", alignItems: "center", gap: 12, paddingTop: 8, paddingBottom: 8 },
    children: [
      { kind: "vstack", style: { flex: 1, gap: 2 }, children: left },
      { kind: "switch", value: on, label: "" + label, actionId, disabled: !!(props && props.disabled) },
    ],
  };
}

export function SettingsSelect(props) {
  const c = useTheme().colors;
  const label = (props && props.label) || "Select";
  const val = (props && props.value !== undefined && props.value !== null) ? "" + props.value : "";
  const rawOpts = (props && Array.isArray(props.options)) ? props.options : [];
  const options = [];
  for (let i = 0; i < rawOpts.length; i++) {
    const opt = rawOpts[i];
    if (!opt) continue;
    const optVal = opt.value !== undefined && opt.value !== null ? "" + opt.value : "";
    const optLabel = opt.label !== undefined ? "" + opt.label : optVal;
    let actionId = "";
    if (typeof (props && props.onValueChange) === "function") {
      actionId = "p_" + (__cbSeq++);
      __pressCallbacks[actionId] = () => props.onValueChange(opt.value);
    }
    options.push({ value: optVal, label: optLabel, actionId });
  }
  const left = [{ kind: "text", text: "" + label, style: { fontSize: 13, color: c.foreground } }];
  if (props && props.hint) {
    left.push({ kind: "text", text: "" + props.hint, muted: true, style: { fontSize: 12, color: c.foregroundMuted } });
  }
  return {
    kind: "hstack",
    style: { flexDirection: "row", alignItems: "center", gap: 12, paddingTop: 8, paddingBottom: 8 },
    children: [
      { kind: "vstack", style: { flex: 1, gap: 2 }, children: left },
      { kind: "select", id: __activePath, label: "" + label, value: val, options, disabled: !!(props && props.disabled) },
    ],
  };
}

export function SettingsAction(props) {
  const c = useTheme().colors;
  const label = (props && (props.label || props.title)) || "";
  const btnLabel = (props && (props.actionLabel || props.buttonLabel || props.label || props.title)) || "Action";
  let actionId = (props && props.actionId) || "";
  if (typeof (props && props.onPress) === "function") {
    actionId = "p_" + (__cbSeq++);
    __pressCallbacks[actionId] = props.onPress;
  }
  const btn = { kind: "button", label: "" + btnLabel, actionId, disabled: !!(props && props.disabled) };
  if (!label || label === btnLabel) return btn;
  const left = [{ kind: "text", text: "" + label, style: { fontSize: 13, color: c.foreground } }];
  if (props && props.hint) {
    left.push({ kind: "text", text: "" + props.hint, muted: true, style: { fontSize: 12, color: c.foregroundMuted } });
  }
  return {
    kind: "hstack",
    style: { flexDirection: "row", alignItems: "center", gap: 12, paddingTop: 8, paddingBottom: 8 },
    children: [
      { kind: "vstack", style: { flex: 1, gap: 2 }, children: left },
      btn,
    ],
  };
}

export const Platform = { OS: "web", select: (m) => (m && (m.web || m.linux || m.default)) };
export const StyleSheet = { create: (s) => s, hairlineWidth: 1, flatten: (s) => s || {} };
export const React = {
  createElement: h,
  cloneElement,
  isValidElement,
  Fragment,
  Component,
  PureComponent,
  Children,
  useState,
  useReducer,
  useMemo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
  useId,
  useDeferredValue,
  useTransition,
  startTransition,
  useInsertionEffect,
  useImperativeHandle,
  useDebugValue,
  createContext,
  useContext,
  memo,
  forwardRef,
};
export default React;

// --- Minimal @getpaseo/plugin & @getpaseo/plugin/client shims ---
export function defineSubscription(def) { return def; }
export function defineRpc(def) { return def; }
export function defineAttachmentSource(def) { return def; }
export function defineSettings(def) { return def; }
export function defineTranslations(def) { return def; }
export function settingsRpc(def) {
  const id = typeof def === "string" ? def : ((def && def.id) || "default");
  return {
    read: { name: "settings." + id + ".read" },
    write: { name: "settings." + id + ".write" },
  };
}

export function useWorkspace(workspaceId, selector) {
  const ws = (__hostInput.workspaces && __hostInput.workspaces[workspaceId]) || __hostInput.workspace || null;
  if (!ws) return undefined;
  return typeof selector === "function" ? selector(ws) : ws;
}

export function useAgent(agentId, selector) {
  const agent = (__hostInput.agents && __hostInput.agents[agentId]) || __hostInput.agent || null;
  if (!agent) return undefined;
  return typeof selector === "function" ? selector(agent) : agent;
}

const __CONNECTING = { status: "connecting" };
const __LIVE = { status: "live" };
const __CLOSED = { status: "closed" };
export function useSubscription(def, input, onEvent) {
  const latest = useRef(onEvent);
  latest.current = onEvent;
  const [state, setState] = useState(__CONNECTING);
  const name = (def && def.name) || "";
  useEffect(() => {
    let active = true;
    setState(__CONNECTING);
    const release = __subscribe(def, input, (event) => latest.current(event), {
      onClosed: (closed) => {
        if (active) setState(closed.error ? { status: "error", error: closed.error } : __CLOSED);
      },
    });
    release.ready.then(() => {
      if (active) setState((now) => (now === __CONNECTING ? __LIVE : now));
    });
    return () => {
      active = false;
      release();
    };
  }, [name, JSON.stringify(input || {})]);
  return state;
}

const __rpcs = {};
export function useRpc(def) {
  const name = (def && def.name) || "";
  const data = __lastAnswers[name];
  const invoke = __rpcs[name] || (__rpcs[name] = (input) => __call(name, input));
  invoke.invoke = invoke;
  invoke.status = data !== undefined ? "success" : "idle";
  invoke.data = data;
  invoke.error = null;
  return invoke;
}

let __requestedSettingsIds = {};
function __extractSchemaDefaults(schema) {
  const out = {};
  if (!schema || !schema.shape || typeof schema.shape !== "object") return out;
  const keys = Object.keys(schema.shape);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    const field = schema.shape[k];
    if (field && field._hasDefault) {
      out[k] = typeof field._default === "function" ? field._default() : field._default;
    }
  }
  return out;
}
export function useSettings(def) {
  const id = (def && def.id) || "default";
  const hasLocal = Object.prototype.hasOwnProperty.call(__localSettings, id);
  const hasHost = !!(__hostInput.settings && Object.prototype.hasOwnProperty.call(__hostInput.settings, id));
  const rawValues = hasLocal ? __localSettings[id] : (hasHost ? __hostInput.settings[id] : {});
  let values = rawValues && typeof rawValues === "object" ? Object.assign({}, rawValues) : rawValues;
  if (def && def.schema && typeof def.schema.parse === "function") {
    try {
      const parsed = def.schema.parse(values);
      if (parsed && typeof parsed === "object") {
        values = Object.assign({}, parsed, rawValues && typeof rawValues === "object" ? rawValues : {});
      }
    } catch {}
  }
  const rev = Object.prototype.hasOwnProperty.call(__localRevisions, id)
    ? __localRevisions[id]
    : ((__hostInput.settingsRevisions && __hostInput.settingsRevisions[id]) || "1");
  const isDevice = !!(def && def.scope === "device");
  if (!isDevice && !hasLocal && !hasHost && !__requestedSettingsIds[id]) {
    __requestedSettingsIds[id] = true;
    __hostEffects.push({ kind: "rpc", method: "settings." + id + ".read", input: {} });
  }
  const ready = isDevice || hasLocal || hasHost;
  const saves = __settingsSaves[id];
  return {
    status: ready ? "ready" : "loading",
    values,
    revision: rev,
    loading: !ready,
    saving: !!(saves && saves.running > 0),
    saveError: (saves && saves.error) || null,
    reload: () => (isDevice ? Promise.resolve() : __call("settings." + id + ".read").then(() => undefined)),
    save: (nextValues, nextRevision) => __saveSettings(id, isDevice, nextRevision || rev, nextValues),
    setValues: (nextValues) => __saveSettings(id, isDevice, rev, nextValues).then(() => undefined),
  };
}

/** Shows the values at once, and the daemon's again once it has answered. */
function __saveSettings(id, isDevice, revision, values) {
  __localSettings[id] = values;
  __localRevisions[id] = "" + ((parseInt(revision, 10) || 1) + 1);
  if (isDevice) return Promise.resolve(true);
  const saves = __settingsSaves[id] || (__settingsSaves[id] = { running: 0, error: null });
  saves.running += 1;
  saves.error = null;
  const done = (error) => {
    saves.running -= 1;
    saves.error = error;
    __stateChanged = true;
    if (saves.running === 0) {
      delete __localSettings[id];
      delete __localRevisions[id];
    }
    return error === null;
  };
  return __call("settings." + id + ".write", { revision, values }).then(
    () => done(null),
    (e) => done((e && e.message) || "" + e),
  );
}
export const useSetting = useSettings;
export function useTheme() {
  const hostColors = __hostInput.theme && __hostInput.theme.colors;
  return {
    colors: Object.assign({
      surface0: "#111111",
      surface1: "#1a1a1a",
      surface2: "#242424",
      foreground: "#eeeeee",
      foregroundMuted: "#999999",
      foregroundExtraMuted: "#666666",
      accent: "#60a5fa",
      accentForeground: "#ffffff",
      border: "#333333",
      statusSuccess: "#22c55e",
      statusWarning: "#f59e0b",
      statusDanger: "#ef4444",
    }, hostColors || {}),
  };
}
export function useAction() {}
export function useActionHandler() {}
export function useActionScope() {}
export function useShortcut() {}
export function useFileText() { return { status: "idle", text: null, error: null }; }
export function useFileUrl() { return { status: "error", url: null, error: { message: "No file open" } }; }
export function useHostRpc(def) { return useRpc(def); }
export function useIsLocalDaemon() { return true; }
export function useWorkspaceLayout() {
  const w = (__hostInput.layout && typeof __hostInput.layout.width === "number" && __hostInput.layout.width > 0)
    ? __hostInput.layout.width
    : 1280;
  return { compact: !!(w < 640 || (__hostInput.layout && __hostInput.layout.compact)), width: w, height: 820 };
}
const __modalApi = { open: () => {}, close: () => {} };
export function useModal() { return __modalApi; }
function __setPrompt(text) {
  __hostEffects.push({ kind: "setComposerText", text: "" + (text || "") });
}
export function useComposer() {
  const aid = __hostInput.agentId || "";
  const agent = (aid && __hostInput.agents && __hostInput.agents[aid]) || __hostInput.agent || { id: aid, provider: "", metadata: {} };
  return {
    context: aid ? "agent" : "new-workspace",
    prompt: __hostInput.composerText || "",
    setPrompt: __setPrompt,
    attachments: [],
    metadata: (agent && agent.metadata) || {},
    setMetadata: () => __unsupported("setMetadata"),
    agent,
  };
}
const __noHosts = [];
export function useHosts() {
  return __hostInput.hosts || __noHosts;
}
export function usePaseo() {
  if (!__paseoApi) __paseoApi = __createPaseoApi();
  __paseoApi.hosts = useHosts();
  return __paseoApi;
}
let __paseoApi = null;
function __createPaseoApi() {
  return {
    hosts: __noHosts,
    agents: {
      list: () => {
        const map = __hostInput.agents || {};
        const keys = Object.keys(map);
        const entries = [];
        for (let i = 0; i < keys.length; i++) entries.push({ agent: map[keys[i]] });
        return syncPromise({
          entries,
          pageInfo: { hasMore: false, nextCursor: null },
          subscription: { subscribe: () => () => {} },
        });
      },
      ref: (id) => ({
        reload: () => __ask("agents.reload", { kind: "reloadAgent", agentId: "" + id }),
        archive: () => {
          __hostEffects.push({ kind: "archiveAgent", agentId: "" + id });
          return syncPromise(undefined);
        },
        send: (message) => {
          const text = typeof message === "string" ? message : message && message.text;
          if (typeof text !== "string") return __unsupported("Sending this message");
          return __ask("agents.send", { kind: "sendMessage", agentId: "" + id, text });
        },
        setMetadata: () => __unsupported("setMetadata"),
      }),
    },
    workspaces: {
      list: () => {
        const map = __hostInput.workspaces || {};
        const keys = Object.keys(map);
        const entries = [];
        for (let i = 0; i < keys.length; i++) entries.push(map[keys[i]]);
        return syncPromise({ entries, pageInfo: { hasMore: false, nextCursor: null } });
      },
      archive: (id) => {
        __hostEffects.push({ kind: "archiveWorkspace", workspaceId: "" + id });
        return syncPromise(undefined);
      },
    },
    projects: {
      list: () => syncPromise({ projects: __hostInput.projects || [] }),
    },
    providers: {
      snapshot: () => syncPromise({ providers: __hostInput.providers || [] }),
    },
    observeEvents: () => ({
      subscribe: () => () => {},
    }),
  };
}

// --- Minimal chainable zod stub (only used for shared contract definitions) ---
const zStub = {
  string: () => zStub,
  number: () => zStub,
  boolean: () => zStub,
  literal: () => zStub,
  enum: (vals) => Object.assign({}, zStub, { options: Array.isArray(vals) ? vals : [] }),
  object: (shape) => Object.assign({}, zStub, { shape: shape || {} }),
  strictObject: (shape) => Object.assign({}, zStub, { shape: shape || {} }),
  looseObject: (shape) => Object.assign({}, zStub, { shape: shape || {} }),
  array: () => zStub,
  optional() { return Object.assign({}, this, { _optional: true }); },
  nullable() { return Object.assign({}, this, { _nullable: true }); },
  nullish() { return Object.assign({}, this, { _optional: true, _nullable: true }); },
  default(v) { return Object.assign({}, this, { _hasDefault: true, _default: v }); },
  record: () => zStub,
  partialRecord: () => zStub,
  union: () => zStub,
  discriminatedUnion: () => zStub,
  tuple: () => zStub,
  unknown: () => zStub,
  any: () => zStub,
  void: () => zStub,
  null: () => zStub,
  undefined: () => zStub,
  never: () => zStub,
  date: () => zStub,
  bigint: () => zStub,
  nativeEnum: () => zStub,
  custom: () => zStub,
  lazy: () => zStub,
  instanceof: () => zStub,
  min: () => zStub,
  max: () => zStub,
  int: () => zStub,
  positive: () => zStub,
  nonnegative: () => zStub,
  finite: () => zStub,
  gte: () => zStub,
  lte: () => zStub,
  gt: () => zStub,
  lt: () => zStub,
  trim: () => zStub,
  url: () => zStub,
  email: () => zStub,
  uuid: () => zStub,
  datetime: () => zStub,
  regex: () => zStub,
  startsWith: () => zStub,
  endsWith: () => zStub,
  nonempty: () => zStub,
  describe() { return this; },
  refine() { return this; },
  superRefine() { return this; },
  check() { return this; },
  overwrite() { return this; },
  meta() { return this; },
  prefault: () => zStub,
  nonoptional: () => zStub,
  unwrap: () => zStub,
  keyof: () => zStub,
  catchall: () => zStub,
  json: () => zStub,
  set: () => zStub,
  map: () => zStub,
  intersection: () => zStub,
  promise: () => zStub,
  function: () => zStub,
  symbol: () => zStub,
  nan: () => zStub,
  multipleOf: () => zStub,
  negative: () => zStub,
  nonpositive: () => zStub,
  length: () => zStub,
  includes: () => zStub,
  toLowerCase: () => zStub,
  toUpperCase: () => zStub,
  lowercase: () => zStub,
  uppercase: () => zStub,
  normalize: () => zStub,
  transform: () => zStub,
  catch(v) { return Object.assign({}, this, { _hasDefault: true, _default: v }); },
  brand: () => zStub,
  readonly: () => zStub,
  pipe: () => zStub,
  passthrough: () => zStub,
  strict: () => zStub,
  partial: () => zStub,
  pick: () => zStub,
  omit: () => zStub,
  extend: () => zStub,
  merge: () => zStub,
  preprocess: (_fn, s) => s || zStub,
  iso: {
    date: () => zStub,
    datetime: () => zStub,
    time: () => zStub,
    duration: () => zStub,
  },
  shape: null,
  parse(v) {
    if (v === undefined && this._hasDefault) {
      return typeof this._default === "function" ? this._default() : this._default;
    }
    if (v === undefined && this._optional) return undefined;
    if (v === null && this._nullable) return null;
    if (this.shape && typeof this.shape === "object") {
      const src = v && typeof v === "object" ? v : {};
      const out = Object.assign({}, src);
      const keys = Object.keys(this.shape);
      for (let i = 0; i < keys.length; i++) {
        const k = keys[i];
        const field = this.shape[k];
        if (field && typeof field.parse === "function") {
          const parsed = field.parse(out[k]);
          if (parsed !== undefined) out[k] = parsed;
        }
      }
      return out;
    }
    return v;
  },
  safeParse(v) { return { success: true, data: this.parse(v) }; },
};
export const z = zStub;
export const modelCatalogSchema = zStub;

// --- PluginClientContext collector ---
export const __panels = [];
export const __screens = [];
export const __settingsScreens = [];
export const __themes = [];
export const __commands = [];
function __addCommand(def, id, title, run) {
  const command = {
    id,
    title: typeof title === "string" ? title : "",
    context: def.context || "global",
    hint: typeof def.argumentHint === "string" ? def.argumentHint : "",
  };
  if (typeof def.action === "string" && typeof run !== "function") command.action = def.action;
  __commands.push(command);
  if (typeof run === "function") __commandCallbacks[id] = run;
  return () => {
    const at = __commands.indexOf(command);
    if (at < 0) return;
    __commands.splice(at, 1);
    if (__commandCallbacks[id] === run) delete __commandCallbacks[id];
  };
}
const __actions = {};
/**
 * The commands as the app lists them. An item for an action has the title of the action and runs it.
 * An action without an item is listed itself, as the app has no keys for it. One without a run function needs
 * a handler of an open page, which the app does not have.
 */
export function __listCommands() {
  const list = [];
  const itemOf = {};
  for (let i = 0; i < __commands.length; i++) {
    const command = __commands[i];
    if (!command.action) {
      list.push(command);
      continue;
    }
    itemOf[command.action] = true;
    const action = __actions[command.action];
    if (!action || typeof action.run !== "function") continue;
    __commandCallbacks[command.id] = action.run;
    list.push(Object.assign({}, command, { title: command.title || __commandTitle(action.title), context: action.context || "global" }));
  }
  const ids = Object.keys(__actions);
  for (let i = 0; i < ids.length; i++) {
    const action = __actions[ids[i]];
    if (itemOf[ids[i]] || typeof action.run !== "function") continue;
    __commandCallbacks[action.id] = action.run;
    list.push({ id: action.id, title: __commandTitle(action.title), context: action.context || "global", hint: "" });
  }
  return list;
}
function __commandTitle(title) {
  return typeof title === "string" ? title : "";
}
export const __badges = [];
export const __chatFooters = [];
export const __sidebarItems = [];
export const __footerIcons = [];
export const __composerItems = [];
export const __attachmentSources = [];

export function createPluginContext() {
  const noop = () => () => {};
  return {
    paseo: usePaseo(),
    openScreen: __openScreen,
    rpc: (def, input) => __call(typeof def === "string" ? def : ((def && def.name) || ""), input),
    addScreen(def) { __screens.push(def); return () => {}; },
    registerScreen(def) { __screens.push(def); return () => {}; },
    addWorkspacePanel(def) { __panels.push(def); return () => {}; },
    addFilePanel() { return () => {}; },
    addSettingsScreen(def) { __settingsScreens.push(def); return () => {}; },
    addTheme(def) { __themes.push(def); return () => {}; },
    addCommandCenterItem: (def) => __addCommand(def, def.id, def.title, def.onSelect),
    addAction(def) {
      __actions[def.id] = def;
      return () => { if (__actions[def.id] === def) delete __actions[def.id]; };
    },
    addKeybinding: noop,
    addSlashCommand: (def) => __addCommand(def, "/" + (def.name || def.id), def.description, def.onSubmit),
    addWorkspaceRowBadgeItem(def) { __badges.push(def); return () => {}; },
    addChatFooterItem(def) { __chatFooters.push(def); return () => {}; },
    addSidebarItem(def) {
      if (def) {
        __sidebarItems.push({
          id: def.id || "item",
          title: def.title || "",
          icon: def.icon || "",
          Component: () => SidebarRow({ icon: def.icon, title: def.title }),
        });
      }
      return () => {};
    },
    addSidebarHeaderItem(def) { __sidebarItems.push(def); return () => {}; },
    addSidebarFooterIcon(def) {
      __footerIcons.push(def);
      return () => {
        const at = __footerIcons.indexOf(def);
        if (at >= 0) __footerIcons.splice(at, 1);
      };
    },
    addSidebarFooterItem(def) { __sidebarItems.push(def); return () => {}; },
    addComposerItem(def) { __composerItems.push(def); return () => {}; },
    addComposerPillItem(def) { __composerItems.push(def); return () => {}; },
    addAttachmentSource(def) { __attachmentSources.push({ id: (def && def.id) || "source", name: (def && (def.title || def.name || def.label || def.id)) || "Source" }); return () => {}; },
    addTimelineTransformer: noop,
    addTimelineRenderer: noop,
    addComposerPill(def) { __composerItems.push(def); return () => {}; },
    addHeaderButton() { return { remove() {}, update() {} }; },
    addWorkspaceHeaderButton() { return { remove() {}, update() {} }; },
    subscribe: __subscribe,
    onSettingsChange: noop,
  };
}
`,
  );

  // If the plugin entry is a self-wrapped `new Function("require", "module", "exports", "<cjs>")`
  // bundle (like better-paseo's prebuilt index.client.ts), unwrap it at build time so Porffor
  // can AOT-compile it without runtime `new Function`.
  let absInput = path.resolve(inputPath);
  const rawSrc = fs.readFileSync(absInput, "utf8");
  const wrappedMatch = rawSrc.match(
    /new Function\(\s*"require"\s*,\s*"module"\s*,\s*"exports"\s*,\s*("(?:[^"\\]|\\.)*")\s*\)/s,
  );
  if (wrappedMatch) {
    let unwrappedCode = JSON.parse(wrappedMatch[1]);
    // Also statically inline sibling `server/tasks-chunk.ts` if present (better-paseo Tasks & Settings chunk).
    const chunkTsPath = path.join(path.dirname(absInput), "server", "tasks-chunk.ts");
    if (fs.existsSync(chunkTsPath)) {
      const chunkSrc = fs.readFileSync(chunkTsPath, "utf8");
      const chunkMatch = chunkSrc.match(/id:\s*"([^"]+)"\s*,\s*code:\s*("(?:[^"\\]|\\.)*")/s);
      if (chunkMatch) {
        const chunkId = chunkMatch[1];
        const chunkCode = JSON.parse(chunkMatch[2]);
        const chunkModPath = path.join(tmpDir, "static_chunk.cjs");
        fs.writeFileSync(
          chunkModPath,
          `module.exports = function(require, module, exports) {\n${chunkCode}\n};\n`,
          "utf8",
        );
        unwrappedCode =
          `globalThis.__paseoStaticChunk = require(${JSON.stringify(chunkModPath)});\n` +
          `globalThis.__betterPaseoTasksChunk = { id: ${JSON.stringify(chunkId)}, code: "__static__" };\n` +
          unwrappedCode
            .replace(
              /new Function\("require","module","exports",[a-zA-Z0-9_$]+\)/g,
              "globalThis.__paseoStaticChunk",
            )
            .replace(
              /hostRequire:\s*[a-zA-Z0-9_$]+\s*=>\s*require\([a-zA-Z0-9_$]+\)/g,
              `hostRequire: () => require(${JSON.stringify(shimPath)})`,
            );
      }
    }
    const unwrappedPath = path.join(tmpDir, "unwrapped.cjs");
    fs.writeFileSync(unwrappedPath, unwrappedCode, "utf8");
    absInput = unwrappedPath;
  }

  // Entry wrapper that registers the plugin on first eval (with live host input) and evaluates all surfaces.
  const entryPath = path.join(tmpDir, "entry.tsx");
  fs.writeFileSync(
    entryPath,
    `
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
} from ${JSON.stringify(shimPath)};
import contribute from ${JSON.stringify(absInput)};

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
      openBrowser(url, opts) {
        var eff = { kind: "openBrowser", url: "" + (url || "") };
        if (opts && opts.profileDir) eff.profileDir = "" + opts.profileDir;
        if (opts && opts.profileLabel) eff.profileLabel = "" + opts.profileLabel;
        __hostEffects.push(eff);
      },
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
`,
  );

  // Pure-JS Web/Node globals injected into the bundle so Porffor does not pull in
  // libuv/OpenSSL/ada native runtime libraries for client UI plugins.
  const globalsPath = path.join(tmpDir, "globals.js");
  fs.writeFileSync(
    globalsPath,
    `
// The timers run at the start of the run after they are due. The app runs the plugin then.
const __timers = {};
let __timerSeq = 1;
function __addTimer(cb, ms, repeats) {
  const id = __timerSeq++;
  const wait = typeof ms === "number" && ms > 0 ? ms : 0;
  if (typeof cb === "function") __timers[id] = { cb, due: Date.now() + wait, every: repeats ? wait : -1 };
  return id;
}
export function setTimeout(cb, ms) { return __addTimer(cb, ms, false); }
export function clearTimeout(id) { delete __timers[id]; }
export function setInterval(cb, ms) { return __addTimer(cb, ms, true); }
export function clearInterval(id) { delete __timers[id]; }
globalThis.__paseoFlushTimers = function() {
  const now = Date.now();
  const ids = Object.keys(__timers);
  for (let i = 0; i < ids.length; i++) {
    const timer = __timers[ids[i]];
    if (!timer || timer.due > now) continue;
    if (timer.every >= 0) timer.due = now + timer.every;
    else delete __timers[ids[i]];
    try { timer.cb(); } catch {}
  }
};
/** How long until the next timer is due, or -1 without one. */
globalThis.__paseoNextTimer = function() {
  const ids = Object.keys(__timers);
  let next = -1;
  const now = Date.now();
  for (let i = 0; i < ids.length; i++) {
    const wait = Math.max(0, __timers[ids[i]].due - now);
    if (next < 0 || wait < next) next = wait;
  }
  return next;
};

const __lsStore = {};
export const localStorage = {
  getItem(k) { return Object.prototype.hasOwnProperty.call(__lsStore, k) ? __lsStore[k] : null; },
  setItem(k, v) { __lsStore[k] = "" + v; },
  removeItem(k) { delete __lsStore[k]; },
  clear() {
    const ks = Object.keys(__lsStore);
    for (let i = 0; i < ks.length; i++) delete __lsStore[ks[i]];
  },
};

export class AbortController {
  constructor() {
    this.signal = { aborted: false, addEventListener() {}, removeEventListener() {} };
  }
  abort() {
    this.signal.aborted = true;
  }
}

export class URLSearchParams {
  constructor(init) {
    this._entries = [];
    if (typeof init === "string") {
      const s = init[0] === "?" ? init.slice(1) : init;
      if (s) {
        const parts = s.split("&");
        for (let i = 0; i < parts.length; i++) {
          const eq = parts[i].indexOf("=");
          if (eq >= 0) {
            this._entries.push([decodeURIComponent(parts[i].slice(0, eq)), decodeURIComponent(parts[i].slice(eq + 1))]);
          } else if (parts[i]) {
            this._entries.push([decodeURIComponent(parts[i]), ""]);
          }
        }
      }
    } else if (init && typeof init === "object") {
      const ks = Object.keys(init);
      for (let i = 0; i < ks.length; i++) {
        this._entries.push([ks[i], "" + init[ks[i]]]);
      }
    }
  }
  get(name) {
    for (let i = 0; i < this._entries.length; i++) {
      if (this._entries[i][0] === name) return this._entries[i][1];
    }
    return null;
  }
  has(name) { return this.get(name) !== null; }
  set(name, value) {
    this.delete(name);
    this._entries.push(["" + name, "" + value]);
  }
  append(name, value) { this._entries.push(["" + name, "" + value]); }
  delete(name) {
    const next = [];
    for (let i = 0; i < this._entries.length; i++) {
      if (this._entries[i][0] !== name) next.push(this._entries[i]);
    }
    this._entries = next;
  }
  toString() {
    const out = [];
    for (let i = 0; i < this._entries.length; i++) {
      out.push(encodeURIComponent(this._entries[i][0]) + "=" + encodeURIComponent(this._entries[i][1]));
    }
    return out.join("&");
  }
}

export class URL {
  constructor(raw, base) {
    const str = "" + (raw || "");
    const m = /^([a-zA-Z][a-zA-Z0-9+.-]*:)(?:\\/\\/([^/?#]*))?([^?#]*)(\\?[^#]*)?(#.*)?$/.exec(str);
    if (!m && !base) throw new TypeError("Invalid URL: " + str);
    const b = (!m && base) ? new URL(base) : null;
    this.protocol = m ? m[1].toLowerCase() : (b ? b.protocol : "https:");
    const auth = m ? (m[2] || "") : (b ? b.host : "");
    const at = auth.lastIndexOf("@");
    const hostPort = at >= 0 ? auth.slice(at + 1) : auth;
    const colon = hostPort.lastIndexOf(":");
    this.host = hostPort;
    this.hostname = colon >= 0 ? hostPort.slice(0, colon) : hostPort;
    this.port = colon >= 0 ? hostPort.slice(colon + 1) : "";
    this.origin = this.protocol + "//" + this.host;
    this.pathname = (m ? m[3] : str) || "/";
    this.search = (m && m[4]) || "";
    this.hash = (m && m[5]) || "";
    this.searchParams = new URLSearchParams(this.search);
    this.href = this.origin + this.pathname + this.search + this.hash;
  }
  toString() { return this.href; }
}

export function fetch() {
  return Promise.reject(new Error("fetch is not available in AOT plugin sandbox"));
}

export const process = { env: {}, platform: "linux", cwd: () => "/" };
`,
  );

  // 1. Bundle TSX -> plain JS with esbuild.
  const esbuild = findEsbuild();
  const bundleJs = path.join(tmpDir, "bundle.js");
  execFileSync(
    esbuild,
    [
      entryPath,
      "--bundle",
      "--format=esm",
      "--jsx=automatic",
      `--inject:${globalsPath}`,
      `--alias:react/jsx-runtime=${shimPath}`,
      `--alias:react/jsx-dev-runtime=${shimPath}`,
      `--alias:react=${shimPath}`,
      `--alias:react-native=${shimPath}`,
      `--alias:@getpaseo/plugin=${shimPath}`,
      `--alias:@getpaseo/plugin/client=${shimPath}`,
      `--alias:@getpaseo/plugin/client/ui=${shimPath}`,
      `--alias:@getpaseo/plugin/client/react-native=${shimPath}`,
      `--alias:@tanstack/react-query=${shimPath}`,
      `--alias:zod=${shimPath}`,
      `--outfile=${bundleJs}`,
    ],
    { stdio: "inherit" },
  );

  if (process.env.PORFFOR_BUNDLE_ONLY === "1") {
    const absOut = path.resolve(outputPath);
    fs.mkdirSync(path.dirname(absOut), { recursive: true });
    fs.copyFileSync(bundleJs, absOut);
    console.log(`Bundled JS to ${absOut}`);
    process.exit(0);
  }

  // 2. Compile bundled JS -> C via Porffor.
  const porfEntry = findPorfforEntry();
  const rawPorfC = path.join(tmpDir, "porf_raw.c");
  const rawFd = fs.openSync(rawPorfC, "w");
  try {
    execFileSync(
      process.execPath,
      ["--experimental-import-text", porfEntry, "c", bundleJs],
      { stdio: ["ignore", rawFd, "inherit"] },
    );
  } finally {
    fs.closeSync(rawFd);
  }
  const porfC = fs.readFileSync(rawPorfC, "utf8");

  // 3. Wrap generated C with direct jsval bytestring/UTF-16 extraction (zero stdout hijacking).
  const bstrTypeMatch = porfC.match(/porf_bstr_new\(u32 len\)\s*\{\s*const u32 s = porf_alloc\(4 \+ len, (\d+)\);/);
  const wideTypeMatch = porfC.match(/const u32 wide = a\.type == (\d+) \|\| b\.type == \1;/);
  const prepareFnMatch = porfC.match(/PORF_CC jsval (p_[a-zA-Z0-9_]*__paseo_prepare_frame[a-zA-Z0-9_]*)\(jsval/);
  const renderFnMatch = porfC.match(/PORF_CC jsval (p_[a-zA-Z0-9_]*__paseo_render_frame[a-zA-Z0-9_]*)\(jsval/);
  const dirtyFnMatch = porfC.match(/PORF_CC jsval (p_[a-zA-Z0-9_]*__paseo_needs_rerender[a-zA-Z0-9_]*)\(jsval/);
  const uncaughtFnMatch = porfC.match(/PORF_CC jsval (p_[a-zA-Z0-9_]*__paseo_uncaught[a-zA-Z0-9_]*)\(jsval/);
  const runJobsMatch = porfC.match(/PORF_CC jsval (p_[a-zA-Z0-9_]*__Porffor_promise_runJobs[a-zA-Z0-9_]*)\(void\)/);
  if (!bstrTypeMatch || !prepareFnMatch || !renderFnMatch || !uncaughtFnMatch) {
    throw new Error("Could not locate porf_bstr_new or the __paseo_* functions in Porffor C output");
  }
  const bstrType = bstrTypeMatch[1];
  const wideType = wideTypeMatch ? wideTypeMatch[1] : "67";
  const prepareFnSym = prepareFnMatch[1];
  const renderFnSym = renderFnMatch[1];
  const dirtyFnSym = dirtyFnMatch ? dirtyFnMatch[1] : null;
  const uncaughtFnSym = uncaughtFnMatch[1];
  const runJobsSym = runJobsMatch ? runJobsMatch[1] : null;

  const wrappedC = path.join(tmpDir, "plugin.c");
  const cHeader = `
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define main paseo_porf_main
#define __executable_start __ehdr_start
`;
  const cFooter = `
#undef main

static int paseo_porf_initialized = 0;

static char* paseo_jsval_to_utf8(jsval v, size_t* out_len) {
  u32 ptr = (u32)v.val;
  u32 len = *(u32*)(MEM + ptr);
  if (v.type == ${bstrType}) {
    // Latin-1 / ASCII bytestring -> UTF-8
    char* buf = (char*)malloc((size_t)len * 2 + 1);
    if (!buf) return NULL;
    const u8* src = (const u8*)(MEM + ptr + 4);
    size_t j = 0;
    for (u32 i = 0; i < len; i++) {
      u8 c = src[i];
      if (c < 0x80) {
        buf[j++] = (char)c;
      } else {
        buf[j++] = (char)(0xC0 | (c >> 6));
        buf[j++] = (char)(0x80 | (c & 0x3F));
      }
    }
    buf[j] = '\\0';
    *out_len = j;
    return buf;
  }
  if (v.type == ${wideType}) {
    // UTF-16 string -> UTF-8
    char* buf = (char*)malloc((size_t)len * 4 + 1);
    if (!buf) return NULL;
    const u16* src = (const u16*)(MEM + ptr + 4);
    size_t j = 0;
    for (u32 i = 0; i < len; i++) {
      u32 cp = src[i];
      if (cp >= 0xD800 && cp <= 0xDBFF && i + 1 < len) {
        u32 lo = src[i + 1];
        if (lo >= 0xDC00 && lo <= 0xDFFF) {
          cp = 0x10000 + (((cp - 0xD800) << 10) | (lo - 0xDC00));
          i++;
        }
      }
      if (cp < 0x80) {
        buf[j++] = (char)cp;
      } else if (cp < 0x800) {
        buf[j++] = (char)(0xC0 | (cp >> 6));
        buf[j++] = (char)(0x80 | (cp & 0x3F));
      } else if (cp < 0x10000) {
        buf[j++] = (char)(0xE0 | (cp >> 12));
        buf[j++] = (char)(0x80 | ((cp >> 6) & 0x3F));
        buf[j++] = (char)(0x80 | (cp & 0x3F));
      } else {
        buf[j++] = (char)(0xF0 | (cp >> 18));
        buf[j++] = (char)(0x80 | ((cp >> 12) & 0x3F));
        buf[j++] = (char)(0x80 | ((cp >> 6) & 0x3F));
        buf[j++] = (char)(0x80 | (cp & 0x3F));
      }
    }
    buf[j] = '\\0';
    *out_len = j;
    return buf;
  }
  *out_len = 0;
  return strdup("{}");
}

static jsval paseo_utf8_to_jsval(const char* src, size_t byte_len) {
  int ascii = 1;
  for (size_t i = 0; i < byte_len; i++) {
    if (((unsigned char)src[i]) >= 0x80) {
      ascii = 0;
      break;
    }
  }
  if (ascii) {
    u32 s = porf_bstr_new((u32)byte_len);
    memcpy(MEM + s + 4, src, byte_len);
    return porf_box((f64)s, ${bstrType});
  }
  // Decode UTF-8 to UTF-16 code units (BMP + surrogate pairs for emojis).
  u16* units = (u16*)malloc((byte_len + 1) * sizeof(u16));
  if (!units) {
    u32 s = porf_bstr_new(0);
    return porf_box((f64)s, ${bstrType});
  }
  size_t ulen = 0;
  size_t i = 0;
  while (i < byte_len) {
    u32 b0 = (unsigned char)src[i];
    u32 cp = 0xFFFD;
    if (b0 < 0x80) {
      cp = b0;
      i += 1;
    } else if ((b0 & 0xE0) == 0xC0 && i + 1 < byte_len) {
      u32 b1 = (unsigned char)src[i + 1];
      if ((b1 & 0xC0) == 0x80) {
        cp = ((b0 & 0x1F) << 6) | (b1 & 0x3F);
        i += 2;
      } else {
        i += 1;
      }
    } else if ((b0 & 0xF0) == 0xE0 && i + 2 < byte_len) {
      u32 b1 = (unsigned char)src[i + 1];
      u32 b2 = (unsigned char)src[i + 2];
      if ((b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80) {
        cp = ((b0 & 0x0F) << 12) | ((b1 & 0x3F) << 6) | (b2 & 0x3F);
        i += 3;
      } else {
        i += 1;
      }
    } else if ((b0 & 0xF8) == 0xF0 && i + 3 < byte_len) {
      u32 b1 = (unsigned char)src[i + 1];
      u32 b2 = (unsigned char)src[i + 2];
      u32 b3 = (unsigned char)src[i + 3];
      if ((b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80 && (b3 & 0xC0) == 0x80) {
        cp = ((b0 & 0x07) << 18) | ((b1 & 0x3F) << 12) | ((b2 & 0x3F) << 6) | (b3 & 0x3F);
        i += 4;
      } else {
        i += 1;
      }
    } else {
      i += 1;
    }
    if (cp <= 0xFFFF) {
      units[ulen++] = (u16)cp;
    } else if (cp <= 0x10FFFF) {
      cp -= 0x10000;
      units[ulen++] = (u16)(0xD800 + (cp >> 10));
      units[ulen++] = (u16)(0xDC00 + (cp & 0x3FF));
    } else {
      units[ulen++] = 0xFFFD;
    }
  }
  u32 s = porf_alloc(4 + (u32)(ulen * 2), ${wideType});
  *(u32*)(MEM + s) = (u32)ulen;
  memcpy(MEM + s + 4, units, ulen * 2);
  free(units);
  return porf_box((f64)s, ${wideType});
}

// Porffor ends the process on an error that nothing catches, and the process is the whole app.
#define PASEO_TRY(ok, statement) do { \
  porf_try_depth++; \
  if (_setjmp(porf_try_ensure()[porf_try_depth - 1]) == 0) { \
    statement; \
    porf_try_depth--; \
    (ok) = 1; \
  } else { \
    porf_try_depth--; \
    (ok) = 0; \
  } \
} while (0)

static void paseo_report_uncaught(void) {
  volatile int ok = 0;
  PASEO_TRY(ok, (void)${uncaughtFnSym}(JV_UNDEFINED, JV_UNDEFINED, porf_exception));
  if (!ok) fprintf(stderr, "Plugin error could not be shown\\n");
}

static void paseo_run_jobs(void) {
${runJobsSym ? `  // Each error leaves the jobs after it. The next run goes on with what is left after so many.
  for (volatile int errors = 0; errors < 100; errors++) {
    volatile int ok = 0;
    PASEO_TRY(ok, (void)${runJobsSym}());
    if (ok) return;
    paseo_report_uncaught();
  }` : ""}
}

__attribute__((visibility("default")))
int paseo_plugin_eval(const char* input_json, char** out_ptr, size_t* out_len) {
  if (!out_ptr || !out_len) return -1;
  const char* in_str = input_json ? input_json : "{}";
  size_t in_len = strlen(in_str);
  volatile int stack_anchor = 0;
  porf_c_stack_top = (void*)&stack_anchor;
  volatile int ok = 0;
  if (paseo_porf_initialized == 0) {
    paseo_porf_initialized = -1;
    char* argv_init[2] = { (char*)"plugin", NULL };
    PASEO_TRY(ok, { porf_init(1, argv_init); porf_start(); });
    if (ok) paseo_porf_initialized = 1;
  }
  // Its own code failed to load, so none of its functions can run.
  if (paseo_porf_initialized < 0) return -3;
  PASEO_TRY(ok, (void)${prepareFnSym}(JV_UNDEFINED, JV_UNDEFINED, paseo_utf8_to_jsval(in_str, in_len)));
  if (!ok) paseo_report_uncaught();
  paseo_run_jobs();
  volatile jsval res = JV_UNDEFINED;
  PASEO_TRY(ok, res = ${renderFnSym}(JV_UNDEFINED, JV_UNDEFINED));
  if (!ok) return -4;
  paseo_run_jobs();
${dirtyFnSym ? `  for (volatile int round = 0; round < 3; round++) {
    volatile int again = 0;
    PASEO_TRY(ok, again = ${dirtyFnSym}(JV_UNDEFINED, JV_UNDEFINED).val != 0);
    if (!ok || !again) break;
    PASEO_TRY(ok, res = ${renderFnSym}(JV_UNDEFINED, JV_UNDEFINED));
    if (!ok) return -4;
    paseo_run_jobs();
  }` : ""}
  size_t len = 0;
  char* buf = paseo_jsval_to_utf8(res, &len);
  if (!buf) return -2;
  *out_ptr = buf;
  *out_len = len;
  return 0;
}

__attribute__((visibility("default")))
void paseo_plugin_free(char* ptr) {
  free(ptr);
}
`;
  fs.writeFileSync(wrappedC, cHeader + porfC + cFooter);

  // 4. Compile C -> shared library (.so). Use -O0 for very large generated C files to keep builds snappy.
  // Porffor uses wrapping integer arithmetic. Zig checks signed overflow by default at -O0.
  const portable = process.argv[4] === "--portable";
  const cc = portable ? "zig" : process.env.CC || "cc";
  const opt = portable ? "-O0" : process.env.PORFFOR_PLUGIN_OPT || (porfC.length > 2_000_000 ? "-O0" : "-O1");
  const absOut = path.resolve(outputPath);
  fs.mkdirSync(path.dirname(absOut), { recursive: true });
  const linkArgs = ["-Wl,--gc-sections", "-Wl,--no-undefined", "-Wl,--as-needed", "-lm"];
  if (/\b(?:X509_|SSL_|EVP_|CRYPTO_|RAND_|BIO_)/.test(porfC)) {
    linkArgs.push("-lssl", "-lcrypto");
  }
  if (/\buv_/.test(porfC)) {
    linkArgs.push("-luv");
  }
  execFileSync(
    cc,
    [
      ...(portable ? ["cc", "-target", "x86_64-linux-gnu.2.28", "-mcpu=baseline", "-fwrapv", "-fno-sanitize=all", "-g0", "-s"] : []),
      "-shared",
      "-fPIC",
      "-fvisibility=hidden",
      "-ffunction-sections",
      "-fdata-sections",
      opt,
      "-w",
      wrappedC,
      ...linkArgs,
      "-o",
      absOut,
    ],
    { stdio: "inherit" },
  );

  // tpui compares this time with the one of this script, which can change during the build.
  fs.utimesSync(absOut, startedAt, startedAt);
  const stat = fs.statSync(absOut);
  console.log(`Built ${absOut} (${(stat.size / 1024).toFixed(1)} KB)`);
} catch (error) {
  const reason = error.signal || (error.status == null ? error.message : `exit code ${error.status}`);
  console.error(`Plugin build failed: ${reason}`);
  process.exitCode = 1;
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
