export type PayloadKind = "json" | "sql";

export interface JsonStats {
  nodeCount: number;
  maxDepth: number;
  keyCount: number;
}

export interface MyBatisParam {
  index: number;
  rawValue: string;
  typeName: string;
  sqlLiteral: string;
}

export interface ExtractedPayload {
  id: string;
  kind: PayloadKind;
  label: string;
  rawFragment: string;
  charCount: number;
  // JSON-specific
  parsedValue?: unknown;
  isValid?: boolean;
  isRepaired?: boolean;
  isUnescaped?: boolean;
  parseError?: string;
  jsonStats?: JsonStats;
  // SQL-specific
  rawSql?: string;
  boundSql?: string;
  params?: MyBatisParam[];
  unmatchedParamWarning?: string;
  isReadOnly?: boolean;
  sqlOperation?: string;
}

export type HighlightTokenType =
  | "key"
  | "string"
  | "number"
  | "boolean"
  | "null"
  | "punct"
  | "keyword"
  | "function"
  | "param"
  | "comment"
  | "operator"
  | "plain";

export interface HighlightToken {
  type: HighlightTokenType;
  text: string;
}

export interface HighlightLine {
  lineNumber: number;
  tokens: HighlightToken[];
}

export type JsonSearchScope = "all" | "key" | "value";
export type JsonValueType =
  | "object"
  | "array"
  | "string"
  | "number"
  | "boolean"
  | "null";

export interface FlatJsonRow {
  rowKey: string;
  kind: "node" | "close" | "loadMore";
  path: string;
  depth: number;
  keyName: string | null;
  arrayIndex: number | null;
  valueType: JsonValueType;
  primitiveValue?: string | number | boolean | null;
  rawNodeValue?: unknown;
  childCount: number;
  isExpandable: boolean;
  isExpanded: boolean;
  isNestedJsonString: boolean;
  isNestedExpanded: boolean;
  isNestedRoot?: boolean;
  closingToken?: "}" | "]";
  hasTrailingComma?: boolean;
  matchKey?: boolean;
  matchValue?: boolean;
  // loadMore specific
  containerPath?: string;
  remainingCount?: number;
  shownCount?: number;
  totalCount?: number;
}

export interface FlattenJsonTreeOptions {
  expandedPaths: Set<string>;
  nestedExpandedPaths: Set<string>;
  searchQuery: string;
  searchScope: JsonSearchScope;
  filterOnlyMatches: boolean;
  containerLimits?: Map<string, number>;
  defaultPageSize?: number;
}

export interface FlattenJsonTreeResult {
  rows: FlatJsonRow[];
  matchedPaths: string[];
  totalMatchedCount: number;
}

const MYBATIS_PREPARING_RE = /(?:==>\s*)?Preparing:\s*(.+)$/i;
const MYBATIS_PARAMETERS_RE = /(?:==>\s*)?Parameters:\s*(.*)$/i;
const SQL_START_RE =
  /\b(SELECT\b[\s\S]{0,600}?\bFROM\b|WITH\s+[A-Za-z_][A-Za-z0-9_]*\s+AS\s*\(|INSERT\s+INTO\s+\S+|UPDATE\s+[`"\w.]+\s+SET\b|DELETE\s+FROM\s+\S+)/i;

export function normalizeLineEndings(input: string): string {
  if (!input) return "";
  let s = input;
  if (s.charCodeAt(0) === 0xfeff) {
    s = s.slice(1);
  }
  return s.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
}

/**
 * Lightweight heuristic for log lines (runs fast on 200+ visible lines).
 */
export function detectLinePayloadKind(line: string): PayloadKind | null {
  if (!line || line.length < 4) return null;

  if (line.includes("Preparing:") || line.includes("Parameters:")) {
    if (MYBATIS_PREPARING_RE.test(line) || MYBATIS_PARAMETERS_RE.test(line)) {
      return "sql";
    }
  }

  const hasBrace = line.includes("{");
  const hasBracket = line.includes("[");
  if (
    (hasBrace && (line.includes('":') || line.includes('\\":'))) ||
    (hasBracket && (line.includes('{"') || line.includes('{\\"')))
  ) {
    return "json";
  }

  // Pure JSON object/array line like {"a":1} or ["a","b"]
  const trimmed = line.trim();
  if (
    (trimmed.startsWith("{") && trimmed.includes(":")) ||
    (trimmed.startsWith("[") && (trimmed.includes('"') || trimmed.includes("{")))
  ) {
    return "json";
  }

  if (
    /\b(?:SELECT|INSERT|UPDATE|DELETE|WITH)\b/i.test(line) &&
    SQL_START_RE.test(line)
  ) {
    return "sql";
  }

  return null;
}

/**
 * Checks whether a single line is a MyBatis Preparing or Parameters line.
 */
export function isMyBatisSqlLine(line: string): "preparing" | "parameters" | null {
  if (MYBATIS_PREPARING_RE.test(line)) return "preparing";
  if (MYBATIS_PARAMETERS_RE.test(line)) return "parameters";
  return null;
}

export function tryParseNestedJsonString(val: string): {
  parsed: unknown;
  isContainer: boolean;
} | null {
  const t = val.trim();
  if (t.length < 2) return null;
  const first = t[0];
  const last = t[t.length - 1];
  if (!((first === "{" && last === "}") || (first === "[" && last === "]"))) {
    return null;
  }
  try {
    const parsed = JSON.parse(t);
    if (parsed !== null && typeof parsed === "object") {
      return { parsed, isContainer: true };
    }
  } catch {
    // Try single-pass unescape for double-escaped nested JSON strings
    if (t.includes('\\"')) {
      try {
        const unescaped = unescapeJsonFragment(t);
        const parsed = JSON.parse(unescaped);
        if (parsed !== null && typeof parsed === "object") {
          return { parsed, isContainer: true };
        }
      } catch {
        // ignore
      }
    }
  }
  return null;
}

export function unescapeJsonFragment(input: string): string {
  // Replace escaped double quotes and escaped backslashes safely
  let out = "";
  let i = 0;
  while (i < input.length) {
    if (input[i] === "\\" && i + 1 < input.length) {
      const next = input[i + 1];
      if (next === '"') {
        out += '"';
        i += 2;
        continue;
      }
      if (next === "\\") {
        // Keep \\ if followed by another escape char like \" or n/t/r/u, else reduce
        if (i + 2 < input.length && '"\\bfnrtu/'.includes(input[i + 2])) {
          out += "\\";
          i += 2;
          continue;
        }
        out += "\\";
        i += 2;
        continue;
      }
      if (next === "n" || next === "r" || next === "t") {
        // Keep standard JSON string escapes intact unless outside strings
        out += "\\" + next;
        i += 2;
        continue;
      }
    }
    out += input[i];
    i++;
  }
  return out;
}

function tryParseDirectJson(text: string): {
  value: unknown;
  unescaped: boolean;
} | null {
  const t = text.trim();
  if (!t) return null;

  // 1. Direct valid JSON
  if (t.startsWith("{") || t.startsWith("[")) {
    try {
      const parsed = JSON.parse(t);
      if (parsed !== null && typeof parsed === "object") {
        return { value: parsed, unescaped: false };
      }
    } catch {
      // continue to unescaped check
    }
  }

  // 2. Quoted JSON string wrapping a JSON object/array: "{\"code\":200}"
  if (t.startsWith('"') && t.endsWith('"') && t.length >= 4) {
    try {
      const unwrapped = JSON.parse(t);
      if (typeof unwrapped === "string") {
        const inner = unwrapped.trim();
        if (inner.startsWith("{") || inner.startsWith("[")) {
          const parsed = JSON.parse(inner);
          if (parsed !== null && typeof parsed === "object") {
            return { value: parsed, unescaped: true };
          }
        }
      }
    } catch {
      // ignore
    }
  }

  // 3. Raw unquoted escaped JSON: {\"code\":200,\"msg\":\"ok\"}
  if (
    (t.startsWith("{\\") || t.startsWith("[{\\")) &&
    t.includes('\\"')
  ) {
    try {
      const unescaped = unescapeJsonFragment(t);
      const parsed = JSON.parse(unescaped);
      if (parsed !== null && typeof parsed === "object") {
        return { value: parsed, unescaped: true };
      }
    } catch {
      // ignore
    }
  }

  return null;
}

/**
 * Best-effort repair for truncated JSON logs (e.g., cut off at 4096 chars with "...").
 */
export function tryRepairTruncatedJson(fragment: string): {
  value: unknown;
  unescaped: boolean;
} | null {
  let src = fragment.trim();
  if (!src) return null;

  let unescaped = false;
  if (
    (src.startsWith("{\\") || src.startsWith("[{\\")) &&
    src.includes('\\"')
  ) {
    src = unescapeJsonFragment(src);
    unescaped = true;
  }

  if (!src.startsWith("{") && !src.startsWith("[")) return null;

  // Strip common log truncation suffixes like "..." or "...(truncated)"
  src = src.replace(/\s*(?:\.{3,}|…)(?:\s*\([^)]*\))?\s*$/, "");

  const stack: Array<"{" | "["> = [];
  let inString = false;
  let escape = false;
  let lastValidEnd = 0;

  for (let i = 0; i < src.length; i++) {
    const ch = src[i];
    if (inString) {
      if (escape) {
        escape = false;
      } else if (ch === "\\") {
        escape = true;
      } else if (ch === '"') {
        inString = false;
        lastValidEnd = i + 1;
      }
      continue;
    }

    if (ch === '"') {
      inString = true;
    } else if (ch === "{" || ch === "[") {
      stack.push(ch);
      lastValidEnd = i + 1;
    } else if (ch === "}" || ch === "]") {
      const expected = ch === "}" ? "{" : "[";
      if (stack.length > 0 && stack[stack.length - 1] === expected) {
        stack.pop();
        lastValidEnd = i + 1;
      }
    } else if (!/\s/.test(ch)) {
      lastValidEnd = i + 1;
    }
  }

  let candidate = src.slice(0, lastValidEnd);

  // If truncated inside a string, close the string cleanly (strip trailing lone backslash)
  if (inString) {
    let raw = src;
    if (escape && raw.endsWith("\\")) {
      raw = raw.slice(0, -1);
    }
    // Strip incomplete \uXXXX escape at tail
    raw = raw.replace(/\\u[0-9a-fA-F]{0,3}$/, "");
    candidate = `${raw}"`;
  }

  // Try iteratively trimming dangling tail tokens (: / , / incomplete key / partial keyword)
  const buildClosers = (text: string): string => {
    const st: Array<"{" | "["> = [];
    let str = false;
    let esc = false;
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (str) {
        if (esc) esc = false;
        else if (c === "\\") esc = true;
        else if (c === '"') str = false;
      } else if (c === '"') {
        str = true;
      } else if (c === "{" || c === "[") {
        st.push(c);
      } else if (c === "}" || c === "]") {
        const expected = c === "}" ? "{" : "[";
        if (st.length > 0 && st[st.length - 1] === expected) st.pop();
      }
    }
    return st
      .reverse()
      .map((b) => (b === "{" ? "}" : "]"))
      .join("");
  };

  const attempts: string[] = [];
  let cur = candidate.trimEnd();
  for (let step = 0; step < 6; step++) {
    if (!cur) break;
    attempts.push(cur);
    // Attempt appending null if ends with ":"
    if (cur.endsWith(":")) {
      attempts.push(`${cur} null`);
    }
    // Trim trailing comma or colon
    const strippedDelim = cur.replace(/[,:\s]+$/, "");
    if (strippedDelim !== cur) {
      cur = strippedDelim;
      attempts.push(cur);
      continue;
    }
    // Trim dangling key inside object: , "incompleteKey"
    const strippedKey = cur.replace(/,\s*"(?:\\.|[^"\\])*"\s*$/, "");
    if (strippedKey !== cur) {
      cur = strippedKey;
      attempts.push(cur);
      continue;
    }
    // Trim partial primitive token at tail (e.g., "tru", "fal", "nul", "123.")
    const strippedPrim = cur.replace(/([,:\[]\s*)(?:[a-zA-Z]+|-?\d+\.|-)$/, "$1");
    if (strippedPrim !== cur) {
      cur = strippedPrim.replace(/[,:\s]+$/, "");
      attempts.push(cur);
      continue;
    }
    // Drop last comma-separated item
    const lastComma = cur.lastIndexOf(",");
    if (lastComma > 0) {
      cur = cur.slice(0, lastComma).trimEnd();
      attempts.push(cur);
      continue;
    }
    break;
  }

  for (const base of attempts) {
    const closers = buildClosers(base);
    try {
      const parsed = JSON.parse(base + closers);
      if (parsed !== null && typeof parsed === "object") {
        return { value: parsed, unescaped };
      }
    } catch {
      // try next cleanup attempt
    }
  }

  return null;
}

export function computeJsonStats(value: unknown): JsonStats {
  let nodeCount = 0;
  let maxDepth = 0;
  let keyCount = 0;

  const walk = (node: unknown, depth: number) => {
    nodeCount += 1;
    if (depth > maxDepth) maxDepth = depth;
    if (node === null || typeof node !== "object") return;
    if (Array.isArray(node)) {
      for (let i = 0; i < node.length; i++) {
        walk(node[i], depth + 1);
      }
    } else {
      const obj = node as Record<string, unknown>;
      const keys = Object.keys(obj);
      keyCount += keys.length;
      for (let i = 0; i < keys.length; i++) {
        walk(obj[keys[i]], depth + 1);
      }
    }
  };

  walk(value, 0);
  return { nodeCount, maxDepth, keyCount };
}

function inferPrefixLabel(text: string, startIndex: number): string | null {
  const lookbackStart = Math.max(0, startIndex - 48);
  const before = text.slice(lookbackStart, startIndex).trimEnd();
  // Match patterns like "resp=", "responseBody:", "入参:", "params ="
  const m = before.match(/([A-Za-z0-9_.\-\u4e00-\u9fa5]{1,28})\s*[:=]\s*["']?$/);
  if (!m) return null;
  const candidate = m[1].trim();
  // Ignore timestamp tails or purely numeric prefixes
  if (/^\d+$/.test(candidate)) return null;
  if (/^(?:INFO|WARN|ERROR|DEBUG|TRACE)$/i.test(candidate)) return null;
  return candidate;
}

interface RawSpan {
  start: number;
  end: number;
}

function isInsideSpans(pos: number, spans: RawSpan[]): boolean {
  for (const s of spans) {
    if (pos >= s.start && pos < s.end) return true;
  }
  return false;
}

/**
 * Scans balanced (normal or escaped) or truncated JSON fragments from mixed Java log text.
 */
function scanEmbeddedJsonFragments(
  text: string,
  excludedSpans: RawSpan[]
): Array<{
  start: number;
  end: number;
  rawFragment: string;
  labelHint: string | null;
  parsedValue?: unknown;
  isValid: boolean;
  isRepaired: boolean;
  isUnescaped: boolean;
  parseError?: string;
}> {
  const results: Array<{
    start: number;
    end: number;
    rawFragment: string;
    labelHint: string | null;
    parsedValue?: unknown;
    isValid: boolean;
    isRepaired: boolean;
    isUnescaped: boolean;
    parseError?: string;
  }> = [];

  let i = 0;
  const n = text.length;

  while (i < n) {
    if (isInsideSpans(i, excludedSpans)) {
      i++;
      continue;
    }

    const ch = text[i];
    if (ch !== "{" && ch !== "[") {
      i++;
      continue;
    }

    // Check if escaped JSON mode: right after '{' or '[' + optional spaces we see '\"'
    let j = i + 1;
    while (j < n && /\s/.test(text[j])) j++;
    const escapedMode =
      j + 1 < n && text[j] === "\\" && text[j + 1] === '"';

    // Scan for matching closing bracket
    const stack: Array<"{" | "["> = [ch];
    let inString = false;
    let esc = false;
    let pos = i + 1;
    let matchedEnd = -1;

    while (pos < n && stack.length > 0) {
      const c = text[pos];
      if (escapedMode) {
        if (inString) {
          if (
            c === "\\" &&
            pos + 2 < n &&
            text[pos + 1] === "\\" &&
            text[pos + 2] === "\\" &&
            pos + 3 < n &&
            text[pos + 3] === '"'
          ) {
            // \\\" inside escaped string
            pos += 4;
            continue;
          }
          if (c === "\\" && pos + 1 < n && text[pos + 1] === '"') {
            inString = false;
            pos += 2;
            continue;
          }
          if (c === "\\" && pos + 1 < n) {
            pos += 2;
            continue;
          }
          pos++;
          continue;
        } else {
          if (c === "\\" && pos + 1 < n && text[pos + 1] === '"') {
            inString = true;
            pos += 2;
            continue;
          }
          if (c === "{" || c === "[") {
            stack.push(c);
          } else if (c === "}" || c === "]") {
            const expected = c === "}" ? "{" : "[";
            if (stack[stack.length - 1] === expected) {
              stack.pop();
              if (stack.length === 0) {
                matchedEnd = pos + 1;
                break;
              }
            } else {
              // Mismatched bracket -> abort this start position
              break;
            }
          }
          pos++;
        }
      } else {
        if (inString) {
          if (esc) {
            esc = false;
          } else if (c === "\\") {
            esc = true;
          } else if (c === '"') {
            inString = false;
          }
        } else {
          if (c === '"') {
            inString = true;
          } else if (c === "{" || c === "[") {
            stack.push(c);
          } else if (c === "}" || c === "]") {
            const expected = c === "}" ? "{" : "[";
            if (stack[stack.length - 1] === expected) {
              stack.pop();
              if (stack.length === 0) {
                matchedEnd = pos + 1;
                break;
              }
            } else {
              break;
            }
          }
        }
        pos++;
      }
    }

    if (matchedEnd > i) {
      const slice = text.slice(i, matchedEnd);
      const parsed = tryParseDirectJson(slice);
      if (parsed) {
        // Skip trivial 2-char empty containers like "{}" / "[]" only if embedded in noisy text AND length <= 2? Keep them if explicit, skip log thread brackets which already fail JSON.parse.
        results.push({
          start: i,
          end: matchedEnd,
          rawFragment: slice,
          labelHint: inferPrefixLabel(text, i),
          parsedValue: parsed.value,
          isValid: true,
          isRepaired: false,
          isUnescaped: parsed.unescaped,
        });
        i = matchedEnd;
        continue;
      }
    } else if (stack.length > 0) {
      // Unclosed at end of line / text -> check if it looks like truncated JSON
      const lineEnd = text.indexOf("\n", i);
      const sliceEnd = lineEnd === -1 ? n : lineEnd;
      const candidateSlice = text.slice(i, sliceEnd).trimEnd();
      const looksJsonLike =
        candidateSlice.length >= 10 &&
        (candidateSlice.includes('":') ||
          candidateSlice.includes('\\":') ||
          candidateSlice.startsWith('{"') ||
          candidateSlice.startsWith('[{"') ||
          candidateSlice.startsWith('{\\"'));

      if (looksJsonLike) {
        const repaired = tryRepairTruncatedJson(candidateSlice);
        if (repaired) {
          results.push({
            start: i,
            end: sliceEnd,
            rawFragment: candidateSlice,
            labelHint: inferPrefixLabel(text, i),
            parsedValue: repaired.value,
            isValid: true,
            isRepaired: true,
            isUnescaped: repaired.unescaped,
          });
          i = sliceEnd;
          continue;
        } else {
          // Keep as degraded invalid JSON so user gets highlighted raw view + error hint
          let parseErr = "JSON 未闭合或格式有误（日志可能已被截断）";
          try {
            JSON.parse(
              escapedMode ? unescapeJsonFragment(candidateSlice) : candidateSlice
            );
          } catch (e) {
            parseErr = e instanceof Error ? e.message : String(e);
          }
          results.push({
            start: i,
            end: sliceEnd,
            rawFragment: candidateSlice,
            labelHint: inferPrefixLabel(text, i),
            isValid: false,
            isRepaired: false,
            isUnescaped: escapedMode,
            parseError: parseErr,
          });
          i = sliceEnd;
          continue;
        }
      }
    }

    i++;
  }

  return results;
}

const NUMERIC_MYBATIS_TYPES = new Set([
  "long",
  "integer",
  "int",
  "short",
  "byte",
  "double",
  "float",
  "bigdecimal",
  "biginteger",
  "number",
]);

function formatMyBatisParamToSqlLiteral(rawValue: string, typeName: string): string {
  const lowerType = typeName.toLowerCase();
  if (lowerType === "null") return "NULL";
  if (lowerType === "boolean") {
    const v = rawValue.trim().toLowerCase();
    return v === "true" || v === "1" ? "TRUE" : "FALSE";
  }
  if (NUMERIC_MYBATIS_TYPES.has(lowerType)) {
    const trimmed = rawValue.trim();
    if (/^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(trimmed)) {
      return trimmed;
    }
  }
  return `'${rawValue.replace(/'/g, "''")}'`;
}

/**
 * Parses MyBatis `Parameters:` value string while preserving commas inside string values.
 * Example: `123(Long), null, hello, world(String), 2026-12-16 10:00:00.0(Timestamp)`
 */
export function parseMyBatisParameters(rawParams: string): MyBatisParam[] {
  const text = rawParams.trim();
  if (!text) return [];

  const params: MyBatisParam[] = [];
  let cursor = 0;
  const len = text.length;

  while (cursor < len) {
    while (cursor < len && /\s/.test(text[cursor])) cursor++;
    if (cursor >= len) break;

    // Case 1: standalone null followed by comma or EOL
    const rest = text.slice(cursor);
    const nullMatch = rest.match(/^null(?=\s*(?:,|$))/);
    if (nullMatch) {
      params.push({
        index: params.length + 1,
        rawValue: "null",
        typeName: "null",
        sqlLiteral: "NULL",
      });
      cursor += nullMatch[0].length;
      const commaMatch = text.slice(cursor).match(/^\s*,\s*/);
      cursor += commaMatch ? commaMatch[0].length : 0;
      continue;
    }

    // Case 2: value(TypeName) followed by comma or EOL
    const typedRe = /\(([A-Za-z][A-Za-z0-9_$.[\]]*)\)(?=\s*(?:,|$))/g;
    typedRe.lastIndex = cursor;
    const match = typedRe.exec(text);
    if (match) {
      const rawValue = text.slice(cursor, match.index);
      const typeName = match[1];
      params.push({
        index: params.length + 1,
        rawValue,
        typeName,
        sqlLiteral: formatMyBatisParamToSqlLiteral(rawValue, typeName),
      });
      cursor = match.index + match[0].length;
      const commaMatch = text.slice(cursor).match(/^\s*,\s*/);
      cursor += commaMatch ? commaMatch[0].length : 0;
      continue;
    }

    // Fallback: take remaining until next comma
    const nextComma = text.indexOf(",", cursor);
    const end = nextComma === -1 ? len : nextComma;
    const fallbackVal = text.slice(cursor, end).trim();
    if (fallbackVal) {
      const isNull = fallbackVal.toLowerCase() === "null";
      params.push({
        index: params.length + 1,
        rawValue: fallbackVal,
        typeName: isNull ? "null" : "String",
        sqlLiteral: isNull ? "NULL" : formatMyBatisParamToSqlLiteral(fallbackVal, "String"),
      });
    }
    cursor = nextComma === -1 ? len : nextComma + 1;
  }

  return params;
}

/**
 * Binds MyBatis `?` placeholders outside SQL string literals and comments.
 */
export function bindSqlParameters(
  rawSql: string,
  params: MyBatisParam[]
): { boundSql: string; placeholderCount: number; warning?: string } {
  let out = "";
  let i = 0;
  const n = rawSql.length;
  let placeholderCount = 0;

  while (i < n) {
    const ch = rawSql[i];
    // Single-quoted string
    if (ch === "'") {
      out += ch;
      i++;
      while (i < n) {
        out += rawSql[i];
        if (rawSql[i] === "'" && rawSql[i + 1] === "'") {
          out += rawSql[i + 1];
          i += 2;
          continue;
        }
        if (rawSql[i] === "\\" && i + 1 < n) {
          out += rawSql[i + 1];
          i += 2;
          continue;
        }
        if (rawSql[i] === "'") {
          i++;
          break;
        }
        i++;
      }
      continue;
    }
    // Line comment
    if (ch === "-" && rawSql[i + 1] === "-") {
      const nl = rawSql.indexOf("\n", i);
      const end = nl === -1 ? n : nl;
      out += rawSql.slice(i, end);
      i = end;
      continue;
    }
    // Block comment
    if (ch === "/" && rawSql[i + 1] === "*") {
      const close = rawSql.indexOf("*/", i + 2);
      const end = close === -1 ? n : close + 2;
      out += rawSql.slice(i, end);
      i = end;
      continue;
    }
    if (ch === "?") {
      if (placeholderCount < params.length) {
        out += params[placeholderCount].sqlLiteral;
      } else {
        out += "?";
      }
      placeholderCount++;
      i++;
      continue;
    }
    out += ch;
    i++;
  }

  let warning: string | undefined;
  if (params.length > 0 && placeholderCount !== params.length) {
    warning = `占位符数量 (${placeholderCount}) 与参数数量 (${params.length}) 不一致，已按顺序替换前 ${Math.min(placeholderCount, params.length)} 个`;
  }
  return { boundSql: out, placeholderCount, warning };
}

export function classifySqlSafety(sql: string): {
  isReadOnly: boolean;
  operation: string;
} {
  const cleaned = sql
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .replace(/--[^\n]*/g, " ")
    .trim();
  const firstWord = cleaned.match(/^([A-Za-z]+)/)?.[1]?.toUpperCase() ?? "SQL";
  const hasWriteKeyword =
    /\b(INSERT|UPDATE|DELETE|DROP|ALTER|TRUNCATE|CREATE|REPLACE|MERGE|GRANT|REVOKE)\b/i.test(
      cleaned
    );
  const readStarts =
    firstWord === "SELECT" ||
    firstWord === "WITH" ||
    firstWord === "SHOW" ||
    firstWord === "EXPLAIN" ||
    firstWord === "DESC" ||
    firstWord === "DESCRIBE";
  return {
    isReadOnly: readStarts && !hasWriteKeyword,
    operation: firstWord,
  };
}

function extractMyBatisSqlPayloads(text: string): {
  payloads: ExtractedPayload[];
  consumedSpans: RawSpan[];
} {
  const payloads: ExtractedPayload[] = [];
  const consumedSpans: RawSpan[] = [];

  const lines = text.split("\n");
  const lineOffsets: number[] = [];
  let acc = 0;
  for (const line of lines) {
    lineOffsets.push(acc);
    acc += line.length + 1;
  }

  const usedLineIdx = new Set<number>();

  for (let i = 0; i < lines.length; i++) {
    if (usedLineIdx.has(i)) continue;
    const prepMatch = lines[i].match(MYBATIS_PREPARING_RE);
    if (!prepMatch) continue;

    const rawSql = prepMatch[1].trim();
    if (!rawSql) continue;
    usedLineIdx.add(i);

    let params: MyBatisParam[] = [];
    let paramsLineIdx = -1;

    // Look ahead up to 6 lines for matching Parameters:
    for (let k = i + 1; k < Math.min(lines.length, i + 7); k++) {
      if (usedLineIdx.has(k)) continue;
      if (MYBATIS_PREPARING_RE.test(lines[k])) break;
      const pMatch = lines[k].match(MYBATIS_PARAMETERS_RE);
      if (pMatch) {
        params = parseMyBatisParameters(pMatch[1]);
        paramsLineIdx = k;
        usedLineIdx.add(k);
        break;
      }
    }

    // Also look behind up to 2 lines if Parameters appeared before Preparing (rare async flush)
    if (paramsLineIdx === -1) {
      for (let k = Math.max(0, i - 2); k < i; k++) {
        if (usedLineIdx.has(k)) continue;
        const pMatch = lines[k].match(MYBATIS_PARAMETERS_RE);
        if (pMatch) {
          params = parseMyBatisParameters(pMatch[1]);
          paramsLineIdx = k;
          usedLineIdx.add(k);
          break;
        }
      }
    }

    const startLine = paramsLineIdx !== -1 ? Math.min(i, paramsLineIdx) : i;
    const endLine = paramsLineIdx !== -1 ? Math.max(i, paramsLineIdx) : i;
    const spanStart = lineOffsets[startLine];
    const spanEnd = lineOffsets[endLine] + lines[endLine].length;
    consumedSpans.push({ start: spanStart, end: spanEnd });

    const { boundSql, warning } =
      params.length > 0
        ? bindSqlParameters(rawSql, params)
        : { boundSql: rawSql, warning: undefined };
    const safety = classifySqlSafety(rawSql);
    const rawFragment =
      paramsLineIdx !== -1
        ? `${lines[i]}\n${lines[paramsLineIdx]}`
        : lines[i];

    payloads.push({
      id: `sql-mb-${payloads.length + 1}`,
      kind: "sql",
      label:
        params.length > 0
          ? `MyBatis SQL (已绑定 ${params.length} 参数)`
          : "MyBatis SQL",
      rawFragment,
      charCount: boundSql.length,
      rawSql,
      boundSql: params.length > 0 ? boundSql : undefined,
      params,
      unmatchedParamWarning: warning,
      isReadOnly: safety.isReadOnly,
      sqlOperation: safety.operation,
    });
  }

  return { payloads, consumedSpans };
}

function extractStandaloneSqlPayloads(
  text: string,
  excludedSpans: RawSpan[]
): ExtractedPayload[] {
  const results: ExtractedPayload[] = [];
  const lines = text.split("\n");
  let offset = 0;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const lineStart = offset;
    const lineEnd = offset + line.length;
    offset = lineEnd + 1;

    if (
      excludedSpans.some(
        (s) =>
          (lineStart >= s.start && lineStart < s.end) ||
          (lineEnd > s.start && lineEnd <= s.end)
      )
    ) {
      continue;
    }

    const match = line.match(SQL_START_RE);
    if (!match || match.index === undefined) continue;

    // Skip if match starts inside an already-extracted JSON span
    const absStart = lineStart + match.index;
    if (isInsideSpans(absStart, excludedSpans)) continue;

    const sqlText = line.slice(match.index).trim();
    if (sqlText.length < 12) continue;

    const safety = classifySqlSafety(sqlText);
    results.push({
      id: `sql-raw-${results.length + 1}`,
      kind: "sql",
      label: `SQL (${safety.operation})`,
      rawFragment: sqlText,
      charCount: sqlText.length,
      rawSql: sqlText,
      isReadOnly: safety.isReadOnly,
      sqlOperation: safety.operation,
    });
  }

  // Handle multi-line pure SQL input if nothing matched per-line
  if (results.length === 0 && excludedSpans.length === 0) {
    const trimmed = text.trim();
    const m = trimmed.match(SQL_START_RE);
    if (m && m.index !== undefined) {
      const sqlText = trimmed.slice(m.index).trim();
      const safety = classifySqlSafety(sqlText);
      results.push({
        id: "sql-multiline-1",
        kind: "sql",
        label: `SQL (${safety.operation})`,
        rawFragment: sqlText,
        charCount: sqlText.length,
        rawSql: sqlText,
        isReadOnly: safety.isReadOnly,
        sqlOperation: safety.operation,
      });
    }
  }

  return results;
}

/**
 * Main extraction entry point: extracts all JSON and SQL payloads from raw log text.
 */
export function extractPayloads(rawText: string): ExtractedPayload[] {
  const normalized = normalizeLineEndings(rawText).trim();
  if (!normalized) return [];

  // Fast path: whole input is valid JSON or escaped JSON
  const direct = tryParseDirectJson(normalized);
  if (direct) {
    const stats = computeJsonStats(direct.value);
    return [
      {
        id: "json-direct-1",
        kind: "json",
        label: direct.unescaped ? "JSON (已反转义)" : "JSON",
        rawFragment: normalized,
        charCount: normalized.length,
        parsedValue: direct.value,
        isValid: true,
        isRepaired: false,
        isUnescaped: direct.unescaped,
        jsonStats: stats,
      },
    ];
  }

  const payloads: ExtractedPayload[] = [];
  const consumedSpans: RawSpan[] = [];

  // 1. MyBatis Preparing + Parameters pairs
  const mybatis = extractMyBatisSqlPayloads(normalized);
  payloads.push(...mybatis.payloads);
  consumedSpans.push(...mybatis.consumedSpans);

  // 2. Embedded / escaped / truncated JSON fragments
  const jsonFrags = scanEmbeddedJsonFragments(normalized, consumedSpans);
  jsonFrags.forEach((frag, idx) => {
    consumedSpans.push({ start: frag.start, end: frag.end });
    const baseLabel = frag.labelHint
      ? `JSON · ${frag.labelHint}`
      : jsonFrags.length > 1
        ? `JSON #${idx + 1}`
        : "JSON";
    const suffix = frag.isRepaired
      ? " (截断修复)"
      : frag.isUnescaped
        ? " (反转义)"
        : !frag.isValid
          ? " (格式异常)"
          : "";
    payloads.push({
      id: `json-frag-${idx + 1}`,
      kind: "json",
      label: `${baseLabel}${suffix}`,
      rawFragment: frag.rawFragment,
      charCount: frag.rawFragment.length,
      parsedValue: frag.parsedValue,
      isValid: frag.isValid,
      isRepaired: frag.isRepaired,
      isUnescaped: frag.isUnescaped,
      parseError: frag.parseError,
      jsonStats:
        frag.isValid && frag.parsedValue !== undefined
          ? computeJsonStats(frag.parsedValue)
          : undefined,
    });
  });

  // 3. Standalone SQL statements outside JSON & MyBatis spans
  const standaloneSqls = extractStandaloneSqlPayloads(normalized, consumedSpans);
  payloads.push(...standaloneSqls);

  // 4. Fallback: if user pasted broken JSON starting with { or [, expose parse error clearly
  if (
    payloads.length === 0 &&
    (normalized.startsWith("{") || normalized.startsWith("["))
  ) {
    let errMsg = "JSON 解析失败";
    try {
      JSON.parse(normalized);
    } catch (e) {
      errMsg = e instanceof Error ? e.message : String(e);
    }
    payloads.push({
      id: "json-invalid-1",
      kind: "json",
      label: "JSON (格式异常)",
      rawFragment: normalized,
      charCount: normalized.length,
      isValid: false,
      isRepaired: false,
      isUnescaped: false,
      parseError: errMsg,
    });
  }

  return payloads;
}

export function formatJsonPretty(value: unknown, spaces = 2): string {
  try {
    return JSON.stringify(value, null, spaces);
  } catch {
    return String(value);
  }
}

export function formatJsonMinified(value: unknown): string {
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

/**
 * Pretty-indents arbitrary (even broken/truncated) JSON text for fallback view.
 */
export function roughPrettyJson(raw: string): string {
  const src = normalizeLineEndings(raw).trim();
  let out = "";
  let indent = 0;
  let inString = false;
  let esc = false;

  for (let i = 0; i < src.length; i++) {
    const ch = src[i];
    if (inString) {
      out += ch;
      if (esc) esc = false;
      else if (ch === "\\") esc = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') {
      inString = true;
      out += ch;
    } else if (ch === "{" || ch === "[") {
      indent++;
      out += `${ch}\n${"  ".repeat(indent)}`;
    } else if (ch === "}" || ch === "]") {
      indent = Math.max(0, indent - 1);
      out += `\n${"  ".repeat(indent)}${ch}`;
    } else if (ch === ",") {
      out += `,\n${"  ".repeat(indent)}`;
    } else if (ch === ":") {
      out += ": ";
    } else if (!/\s/.test(ch)) {
      out += ch;
    }
  }
  return out;
}

export function buildJsonPath(parentPath: string, keyOrIndex: string | number): string {
  if (typeof keyOrIndex === "number") {
    return `${parentPath}[${keyOrIndex}]`;
  }
  if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(keyOrIndex)) {
    return `${parentPath}.${keyOrIndex}`;
  }
  const escaped = keyOrIndex.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  return `${parentPath}["${escaped}"]`;
}

export function getValueType(val: unknown): JsonValueType {
  if (val === null) return "null";
  if (Array.isArray(val)) return "array";
  const t = typeof val;
  if (t === "object") return "object";
  if (t === "string") return "string";
  if (t === "number") return "number";
  if (t === "boolean") return "boolean";
  return "string";
}

export function computeDefaultExpandDepth(stats?: JsonStats): number {
  if (!stats) return 2;
  if (stats.nodeCount <= 350) return 3;
  if (stats.nodeCount <= 2000) return 2;
  return 1;
}

export function collectPathsByDepth(
  root: unknown,
  maxDepth: number,
  nestedExpandedPaths?: Set<string>
): Set<string> {
  const result = new Set<string>();
  const walk = (node: unknown, path: string, depth: number) => {
    if (depth >= maxDepth) return;
    if (node !== null && typeof node === "object") {
      result.add(path);
      if (Array.isArray(node)) {
        for (let i = 0; i < node.length; i++) {
          walk(node[i], buildJsonPath(path, i), depth + 1);
        }
      } else {
        const obj = node as Record<string, unknown>;
        for (const k of Object.keys(obj)) {
          walk(obj[k], buildJsonPath(path, k), depth + 1);
        }
      }
    } else if (
      typeof node === "string" &&
      nestedExpandedPaths?.has(path)
    ) {
      const nested = tryParseNestedJsonString(node);
      if (nested) {
        result.add(path);
        walk(nested.parsed, `${path}::nested`, depth + 1);
      }
    }
  };
  walk(root, "$", 0);
  return result;
}

export function getAncestorPaths(path: string): string[] {
  const ancestors: string[] = [];
  if (path === "$") return ancestors;
  ancestors.push("$");

  let cur = "$";
  let i = 1;
  while (i < path.length) {
    if (path.startsWith("::nested", i)) {
      cur += "::nested";
      if (i + 8 < path.length) ancestors.push(cur);
      i += 8;
      continue;
    }
    if (path[i] === ".") {
      let j = i + 1;
      while (j < path.length && path[j] !== "." && path[j] !== "[" && !path.startsWith("::nested", j)) {
        j++;
      }
      cur += path.slice(i, j);
      if (j < path.length) ancestors.push(cur);
      i = j;
      continue;
    }
    if (path[i] === "[") {
      let j = i + 1;
      let inQ = false;
      let esc = false;
      while (j < path.length) {
        if (inQ) {
          if (esc) esc = false;
          else if (path[j] === "\\") esc = true;
          else if (path[j] === '"') inQ = false;
        } else if (path[j] === '"') {
          inQ = true;
        } else if (path[j] === "]") {
          j++;
          break;
        }
        j++;
      }
      cur += path.slice(i, j);
      if (j < path.length) ancestors.push(cur);
      i = j;
      continue;
    }
    i++;
  }
  return ancestors;
}

function matchesNodeSearch(
  keyName: string | null,
  val: unknown,
  isContainer: boolean,
  qLower: string,
  scope: JsonSearchScope
): { matchKey: boolean; matchValue: boolean } {
  if (!qLower) return { matchKey: false, matchValue: false };
  const matchKey =
    (scope === "all" || scope === "key") &&
    keyName !== null &&
    keyName.toLowerCase().includes(qLower);

  let matchValue = false;
  if ((scope === "all" || scope === "value") && !isContainer) {
    const strVal = val === null ? "null" : String(val);
    matchValue = strVal.toLowerCase().includes(qLower);
  }
  return { matchKey, matchValue };
}

/**
 * Flattens a JSON value into visible rows with full-tree search, branch filtering,
 * nested JSON string inline expansion, and large-container pagination protection.
 */
export function flattenJsonTree(
  root: unknown,
  options: FlattenJsonTreeOptions
): FlattenJsonTreeResult {
  const {
    expandedPaths,
    nestedExpandedPaths,
    searchQuery,
    searchScope,
    filterOnlyMatches,
    containerLimits,
    defaultPageSize = 200,
  } = options;

  const qLower = searchQuery.trim().toLowerCase();
  const matchedPaths: string[] = [];
  const matchedSet = new Set<string>();
  const keepForFilter = new Set<string>();

  // Pass 1: full-tree search scan (covers collapsed branches too)
  if (qLower) {
    const scan = (
      node: unknown,
      path: string,
      keyName: string | null
    ): boolean => {
      const isObj = node !== null && typeof node === "object";
      const isNestedExpanded =
        typeof node === "string" && nestedExpandedPaths.has(path);
      const nestedParsed = isNestedExpanded
        ? tryParseNestedJsonString(node as string)
        : null;

      const { matchKey, matchValue } = matchesNodeSearch(
        keyName,
        node,
        isObj,
        qLower,
        searchScope
      );
      const selfHit = matchKey || matchValue;
      if (selfHit) {
        matchedPaths.push(path);
        matchedSet.add(path);
      }

      let childHit = false;
      if (isObj) {
        if (Array.isArray(node)) {
          for (let i = 0; i < node.length; i++) {
            if (scan(node[i], buildJsonPath(path, i), null)) {
              childHit = true;
            }
          }
        } else {
          const obj = node as Record<string, unknown>;
          const keys = Object.keys(obj);
          for (let i = 0; i < keys.length; i++) {
            const k = keys[i];
            if (scan(obj[k], buildJsonPath(path, k), k)) {
              childHit = true;
            }
          }
        }
      } else if (nestedParsed) {
        if (scan(nestedParsed.parsed, `${path}::nested`, null)) {
          childHit = true;
        }
      }

      const kept = selfHit || childHit;
      if (kept) {
        keepForFilter.add(path);
      }
      return kept;
    };

    scan(root, "$", null);
  }

  // Pass 2: emit visible flat rows
  const rows: FlatJsonRow[] = [];
  const activeFilter = Boolean(qLower) && filterOnlyMatches;

  const emitNode = (
    node: unknown,
    path: string,
    depth: number,
    keyName: string | null,
    arrayIndex: number | null,
    hasTrailingComma: boolean,
    isNestedRoot = false
  ) => {
    if (activeFilter && !keepForFilter.has(path)) {
      return;
    }

    const valueType = getValueType(node);
    const isContainer = valueType === "object" || valueType === "array";

    let isNestedJsonString = false;
    let nestedParsed: unknown = undefined;
    if (valueType === "string") {
      const check = tryParseNestedJsonString(node as string);
      if (check) {
        isNestedJsonString = true;
        nestedParsed = check.parsed;
      }
    }

    const isNestedExpanded =
      isNestedJsonString && nestedExpandedPaths.has(path);

    const { matchKey, matchValue } = matchesNodeSearch(
      keyName,
      node,
      isContainer,
      qLower,
      searchScope
    );

    if (isContainer) {
      const isArr = Array.isArray(node);
      const entries: Array<{ k: string | null; idx: number | null; v: unknown; childPath: string }> = isArr
        ? (node as unknown[]).map((v, idx) => ({
            k: null,
            idx,
            v,
            childPath: buildJsonPath(path, idx),
          }))
        : Object.keys(node as Record<string, unknown>).map((k) => ({
            k,
            idx: null,
            v: (node as Record<string, unknown>)[k],
            childPath: buildJsonPath(path, k),
          }));

      const isExpandable = entries.length > 0;
      const isExpanded =
        isExpandable &&
        (activeFilter ? keepForFilter.has(path) : expandedPaths.has(path));

      rows.push({
        rowKey: `n:${path}`,
        kind: "node",
        path,
        depth,
        keyName,
        arrayIndex,
        valueType,
        rawNodeValue: node,
        childCount: entries.length,
        isExpandable,
        isExpanded,
        isNestedJsonString: false,
        isNestedExpanded: false,
        isNestedRoot,
        hasTrailingComma: !isExpanded && hasTrailingComma,
        matchKey,
        matchValue,
      });

      if (isExpanded) {
        const visibleEntries = activeFilter
          ? entries.filter((e) => keepForFilter.has(e.childPath))
          : entries;
        const limit = activeFilter
          ? visibleEntries.length
          : (containerLimits?.get(path) ?? defaultPageSize);
        const renderCount = Math.min(visibleEntries.length, limit);

        for (let i = 0; i < renderCount; i++) {
          const item = visibleEntries[i];
          const childHasComma = i < visibleEntries.length - 1;
          emitNode(
            item.v,
            item.childPath,
            depth + 1,
            item.k,
            item.idx,
            childHasComma,
            false
          );
        }

        if (renderCount < visibleEntries.length) {
          rows.push({
            rowKey: `more:${path}`,
            kind: "loadMore",
            path: `${path}::__more`,
            depth: depth + 1,
            keyName: null,
            arrayIndex: null,
            valueType,
            childCount: 0,
            isExpandable: false,
            isExpanded: false,
            isNestedJsonString: false,
            isNestedExpanded: false,
            containerPath: path,
            shownCount: renderCount,
            totalCount: visibleEntries.length,
            remainingCount: visibleEntries.length - renderCount,
          });
        }

        rows.push({
          rowKey: `c:${path}`,
          kind: "close",
          path,
          depth,
          keyName: null,
          arrayIndex: null,
          valueType,
          childCount: entries.length,
          isExpandable: false,
          isExpanded: false,
          isNestedJsonString: false,
          isNestedExpanded: false,
          closingToken: isArr ? "]" : "}",
          hasTrailingComma,
        });
      }
      return;
    }

    // Primitive leaf (or nested JSON string expanded inline)
    rows.push({
      rowKey: `n:${path}`,
      kind: "node",
      path,
      depth,
      keyName,
      arrayIndex,
      valueType,
      primitiveValue: node as string | number | boolean | null,
      rawNodeValue: node,
      childCount: 0,
      isExpandable: false,
      isExpanded: false,
      isNestedJsonString,
      isNestedExpanded,
      isNestedRoot,
      hasTrailingComma,
      matchKey,
      matchValue,
    });

    if (isNestedExpanded && nestedParsed !== undefined) {
      emitNode(
        nestedParsed,
        `${path}::nested`,
        depth + 1,
        null,
        null,
        false,
        true
      );
    }
  };

  emitNode(root, "$", 0, null, null, false, false);

  return {
    rows,
    matchedPaths,
    totalMatchedCount: matchedPaths.length,
  };
}

/**
 * Syntax highlights formatted (or rough-formatted) JSON text line by line.
 */
export function tokenizeJsonLines(text: string): HighlightLine[] {
  const lines = normalizeLineEndings(text).split("\n");
  const tokenRe =
    /("(?:\\.|[^"\\])*"\s*:)|("(?:\\.|[^"\\])*")|(\b(?:true|false)\b)|(\bnull\b)|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|([{}[\],:])|(\s+)|([^\s{}[\],:"]+)/g;

  return lines.map((line, idx) => {
    const tokens: HighlightToken[] = [];
    let match: RegExpExecArray | null;
    tokenRe.lastIndex = 0;

    while ((match = tokenRe.exec(line)) !== null) {
      if (match[1]) {
        // Key with trailing colon -> split colon into punct
        const colonIdx = match[1].lastIndexOf(":");
        tokens.push({ type: "key", text: match[1].slice(0, colonIdx) });
        tokens.push({ type: "punct", text: match[1].slice(colonIdx) });
      } else if (match[2]) {
        tokens.push({ type: "string", text: match[2] });
      } else if (match[3]) {
        tokens.push({ type: "boolean", text: match[3] });
      } else if (match[4]) {
        tokens.push({ type: "null", text: match[4] });
      } else if (match[5]) {
        tokens.push({ type: "number", text: match[5] });
      } else if (match[6]) {
        tokens.push({ type: "punct", text: match[6] });
      } else {
        tokens.push({ type: "plain", text: match[0] });
      }
    }

    return { lineNumber: idx + 1, tokens };
  });
}

// ============================================================
// SQL Formatter & Syntax Highlighter
// ============================================================

const SQL_KEYWORDS = new Set([
  "SELECT",
  "DISTINCT",
  "FROM",
  "WHERE",
  "AND",
  "OR",
  "NOT",
  "IN",
  "IS",
  "NULL",
  "AS",
  "ON",
  "JOIN",
  "INNER",
  "LEFT",
  "RIGHT",
  "FULL",
  "OUTER",
  "CROSS",
  "GROUP",
  "BY",
  "HAVING",
  "ORDER",
  "ASC",
  "DESC",
  "LIMIT",
  "OFFSET",
  "UNION",
  "ALL",
  "INSERT",
  "INTO",
  "VALUES",
  "UPDATE",
  "SET",
  "DELETE",
  "CREATE",
  "TABLE",
  "ALTER",
  "DROP",
  "INDEX",
  "WITH",
  "CASE",
  "WHEN",
  "THEN",
  "ELSE",
  "END",
  "BETWEEN",
  "LIKE",
  "ILIKE",
  "EXISTS",
  "TRUE",
  "FALSE",
  "FOR",
  "FORCE",
  "USE",
  "USING",
  "TOP",
  "FETCH",
  "FIRST",
  "NEXT",
  "ROWS",
  "ONLY",
  "OVER",
  "PARTITION",
  "RETURNING",
  "ON DUPLICATE KEY",
]);

const SQL_FUNCTIONS = new Set([
  "COUNT",
  "SUM",
  "AVG",
  "MIN",
  "MAX",
  "COALESCE",
  "IFNULL",
  "NVL",
  "IF",
  "CONCAT",
  "CONCAT_WS",
  "SUBSTR",
  "SUBSTRING",
  "TRIM",
  "LTRIM",
  "RTRIM",
  "UPPER",
  "LOWER",
  "LENGTH",
  "CHAR_LENGTH",
  "NOW",
  "CURRENT_TIMESTAMP",
  "CURRENT_DATE",
  "DATE_FORMAT",
  "STR_TO_DATE",
  "TO_CHAR",
  "TO_DATE",
  "CAST",
  "CONVERT",
  "ROUND",
  "FLOOR",
  "CEIL",
  "ABS",
  "ROW_NUMBER",
  "RANK",
  "DENSE_RANK",
  "GROUP_CONCAT",
  "JSON_EXTRACT",
]);

interface SqlLexToken {
  kind: "word" | "string" | "number" | "comment" | "param" | "punct" | "op";
  text: string;
  upper: string;
}

function lexSql(sql: string): SqlLexToken[] {
  const s = normalizeLineEndings(sql);
  const tokens: SqlLexToken[] = [];
  let i = 0;
  const n = s.length;

  while (i < n) {
    const ch = s[i];
    if (/\s/.test(ch)) {
      i++;
      continue;
    }
    // Line comment
    if (ch === "-" && s[i + 1] === "-") {
      const nl = s.indexOf("\n", i);
      const end = nl === -1 ? n : nl;
      const text = s.slice(i, end);
      tokens.push({ kind: "comment", text, upper: text });
      i = end;
      continue;
    }
    // Block comment
    if (ch === "/" && s[i + 1] === "*") {
      const close = s.indexOf("*/", i + 2);
      const end = close === -1 ? n : close + 2;
      const text = s.slice(i, end);
      tokens.push({ kind: "comment", text, upper: text });
      i = end;
      continue;
    }
    // String literal '...'
    if (ch === "'") {
      let j = i + 1;
      while (j < n) {
        if (s[j] === "'" && s[j + 1] === "'") {
          j += 2;
          continue;
        }
        if (s[j] === "\\" && j + 1 < n) {
          j += 2;
          continue;
        }
        if (s[j] === "'") {
          j++;
          break;
        }
        j++;
      }
      const text = s.slice(i, j);
      tokens.push({ kind: "string", text, upper: text });
      i = j;
      continue;
    }
    // Quoted identifier "..." or `...`
    if (ch === '"' || ch === "`") {
      const quote = ch;
      let j = i + 1;
      while (j < n && s[j] !== quote) {
        if (s[j] === "\\" && j + 1 < n) j += 2;
        else j++;
      }
      if (j < n) j++;
      const text = s.slice(i, j);
      tokens.push({ kind: "word", text, upper: text.toUpperCase() });
      i = j;
      continue;
    }
    // MyBatis #{...} or ${...} or ?
    if (ch === "?") {
      tokens.push({ kind: "param", text: "?", upper: "?" });
      i++;
      continue;
    }
    if ((ch === "#" || ch === "$") && s[i + 1] === "{") {
      const close = s.indexOf("}", i + 2);
      const end = close === -1 ? n : close + 1;
      const text = s.slice(i, end);
      tokens.push({ kind: "param", text, upper: text });
      i = end;
      continue;
    }
    // Numbers
    if (/\d/.test(ch)) {
      let j = i + 1;
      while (j < n && /[\d.]/.test(s[j])) j++;
      const text = s.slice(i, j);
      tokens.push({ kind: "number", text, upper: text });
      i = j;
      continue;
    }
    // Multi-char operators
    const two = s.slice(i, i + 2);
    if (["<>", "!=", "<=", ">=", "||", "::"].includes(two)) {
      tokens.push({ kind: "op", text: two, upper: two });
      i += 2;
      continue;
    }
    // Punctuation
    if ("(),;.".includes(ch)) {
      tokens.push({ kind: "punct", text: ch, upper: ch });
      i++;
      continue;
    }
    // Single-char operators
    if ("=<>+-*/%".includes(ch)) {
      tokens.push({ kind: "op", text: ch, upper: ch });
      i++;
      continue;
    }
    // Words / identifiers
    if (/[A-Za-z_\u4e00-\u9fa5]/.test(ch)) {
      let j = i + 1;
      while (j < n && /[A-Za-z0-9_$\u4e00-\u9fa5]/.test(s[j])) j++;
      const text = s.slice(i, j);
      tokens.push({ kind: "word", text, upper: text.toUpperCase() });
      i = j;
      continue;
    }
    tokens.push({ kind: "op", text: ch, upper: ch });
    i++;
  }

  return tokens;
}

const MAJOR_SINGLE_CLAUSES = new Set([
  "SELECT",
  "FROM",
  "WHERE",
  "HAVING",
  "LIMIT",
  "OFFSET",
  "SET",
  "VALUES",
  "UPDATE",
  "JOIN",
  "ON",
  "RETURNING",
]);

export function formatSql(sql: string): string {
  const tokens = lexSql(sql);
  if (tokens.length === 0) return "";

  const lines: string[] = [];
  let curLine = "";
  let indentLevel = 0;
  let clauseContext: "SELECT" | "SET" | "OTHER" = "OTHER";
  const parenStack: Array<{ isSubquery: boolean; prevClause: "SELECT" | "SET" | "OTHER" }> = [];

  const pad = (lvl: number) => "  ".repeat(Math.max(0, lvl));

  const flushLine = () => {
    const trimmed = curLine.trimEnd();
    if (trimmed) lines.push(trimmed);
    curLine = "";
  };

  const startNewLine = (lvl: number, text: string) => {
    flushLine();
    curLine = `${pad(lvl)}${text}`;
  };

  const appendToken = (text: string, noLeadingSpace = false) => {
    if (!curLine) {
      curLine = `${pad(indentLevel)}${text}`;
      return;
    }
    const lastChar = curLine[curLine.length - 1];
    if (
      noLeadingSpace ||
      lastChar === "(" ||
      lastChar === "." ||
      lastChar === " "
    ) {
      curLine += text;
    } else {
      curLine += ` ${text}`;
    }
  };

  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    const next = tokens[i + 1];
    const next2 = tokens[i + 2];

    if (t.kind === "comment") {
      startNewLine(indentLevel, t.text);
      flushLine();
      continue;
    }

    if (t.kind === "word") {
      // Multi-word clauses
      const twoWord = next?.kind === "word" ? `${t.upper} ${next.upper}` : "";
      const threeWord =
        next?.kind === "word" && next2?.kind === "word"
          ? `${t.upper} ${next.upper} ${next2.upper}`
          : "";

      if (
        threeWord === "LEFT OUTER JOIN" ||
        threeWord === "RIGHT OUTER JOIN" ||
        threeWord === "FULL OUTER JOIN"
      ) {
        clauseContext = "OTHER";
        startNewLine(indentLevel, `${t.text} ${next!.text} ${next2!.text}`);
        i += 2;
        continue;
      }

      if (
        twoWord === "GROUP BY" ||
        twoWord === "ORDER BY" ||
        twoWord === "LEFT JOIN" ||
        twoWord === "RIGHT JOIN" ||
        twoWord === "INNER JOIN" ||
        twoWord === "FULL JOIN" ||
        twoWord === "CROSS JOIN" ||
        twoWord === "INSERT INTO" ||
        twoWord === "DELETE FROM" ||
        twoWord === "UNION ALL"
      ) {
        clauseContext = "OTHER";
        startNewLine(indentLevel, `${t.text} ${next!.text}`);
        i += 1;
        continue;
      }

      if (t.upper === "UNION") {
        clauseContext = "OTHER";
        startNewLine(indentLevel, t.text);
        continue;
      }

      if (MAJOR_SINGLE_CLAUSES.has(t.upper)) {
        if (t.upper === "SELECT") {
          clauseContext = "SELECT";
          if (curLine.trim() || lines.length > 0) {
            startNewLine(indentLevel, t.text);
          } else {
            curLine = `${pad(indentLevel)}${t.text}`;
          }
          continue;
        }
        if (t.upper === "SET") {
          clauseContext = "SET";
          startNewLine(indentLevel, t.text);
          continue;
        }
        clauseContext = "OTHER";
        const targetIndent = t.upper === "ON" ? indentLevel + 1 : indentLevel;
        startNewLine(targetIndent, t.text);
        continue;
      }

      if (t.upper === "AND" || t.upper === "OR") {
        // Keep BETWEEN a AND b on same line
        const prev2 = tokens[i - 2];
        if (t.upper === "AND" && prev2?.kind === "word" && prev2.upper === "BETWEEN") {
          appendToken(t.text);
        } else {
          startNewLine(indentLevel + 1, t.text);
        }
        continue;
      }

      if (t.upper === "WHEN" || t.upper === "ELSE") {
        startNewLine(indentLevel + 1, t.text);
        continue;
      }
    }

    if (t.kind === "punct") {
      if (t.text === "(") {
        const isSubquery = next?.kind === "word" && next.upper === "SELECT";
        const prevTok = tokens[i - 1];
        const attachedToFunc =
          prevTok?.kind === "word" &&
          !SQL_KEYWORDS.has(prevTok.upper);
        appendToken("(", attachedToFunc);
        parenStack.push({ isSubquery, prevClause: clauseContext });
        if (isSubquery) {
          indentLevel += 1;
          flushLine();
        }
        continue;
      }
      if (t.text === ")") {
        const frame = parenStack.pop();
        if (frame?.isSubquery) {
          indentLevel = Math.max(0, indentLevel - 1);
          startNewLine(indentLevel, ")");
        } else {
          appendToken(")", true);
        }
        if (frame) clauseContext = frame.prevClause;
        continue;
      }
      if (t.text === ",") {
        appendToken(",", true);
        if (
          parenStack.every((p) => p.isSubquery) &&
          (clauseContext === "SELECT" || clauseContext === "SET")
        ) {
          flushLine();
          curLine = pad(indentLevel + 1);
        } else if (curLine.length > 110) {
          flushLine();
          curLine = pad(indentLevel + 1);
        }
        continue;
      }
      if (t.text === ".") {
        appendToken(".", true);
        continue;
      }
      if (t.text === ";") {
        appendToken(";", true);
        flushLine();
        continue;
      }
    }

    appendToken(t.text);
  }

  flushLine();
  return lines.join("\n");
}

export function minifySql(sql: string): string {
  const tokens = lexSql(sql);
  let out = "";
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    if (t.kind === "comment") continue;
    if (!out) {
      out = t.text;
      continue;
    }
    const prev = tokens[i - 1];
    const noSpaceBefore =
      t.text === "," ||
      t.text === ")" ||
      t.text === "." ||
      t.text === ";" ||
      (t.text === "(" &&
        prev?.kind === "word" &&
        !SQL_KEYWORDS.has(prev.upper));
    const noSpaceAfterPrev = prev?.text === "(" || prev?.text === ".";
    out += noSpaceBefore || noSpaceAfterPrev ? t.text : ` ${t.text}`;
  }
  return out;
}

export function tokenizeSqlLines(sql: string): HighlightLine[] {
  const lines = normalizeLineEndings(sql).split("\n");
  const tokenRe =
    /(--[^\n]*|\/\*[\s\S]*?\*\/)|('(?:''|\\.|[^'\\])*')|(#\{[^}]*\}|\$\{[^}]*\}|\?)|(\b\d+(?:\.\d+)?\b)|([A-Za-z_][A-Za-z0-9_$]*)|(<>|!=|<=|>=|\|\||[=<>+\-*/%])|([(),;.])|(\s+)|([^\s(),;.=<>+\-*/%'?]+)/g;

  return lines.map((line, idx) => {
    const tokens: HighlightToken[] = [];
    let match: RegExpExecArray | null;
    tokenRe.lastIndex = 0;

    while ((match = tokenRe.exec(line)) !== null) {
      if (match[1]) {
        tokens.push({ type: "comment", text: match[1] });
      } else if (match[2]) {
        tokens.push({ type: "string", text: match[2] });
      } else if (match[3]) {
        tokens.push({ type: "param", text: match[3] });
      } else if (match[4]) {
        tokens.push({ type: "number", text: match[4] });
      } else if (match[5]) {
        const upper = match[5].toUpperCase();
        const afterPos = match.index + match[5].length;
        const nextNonSpace = line.slice(afterPos).match(/^\s*\(/);
        if (SQL_FUNCTIONS.has(upper) && nextNonSpace) {
          tokens.push({ type: "function", text: match[5] });
        } else if (SQL_KEYWORDS.has(upper)) {
          tokens.push({ type: "keyword", text: match[5] });
        } else {
          tokens.push({ type: "plain", text: match[5] });
        }
      } else if (match[6]) {
        tokens.push({ type: "operator", text: match[6] });
      } else if (match[7]) {
        tokens.push({ type: "punct", text: match[7] });
      } else {
        tokens.push({ type: "plain", text: match[0] });
      }
    }

    return { lineNumber: idx + 1, tokens };
  });
}
