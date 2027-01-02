#!/usr/bin/env node
// Zero-dependency ESM validator for the umbrella hexu plugin ecosystem
// (first-party plugins under `plugins/`, example plugins under `examples/plugins/`,
// README relative link integrity, media assets, and sibling skill parity).

import { createHash } from "node:crypto";
import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_PATH = fileURLToPath(import.meta.url);
const DEFAULT_HEXU_ROOT = resolve(dirname(SCRIPT_PATH), "..");

const CURRENT_MANIFEST = "hexu-plugin.json";
const LEGACY_MANIFEST = "paseo-plugin.json";
const README_FILENAME = "README.md";

const MAX_MANIFEST_BYTES = 256 * 1024;
const MAX_MEDIA_BYTES = 12 * 1024 * 1024;
const MAX_PLUGIN_ID_BYTES = 128;
const MAX_SUBDIR_DEPTH = 2;

const PLUGIN_ID_RE = /^[a-z][a-z0-9-]*$/;
const PERMISSION_SCOPE_RE = /^[a-z][a-z0-9._:-]*$/;
const ACTION_NAME_RE = /^[a-z][a-zA-Z0-9_.-]*$/;
const ROUTE_RE = /^(GET|POST|PUT|PATCH|DELETE) \/[^\s\u0000-\u001F\u007F]*$/;
const MEDIA_EXT_RE = /\.(?:png|jpe?g|webp|gif|mp4|webm)$/i;
const PNG_EXT_RE = /\.png$/i;
const CONTROL_CHAR_RE = /[\u0000-\u001F\u007F]/;
const HTTPS_URL_RE = /^https:\/\/[^\s\u0000-\u001F\u007F]+$/;
const LOCALE_TAG_RE = /^[a-z]{2,3}(?:-[A-Z][a-z]{3})?(?:-(?:[A-Z]{2}|[0-9]{3}))?$/;
const EXTERNAL_URL_RE = /^(?:[a-z][a-z0-9+.-]*:|\/\/)/i;
const SEMVER_PART_RE = /^(?:0|[1-9]\d*|x|X|\*)$/;
const SEMVER_PRERELEASE_RE = /^[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*$/;
const SEMVER_BUILD_RE = /^[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*$/;
const SEMVER_COMPARATOR_RE = /^(>=|<=|>|<|=|\^|~)?v?([^\s]+)$/;

const FORBIDDEN_PROTO_KEYS = new Set(["__proto__", "constructor", "prototype"]);

const ALLOWED_TOP_LEVEL_KEYS = new Set([
  "$schema",
  "id",
  "name",
  "version",
  "description",
  "license",
  "repository",
  "bundleVersion",
  "experimental",
  "icon",
  "requirements",
  "media",
  "translations",
  "permissions",
  "capabilities",
  "managerSummary",
  "managerActions",
  "wasm",
  "build",
]);

const ALLOWED_REQUIREMENT_KEYS = new Set(["paseo", "app", "hexu"]);
const ALLOWED_TRANSLATION_KEYS = new Set(["name", "description", "media"]);
const ALLOWED_ACTION_KEYS = new Set([
  "title",
  "description",
  "effect",
  "hidden",
  "rpc",
  "route",
  "input",
]);
const ALLOWED_WASM_KEYS = new Set(["abi", "ui", "server"]);
const ALLOWED_SUMMARY_KEYS = new Set(["id", "description"]);
const ALLOWED_REPO_KEYS = new Set(["type", "url", "directory"]);
const ALLOWED_EFFECTS = new Set(["read", "change"]);
const VALID_SCHEMA_TYPES = new Set([
  "string",
  "number",
  "integer",
  "boolean",
  "array",
  "object",
  "null",
]);

const SKIP_SCAN_DIRS = new Set([
  "node_modules",
  "target",
  "dist",
  "assets",
  "src",
  "server",
  "client",
  "shared",
  "tests",
  "native",
  "writer",
  "transport",
  "lib",
]);

function isPlainObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isNonEmptyTrimmedString(value) {
  return typeof value === "string" && value.trim().length > 0;
}

function isSafeRelativePath(value) {
  if (typeof value !== "string" || value.length === 0) return false;
  if (value !== value.trim()) return false;
  if (value.startsWith("/") || value.endsWith("/")) return false;
  if (/[\\:?#]/.test(value) || CONTROL_CHAR_RE.test(value)) return false;
  const parts = value.split("/");
  for (const part of parts) {
    if (part === "" || part === "." || part === "..") return false;
  }
  return true;
}

function isValidSemverVersionToken(token) {
  if (typeof token !== "string" || token.length === 0) return false;
  if (token === "*" || token === "x" || token === "X") return true;

  let core = token;
  const plusIdx = core.indexOf("+");
  if (plusIdx !== -1) {
    const build = core.slice(plusIdx + 1);
    if (!SEMVER_BUILD_RE.test(build)) return false;
    core = core.slice(0, plusIdx);
  }

  const dashIdx = core.indexOf("-");
  if (dashIdx !== -1) {
    const pre = core.slice(dashIdx + 1);
    if (!SEMVER_PRERELEASE_RE.test(pre)) return false;
    core = core.slice(0, dashIdx);
  }

  const parts = core.split(".");
  if (parts.length < 1 || parts.length > 3) return false;
  for (const part of parts) {
    if (!SEMVER_PART_RE.test(part)) return false;
  }
  return true;
}

export function isValidSemverRange(value) {
  if (!isNonEmptyTrimmedString(value) || CONTROL_CHAR_RE.test(value)) return false;
  const branches = value.split("||");
  for (const rawBranch of branches) {
    const branch = rawBranch.trim();
    if (branch.length === 0) return false;

    const tokens = branch.split(/\s+/);
    if (tokens.length === 3 && tokens[1] === "-") {
      if (
        !isValidSemverVersionToken(tokens[0].replace(/^v/, "")) ||
        !isValidSemverVersionToken(tokens[2].replace(/^v/, ""))
      ) {
        return false;
      }
      continue;
    }

    for (const token of tokens) {
      const match = SEMVER_COMPARATOR_RE.exec(token);
      if (!match) return false;
      if (!isValidSemverVersionToken(match[2])) return false;
    }
  }
  return true;
}

function isValidTranslationLocale(locale) {
  if (typeof locale !== "string" || FORBIDDEN_PROTO_KEYS.has(locale)) return false;
  if (!LOCALE_TAG_RE.test(locale)) return false;
  if (locale === "en" || locale.startsWith("en-")) return false;
  try {
    return Intl.getCanonicalLocales(locale)[0] === locale;
  } catch {
    return false;
  }
}

function canonicalizeJson(value) {
  if (Array.isArray(value)) {
    return value.map(canonicalizeJson);
  }
  if (isPlainObject(value)) {
    const sorted = {};
    for (const key of Object.keys(value).sort()) {
      sorted[key] = canonicalizeJson(value[key]);
    }
    return sorted;
  }
  return value;
}

function jsonDeepEqual(a, b) {
  return JSON.stringify(canonicalizeJson(a)) === JSON.stringify(canonicalizeJson(b));
}

function sha256Hex(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

function readRegularJson(filePath) {
  let info;
  try {
    info = lstatSync(filePath);
  } catch (err) {
    if (err && err.code === "ENOENT") return { exists: false };
    return { exists: true, error: `cannot stat file: ${err.message}` };
  }
  if (info.isSymbolicLink()) {
    return { exists: true, error: "manifest must not be a symbolic link" };
  }
  if (!info.isFile()) {
    return { exists: true, error: "manifest must be a regular file" };
  }
  if (info.size > MAX_MANIFEST_BYTES) {
    return {
      exists: true,
      error: `manifest exceeds ${MAX_MANIFEST_BYTES} bytes (${info.size} bytes)`,
    };
  }
  try {
    const text = readFileSync(filePath, "utf8");
    return { exists: true, data: JSON.parse(text) };
  } catch (err) {
    return { exists: true, error: `invalid JSON: ${err.message}` };
  }
}

function checkRelativeAssetFile(pluginDir, relPath, fieldLabel, maxBytes, errors) {
  let current = pluginDir;
  for (const part of relPath.split("/")) {
    current = join(current, part);
    let info;
    try {
      info = lstatSync(current);
    } catch (err) {
      errors.push(`${fieldLabel}: missing asset "${relPath}" (${err.code || err.message})`);
      return false;
    }
    if (info.isSymbolicLink()) {
      errors.push(`${fieldLabel}: asset path "${relPath}" traverses a symbolic link`);
      return false;
    }
  }
  let stat;
  try {
    stat = lstatSync(current);
  } catch (err) {
    errors.push(`${fieldLabel}: cannot inspect asset "${relPath}" (${err.message})`);
    return false;
  }
  if (!stat.isFile()) {
    errors.push(`${fieldLabel}: asset "${relPath}" is not a regular file`);
    return false;
  }
  if (stat.size === 0 || stat.size > maxBytes) {
    errors.push(
      `${fieldLabel}: asset "${relPath}" must be non-empty and at most ${maxBytes} bytes (got ${stat.size})`,
    );
    return false;
  }
  return true;
}

function validateMediaArray(media, fieldPrefix, pluginDir, checkAssets, errors, stats) {
  if (!Array.isArray(media)) {
    errors.push(`${fieldPrefix} must be an array`);
    return;
  }
  const seen = new Set();
  for (let idx = 0; idx < media.length; idx++) {
    const entry = media[idx];
    const fieldLabel = `${fieldPrefix}[${idx}]`;
    if (typeof entry !== "string" || entry.length === 0) {
      errors.push(`${fieldLabel}: must be a non-empty string`);
      continue;
    }
    if (seen.has(entry)) {
      errors.push(`${fieldLabel}: duplicate media entry "${entry}"`);
    }
    seen.add(entry);
    if (entry.startsWith("https://")) {
      if (!HTTPS_URL_RE.test(entry)) {
        errors.push(`${fieldLabel}: invalid HTTPS URL "${entry}"`);
      }
    } else if (!isSafeRelativePath(entry) || !MEDIA_EXT_RE.test(entry)) {
      errors.push(
        `${fieldLabel}: must be a safe relative media path (.png/.jpg/.jpeg/.webp/.gif/.mp4/.webm) or https:// URL`,
      );
    } else if (checkAssets && pluginDir) {
      const ok = checkRelativeAssetFile(pluginDir, entry, fieldLabel, MAX_MEDIA_BYTES, errors);
      if (ok && stats) stats.mediaFilesChecked++;
    }
  }
}

function validateInputSchema(schema, pathLabel, errors) {
  if (!isPlainObject(schema)) {
    errors.push(`${pathLabel}: must be a JSON Schema object`);
    return;
  }
  if (schema.type !== "object") {
    errors.push(`${pathLabel}.type: must be "object"`);
  }
  let propKeys = null;
  if (schema.properties !== undefined) {
    if (!isPlainObject(schema.properties)) {
      errors.push(`${pathLabel}.properties: must be an object`);
    } else {
      propKeys = new Set();
      for (const [propName, propSchema] of Object.entries(schema.properties)) {
        if (FORBIDDEN_PROTO_KEYS.has(propName)) {
          errors.push(`${pathLabel}.properties.${propName}: forbidden property name`);
          continue;
        }
        propKeys.add(propName);
        if (!isPlainObject(propSchema)) {
          errors.push(`${pathLabel}.properties.${propName}: must be a schema object`);
          continue;
        }
        if (propSchema.type !== undefined) {
          if (typeof propSchema.type === "string") {
            if (!VALID_SCHEMA_TYPES.has(propSchema.type)) {
              errors.push(
                `${pathLabel}.properties.${propName}.type: invalid JSON Schema type "${propSchema.type}"`,
              );
            }
          } else if (Array.isArray(propSchema.type)) {
            if (
              propSchema.type.length === 0 ||
              propSchema.type.some((t) => typeof t !== "string" || !VALID_SCHEMA_TYPES.has(t))
            ) {
              errors.push(`${pathLabel}.properties.${propName}.type: invalid union type array`);
            }
          } else {
            errors.push(`${pathLabel}.properties.${propName}.type: must be a string or array`);
          }
        }
        if (
          propSchema.minLength !== undefined &&
          (!Number.isInteger(propSchema.minLength) || propSchema.minLength < 0)
        ) {
          errors.push(
            `${pathLabel}.properties.${propName}.minLength: must be a non-negative integer`,
          );
        }
        if (
          propSchema.maxLength !== undefined &&
          (!Number.isInteger(propSchema.maxLength) || propSchema.maxLength < 0)
        ) {
          errors.push(
            `${pathLabel}.properties.${propName}.maxLength: must be a non-negative integer`,
          );
        }
        if (
          Number.isInteger(propSchema.minLength) &&
          Number.isInteger(propSchema.maxLength) &&
          propSchema.minLength > propSchema.maxLength
        ) {
          errors.push(`${pathLabel}.properties.${propName}: minLength exceeds maxLength`);
        }
        if (
          typeof propSchema.minimum === "number" &&
          typeof propSchema.maximum === "number" &&
          propSchema.minimum > propSchema.maximum
        ) {
          errors.push(`${pathLabel}.properties.${propName}: minimum exceeds maximum`);
        }
        if (propSchema.pattern !== undefined) {
          if (typeof propSchema.pattern !== "string") {
            errors.push(`${pathLabel}.properties.${propName}.pattern: must be a string`);
          } else {
            try {
              new RegExp(propSchema.pattern);
            } catch {
              errors.push(`${pathLabel}.properties.${propName}.pattern: invalid RegExp`);
            }
          }
        }
      }
    }
  }
  if (schema.required !== undefined) {
    if (!Array.isArray(schema.required)) {
      errors.push(`${pathLabel}.required: must be an array of strings`);
    } else {
      const seen = new Set();
      for (const reqKey of schema.required) {
        if (typeof reqKey !== "string" || reqKey.length === 0) {
          errors.push(`${pathLabel}.required: entries must be non-empty strings`);
          continue;
        }
        if (seen.has(reqKey)) {
          errors.push(`${pathLabel}.required: duplicate entry "${reqKey}"`);
        }
        seen.add(reqKey);
        if (propKeys !== null && !propKeys.has(reqKey)) {
          errors.push(`${pathLabel}.required: "${reqKey}" is not declared in properties`);
        }
      }
    }
  }
  if (
    schema.additionalProperties !== undefined &&
    typeof schema.additionalProperties !== "boolean" &&
    !isPlainObject(schema.additionalProperties)
  ) {
    errors.push(`${pathLabel}.additionalProperties: must be a boolean or object`);
  }
}

export function validateManifestObject(manifest, options = {}) {
  const { pluginDir = null, checkAssets = false, stats = null } = options;
  const errors = [];

  if (!isPlainObject(manifest)) {
    return ["manifest root must be a JSON object"];
  }

  for (const key of Object.keys(manifest)) {
    if (!ALLOWED_TOP_LEVEL_KEYS.has(key)) {
      errors.push(`unknown top-level field "${key}"`);
    }
  }

  if (manifest.$schema !== undefined && !isNonEmptyTrimmedString(manifest.$schema)) {
    errors.push("$schema must be a non-empty string");
  }

  // id (required)
  if (typeof manifest.id !== "string") {
    errors.push('missing required string field "id"');
  } else if (
    manifest.id.length === 0 ||
    Buffer.byteLength(manifest.id, "utf8") > MAX_PLUGIN_ID_BYTES ||
    !PLUGIN_ID_RE.test(manifest.id)
  ) {
    errors.push(
      `id "${manifest.id}" must match ^[a-z][a-z0-9-]*$ and be at most ${MAX_PLUGIN_ID_BYTES} bytes`,
    );
  } else if (manifest.id === "paseo") {
    errors.push('id "paseo" is reserved and cannot be used by plugins');
  }

  // name (required for umbrella ecosystem plugins)
  if (
    !isNonEmptyTrimmedString(manifest.name) ||
    CONTROL_CHAR_RE.test(manifest.name)
  ) {
    errors.push('missing or invalid required field "name" (must be non-empty without control chars)');
  }

  // description (required for umbrella ecosystem plugins)
  if (
    !isNonEmptyTrimmedString(manifest.description) ||
    CONTROL_CHAR_RE.test(manifest.description)
  ) {
    errors.push(
      'missing or invalid required field "description" (must be non-empty without control chars)',
    );
  }

  // version / license (optional)
  for (const key of ["version", "license"]) {
    if (manifest[key] !== undefined && !isNonEmptyTrimmedString(manifest[key])) {
      errors.push(`${key} must be a non-empty string`);
    }
  }

  // repository (optional)
  if (manifest.repository !== undefined) {
    if (typeof manifest.repository === "string") {
      if (!isNonEmptyTrimmedString(manifest.repository)) {
        errors.push("repository string must be non-empty");
      }
    } else if (isPlainObject(manifest.repository)) {
      for (const key of Object.keys(manifest.repository)) {
        if (!ALLOWED_REPO_KEYS.has(key)) {
          errors.push(`repository: unknown field "${key}"`);
        }
      }
      if (!isNonEmptyTrimmedString(manifest.repository.url)) {
        errors.push("repository.url must be a non-empty string");
      }
      if (
        manifest.repository.type !== undefined &&
        !isNonEmptyTrimmedString(manifest.repository.type)
      ) {
        errors.push("repository.type must be a non-empty string");
      }
      if (
        manifest.repository.directory !== undefined &&
        !isSafeRelativePath(manifest.repository.directory)
      ) {
        errors.push("repository.directory must be a safe relative path");
      }
    } else {
      errors.push("repository must be a non-empty string or object");
    }
  }

  // bundleVersion
  if (manifest.bundleVersion !== undefined) {
    if (!Number.isInteger(manifest.bundleVersion) || manifest.bundleVersion < 1) {
      errors.push("bundleVersion must be an integer >= 1");
    }
  }

  // experimental
  if (manifest.experimental !== undefined && typeof manifest.experimental !== "boolean") {
    errors.push("experimental must be a boolean");
  }

  // icon
  if (manifest.icon !== undefined) {
    if (!isSafeRelativePath(manifest.icon) || !PNG_EXT_RE.test(manifest.icon)) {
      errors.push("icon must be a safe package-relative .png path");
    } else if (checkAssets && pluginDir) {
      checkRelativeAssetFile(pluginDir, manifest.icon, "icon", MAX_MEDIA_BYTES, errors);
    }
  }

  // requirements (requirements.paseo is required and must be a valid semver range)
  if (!isPlainObject(manifest.requirements)) {
    errors.push('missing or invalid required object field "requirements"');
  } else {
    for (const [key, value] of Object.entries(manifest.requirements)) {
      if (!ALLOWED_REQUIREMENT_KEYS.has(key)) {
        errors.push(`requirements: unknown key "${key}"`);
      } else if (!isValidSemverRange(value)) {
        errors.push(`requirements.${key} must be a valid semver range (got ${JSON.stringify(value)})`);
      }
    }
    if (manifest.requirements.paseo === undefined) {
      errors.push('missing required field "requirements.paseo"');
    }
  }

  // media
  if (manifest.media !== undefined) {
    validateMediaArray(manifest.media, "media", pluginDir, checkAssets, errors, stats);
  }

  // translations
  if (manifest.translations !== undefined) {
    if (!isPlainObject(manifest.translations)) {
      errors.push(
        "translations must be an object mapping canonical locale tags to translation entries",
      );
    } else {
      for (const [locale, entry] of Object.entries(manifest.translations)) {
        const label = `translations["${locale}"]`;
        if (!isValidTranslationLocale(locale)) {
          errors.push(
            `${label}: locale key must be a canonical non-English BCP 47 language tag (for example, "zh-CN" or "fr")`,
          );
        }
        if (!isPlainObject(entry)) {
          errors.push(`${label}: must be an object`);
          continue;
        }
        const entryKeys = Object.keys(entry);
        if (entryKeys.length === 0) {
          errors.push(`${label}: must declare at least one of "name", "description", or "media"`);
          continue;
        }
        for (const key of entryKeys) {
          if (!ALLOWED_TRANSLATION_KEYS.has(key)) {
            errors.push(`${label}: unknown field "${key}"`);
          }
        }
        if (entry.name !== undefined) {
          if (!isNonEmptyTrimmedString(entry.name) || CONTROL_CHAR_RE.test(entry.name)) {
            errors.push(`${label}.name: must be a non-empty string without control characters`);
          }
        }
        if (entry.description !== undefined && !isNonEmptyTrimmedString(entry.description)) {
          errors.push(`${label}.description: must be a non-empty string`);
        }
        if (entry.media !== undefined) {
          validateMediaArray(
            entry.media,
            `${label}.media`,
            pluginDir,
            checkAssets,
            errors,
            stats,
          );
        }
      }
    }
  }

  // permissions & capabilities
  for (const field of ["permissions", "capabilities"]) {
    if (manifest[field] !== undefined) {
      if (!Array.isArray(manifest[field])) {
        errors.push(`${field} must be an array of scope strings`);
      } else {
        const seen = new Set();
        for (let idx = 0; idx < manifest[field].length; idx++) {
          const scope = manifest[field][idx];
          if (
            typeof scope !== "string" ||
            scope.length === 0 ||
            scope.length > 128 ||
            !PERMISSION_SCOPE_RE.test(scope)
          ) {
            errors.push(
              `${field}[${idx}]: invalid scope "${scope}" (must match ^[a-z][a-z0-9._:-]*$, wildcards forbidden)`,
            );
            continue;
          }
          if (seen.has(scope)) {
            errors.push(`${field}[${idx}]: duplicate scope "${scope}"`);
          }
          seen.add(scope);
        }
      }
    }
  }

  // managerSummary
  if (manifest.managerSummary !== undefined) {
    const summary = manifest.managerSummary;
    if (!isPlainObject(summary)) {
      errors.push("managerSummary must be an object");
    } else {
      for (const key of Object.keys(summary)) {
        if (!ALLOWED_SUMMARY_KEYS.has(key)) {
          errors.push(`managerSummary: unknown field "${key}"`);
        }
      }
      if (
        typeof summary.id !== "string" ||
        summary.id.length === 0 ||
        summary.id.length > 120 ||
        !PLUGIN_ID_RE.test(summary.id)
      ) {
        errors.push("managerSummary.id must match ^[a-z][a-z0-9-]*$ (max 120 chars)");
      } else if (typeof manifest.id === "string" && summary.id !== manifest.id) {
        errors.push(
          `managerSummary.id ("${summary.id}") must match manifest id ("${manifest.id}")`,
        );
      }
      if (
        !isNonEmptyTrimmedString(summary.description) ||
        CONTROL_CHAR_RE.test(summary.description) ||
        summary.description.length > 240
      ) {
        errors.push(
          "managerSummary.description must be a non-empty string without control chars (max 240 chars)",
        );
      }
    }
  }

  // managerActions
  if (manifest.managerActions !== undefined) {
    if (!isPlainObject(manifest.managerActions)) {
      errors.push("managerActions must be an object");
    } else {
      for (const [actionId, action] of Object.entries(manifest.managerActions)) {
        const label = `managerActions["${actionId}"]`;
        if (
          FORBIDDEN_PROTO_KEYS.has(actionId) ||
          actionId.length === 0 ||
          actionId.length > 96 ||
          !ACTION_NAME_RE.test(actionId) ||
          actionId.startsWith("hexu.")
        ) {
          errors.push(
            `${label}: invalid action ID (must match ^[a-z][a-zA-Z0-9_.-]*$, max 96 chars, not hexu.*)`,
          );
        }
        if (!isPlainObject(action)) {
          errors.push(`${label}: must be an object`);
          continue;
        }
        for (const key of Object.keys(action)) {
          if (!ALLOWED_ACTION_KEYS.has(key)) {
            errors.push(`${label}: unknown field "${key}"`);
          }
        }
        if (
          action.title !== undefined &&
          (!isNonEmptyTrimmedString(action.title) || CONTROL_CHAR_RE.test(action.title))
        ) {
          errors.push(`${label}.title: must be a non-empty string without control characters`);
        }
        if (action.description !== undefined && !isNonEmptyTrimmedString(action.description)) {
          errors.push(`${label}.description: must be a non-empty string`);
        }
        if (action.hidden !== undefined && typeof action.hidden !== "boolean") {
          errors.push(`${label}.hidden: must be a boolean`);
        }
        const isHidden = action.hidden === true;
        if (action.effect !== undefined) {
          if (typeof action.effect !== "string" || !ALLOWED_EFFECTS.has(action.effect)) {
            errors.push(`${label}.effect: must be "read" or "change"`);
          }
        } else if (!isHidden) {
          errors.push(`${label}.effect: visible action must declare explicit "read" or "change"`);
        }
        if (action.rpc !== undefined && typeof action.rpc !== "boolean") {
          errors.push(`${label}.rpc: must be a boolean`);
        }
        if (
          action.route !== undefined &&
          (typeof action.route !== "string" || !ROUTE_RE.test(action.route))
        ) {
          errors.push(
            `${label}.route: must match "<GET|POST|PUT|PATCH|DELETE> /<path>" without whitespace or control chars`,
          );
        }
        if (action.input !== undefined) {
          validateInputSchema(action.input, `${label}.input`, errors);
        }
        if (stats) {
          if (isHidden) stats.hiddenActions++;
          else stats.visibleActions++;
        }
      }
    }
  }

  // wasm
  if (manifest.wasm !== undefined) {
    if (!isPlainObject(manifest.wasm)) {
      errors.push("wasm must be an object");
    } else {
      for (const key of Object.keys(manifest.wasm)) {
        if (!ALLOWED_WASM_KEYS.has(key)) {
          errors.push(`wasm: unknown field "${key}"`);
        }
      }
      if (manifest.wasm.abi !== 1) {
        errors.push(`wasm.abi must equal 1 (got ${JSON.stringify(manifest.wasm.abi)})`);
      }
      const hasUi = manifest.wasm.ui !== undefined;
      const hasServer = manifest.wasm.server !== undefined;
      if (!hasUi && !hasServer) {
        errors.push('wasm must declare at least one role ("ui" or "server")');
      }
      for (const role of ["ui", "server"]) {
        if (manifest.wasm[role] !== undefined) {
          const modPath = manifest.wasm[role];
          if (!isSafeRelativePath(modPath) || !modPath.endsWith(".wasm")) {
            errors.push(`wasm.${role} must be a safe relative .wasm file path`);
          }
        }
      }
    }
  }

  // build
  if (manifest.build !== undefined) {
    if (!Array.isArray(manifest.build) || manifest.build.length === 0) {
      errors.push("build must be a non-empty array of command arrays");
    } else {
      for (let i = 0; i < manifest.build.length; i++) {
        const cmd = manifest.build[i];
        if (
          !Array.isArray(cmd) ||
          cmd.length === 0 ||
          cmd.some((arg) => !isNonEmptyTrimmedString(arg))
        ) {
          errors.push(`build[${i}] must be a non-empty array of non-empty strings`);
        }
      }
    }
  }

  // wasm + build mutual exclusion
  if (manifest.wasm !== undefined && manifest.build !== undefined) {
    errors.push("wasm and build cannot both be declared in the same manifest");
  }

  return errors;
}

function stripMarkdownCode(markdown) {
  let out = markdown.replace(/^([ \t]*)(`{3,}|~{3,}).*\r?\n[\s\S]*?^\1\2[ \t]*$/gm, "");
  out = out.replace(/(`+)[^`\r\n]*?\1/g, "");
  return out;
}

function headingId(heading) {
  return heading
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .replace(/ /g, "-");
}

function getMarkdownHeadings(filePath, headingCache) {
  let ids = headingCache.get(filePath);
  if (ids) return ids;
  const contents = stripMarkdownCode(readFileSync(filePath, "utf8"));
  const counts = new Map();
  ids = new Set();
  for (const match of contents.matchAll(/^#{1,6} +(.+?) *#*$/gm)) {
    const base = headingId(match[1]);
    const seen = counts.get(base) || 0;
    counts.set(base, seen + 1);
    ids.add(seen === 0 ? base : `${base}-${seen}`);
  }
  headingCache.set(filePath, ids);
  return ids;
}

export function validatePluginReadme(pluginDir, headingCache = new Map()) {
  const readmePath = join(pluginDir, README_FILENAME);
  const errors = [];
  let linksChecked = 0;

  let info;
  try {
    info = lstatSync(readmePath);
  } catch (err) {
    if (err && err.code === "ENOENT") {
      return { exists: false, linksChecked: 0, errors: [`missing required ${README_FILENAME}`] };
    }
    return {
      exists: false,
      linksChecked: 0,
      errors: [`cannot stat ${README_FILENAME}: ${err.message}`],
    };
  }

  if (info.isSymbolicLink()) {
    return { exists: true, linksChecked: 0, errors: [`${README_FILENAME} must not be a symlink`] };
  }
  if (!info.isFile()) {
    return {
      exists: true,
      linksChecked: 0,
      errors: [`${README_FILENAME} must be a regular file`],
    };
  }

  const raw = readFileSync(readmePath, "utf8");
  if (raw.trim().length === 0) {
    return {
      exists: true,
      linksChecked: 0,
      errors: [`${README_FILENAME} must not be empty`],
    };
  }

  const stripped = stripMarkdownCode(raw);
  const inlineMatches = [
    ...stripped.matchAll(
      /\]\(\s*(?:<([^>\r\n]+)>|([^\s)]+))(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?\s*\)/g,
    ),
  ];
  const refMatches = [
    ...stripped.matchAll(/^[ \t]{0,3}\[[^\]]+\]:[ \t]*(?:<([^>\r\n]+)>|([^\s]+))/gm),
  ];

  for (const match of [...inlineMatches, ...refMatches]) {
    const target = match[1] ?? match[2];
    if (!target || EXTERNAL_URL_RE.test(target)) continue;

    linksChecked++;
    const hashIdx = target.indexOf("#");
    const rawPath = hashIdx === -1 ? target : target.slice(0, hashIdx);
    const rawFragment = hashIdx === -1 ? "" : target.slice(hashIdx + 1);

    let decodedPath = "";
    let decodedFragment = "";
    try {
      decodedPath = rawPath ? decodeURIComponent(rawPath) : "";
      decodedFragment = rawFragment ? decodeURIComponent(rawFragment) : "";
    } catch {
      errors.push(`${README_FILENAME}: malformed URI encoding in link "${target}"`);
      continue;
    }

    const destination = decodedPath ? resolve(dirname(readmePath), decodedPath) : resolve(readmePath);
    if (!existsSync(destination)) {
      errors.push(`${README_FILENAME}: broken relative link "${target}" (missing path)`);
      continue;
    }

    if (decodedFragment && destination.endsWith(".md")) {
      let destStat;
      try {
        destStat = statSync(destination);
      } catch {
        destStat = null;
      }
      if (destStat && destStat.isFile()) {
        const ids = getMarkdownHeadings(destination, headingCache);
        if (!ids.has(decodedFragment)) {
          errors.push(
            `${README_FILENAME}: broken relative link "${target}" (missing heading "#${decodedFragment}")`,
          );
        }
      }
    }
  }

  return { exists: true, linksChecked, errors };
}

export function validatePluginDirectory(pluginDir, options = {}) {
  const { category = "plugin", rootDir = DEFAULT_HEXU_ROOT, headingCache = new Map() } = options;
  const currentPath = join(pluginDir, CURRENT_MANIFEST);
  const legacyPath = join(pluginDir, LEGACY_MANIFEST);
  const current = readRegularJson(currentPath);
  const legacy = readRegularJson(legacyPath);

  const manifestFiles = [];
  const errors = [];
  const stats = {
    mediaFilesChecked: 0,
    visibleActions: 0,
    hiddenActions: 0,
    readmeLinksChecked: 0,
  };

  if (!current.exists && !legacy.exists) {
    errors.push(`missing manifest (${LEGACY_MANIFEST} or ${CURRENT_MANIFEST})`);
  } else {
    if (current.exists) {
      manifestFiles.push(CURRENT_MANIFEST);
      if (current.error) errors.push(`${CURRENT_MANIFEST}: ${current.error}`);
    }
    if (legacy.exists) {
      manifestFiles.push(LEGACY_MANIFEST);
      if (legacy.error) errors.push(`${LEGACY_MANIFEST}: ${legacy.error}`);
    }
    if (current.exists && legacy.exists && !current.error && !legacy.error) {
      if (!jsonDeepEqual(current.data, legacy.data)) {
        errors.push(
          `conflicting dual manifests: ${CURRENT_MANIFEST} and ${LEGACY_MANIFEST} do not match`,
        );
      }
    }
  }

  const manifest = !current.error && current.exists ? current.data : legacy.data;
  if (manifest !== undefined) {
    errors.push(...validateManifestObject(manifest, { pluginDir, checkAssets: true, stats }));
  }

  const readmeResult = validatePluginReadme(pluginDir, headingCache);
  stats.readmeLinksChecked = readmeResult.linksChecked;
  errors.push(...readmeResult.errors);

  return {
    category,
    path: relative(rootDir, pluginDir) || ".",
    dir: pluginDir,
    id: isPlainObject(manifest) && typeof manifest.id === "string" ? manifest.id : null,
    manifestFiles,
    status: errors.length === 0 ? "passed" : "failed",
    stats,
    errors,
  };
}

function hasManifest(dir) {
  return (
    readRegularJson(join(dir, CURRENT_MANIFEST)).exists ||
    readRegularJson(join(dir, LEGACY_MANIFEST)).exists
  );
}

function findNestedManifestDirs(dir, depth, found) {
  if (hasManifest(dir)) {
    found.push(dir);
    return;
  }
  if (depth >= MAX_SUBDIR_DEPTH) return;

  const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
  );
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    if (entry.name.startsWith(".") || SKIP_SCAN_DIRS.has(entry.name)) continue;
    findNestedManifestDirs(join(dir, entry.name), depth + 1, found);
  }
}

export function discoverEcosystemPlugins(hexuRoot) {
  const roots = [
    { category: "first-party", dir: join(hexuRoot, "plugins") },
    { category: "example", dir: join(hexuRoot, "examples", "plugins") },
  ];

  const discovered = [];
  const skippedEmptyDirs = [];
  const discoveryErrors = [];

  for (const root of roots) {
    if (!existsSync(root.dir)) {
      discoveryErrors.push(`missing expected plugin root directory: ${relative(hexuRoot, root.dir)}`);
      continue;
    }

    const entries = readdirSync(root.dir, { withFileTypes: true }).sort((a, b) =>
      a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
    );
    for (const entry of entries) {
      if (!entry.isDirectory() || entry.name.startsWith(".")) continue;
      const childDir = join(root.dir, entry.name);
      const childEntries = readdirSync(childDir);
      if (childEntries.length === 0) {
        skippedEmptyDirs.push(relative(hexuRoot, childDir));
        continue;
      }

      const found = [];
      findNestedManifestDirs(childDir, 0, found);
      if (found.length === 0) {
        discovered.push({ category: root.category, dir: childDir });
      } else {
        for (const pluginDir of found) {
          discovered.push({ category: root.category, dir: pluginDir });
        }
      }
    }
  }

  return { discovered, skippedEmptyDirs, discoveryErrors };
}

function readRegularBytes(filePath) {
  let info;
  try {
    info = lstatSync(filePath);
  } catch (err) {
    if (err && err.code === "ENOENT") {
      return { ok: false, error: `missing file "${filePath}"` };
    }
    return { ok: false, error: `cannot stat "${filePath}": ${err.message}` };
  }
  if (info.isSymbolicLink()) {
    return { ok: false, error: `must not be a symbolic link ("${filePath}")` };
  }
  if (!info.isFile()) {
    return { ok: false, error: `must be a regular file ("${filePath}")` };
  }
  if (info.size === 0) {
    return { ok: false, error: `file must not be empty ("${filePath}")` };
  }
  const bytes = readFileSync(filePath);
  return { ok: true, bytes, sha256: sha256Hex(bytes) };
}

export function validateSkillParity(hexuRoot, options = {}) {
  const { skipSiblingSkills = false } = options;
  const parentRoot = resolve(hexuRoot, "..");

  const pairs = [
    {
      name: "hexu-plugin",
      leftRepo: hexuRoot,
      leftLabel: "hexu/skills/hexu-plugin/SKILL.md",
      leftPath: join(hexuRoot, "skills", "hexu-plugin", "SKILL.md"),
      rightRepo: join(parentRoot, "hexu-cli"),
      rightRepoLabel: "../hexu-cli",
      rightLabel: "../hexu-cli/skills/hexu-plugin/SKILL.md",
      rightPath: join(parentRoot, "hexu-cli", "skills", "hexu-plugin", "SKILL.md"),
    },
    {
      name: "hexu-ui-plugin",
      leftRepo: join(parentRoot, "hexu-ui"),
      leftRepoLabel: "../hexu-ui",
      leftLabel: "../hexu-ui/skills/hexu-ui-plugin/SKILL.md",
      leftPath: join(parentRoot, "hexu-ui", "skills", "hexu-ui-plugin", "SKILL.md"),
      rightRepo: join(parentRoot, "hexu-cli"),
      rightRepoLabel: "../hexu-cli",
      rightLabel: "../hexu-cli/ui-skills/hexu-ui-plugin/SKILL.md",
      rightPath: join(parentRoot, "hexu-cli", "ui-skills", "hexu-ui-plugin", "SKILL.md"),
    },
  ];

  const results = [];
  for (const pair of pairs) {
    if (skipSiblingSkills) {
      results.push({
        name: pair.name,
        left: pair.leftLabel,
        right: pair.rightLabel,
        status: "skipped",
        reason: "--skip-sibling-skills",
        errors: [],
      });
      continue;
    }

    const missingRepos = [];
    if (pair.leftRepoLabel && !existsSync(pair.leftRepo)) missingRepos.push(pair.leftRepoLabel);
    if (pair.rightRepoLabel && !existsSync(pair.rightRepo)) missingRepos.push(pair.rightRepoLabel);

    if (missingRepos.length > 0) {
      results.push({
        name: pair.name,
        left: pair.leftLabel,
        right: pair.rightLabel,
        status: "skipped",
        reason: `sibling repo not present: ${missingRepos.join(", ")}`,
        errors: [],
      });
      continue;
    }

    const leftRead = readRegularBytes(pair.leftPath);
    const rightRead = readRegularBytes(pair.rightPath);
    const errors = [];

    if (!leftRead.ok) errors.push(`${pair.leftLabel}: ${leftRead.error}`);
    if (!rightRead.ok) errors.push(`${pair.rightLabel}: ${rightRead.error}`);

    if (leftRead.ok && rightRead.ok && !leftRead.bytes.equals(rightRead.bytes)) {
      errors.push(
        `byte-for-byte mismatch between ${pair.leftLabel} (${leftRead.bytes.length} B, sha256:${leftRead.sha256.slice(0, 12)}) and ${pair.rightLabel} (${rightRead.bytes.length} B, sha256:${rightRead.sha256.slice(0, 12)})`,
      );
    }

    results.push({
      name: pair.name,
      left: pair.leftLabel,
      right: pair.rightLabel,
      status: errors.length === 0 ? "passed" : "failed",
      bytes: leftRead.ok ? leftRead.bytes.length : null,
      sha256: leftRead.ok && rightRead.ok && errors.length === 0 ? leftRead.sha256 : null,
      errors,
    });
  }

  return results;
}

export function runEcosystemCheck(options = {}) {
  const { hexuRoot = DEFAULT_HEXU_ROOT, skipSiblingSkills = false } = options;
  const headingCache = new Map();

  const { discovered, skippedEmptyDirs, discoveryErrors } = discoverEcosystemPlugins(hexuRoot);
  const plugins = [];
  const seenIds = new Map();

  for (const item of discovered) {
    const result = validatePluginDirectory(item.dir, {
      category: item.category,
      rootDir: hexuRoot,
      headingCache,
    });
    if (result.id) {
      const prev = seenIds.get(result.id);
      if (prev) {
        result.errors.push(`duplicate plugin id "${result.id}" (already declared in ${prev})`);
        result.status = "failed";
      } else {
        seenIds.set(result.id, result.path);
      }
    }
    plugins.push(result);
  }

  const skillParity = validateSkillParity(hexuRoot, { skipSiblingSkills });

  const firstPartyPlugins = plugins.filter((p) => p.category === "first-party");
  const examplePlugins = plugins.filter((p) => p.category === "example");
  const passedPlugins = plugins.filter((p) => p.status === "passed").length;
  const failedPlugins = plugins.filter((p) => p.status === "failed").length;

  const passedSkills = skillParity.filter((s) => s.status === "passed").length;
  const skippedSkills = skillParity.filter((s) => s.status === "skipped").length;
  const failedSkills = skillParity.filter((s) => s.status === "failed").length;

  const totalMediaFiles = plugins.reduce((sum, p) => sum + p.stats.mediaFilesChecked, 0);
  const totalReadmeLinks = plugins.reduce((sum, p) => sum + p.stats.readmeLinksChecked, 0);

  const ok = discoveryErrors.length === 0 && failedPlugins === 0 && failedSkills === 0;

  return {
    ok,
    summary: {
      pluginsTotal: plugins.length,
      pluginsPassed: passedPlugins,
      pluginsFailed: failedPlugins,
      firstPartyCount: firstPartyPlugins.length,
      exampleCount: examplePlugins.length,
      skippedEmptyDirsCount: skippedEmptyDirs.length,
      mediaFilesChecked: totalMediaFiles,
      readmeLinksChecked: totalReadmeLinks,
      skillsTotal: skillParity.length,
      skillsPassed: passedSkills,
      skillsSkipped: skippedSkills,
      skillsFailed: failedSkills,
      discoveryErrorsCount: discoveryErrors.length,
    },
    skippedEmptyDirs,
    discoveryErrors,
    plugins: plugins.map((p) => ({
      category: p.category,
      path: p.path,
      id: p.id,
      manifestFiles: p.manifestFiles,
      status: p.status,
      stats: p.stats,
      errors: p.errors,
    })),
    skillParity,
  };
}

function runSelfTest() {
  const results = [];
  function testCase(name, fn) {
    try {
      const outcome = fn();
      if (outcome.ok) {
        results.push({ name, status: "passed" });
      } else {
        results.push({ name, status: "failed", detail: outcome.detail });
      }
    } catch (err) {
      results.push({
        name,
        status: "failed",
        detail: err instanceof Error ? err.message : String(err),
      });
    }
  }

  function expectManifest(name, manifest, expectValid) {
    testCase(name, () => {
      const errors = validateManifestObject(manifest);
      const valid = errors.length === 0;
      if (valid === expectValid) return { ok: true };
      return {
        ok: false,
        detail: `expected ${expectValid ? "valid" : "invalid"}, got errors=${JSON.stringify(errors)}`,
      };
    });
  }

  // 1. Manifest positive & negative cases
  expectManifest(
    "valid minimal manifest",
    {
      id: "sample-plugin",
      name: "Sample Plugin",
      description: "A concise description.",
      requirements: { paseo: ">=0.23.0" },
    },
    true,
  );

  expectManifest(
    "valid full manifest with visible & hidden managerActions and managerSummary",
    {
      id: "full-sample",
      name: "Full Sample",
      description: "Demonstrates all validated fields.",
      requirements: { paseo: ">=0.23.0 <2.0.0", app: "^0.23.0" },
      media: ["https://example.com/demo.png"],
      managerSummary: {
        id: "full-sample",
        description: "Summary of sample state.",
      },
      managerActions: {
        "sample.read": {
          rpc: true,
          title: "Read state",
          description: "Read current state.",
          effect: "read",
          input: { type: "object", properties: {}, additionalProperties: false },
        },
        "sample.write": {
          rpc: true,
          title: "Update state",
          description: "Mutate current state.",
          effect: "change",
          input: {
            type: "object",
            properties: { value: { type: "string", minLength: 1 } },
            required: ["value"],
            additionalProperties: false,
          },
        },
        "sample.internal": { hidden: true },
        "sample.secret": { hidden: true, effect: "change" },
      },
    },
    true,
  );

  expectManifest(
    "rejects reserved paseo id",
    {
      id: "paseo",
      name: "Reserved",
      description: "Should fail.",
      requirements: { paseo: ">=0.23.0" },
    },
    false,
  );

  expectManifest(
    "rejects invalid id characters",
    {
      id: "Bad_ID",
      name: "Bad",
      description: "Should fail.",
      requirements: { paseo: ">=0.23.0" },
    },
    false,
  );

  expectManifest(
    "rejects id exceeding 128 bytes",
    {
      id: "a".repeat(129),
      name: "Too Long",
      description: "Should fail.",
      requirements: { paseo: ">=0.23.0" },
    },
    false,
  );

  expectManifest(
    "rejects missing name and blank description",
    {
      id: "missing-meta",
      name: "   ",
      description: "",
      requirements: { paseo: ">=0.23.0" },
    },
    false,
  );

  expectManifest(
    "rejects missing requirements.paseo",
    {
      id: "missing-req",
      name: "Missing Req",
      description: "No requirements.",
    },
    false,
  );

  expectManifest(
    "rejects invalid requirements.paseo semver range",
    {
      id: "bad-req",
      name: "Bad Req",
      description: "Invalid semver.",
      requirements: { paseo: ">=not-a-semver" },
    },
    false,
  );

  expectManifest(
    "rejects visible managerActions entry missing effect",
    {
      id: "missing-effect",
      name: "Missing Effect",
      description: "Visible action without effect.",
      requirements: { paseo: ">=0.23.0" },
      managerActions: {
        "demo.run": { description: "Runs demo." },
      },
    },
    false,
  );

  expectManifest(
    "rejects visible managerActions entry with invalid effect",
    {
      id: "bad-visible-effect",
      name: "Bad Effect",
      description: "Invalid effect value.",
      requirements: { paseo: ">=0.23.0" },
      managerActions: {
        "demo.run": { description: "Runs demo.", effect: "write" },
      },
    },
    false,
  );

  expectManifest(
    "rejects hidden managerActions entry with invalid effect",
    {
      id: "bad-hidden-effect",
      name: "Bad Hidden Effect",
      description: "Invalid effect on hidden action.",
      requirements: { paseo: ">=0.23.0" },
      managerActions: {
        "demo.secret": { hidden: true, effect: "mutate" },
      },
    },
    false,
  );

  expectManifest(
    "rejects mismatched managerSummary.id",
    {
      id: "alpha-plugin",
      name: "Alpha",
      description: "Mismatch test.",
      requirements: { paseo: ">=0.23.0" },
      managerSummary: { id: "beta-plugin", description: "Wrong id." },
    },
    false,
  );

  expectManifest(
    "rejects invalid media extension and path traversal",
    {
      id: "bad-media",
      name: "Bad Media",
      description: "Media check.",
      requirements: { paseo: ">=0.23.0" },
      media: ["assets/logo.svg", "../escape.png"],
    },
    false,
  );

  expectManifest(
    "rejects wasm combined with build",
    {
      id: "wasm-build",
      name: "Wasm Build",
      description: "Mutually exclusive.",
      requirements: { paseo: ">=0.23.0" },
      wasm: { abi: 1, server: "server.wasm" },
      build: [["cargo", "build"]],
    },
    false,
  );

  // 2. Filesystem tests in isolated temp directory (never mutates repo)
  const tmpRoot = mkdtempSync(join(tmpdir(), "hexu-plugin-ecosystem-test-"));
  try {
    // 2a. Dual manifest identical vs conflicting
    const dualOkDir = join(tmpRoot, "dual-ok");
    mkdirSync(join(dualOkDir, "assets"), { recursive: true });
    writeFileSync(join(dualOkDir, "assets", "shot.png"), Buffer.from([137, 80, 78, 71, 13, 10]));
    writeFileSync(
      join(dualOkDir, "README.md"),
      "# Dual OK\n\n![Shot](assets/shot.png)\n\nSee [section](#details) and `ignored [bad](nope.md)`.\n\n```md\n[also ignored](missing.md)\n```\n\n## Details\n\nExternal [link](https://example.com).\n",
    );
    writeFileSync(
      join(dualOkDir, LEGACY_MANIFEST),
      JSON.stringify(
        {
          id: "dual-ok",
          name: "Dual OK",
          description: "Matching dual manifests.",
          requirements: { paseo: ">=0.23.0" },
          media: ["assets/shot.png"],
        },
        null,
        2,
      ),
    );
    // Same semantics, reordered keys -> must pass
    writeFileSync(
      join(dualOkDir, CURRENT_MANIFEST),
      JSON.stringify({
        media: ["assets/shot.png"],
        requirements: { paseo: ">=0.23.0" },
        description: "Matching dual manifests.",
        name: "Dual OK",
        id: "dual-ok",
      }),
    );

    testCase("accepts identical dual manifests, non-empty media, and valid README links", () => {
      const res = validatePluginDirectory(dualOkDir, { rootDir: tmpRoot });
      return res.status === "passed"
        ? { ok: true }
        : { ok: false, detail: `unexpected errors: ${JSON.stringify(res.errors)}` };
    });

    const dualConflictDir = join(tmpRoot, "dual-conflict");
    mkdirSync(dualConflictDir, { recursive: true });
    writeFileSync(join(dualConflictDir, "README.md"), "# Conflict\n");
    writeFileSync(
      join(dualConflictDir, LEGACY_MANIFEST),
      JSON.stringify({
        id: "dual-conflict",
        name: "One",
        description: "First.",
        requirements: { paseo: ">=0.23.0" },
      }),
    );
    writeFileSync(
      join(dualConflictDir, CURRENT_MANIFEST),
      JSON.stringify({
        id: "dual-conflict",
        name: "Two",
        description: "Different.",
        requirements: { paseo: ">=0.23.0" },
      }),
    );

    testCase("rejects conflicting dual manifests (fail-closed)", () => {
      const res = validatePluginDirectory(dualConflictDir, { rootDir: tmpRoot });
      const hasConflict = res.errors.some((e) => e.includes("conflicting dual manifests"));
      return res.status === "failed" && hasConflict
        ? { ok: true }
        : { ok: false, detail: `expected conflict error, got ${JSON.stringify(res.errors)}` };
    });

    // 2b. Missing, empty, and symlinked media assets
    const badMediaDir = join(tmpRoot, "bad-media-fs");
    mkdirSync(join(badMediaDir, "assets"), { recursive: true });
    writeFileSync(join(badMediaDir, "README.md"), "# Bad Media\n");
    writeFileSync(join(badMediaDir, "assets", "empty.png"), "");
    writeFileSync(join(badMediaDir, "assets", "real.png"), "data");
    symlinkSync("real.png", join(badMediaDir, "assets", "linked.png"));
    writeFileSync(
      join(badMediaDir, LEGACY_MANIFEST),
      JSON.stringify({
        id: "bad-media-fs",
        name: "Bad Media FS",
        description: "Tests broken disk media.",
        requirements: { paseo: ">=0.23.0" },
        media: ["assets/missing.png", "assets/empty.png", "assets/linked.png"],
      }),
    );

    testCase("rejects missing, empty, and symlinked media files on disk", () => {
      const res = validatePluginDirectory(badMediaDir, { rootDir: tmpRoot });
      const hasMissing = res.errors.some((e) => e.includes("missing asset"));
      const hasEmpty = res.errors.some((e) => e.includes("must be non-empty"));
      const hasSymlink = res.errors.some((e) => e.includes("symbolic link"));
      return res.status === "failed" && hasMissing && hasEmpty && hasSymlink
        ? { ok: true }
        : { ok: false, detail: `expected 3 media errors, got ${JSON.stringify(res.errors)}` };
    });

    // 2c. Broken README link and broken heading fragment
    const badReadmeDir = join(tmpRoot, "bad-readme");
    mkdirSync(badReadmeDir, { recursive: true });
    writeFileSync(
      join(badReadmeDir, LEGACY_MANIFEST),
      JSON.stringify({
        id: "bad-readme",
        name: "Bad README",
        description: "Broken links.",
        requirements: { paseo: ">=0.23.0" },
      }),
    );
    writeFileSync(
      join(badReadmeDir, "README.md"),
      "# Title\n\nBroken [file](does-not-exist.md) and [anchor](#missing-section).\n",
    );

    testCase("rejects broken relative markdown links and missing heading anchors", () => {
      const res = validatePluginDirectory(badReadmeDir, { rootDir: tmpRoot });
      const hasMissingPath = res.errors.some((e) => e.includes("missing path"));
      const hasMissingHeading = res.errors.some((e) => e.includes("missing heading"));
      return res.status === "failed" && hasMissingPath && hasMissingHeading
        ? { ok: true }
        : { ok: false, detail: `expected broken link errors, got ${JSON.stringify(res.errors)}` };
    });

    // 2d. Missing README
    const noReadmeDir = join(tmpRoot, "no-readme");
    mkdirSync(noReadmeDir, { recursive: true });
    writeFileSync(
      join(noReadmeDir, LEGACY_MANIFEST),
      JSON.stringify({
        id: "no-readme",
        name: "No README",
        description: "Missing README.",
        requirements: { paseo: ">=0.23.0" },
      }),
    );

    testCase("rejects plugin directory missing README.md", () => {
      const res = validatePluginDirectory(noReadmeDir, { rootDir: tmpRoot });
      const hasMissing = res.errors.some((e) => e.includes("missing required README.md"));
      return res.status === "failed" && hasMissing
        ? { ok: true }
        : { ok: false, detail: `expected missing README error, got ${JSON.stringify(res.errors)}` };
    });

    // 2e. Ecosystem discovery + duplicate ID + empty submodule dir + skill parity
    const fakeWorkspace = join(tmpRoot, "workspace");
    const fakeHexu = join(fakeWorkspace, "hexu");
    const fakeCli = join(fakeWorkspace, "hexu-cli");
    const fakeUi = join(fakeWorkspace, "hexu-ui");

    mkdirSync(join(fakeHexu, "plugins", "uninit-submodule"), { recursive: true });
    mkdirSync(join(fakeHexu, "plugins", "alpha"), { recursive: true });
    mkdirSync(join(fakeHexu, "examples", "plugins", "starter", "hexu-plugin"), {
      recursive: true,
    });
    mkdirSync(join(fakeHexu, "skills", "hexu-plugin"), { recursive: true });
    mkdirSync(join(fakeCli, "skills", "hexu-plugin"), { recursive: true });
    mkdirSync(join(fakeCli, "ui-skills", "hexu-ui-plugin"), { recursive: true });
    mkdirSync(join(fakeUi, "skills", "hexu-ui-plugin"), { recursive: true });

    writeFileSync(
      join(fakeHexu, "plugins", "alpha", LEGACY_MANIFEST),
      JSON.stringify({
        id: "alpha",
        name: "Alpha",
        description: "First-party plugin.",
        requirements: { paseo: ">=0.23.0" },
      }),
    );
    writeFileSync(join(fakeHexu, "plugins", "alpha", "README.md"), "# Alpha\n");

    writeFileSync(
      join(fakeHexu, "examples", "plugins", "starter", "hexu-plugin", LEGACY_MANIFEST),
      JSON.stringify({
        id: "starter",
        name: "Starter",
        description: "Nested starter example.",
        requirements: { paseo: ">=0.22.4" },
      }),
    );
    writeFileSync(
      join(fakeHexu, "examples", "plugins", "starter", "hexu-plugin", "README.md"),
      "# Starter\n",
    );

    writeFileSync(join(fakeHexu, "skills", "hexu-plugin", "SKILL.md"), "skill-a\n");
    writeFileSync(join(fakeCli, "skills", "hexu-plugin", "SKILL.md"), "skill-a\n");
    writeFileSync(join(fakeUi, "skills", "hexu-ui-plugin", "SKILL.md"), "skill-ui\n");
    writeFileSync(join(fakeCli, "ui-skills", "hexu-ui-plugin", "SKILL.md"), "skill-ui\n");

    testCase("passes synthetic umbrella workspace with nested starter, empty submodule, and matching skills", () => {
      const report = runEcosystemCheck({ hexuRoot: fakeHexu });
      return report.ok &&
        report.summary.pluginsPassed === 2 &&
        report.summary.skippedEmptyDirsCount === 1 &&
        report.summary.skillsPassed === 2
        ? { ok: true }
        : { ok: false, detail: `unexpected report: ${JSON.stringify(report)}` };
    });

    // Introduce 1-byte skill drift
    writeFileSync(join(fakeCli, "ui-skills", "hexu-ui-plugin", "SKILL.md"), "skill-ui!\n");

    testCase("rejects 1-byte drift in sibling SKILL.md parity", () => {
      const report = runEcosystemCheck({ hexuRoot: fakeHexu });
      return !report.ok && report.summary.skillsFailed === 1
        ? { ok: true }
        : { ok: false, detail: `expected 1 skill failure, got ${JSON.stringify(report.skillParity)}` };
    });

    testCase("skips sibling skill parity when --skip-sibling-skills is enabled", () => {
      const report = runEcosystemCheck({ hexuRoot: fakeHexu, skipSiblingSkills: true });
      return report.ok && report.summary.skillsSkipped === 2
        ? { ok: true }
        : { ok: false, detail: `expected 2 skipped skills, got ${JSON.stringify(report.skillParity)}` };
    });

    // Introduce duplicate plugin ID
    mkdirSync(join(fakeHexu, "examples", "plugins", "dup-alpha"), { recursive: true });
    writeFileSync(
      join(fakeHexu, "examples", "plugins", "dup-alpha", LEGACY_MANIFEST),
      JSON.stringify({
        id: "alpha",
        name: "Duplicate Alpha",
        description: "Duplicate ID.",
        requirements: { paseo: ">=0.23.0" },
      }),
    );
    writeFileSync(join(fakeHexu, "examples", "plugins", "dup-alpha", "README.md"), "# Dup\n");

    testCase("rejects duplicate plugin IDs across the ecosystem", () => {
      const report = runEcosystemCheck({ hexuRoot: fakeHexu, skipSiblingSkills: true });
      const hasDup = report.plugins.some((p) =>
        p.errors.some((e) => e.includes('duplicate plugin id "alpha"')),
      );
      return !report.ok && hasDup
        ? { ok: true }
        : { ok: false, detail: `expected duplicate id error, got ${JSON.stringify(report.plugins)}` };
    });
  } finally {
    rmSync(tmpRoot, { recursive: true, force: true });
  }

  const passed = results.filter((r) => r.status === "passed").length;
  const failed = results.filter((r) => r.status === "failed").length;
  return {
    ok: failed === 0,
    total: results.length,
    passed,
    failed,
    cases: results,
  };
}

function printHelp() {
  console.log(`Usage: node scripts/check-plugin-ecosystem.mjs [options]

Validate all first-party (plugins/*) and example (examples/plugins/*) plugins,
README relative markdown links, media assets, and sibling SKILL.md byte parity.

Options:
  --json                 Output machine-readable JSON report to stdout
  --self-test            Run built-in positive & negative unit tests (no repo mutation)
  --skip-sibling-skills  Skip sibling repo SKILL.md byte-for-byte parity checks
  -h, --help             Show this help message`);
}

function parseArgs(argv) {
  const opts = {
    json: false,
    selfTest: false,
    skipSiblingSkills: false,
    help: false,
    unknown: [],
  };
  for (const arg of argv) {
    if (arg === "--json") opts.json = true;
    else if (arg === "--self-test") opts.selfTest = true;
    else if (arg === "--skip-sibling-skills") opts.skipSiblingSkills = true;
    else if (arg === "-h" || arg === "--help") opts.help = true;
    else opts.unknown.push(arg);
  }
  return opts;
}

function main(argv) {
  const opts = parseArgs(argv);

  if (opts.help) {
    printHelp();
    return;
  }

  if (opts.unknown.length > 0) {
    const message = `Unknown argument(s): ${opts.unknown.join(", ")}. Run with --help for usage.`;
    if (opts.json) {
      console.log(JSON.stringify({ ok: false, error: message }, null, 2));
    } else {
      console.error(message);
    }
    process.exitCode = 2;
    return;
  }

  if (opts.selfTest) {
    const selfTestReport = runSelfTest();
    if (opts.json) {
      console.log(JSON.stringify(selfTestReport, null, 2));
    } else {
      for (const tc of selfTestReport.cases) {
        if (tc.status === "failed") {
          console.error(`FAIL [self-test] ${tc.name}: ${tc.detail}`);
        }
      }
      if (selfTestReport.ok) {
        console.log(
          `Self-test passed (${selfTestReport.passed}/${selfTestReport.total} cases).`,
        );
      } else {
        console.error(
          `Self-test failed (${selfTestReport.passed}/${selfTestReport.total} passed, ${selfTestReport.failed} failed).`,
        );
      }
    }
    if (!selfTestReport.ok) process.exitCode = 1;
    return;
  }

  const report = runEcosystemCheck({
    hexuRoot: DEFAULT_HEXU_ROOT,
    skipSiblingSkills: opts.skipSiblingSkills,
  });

  if (opts.json) {
    console.log(JSON.stringify(report, null, 2));
    if (!report.ok) process.exitCode = 1;
    return;
  }

  for (const err of report.discoveryErrors) {
    console.error(`FAIL [discovery] ${err}`);
  }

  for (const plugin of report.plugins) {
    if (plugin.status === "failed") {
      const manifests =
        plugin.manifestFiles.length > 0 ? ` (${plugin.manifestFiles.join(", ")})` : "";
      console.error(`FAIL [plugin] ${plugin.path}${manifests}:`);
      for (const err of plugin.errors) {
        console.error(`  - ${err}`);
      }
    }
  }

  for (const skill of report.skillParity) {
    if (skill.status === "failed") {
      console.error(`FAIL [skill-parity] ${skill.name}:`);
      for (const err of skill.errors) {
        console.error(`  - ${err}`);
      }
    }
  }

  const s = report.summary;
  const skillSummary =
    s.skillsSkipped > 0
      ? `${s.skillsPassed}/${s.skillsTotal} skill parity checks (${s.skillsSkipped} skipped)`
      : `${s.skillsPassed}/${s.skillsTotal} skill parity checks`;

  if (!report.ok) {
    console.error(
      `Ecosystem validation failed: ${s.pluginsPassed}/${s.pluginsTotal} plugins passed (${s.pluginsFailed} failed), ${skillSummary} (${s.skillsFailed} failed).`,
    );
    process.exitCode = 1;
    return;
  }

  console.log(
    `Verified ${s.pluginsPassed}/${s.pluginsTotal} plugins (${s.firstPartyCount} first-party, ${s.exampleCount} examples; ${s.mediaFilesChecked} media assets, ${s.readmeLinksChecked} README links) + ${skillSummary}: 0 errors.`,
  );
}

const isCli =
  process.argv[1] !== undefined &&
  resolve(process.argv[1]) === resolve(SCRIPT_PATH);

if (isCli) {
  main(process.argv.slice(2));
}
