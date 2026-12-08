import type { NewField } from "$lib/api";

/** A field as it is edited in CollectionEditor, before it is sent to the server. */
export type DraftField = {
  key: string;
  id: string;
  name: string;
  type: string;
  required: boolean;
  unique: boolean;
  indexed: boolean;
  presentable: boolean;
  hidden: boolean;
  /** text/editor: render as a textarea. Stored only. */
  multiline: boolean;
  /** text/editor: `options.min` / `options.max`, empty = unset. */
  min: string;
  max: string;
  /** text/editor: `options.pattern`. */
  pattern: string;
  /** text/editor: `options.autogeneratePattern`. */
  autogenerate: string;
  /** every type: `options.help`, shown to whoever renders the field. */
  help: string;
  /** select: `options.values`. */
  values: string[];
  /** select: an array column (`options.maxSelect` > 1). */
  multiselect: "single" | "multi";
  maxSelect: string;
  /** json: `options.maxSize` in bytes; file: the upload limit. */
  maxSize: string;
  /** file: `options.mimeTypes`, comma separated (`image/*` matches a whole kind). */
  mimeTypes: string;
  /** relation: `options.collectionName`, the collection this points at. */
  collection: string;
  /** relation: `options.displayField`, the column that names a related record. */
  displayField: string;
  /** number: `options.onlyInt`. */
  onlyInt: boolean;
  /** email/url: `options.exceptDomains` / `options.onlyDomains`, comma separated. */
  exceptDomains: string;
  onlyDomains: string;
  /** the settings panel is open for this row. */
  open: boolean;
};

type Options = {
  values?: string[];
  maxSelect?: number;
  onlyInt?: boolean;
  min?: number;
  max?: number;
  maxSize?: number;
  pattern?: string;
  autogeneratePattern?: string;
  multiline?: boolean;
  help?: string;
  indexed?: boolean;
  presentable?: boolean;
  exceptDomains?: string[];
  onlyDomains?: string[];
  mimeTypes?: string[];
  collectionName?: string;
  displayField?: string;
};

const text = (value: unknown) => (value == null ? "" : String(value));
const list = (value: unknown) => (Array.isArray(value) ? (value as string[]) : []);
const joined = (value: unknown) => list(value).join(", ");

export function draftField(field: NewField, key: string): DraftField {
  const options = (field.options ?? {}) as Options;
  return {
    key,
    id: field.id,
    name: field.name,
    type: field.type,
    required: field.required,
    unique: field.unique,
    indexed: options.indexed === true,
    presentable: options.presentable === true,
    hidden: field.hidden,
    multiline: options.multiline === true,
    min: text(options.min),
    max: text(options.max),
    pattern: text(options.pattern),
    autogenerate: text(options.autogeneratePattern),
    help: text(options.help),
    values: list(options.values),
    multiselect: (options.maxSelect ?? 1) > 1 ? "multi" : "single",
    maxSelect: text(options.maxSelect),
    maxSize: text(options.maxSize),
    mimeTypes: joined(options.mimeTypes),
    collection: text(options.collectionName),
    displayField: text(options.displayField),
    onlyInt: options.onlyInt === true,
    exceptDomains: joined(options.exceptDomains),
    onlyDomains: joined(options.onlyDomains),
    open: false,
  };
}

const words = (value: string) =>
  value
    .split(",")
    .map((entry) => entry.trim().toLowerCase())
    .filter(Boolean);

const size = (value: string) => (value === "" ? undefined : Number(value));

/** The `options` object the server stores; it ignores unknown keys. */
export function fieldOptions(field: DraftField): Record<string, unknown> {
  const options: Record<string, unknown> = {};
  if (field.help) options.help = field.help;
  if (field.indexed) options.indexed = true;
  if (field.presentable) options.presentable = true;

  if (field.type === "text" || field.type === "editor") {
    if (field.multiline) options.multiline = true;
    const min = size(field.min);
    const max = size(field.max);
    if (min !== undefined) options.min = min;
    if (max !== undefined) options.max = max;
    if (field.pattern) options.pattern = field.pattern;
    if (field.autogenerate) options.autogeneratePattern = field.autogenerate;
  } else if (field.type === "number") {
    const min = size(field.min);
    const max = size(field.max);
    if (min !== undefined) options.min = min;
    if (max !== undefined) options.max = max;
    if (field.onlyInt) options.onlyInt = true;
  } else if (field.type === "email" || field.type === "url") {
    const except = words(field.exceptDomains);
    const only = words(field.onlyDomains);
    if (except.length) options.exceptDomains = except;
    if (only.length) options.onlyDomains = only;
  } else if (field.type === "select") {
    const values = field.values.map((value) => value.trim()).filter(Boolean);
    if (values.length) options.values = values;
    if (field.multiselect === "multi") options.maxSelect = size(field.maxSelect) ?? 999;
  } else if (field.type === "relation") {
    if (field.collection) options.collectionName = field.collection;
    if (field.displayField) options.displayField = field.displayField;
    if (field.multiselect === "multi") options.maxSelect = size(field.maxSelect) ?? 999;
  } else if (field.type === "file") {
    const max = size(field.maxSize);
    if (max !== undefined) options.maxSize = max;
    const types = words(field.mimeTypes);
    if (types.length) options.mimeTypes = types;
    if (field.multiselect === "multi") options.maxSelect = size(field.maxSelect) ?? 999;
  } else if (field.type === "json") {
    const max = size(field.maxSize);
    if (max !== undefined) options.maxSize = max;
  }
  return options;
}
