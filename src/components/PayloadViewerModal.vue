<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import {
  AlertTriangle,
  Braces,
  Check,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  ClipboardPaste,
  Code2,
  Copy,
  Database,
  FileCode2,
  Filter,
  Info,
  Layers,
  Maximize2,
  Minimize2,
  Search,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Trash2,
  UnfoldVertical,
  WrapText,
  X,
} from "lucide-vue-next";
import type { PayloadViewerRequest } from "../types";
import {
  collectPathsByDepth,
  computeDefaultExpandDepth,
  extractPayloads,
  flattenJsonTree,
  formatJsonMinified,
  formatJsonPretty,
  formatSql,
  getAncestorPaths,
  minifySql,
  roughPrettyJson,
  tokenizeJsonLines,
  tokenizeSqlLines,
  tryParseNestedJsonString,
  type ExtractedPayload,
  type FlatJsonRow,
  type HighlightLine,
  type HighlightTokenType,
  type JsonSearchScope,
} from "../utils/payloadFormatter";

const props = defineProps<{
  open: boolean;
  initialRequest: PayloadViewerRequest | null;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "search-value", value: string): void;
  (e: "toast", message: string): void;
}>();

const DEMO_SAMPLE = `2026-12-16 17:04:12.388 INFO  [http-nio-8080-exec-12] c.b.f.FeignLogInterceptor - call reimburse-service req={"billNo":"BX202612160089","tenantId":10086,"amount":3580.5,"items":[{"sku":"HOTEL-01","days":2,"tax":128.4},{"sku":"FLIGHT-02","days":1,"tax":90.0}]}, resp={"code":200,"success":true,"traceId":"a1b2c3d4e5f67890","data":"{\\"approveStatus\\":\\"REJECTED\\",\\"reason\\":\\"发票抬头不一致\\",\\"approver\\":{\\"id\\":8842,\\"name\\":\\"张财务\\"}}"}
2026-12-16 17:04:12.402 DEBUG [http-nio-8080-exec-12] c.b.m.ReimburseBillMapper.selectDetail - ==>  Preparing: SELECT b.id, b.bill_no, b.status, b.total_amount, u.user_name FROM t_reimburse_bill b LEFT JOIN t_sys_user u ON b.creator_id = u.id WHERE b.bill_no = ? AND b.tenant_id = ? AND b.deleted = ? ORDER BY b.create_time DESC LIMIT ?
2026-12-16 17:04:12.403 DEBUG [http-nio-8080-exec-12] c.b.m.ReimburseBillMapper.selectDetail - ==> Parameters: BX202612160089(String), 10086(Long), false(Boolean), 20(Integer)`;

const rawInput = ref("");
const sourceLabel = ref("手动粘贴分析");
const editorExpanded = ref(false);
const fullscreen = ref(false);

const payloads = ref<ExtractedPayload[]>([]);
const activePayloadId = ref<string>("");

// JSON viewer states
const jsonViewMode = ref<"tree" | "code">("tree");
const jsonSearchQuery = ref("");
const jsonSearchScope = ref<JsonSearchScope>("all");
const jsonFilterOnlyMatches = ref(false);
const activeMatchIdx = ref(-1);
const expandedPaths = ref<Set<string>>(new Set(["$"]));
const nestedExpandedPaths = ref<Set<string>>(new Set());
const containerLimits = ref<Map<string, number>>(new Map());
const jsonCodeWrap = ref(true);

// SQL viewer states
const sqlUseBound = ref(true);
const sqlFormatMode = ref<"pretty" | "minified">("pretty");
const sqlShowParams = ref(true);
const sqlSearchQuery = ref("");
const sqlWordWrap = ref(true);

// Copy feedback states
const copiedTag = ref<string | null>(null);
let copiedTimer: ReturnType<typeof setTimeout> | null = null;
let reparseTimer: ReturnType<typeof setTimeout> | null = null;

// Refs
const searchInputRef = ref<HTMLInputElement | null>(null);
const rawTextareaRef = ref<HTMLTextAreaElement | null>(null);
const treeContainerRef = ref<HTMLElement | null>(null);

const activePayload = computed<ExtractedPayload | null>(() => {
  if (payloads.value.length === 0) return null;
  return (
    payloads.value.find((p) => p.id === activePayloadId.value) ??
    payloads.value[0]
  );
});

function triggerCopied(tag: string, toastMsg?: string) {
  copiedTag.value = tag;
  if (copiedTimer) clearTimeout(copiedTimer);
  copiedTimer = setTimeout(() => {
    if (copiedTag.value === tag) copiedTag.value = null;
  }, 1500);
  if (toastMsg) emit("toast", toastMsg);
}

async function copyText(text: string, tag: string, toastMsg?: string) {
  try {
    await navigator.clipboard.writeText(text);
    triggerCopied(tag, toastMsg);
  } catch (err) {
    emit("toast", `复制失败：${String(err)}`);
  }
}

function formatCharCount(len: number): string {
  if (len >= 1024 * 1024) return `${(len / (1024 * 1024)).toFixed(2)} MB`;
  if (len >= 1024) return `${(len / 1024).toFixed(1)} KB`;
  return `${len} 字符`;
}

function resetViewerForPayload(payload: ExtractedPayload | null) {
  jsonSearchQuery.value = "";
  jsonFilterOnlyMatches.value = false;
  activeMatchIdx.value = -1;
  nestedExpandedPaths.value = new Set();
  containerLimits.value = new Map();
  sqlSearchQuery.value = "";

  if (!payload) {
    expandedPaths.value = new Set(["$"]);
    return;
  }

  if (payload.kind === "json") {
    if (payload.isValid && payload.parsedValue !== undefined) {
      jsonViewMode.value = "tree";
      const depth = computeDefaultExpandDepth(payload.jsonStats);
      expandedPaths.value = collectPathsByDepth(payload.parsedValue, depth);
    } else {
      jsonViewMode.value = "code";
      expandedPaths.value = new Set(["$"]);
    }
  } else {
    sqlUseBound.value = Boolean(payload.boundSql);
    sqlFormatMode.value = "pretty";
    sqlShowParams.value = (payload.params?.length ?? 0) > 0;
  }
}

function runExtraction(preferredKind?: "json" | "sql" | "auto") {
  const list = extractPayloads(rawInput.value);
  payloads.value = list;
  if (list.length === 0) {
    activePayloadId.value = "";
    resetViewerForPayload(null);
    return;
  }

  let chosen = list[0];
  if (preferredKind === "sql" || preferredKind === "json") {
    const matched = list.find((p) => p.kind === preferredKind);
    if (matched) chosen = matched;
  }
  activePayloadId.value = chosen.id;
  resetViewerForPayload(chosen);
}

watch(
  () => [props.open, props.initialRequest] as const,
  ([isOpen, req]) => {
    if (!isOpen) return;
    const text = req?.rawText ?? "";
    rawInput.value = text;
    sourceLabel.value = req?.sourceLabel?.trim() || "手动粘贴分析";
    runExtraction(req?.preferredKind ?? "auto");

    const shouldOpenEditor =
      Boolean(req?.openEditor) ||
      !text.trim() ||
      payloads.value.length === 0;
    editorExpanded.value = shouldOpenEditor;

    nextTick(() => {
      if (shouldOpenEditor) {
        rawTextareaRef.value?.focus();
      }
    });
  },
  { immediate: true }
);

function handleRawInputChange() {
  if (reparseTimer) clearTimeout(reparseTimer);
  const delay = rawInput.value.length > 120_000 ? 180 : 40;
  reparseTimer = setTimeout(() => {
    runExtraction("auto");
  }, delay);
}

function selectPayload(id: string) {
  if (activePayloadId.value === id) return;
  activePayloadId.value = id;
  const target = payloads.value.find((p) => p.id === id) ?? null;
  resetViewerForPayload(target);
}

async function handlePasteFromClipboard() {
  try {
    const text = await navigator.clipboard.readText();
    if (!text.trim()) {
      emit("toast", "剪贴板为空");
      return;
    }
    rawInput.value = text;
    sourceLabel.value = "剪贴板粘贴";
    runExtraction("auto");
    if (payloads.value.length > 0) {
      editorExpanded.value = false;
    }
  } catch {
    editorExpanded.value = true;
    nextTick(() => rawTextareaRef.value?.focus());
    emit("toast", "请在输入框中按 ⌘V / Ctrl+V 手动粘贴内容");
  }
}

function handleLoadDemo() {
  rawInput.value = DEMO_SAMPLE;
  sourceLabel.value = "内置 Java 日志示例";
  runExtraction("auto");
  editorExpanded.value = false;
}

function handleClearRaw() {
  rawInput.value = "";
  sourceLabel.value = "手动粘贴分析";
  payloads.value = [];
  activePayloadId.value = "";
  resetViewerForPayload(null);
  editorExpanded.value = true;
  nextTick(() => rawTextareaRef.value?.focus());
}

// ============================================================
// JSON Tree Computed & Interactions
// ============================================================

const flattenedTree = computed(() => {
  const payload = activePayload.value;
  if (
    !payload ||
    payload.kind !== "json" ||
    !payload.isValid ||
    payload.parsedValue === undefined
  ) {
    return { rows: [] as FlatJsonRow[], matchedPaths: [] as string[], totalMatchedCount: 0 };
  }
  return flattenJsonTree(payload.parsedValue, {
    expandedPaths: expandedPaths.value,
    nestedExpandedPaths: nestedExpandedPaths.value,
    searchQuery: jsonSearchQuery.value,
    searchScope: jsonSearchScope.value,
    filterOnlyMatches: jsonFilterOnlyMatches.value,
    containerLimits: containerLimits.value,
    defaultPageSize: 200,
  });
});

const activeMatchedPath = computed<string | null>(() => {
  const paths = flattenedTree.value.matchedPaths;
  if (paths.length === 0) return null;
  if (activeMatchIdx.value < 0 || activeMatchIdx.value >= paths.length) {
    return paths[0];
  }
  return paths[activeMatchIdx.value];
});

watch(
  () => [
    jsonSearchQuery.value,
    jsonSearchScope.value,
    activePayloadId.value,
  ],
  () => {
    const count = flattenedTree.value.matchedPaths.length;
    if (count > 0 && jsonSearchQuery.value.trim()) {
      activeMatchIdx.value = 0;
      revealPathInTree(flattenedTree.value.matchedPaths[0], false);
    } else {
      activeMatchIdx.value = -1;
    }
  }
);

function revealPathInTree(path: string, shouldScroll = true) {
  const ancestors = getAncestorPaths(path);
  let changed = false;
  const next = new Set(expandedPaths.value);
  for (const anc of ancestors) {
    if (!next.has(anc)) {
      next.add(anc);
      changed = true;
    }
  }
  if (changed) {
    expandedPaths.value = next;
  }

  // Ensure parent container limit covers this path if it's inside a paginated array/object
  const idxMatch = path.match(/^(.*)\[(\d+)\]$/);
  if (idxMatch) {
    const parentPath = idxMatch[1];
    const indexNum = Number.parseInt(idxMatch[2], 10);
    const curLimit = containerLimits.value.get(parentPath) ?? 200;
    if (indexNum >= curLimit) {
      const nextLimits = new Map(containerLimits.value);
      nextLimits.set(parentPath, Math.ceil((indexNum + 1) / 200) * 200);
      containerLimits.value = nextLimits;
    }
  }

  if (shouldScroll) {
    nextTick(() => {
      const container = treeContainerRef.value;
      if (!container) return;
      const rows = container.querySelectorAll<HTMLElement>("[data-json-path]");
      for (const el of rows) {
        if (el.dataset.jsonPath === path) {
          el.scrollIntoView({ block: "center", behavior: "smooth" });
          break;
        }
      }
    });
  }
}

function stepJsonMatch(delta: number) {
  const paths = flattenedTree.value.matchedPaths;
  if (paths.length === 0) return;
  const current = activeMatchIdx.value < 0 ? 0 : activeMatchIdx.value;
  const nextIdx = (current + delta + paths.length) % paths.length;
  activeMatchIdx.value = nextIdx;
  revealPathInTree(paths[nextIdx], true);
}

function handleJsonSearchKeydown(e: KeyboardEvent) {
  if (e.key === "Enter") {
    e.preventDefault();
    stepJsonMatch(e.shiftKey ? -1 : 1);
  }
}

function toggleNodeExpand(path: string) {
  const next = new Set(expandedPaths.value);
  if (next.has(path)) {
    next.delete(path);
  } else {
    next.add(path);
  }
  expandedPaths.value = next;
}

function toggleNestedJsonExpand(row: FlatJsonRow) {
  const nextNested = new Set(nestedExpandedPaths.value);
  const nextExpanded = new Set(expandedPaths.value);
  const nestedRootPath = `${row.path}::nested`;

  if (nextNested.has(row.path)) {
    nextNested.delete(row.path);
  } else {
    nextNested.add(row.path);
    // Auto-expand the nested root up to 2 levels for immediate visibility
    if (typeof row.primitiveValue === "string") {
      const parsed = tryParseNestedJsonString(row.primitiveValue);
      if (parsed) {
        const subPaths = collectPathsByDepth(parsed.parsed, 2);
        for (const p of subPaths) {
          nextExpanded.add(p === "$" ? nestedRootPath : `${nestedRootPath}${p.slice(1)}`);
        }
      }
    }
    nextExpanded.add(nestedRootPath);
  }
  nestedExpandedPaths.value = nextNested;
  expandedPaths.value = nextExpanded;
}

function expandToDepth(depth: number) {
  const payload = activePayload.value;
  if (!payload || payload.parsedValue === undefined) return;
  expandedPaths.value = collectPathsByDepth(
    payload.parsedValue,
    depth,
    nestedExpandedPaths.value
  );
}

function expandAllNodes() {
  const payload = activePayload.value;
  if (!payload || payload.parsedValue === undefined) return;
  if ((payload.jsonStats?.nodeCount ?? 0) > 8000) {
    emit(
      "toast",
      `当前 JSON 包含 ${payload.jsonStats?.nodeCount.toLocaleString()} 个节点，已展开至 6 层以保持流畅`
    );
    expandToDepth(6);
    return;
  }
  expandToDepth(99);
}

function collapseAllNodes() {
  expandedPaths.value = new Set(["$"]);
}

function expandContainerMore(containerPath: string, totalCount: number, all = false) {
  const next = new Map(containerLimits.value);
  const cur = next.get(containerPath) ?? 200;
  next.set(containerPath, all ? totalCount : cur + 200);
  containerLimits.value = next;
}

function displayCleanPath(path: string): string {
  return path.replace(/::nested/g, "");
}

function formatRowValueForCopy(row: FlatJsonRow): string {
  if (row.valueType === "object" || row.valueType === "array") {
    return formatJsonPretty(row.rawNodeValue, 2);
  }
  if (row.primitiveValue === null || row.primitiveValue === undefined) {
    return "null";
  }
  return String(row.primitiveValue);
}

function canReverseSearchRow(row: FlatJsonRow): boolean {
  if (row.kind !== "node") return false;
  if (row.valueType !== "string" && row.valueType !== "number") return false;
  const val = String(row.primitiveValue ?? "").trim();
  return val.length >= 2 && val.length <= 160 && !val.includes("\n");
}

function handleReverseSearch(row: FlatJsonRow) {
  const val = String(row.primitiveValue ?? "").trim();
  if (!val) return;
  emit("search-value", val);
}

function splitHighlight(text: string, query: string): Array<{ text: string; hit: boolean }> {
  const q = query.trim();
  if (!q) return [{ text, hit: false }];
  const lowerText = text.toLowerCase();
  const lowerQ = q.toLowerCase();
  const out: Array<{ text: string; hit: boolean }> = [];
  let cursor = 0;
  let idx = lowerText.indexOf(lowerQ, cursor);
  while (idx !== -1) {
    if (idx > cursor) {
      out.push({ text: text.slice(cursor, idx), hit: false });
    }
    out.push({ text: text.slice(idx, idx + q.length), hit: true });
    cursor = idx + q.length;
    idx = lowerText.indexOf(lowerQ, cursor);
  }
  if (cursor < text.length) {
    out.push({ text: text.slice(cursor), hit: false });
  }
  return out.length > 0 ? out : [{ text, hit: false }];
}

function formatPrimitiveDisplay(row: FlatJsonRow): string {
  if (row.valueType === "string") {
    return JSON.stringify(row.primitiveValue ?? "");
  }
  if (row.valueType === "null") return "null";
  return String(row.primitiveValue);
}

// ============================================================
// JSON Code View Computed
// ============================================================

const jsonCodeText = computed<string>(() => {
  const payload = activePayload.value;
  if (!payload || payload.kind !== "json") return "";
  if (payload.isValid && payload.parsedValue !== undefined) {
    return formatJsonPretty(payload.parsedValue, 2);
  }
  return roughPrettyJson(payload.rawFragment);
});

const jsonCodeLines = computed<HighlightLine[]>(() => {
  if (jsonViewMode.value !== "code" && activePayload.value?.isValid) return [];
  return tokenizeJsonLines(jsonCodeText.value);
});

const jsonCodeMatchCount = computed<number>(() => {
  const q = jsonSearchQuery.value.trim().toLowerCase();
  if (!q || !jsonCodeText.value) return 0;
  const lower = jsonCodeText.value.toLowerCase();
  let count = 0;
  let pos = 0;
  while ((pos = lower.indexOf(q, pos)) !== -1) {
    count++;
    pos += q.length;
  }
  return count;
});

function handleCopyJsonPretty() {
  const payload = activePayload.value;
  if (!payload || payload.kind !== "json") return;
  const text =
    payload.isValid && payload.parsedValue !== undefined
      ? formatJsonPretty(payload.parsedValue, 2)
      : jsonCodeText.value;
  void copyText(text, "json-pretty", "已复制格式化 JSON");
}

function handleCopyJsonMinified() {
  const payload = activePayload.value;
  if (!payload || payload.kind !== "json") return;
  const text =
    payload.isValid && payload.parsedValue !== undefined
      ? formatJsonMinified(payload.parsedValue)
      : payload.rawFragment;
  void copyText(text, "json-min", "已复制单行压缩 JSON");
}

// ============================================================
// SQL View Computed
// ============================================================

const activeSqlSource = computed<string>(() => {
  const payload = activePayload.value;
  if (!payload || payload.kind !== "sql") return "";
  if (sqlUseBound.value && payload.boundSql) {
    return payload.boundSql;
  }
  return payload.rawSql ?? payload.rawFragment;
});

const renderedSqlText = computed<string>(() => {
  if (!activeSqlSource.value) return "";
  return sqlFormatMode.value === "pretty"
    ? formatSql(activeSqlSource.value)
    : minifySql(activeSqlSource.value);
});

const sqlCodeLines = computed<HighlightLine[]>(() => {
  if (activePayload.value?.kind !== "sql") return [];
  return tokenizeSqlLines(renderedSqlText.value);
});

const sqlSearchMatchCount = computed<number>(() => {
  const q = sqlSearchQuery.value.trim().toLowerCase();
  if (!q || !renderedSqlText.value) return 0;
  const lower = renderedSqlText.value.toLowerCase();
  let count = 0;
  let pos = 0;
  while ((pos = lower.indexOf(q, pos)) !== -1) {
    count++;
    pos += q.length;
  }
  return count;
});

function handleCopySql() {
  if (!renderedSqlText.value) return;
  void copyText(
    renderedSqlText.value,
    "sql-copy",
    sqlUseBound.value && activePayload.value?.boundSql
      ? "已复制已绑定参数的 SQL"
      : "已复制格式化 SQL"
  );
}

function tokenColorClass(type: HighlightTokenType): string {
  switch (type) {
    case "key":
      return "text-sky-700 dark:text-sky-300";
    case "string":
      return "text-emerald-700 dark:text-emerald-300";
    case "number":
      return "text-violet-700 dark:text-violet-300";
    case "boolean":
      return "text-amber-700 dark:text-amber-300 font-medium";
    case "null":
      return "text-slate-400 dark:text-slate-500 italic";
    case "keyword":
      return "text-sky-700 dark:text-sky-400 font-semibold";
    case "function":
      return "text-violet-700 dark:text-violet-300";
    case "param":
      return "text-rose-600 dark:text-rose-400 font-bold";
    case "comment":
      return "text-slate-400 dark:text-slate-500 italic";
    case "operator":
      return "text-amber-700 dark:text-amber-300";
    case "punct":
      return "text-slate-500 dark:text-slate-400";
    default:
      return "text-slate-800 dark:text-slate-200";
  }
}

// ============================================================
// Global Keyboard Shortcuts while Modal Open
// ============================================================

function handleKeydown(e: KeyboardEvent) {
  if (!props.open) return;
  if (e.isComposing) return;
  if (e.key === "Escape") {
    e.preventDefault();
    emit("close");
    return;
  }
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
    if (activePayload.value) {
      e.preventDefault();
      searchInputRef.value?.focus();
      searchInputRef.value?.select();
    }
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
  if (copiedTimer) clearTimeout(copiedTimer);
  if (reparseTimer) clearTimeout(reparseTimer);
});
</script>

<template>
  <Teleport to="body">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 backdrop-blur-[2px]"
      :class="fullscreen ? 'p-0' : 'p-4 sm:p-6'"
      @mousedown.self="emit('close')"
    >
      <div
        class="flex flex-col overflow-hidden border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 text-slate-900 dark:text-slate-100 shadow-2xl transition-all duration-150"
        :class="
          fullscreen
            ? 'h-screen w-screen rounded-none'
            : 'h-[86vh] w-[92vw] max-w-[1380px] rounded-2xl'
        "
      >
        <!-- Modal Header -->
        <div
          class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200 dark:border-slate-800 bg-slate-50/95 dark:bg-slate-900/90 px-4 py-2.5"
        >
          <div class="flex min-w-0 items-center gap-2.5">
            <div
              class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
              :class="
                activePayload?.kind === 'sql'
                  ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-500/20 dark:text-emerald-300'
                  : 'bg-sky-100 text-sky-700 dark:bg-sky-500/20 dark:text-sky-300'
              "
            >
              <Database v-if="activePayload?.kind === 'sql'" class="h-4 w-4" />
              <Braces v-else class="h-4 w-4" />
            </div>
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <h2 class="text-sm font-semibold text-slate-900 dark:text-slate-100 whitespace-nowrap">
                  JSON / SQL 格式化查看器
                </h2>
                <span
                  class="max-w-[260px] truncate rounded-full border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-0.5 font-mono text-[10.5px] text-slate-600 dark:text-slate-300"
                  :title="sourceLabel"
                >
                  {{ sourceLabel }}
                </span>
                <span
                  v-if="activePayload"
                  class="hidden sm:inline font-mono text-[10.5px] text-slate-400 dark:text-slate-500"
                >
                  {{ formatCharCount(activePayload.charCount) }}
                  <template v-if="activePayload.jsonStats">
                    · {{ activePayload.jsonStats.nodeCount.toLocaleString() }} 节点 · 深度
                    {{ activePayload.jsonStats.maxDepth }}
                  </template>
                </span>
              </div>
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              class="flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition whitespace-nowrap"
              :class="
                editorExpanded
                  ? 'border-sky-500/60 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
                  : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700'
              "
              @click="editorExpanded = !editorExpanded"
            >
              <FileCode2 class="h-3.5 w-3.5" />
              {{ editorExpanded ? "收起原文区" : "粘贴 / 编辑原文" }}
            </button>

            <button
              type="button"
              :title="fullscreen ? '退出全屏' : '全屏查看'"
              class="flex h-7 w-7 items-center justify-center rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
              @click="fullscreen = !fullscreen"
            >
              <Minimize2 v-if="fullscreen" class="h-3.5 w-3.5" />
              <Maximize2 v-else class="h-3.5 w-3.5" />
            </button>

            <button
              type="button"
              title="关闭 (ESC)"
              class="flex h-7 w-7 items-center justify-center rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:border-rose-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-500/20 dark:hover:text-rose-300"
              @click="emit('close')"
            >
              <X class="h-4 w-4" />
            </button>
          </div>
        </div>

        <!-- Collapsible Raw Text Paste/Edit Drawer -->
        <div
          v-if="editorExpanded"
          class="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/50 px-4 py-3"
        >
          <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2 text-[11px] text-slate-600 dark:text-slate-400">
              <span>支持直接粘贴整行 Java 日志、Feign 入参/响应 JSON、转义 JSON 或 MyBatis Preparing + Parameters</span>
              <span
                v-if="rawInput.trim()"
                class="rounded-full px-2 py-0.5 font-mono text-[10px]"
                :class="
                  payloads.length > 0
                    ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-500/20 dark:text-emerald-300'
                    : 'bg-amber-100 text-amber-700 dark:bg-amber-500/20 dark:text-amber-300'
                "
              >
                {{
                  payloads.length > 0
                    ? `已提取 ${payloads.length} 个片段`
                    : "暂未识别到 JSON / SQL"
                }}
              </span>
            </div>
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                class="flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
                @click="handlePasteFromClipboard"
              >
                <ClipboardPaste class="h-3 w-3" />
                从剪贴板粘贴
              </button>
              <button
                type="button"
                class="flex items-center gap-1 rounded-md border border-sky-500/35 bg-sky-50 dark:bg-sky-500/10 px-2 py-1 text-[11px] text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-500/20"
                @click="handleLoadDemo"
              >
                <Sparkles class="h-3 w-3" />
                填充示例
              </button>
              <button
                v-if="rawInput"
                type="button"
                class="flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-[11px] text-slate-600 dark:text-slate-300 hover:text-rose-600 dark:hover:text-rose-400"
                @click="handleClearRaw"
              >
                <Trash2 class="h-3 w-3" />
                清空
              </button>
            </div>
          </div>

          <textarea
            ref="rawTextareaRef"
            v-model="rawInput"
            rows="4"
            spellcheck="false"
            placeholder='粘贴任意单行超长 JSON、Feign 响应体（如 resp={"code":200,"data":"{\"id\":1}"}）或 MyBatis Preparing / Parameters 日志，自动剥离前缀并实时格式化...'
            class="w-full resize-y rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 font-mono text-[11.5px] leading-5 text-slate-800 dark:text-slate-200 placeholder:text-slate-400 dark:placeholder:text-slate-600 focus:border-sky-500 focus:outline-none"
            @input="handleRawInputChange"
          />
        </div>

        <!-- Multi-Fragment Selector Tabs -->
        <div
          v-if="payloads.length > 1"
          class="flex shrink-0 items-center gap-1.5 overflow-x-auto border-b border-slate-200 dark:border-slate-800 bg-slate-50/60 dark:bg-slate-900/40 px-4 py-1.5 scrollbar-slim"
        >
          <span class="shrink-0 text-[11px] text-slate-500 dark:text-slate-400 mr-1">
            提取片段 ({{ payloads.length }})：
          </span>
          <button
            v-for="item in payloads"
            :key="item.id"
            type="button"
            class="flex shrink-0 items-center gap-1.5 rounded-md border px-2.5 py-1 text-[11px] font-medium transition whitespace-nowrap"
            :class="
              item.id === activePayload?.id
                ? item.kind === 'sql'
                  ? 'border-emerald-500/60 bg-emerald-50 text-emerald-800 shadow-sm dark:bg-emerald-500/20 dark:text-emerald-200'
                  : 'border-sky-500/60 bg-sky-50 text-sky-800 shadow-sm dark:bg-sky-500/20 dark:text-sky-200'
                : 'border-slate-200 dark:border-slate-700/80 bg-white dark:bg-slate-900 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
            "
            @click="selectPayload(item.id)"
          >
            <span
              class="rounded px-1 py-0 font-mono text-[9.5px] font-bold uppercase"
              :class="
                item.kind === 'sql'
                  ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-500/25 dark:text-emerald-300'
                  : 'bg-sky-100 text-sky-700 dark:bg-sky-500/25 dark:text-sky-300'
              "
            >
              {{ item.kind }}
            </span>
            <span>{{ item.label }}</span>
            <span class="font-mono text-[10px] opacity-70">
              {{ formatCharCount(item.charCount) }}
            </span>
          </button>
        </div>

        <!-- Empty State -->
        <div
          v-if="!activePayload"
          class="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center"
        >
          <div
            class="flex h-12 w-12 items-center justify-center rounded-2xl border border-slate-200 dark:border-slate-800 bg-slate-100 dark:bg-slate-900 text-slate-400 dark:text-slate-500"
          >
            <Braces class="h-6 w-6" />
          </div>
          <div class="space-y-1">
            <p class="text-sm font-medium text-slate-700 dark:text-slate-200">
              {{
                rawInput.trim()
                  ? "未在当前文本中识别出 JSON 或 SQL 片段"
                  : "粘贴或从日志行带入超长 JSON / SQL"
              }}
            </p>
            <p class="max-w-md text-xs text-slate-500 dark:text-slate-400">
              支持自动剥离 Java 日志前缀、单行提取多个 JSON、双重转义 JSON 字符串二次展开，以及 MyBatis
              Preparing + Parameters 自动拼接美化。
            </p>
          </div>
          <div class="mt-2 flex items-center gap-2">
            <button
              type="button"
              class="flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500"
              @click="handlePasteFromClipboard"
            >
              <ClipboardPaste class="h-3.5 w-3.5" />
              从剪贴板粘贴解析
            </button>
            <button
              type="button"
              class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
              @click="handleLoadDemo"
            >
              <Sparkles class="h-3.5 w-3.5 text-sky-500" />
              加载示例体验
            </button>
          </div>
        </div>

        <!-- ============================================================ -->
        <!-- JSON VIEWER MODE -->
        <!-- ============================================================ -->
        <template v-else-if="activePayload.kind === 'json'">
          <!-- Status Banners -->
          <div
            v-if="activePayload.isRepaired"
            class="flex shrink-0 items-center gap-2 border-b border-amber-200 dark:border-amber-500/30 bg-amber-50 dark:bg-amber-500/10 px-4 py-1.5 text-[11.5px] text-amber-800 dark:text-amber-200"
          >
            <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
            <span>
              检测到该日志 JSON 可能在末尾被截断，已尽力自动补全闭合括号以供树状预览（末尾字段可能不完整）。
            </span>
          </div>
          <div
            v-else-if="!activePayload.isValid"
            class="flex shrink-0 items-center gap-2 border-b border-rose-200 dark:border-rose-500/30 bg-rose-50 dark:bg-rose-500/10 px-4 py-1.5 text-[11.5px] text-rose-700 dark:text-rose-200"
          >
            <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-rose-600 dark:text-rose-400" />
            <span class="truncate">
              JSON 语法存在错误（{{ activePayload.parseError || "无法解析" }}），已降级为语法高亮源码视图。
            </span>
          </div>
          <div
            v-else-if="activePayload.isUnescaped"
            class="flex shrink-0 items-center gap-2 border-b border-sky-200 dark:border-sky-500/30 bg-sky-50/80 dark:bg-sky-500/10 px-4 py-1.5 text-[11.5px] text-sky-800 dark:text-sky-200"
          >
            <Info class="h-3.5 w-3.5 shrink-0 text-sky-600 dark:text-sky-400" />
            <span>已自动识别转义 JSON 字符串并完成反转义解析。</span>
          </div>

          <!-- JSON Toolbar -->
          <div
            class="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/70 px-4 py-2 text-xs"
          >
            <div class="flex flex-wrap items-center gap-2">
              <!-- Tree vs Code View Toggle -->
              <div
                v-if="activePayload.isValid"
                class="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-100 dark:bg-slate-950 p-0.5 text-[11px]"
              >
                <button
                  type="button"
                  class="flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition"
                  :class="
                    jsonViewMode === 'tree'
                      ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                      : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                  "
                  @click="jsonViewMode = 'tree'"
                >
                  <Layers class="h-3 w-3" />
                  折叠树
                </button>
                <button
                  type="button"
                  class="flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition"
                  :class="
                    jsonViewMode === 'code'
                      ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                      : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                  "
                  @click="jsonViewMode = 'code'"
                >
                  <Code2 class="h-3 w-3" />
                  格式化源码
                </button>
              </div>

              <!-- Search Input + Scope -->
              <div
                class="flex items-center rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-2 py-1 focus-within:border-sky-500"
              >
                <Search class="mr-1.5 h-3.5 w-3.5 shrink-0 text-slate-400" />
                <input
                  ref="searchInputRef"
                  v-model="jsonSearchQuery"
                  type="text"
                  placeholder="搜索键名或值 (Enter 跳转)..."
                  class="w-44 sm:w-52 bg-transparent text-[11.5px] text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none"
                  @keydown="handleJsonSearchKeydown"
                />
                <button
                  v-if="jsonSearchQuery"
                  type="button"
                  class="ml-1 rounded p-0.5 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                  @click="jsonSearchQuery = ''"
                >
                  <X class="h-3 w-3" />
                </button>

                <select
                  v-if="jsonViewMode === 'tree' && activePayload.isValid"
                  v-model="jsonSearchScope"
                  title="搜索范围"
                  class="ml-1.5 border-l border-slate-200 dark:border-slate-700 bg-transparent pl-1.5 text-[11px] text-slate-600 dark:text-slate-300 focus:outline-none cursor-pointer"
                >
                  <option value="all" class="bg-white dark:bg-slate-900">键+值</option>
                  <option value="key" class="bg-white dark:bg-slate-900">仅键名</option>
                  <option value="value" class="bg-white dark:bg-slate-900">仅值</option>
                </select>
              </div>

              <!-- Search Match Counter & Stepper -->
              <div
                v-if="jsonSearchQuery.trim()"
                class="flex items-center gap-1 text-[11px]"
              >
                <template v-if="jsonViewMode === 'tree' && activePayload.isValid">
                  <span
                    class="rounded-md px-1.5 py-0.5 font-mono"
                    :class="
                      flattenedTree.totalMatchedCount > 0
                        ? 'bg-amber-100 text-amber-800 dark:bg-amber-500/20 dark:text-amber-300'
                        : 'bg-slate-100 text-slate-500 dark:bg-slate-800 dark:text-slate-400'
                    "
                  >
                    {{
                      flattenedTree.totalMatchedCount > 0
                        ? `${(activeMatchIdx < 0 ? 0 : activeMatchIdx) + 1} / ${flattenedTree.totalMatchedCount}`
                        : "0 命中"
                    }}
                  </span>
                  <button
                    v-if="flattenedTree.totalMatchedCount > 0"
                    type="button"
                    title="上一处命中 (Shift+Enter)"
                    class="rounded border border-slate-300 dark:border-slate-700 p-0.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
                    @click="stepJsonMatch(-1)"
                  >
                    <ChevronUp class="h-3.5 w-3.5" />
                  </button>
                  <button
                    v-if="flattenedTree.totalMatchedCount > 0"
                    type="button"
                    title="下一处命中 (Enter)"
                    class="rounded border border-slate-300 dark:border-slate-700 p-0.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
                    @click="stepJsonMatch(1)"
                  >
                    <ChevronDown class="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    title="开启后仅显示包含命中节点的路径分支"
                    class="flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium transition"
                    :class="
                      jsonFilterOnlyMatches
                        ? 'border-amber-500 bg-amber-50 text-amber-800 dark:bg-amber-500/20 dark:text-amber-300'
                        : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700'
                    "
                    @click="jsonFilterOnlyMatches = !jsonFilterOnlyMatches"
                  >
                    <Filter class="h-3 w-3" />
                    仅看命中分支
                  </button>
                </template>
                <span
                  v-else
                  class="rounded-md bg-amber-100 dark:bg-amber-500/20 px-1.5 py-0.5 font-mono text-amber-800 dark:text-amber-300"
                >
                  {{ jsonCodeMatchCount }} 处匹配
                </span>
              </div>
            </div>

            <div class="flex flex-wrap items-center gap-1.5">
              <!-- Depth Controls (Tree mode) -->
              <div
                v-if="jsonViewMode === 'tree' && activePayload.isValid"
                class="inline-flex items-center overflow-hidden rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-[11px]"
              >
                <button
                  type="button"
                  title="展开至第 1 层"
                  class="px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
                  @click="expandToDepth(1)"
                >
                  L1
                </button>
                <button
                  type="button"
                  title="展开至第 2 层"
                  class="border-l border-slate-200 dark:border-slate-700 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
                  @click="expandToDepth(2)"
                >
                  L2
                </button>
                <button
                  type="button"
                  title="展开至第 3 层"
                  class="border-l border-slate-200 dark:border-slate-700 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
                  @click="expandToDepth(3)"
                >
                  L3
                </button>
                <button
                  type="button"
                  title="全部展开"
                  class="border-l border-slate-200 dark:border-slate-700 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
                  @click="expandAllNodes"
                >
                  全展
                </button>
                <button
                  type="button"
                  title="全部折叠"
                  class="border-l border-slate-200 dark:border-slate-700 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
                  @click="collapseAllNodes"
                >
                  全折
                </button>
              </div>

              <button
                v-if="jsonViewMode === 'code' || !activePayload.isValid"
                type="button"
                class="flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition"
                :class="
                  jsonCodeWrap
                    ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
                    : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700'
                "
                @click="jsonCodeWrap = !jsonCodeWrap"
              >
                <WrapText class="h-3 w-3" />
                换行
              </button>

              <button
                type="button"
                class="flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
                @click="handleCopyJsonPretty"
              >
                <Check
                  v-if="copiedTag === 'json-pretty'"
                  class="h-3 w-3 text-emerald-500"
                />
                <Copy v-else class="h-3 w-3" />
                复制格式化
              </button>

              <button
                v-if="activePayload.isValid"
                type="button"
                class="flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
                @click="handleCopyJsonMinified"
              >
                <Check
                  v-if="copiedTag === 'json-min'"
                  class="h-3 w-3 text-emerald-500"
                />
                <Copy v-else class="h-3 w-3" />
                复制压缩
              </button>
            </div>
          </div>

          <!-- JSON Collapsible Tree Body -->
          <div
            v-if="jsonViewMode === 'tree' && activePayload.isValid"
            ref="treeContainerRef"
            class="flex-1 overflow-auto bg-slate-50/40 dark:bg-slate-950 px-3 py-2 font-mono text-[12px] leading-6"
          >
            <div
              v-if="flattenedTree.rows.length === 0"
              class="flex h-full items-center justify-center text-xs text-slate-500 dark:text-slate-400"
            >
              没有匹配当前筛选条件的 JSON 节点
            </div>

            <div v-else class="min-w-max">
              <div
                v-for="row in flattenedTree.rows"
                :key="row.rowKey"
                :data-json-path="row.kind === 'node' ? row.path : undefined"
                class="group/jrow relative flex items-center rounded px-1.5 transition-colors"
                :class="
                  row.kind === 'node' && row.path === activeMatchedPath && jsonSearchQuery.trim()
                    ? 'bg-amber-100/90 dark:bg-amber-500/20 ring-1 ring-amber-400/60'
                    : row.kind === 'node' && (row.matchKey || row.matchValue)
                      ? 'bg-amber-50/70 dark:bg-amber-500/10'
                      : 'hover:bg-slate-200/50 dark:hover:bg-slate-800/60'
                "
              >
                <!-- Indentation & Tree Guides -->
                <div
                  class="flex shrink-0 select-none items-stretch self-stretch"
                  :style="{ width: `${row.depth * 18}px` }"
                >
                  <span
                    v-for="d in row.depth"
                    :key="d"
                    class="inline-block w-[18px] border-l border-slate-200/90 dark:border-slate-800"
                  />
                </div>

                <!-- Closing Bracket Row -->
                <template v-if="row.kind === 'close'">
                  <span class="inline-block w-4 shrink-0" />
                  <span class="text-slate-500 dark:text-slate-400">
                    {{ row.closingToken }}{{ row.hasTrailingComma ? "," : "" }}
                  </span>
                </template>

                <!-- Load More Row (Large Container Guard) -->
                <template v-else-if="row.kind === 'loadMore'">
                  <span class="inline-block w-4 shrink-0" />
                  <div
                    class="my-0.5 inline-flex items-center gap-2 rounded-md border border-indigo-200 dark:border-indigo-500/30 bg-indigo-50/80 dark:bg-indigo-500/10 px-2.5 py-0.5 text-[11px] font-sans text-indigo-700 dark:text-indigo-300"
                  >
                    <span>
                      已展示前 {{ row.shownCount?.toLocaleString() }} /
                      {{ row.totalCount?.toLocaleString() }} 项（剩余
                      {{ row.remainingCount?.toLocaleString() }} 项）
                    </span>
                    <button
                      type="button"
                      class="font-medium underline hover:text-indigo-900 dark:hover:text-indigo-100"
                      @click="expandContainerMore(row.containerPath!, row.totalCount!, false)"
                    >
                      +200 项
                    </button>
                    <button
                      type="button"
                      class="font-medium underline hover:text-indigo-900 dark:hover:text-indigo-100"
                      @click="expandContainerMore(row.containerPath!, row.totalCount!, true)"
                    >
                      展开全部
                    </button>
                  </div>
                </template>

                <!-- Normal Node Row -->
                <template v-else>
                  <!-- Expand/Collapse Chevron -->
                  <button
                    v-if="row.isExpandable"
                    type="button"
                    class="mr-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded text-slate-400 hover:bg-slate-200 hover:text-slate-700 dark:hover:bg-slate-700 dark:hover:text-slate-200"
                    @click="toggleNodeExpand(row.path)"
                  >
                    <ChevronDown v-if="row.isExpanded" class="h-3.5 w-3.5" />
                    <ChevronRight v-else class="h-3.5 w-3.5" />
                  </button>
                  <span v-else class="mr-0.5 inline-block w-4 shrink-0" />

                  <!-- Nested Root Badge -->
                  <span
                    v-if="row.isNestedRoot"
                    class="mr-1.5 rounded border border-violet-300 dark:border-violet-500/40 bg-violet-50 dark:bg-violet-500/15 px-1 py-0 font-sans text-[10px] font-medium text-violet-700 dark:text-violet-300"
                  >
                    嵌套 JSON
                  </span>

                  <!-- Array Index -->
                  <span
                    v-if="row.arrayIndex !== null"
                    class="mr-1.5 select-none text-[11px] text-slate-400 dark:text-slate-500"
                  >
                    [{{ row.arrayIndex }}]
                  </span>

                  <!-- Object Key -->
                  <template v-if="row.keyName !== null">
                    <span class="text-sky-700 dark:text-sky-300 select-text">
                      "<template
                        v-for="(seg, sIdx) in splitHighlight(
                          row.keyName,
                          jsonSearchScope === 'value' ? '' : jsonSearchQuery
                        )"
                        :key="sIdx"
                      ><mark
                          v-if="seg.hit"
                          class="rounded-sm bg-amber-300/90 px-0.5 text-slate-950 dark:bg-amber-400/90"
                          >{{ seg.text }}</mark
                        ><template v-else>{{ seg.text }}</template></template
                      >"
                    </span>
                    <span class="mr-1.5 text-slate-500 dark:text-slate-400">:</span>
                  </template>

                  <!-- Container Value -->
                  <template v-if="row.valueType === 'object' || row.valueType === 'array'">
                    <button
                      type="button"
                      class="inline-flex items-center gap-1.5 text-left"
                      @click="row.isExpandable && toggleNodeExpand(row.path)"
                    >
                      <span class="text-slate-500 dark:text-slate-400">
                        {{ row.valueType === "array" ? "[" : "{" }}
                      </span>
                      <template v-if="!row.isExpanded">
                        <span
                          v-if="row.childCount > 0"
                          class="rounded bg-slate-200/80 dark:bg-slate-800 px-1.5 py-0 font-sans text-[10.5px] text-slate-600 dark:text-slate-400"
                        >
                          {{
                            row.valueType === "array"
                              ? `${row.childCount} 项`
                              : `${row.childCount} 字段`
                          }}
                        </span>
                        <span class="text-slate-500 dark:text-slate-400">
                          {{ row.valueType === "array" ? "]" : "}" }}{{ row.hasTrailingComma ? "," : "" }}
                        </span>
                      </template>
                      <span
                        v-else
                        class="font-sans text-[10.5px] text-slate-400 dark:text-slate-500"
                      >
                        {{
                          row.valueType === "array"
                            ? `// ${row.childCount} items`
                            : `// ${row.childCount} keys`
                        }}
                      </span>
                    </button>
                  </template>

                  <!-- Primitive Value -->
                  <template v-else>
                    <span
                      class="select-text"
                      :class="tokenColorClass(row.valueType)"
                    >
                      <template
                        v-for="(seg, sIdx) in splitHighlight(
                          formatPrimitiveDisplay(row),
                          jsonSearchScope === 'key' ? '' : jsonSearchQuery
                        )"
                        :key="sIdx"
                      >
                        <mark
                          v-if="seg.hit"
                          class="rounded-sm bg-amber-300/90 px-0.5 text-slate-950 dark:bg-amber-400/90"
                          >{{ seg.text }}</mark
                        >
                        <template v-else>{{ seg.text }}</template>
                      </template>
                    </span>
                    <span
                      v-if="row.hasTrailingComma"
                      class="text-slate-500 dark:text-slate-400"
                      >,</span
                    >

                    <!-- Inline Nested JSON String Expand Button -->
                    <button
                      v-if="row.isNestedJsonString"
                      type="button"
                      class="ml-2 inline-flex shrink-0 items-center gap-1 rounded-md border border-violet-300 dark:border-violet-500/40 bg-violet-50 dark:bg-violet-500/15 px-1.5 py-0 font-sans text-[10.5px] font-medium text-violet-700 dark:text-violet-300 hover:bg-violet-100 dark:hover:bg-violet-500/25"
                      @click.stop="toggleNestedJsonExpand(row)"
                    >
                      <UnfoldVertical class="h-3 w-3" />
                      {{ row.isNestedExpanded ? "收起嵌套 JSON" : "展开嵌套 JSON" }}
                    </button>
                  </template>

                  <!-- Sticky-Right Row Hover Quick Actions -->
                  <div
                    class="sticky right-0 ml-auto flex shrink-0 items-center gap-1 pl-3 opacity-0 transition-opacity group-hover/jrow:opacity-100"
                  >
                    <div
                      class="flex items-center gap-1 rounded-md border border-slate-200 dark:border-slate-700 bg-white/95 dark:bg-slate-900/95 px-1.5 py-0.5 font-sans text-[10.5px] shadow-sm backdrop-blur"
                    >
                      <button
                        type="button"
                        :title="`复制 JSONPath: ${displayCleanPath(row.path)}`"
                        class="rounded px-1.5 py-0.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-sky-600 dark:hover:text-sky-400"
                        @click.stop="
                          copyText(
                            displayCleanPath(row.path),
                            `path:${row.rowKey}`,
                            `已复制路径：${displayCleanPath(row.path)}`
                          )
                        "
                      >
                        {{ copiedTag === `path:${row.rowKey}` ? "已复制" : "Path" }}
                      </button>

                      <button
                        type="button"
                        title="复制当前节点值"
                        class="rounded px-1.5 py-0.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-sky-600 dark:hover:text-sky-400"
                        @click.stop="
                          copyText(
                            formatRowValueForCopy(row),
                            `val:${row.rowKey}`,
                            '已复制节点值'
                          )
                        "
                      >
                        {{ copiedTag === `val:${row.rowKey}` ? "已复制" : "复制值" }}
                      </button>

                      <button
                        v-if="canReverseSearchRow(row)"
                        type="button"
                        title="关闭弹层并在日志关键字检索中搜索此值"
                        class="flex items-center gap-0.5 rounded bg-sky-50 dark:bg-sky-500/15 px-1.5 py-0.5 font-medium text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-500/25"
                        @click.stop="handleReverseSearch(row)"
                      >
                        <Search class="h-2.5 w-2.5" />
                        搜日志
                      </button>
                    </div>
                  </div>
                </template>
              </div>
            </div>
          </div>

          <!-- JSON Formatted Code Body (also fallback for invalid JSON) -->
          <div
            v-else
            class="flex-1 overflow-auto bg-slate-50/40 dark:bg-slate-950 font-mono text-[12px] leading-6"
          >
            <div class="py-2" :class="jsonCodeWrap ? 'w-full' : 'min-w-max'">
              <div
                v-for="line in jsonCodeLines"
                :key="line.lineNumber"
                class="flex items-stretch pr-4 hover:bg-slate-200/40 dark:hover:bg-slate-900/60"
                :class="jsonCodeWrap ? 'whitespace-pre-wrap break-all' : 'whitespace-pre'"
              >
                <span
                  class="sticky left-0 z-10 w-14 shrink-0 select-none border-r border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950 pr-3 text-right text-[11px] text-slate-400 dark:text-slate-600"
                >
                  {{ line.lineNumber }}
                </span>
                <span class="min-w-0 flex-1 pl-3 select-text">
                  <span
                    v-for="(tok, tIdx) in line.tokens"
                    :key="tIdx"
                    :class="tokenColorClass(tok.type)"
                  >
                    <template
                      v-for="(seg, sIdx) in splitHighlight(tok.text, jsonSearchQuery)"
                      :key="sIdx"
                    >
                      <mark
                        v-if="seg.hit"
                        class="rounded-sm bg-amber-300/90 px-0.5 text-slate-950 dark:bg-amber-400/90"
                        >{{ seg.text }}</mark
                      >
                      <template v-else>{{ seg.text }}</template>
                    </template>
                  </span>
                </span>
              </div>
            </div>
          </div>
        </template>

        <!-- ============================================================ -->
        <!-- SQL VIEWER MODE -->
        <!-- ============================================================ -->
        <template v-else-if="activePayload.kind === 'sql'">
          <!-- Warning Banner if parameter count mismatched -->
          <div
            v-if="activePayload.unmatchedParamWarning"
            class="flex shrink-0 items-center gap-2 border-b border-amber-200 dark:border-amber-500/30 bg-amber-50 dark:bg-amber-500/10 px-4 py-1.5 text-[11.5px] text-amber-800 dark:text-amber-200"
          >
            <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
            <span>{{ activePayload.unmatchedParamWarning }}</span>
          </div>

          <!-- SQL Toolbar -->
          <div
            class="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/70 px-4 py-2 text-xs"
          >
            <div class="flex flex-wrap items-center gap-2">
              <!-- Read-only vs Write Safety Badge -->
              <span
                class="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium"
                :class="
                  activePayload.isReadOnly
                    ? 'border-emerald-300 bg-emerald-50 text-emerald-700 dark:border-emerald-500/35 dark:bg-emerald-500/15 dark:text-emerald-300'
                    : 'border-amber-300 bg-amber-50 text-amber-800 dark:border-amber-500/35 dark:bg-amber-500/15 dark:text-amber-300'
                "
              >
                <ShieldCheck v-if="activePayload.isReadOnly" class="h-3.5 w-3.5" />
                <ShieldAlert v-else class="h-3.5 w-3.5" />
                {{
                  activePayload.isReadOnly
                    ? `只读查询 (${activePayload.sqlOperation || "SELECT"})`
                    : `写操作 SQL (${activePayload.sqlOperation || "WRITE"})`
                }}
              </span>

              <!-- MyBatis Bound vs Raw Toggle -->
              <div
                v-if="activePayload.boundSql"
                class="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-100 dark:bg-slate-950 p-0.5 text-[11px]"
              >
                <button
                  type="button"
                  class="rounded-md px-2.5 py-1 font-medium transition"
                  :class="
                    sqlUseBound
                      ? 'bg-white text-emerald-700 shadow-sm dark:bg-slate-800 dark:text-emerald-300'
                      : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                  "
                  @click="sqlUseBound = true"
                >
                  已绑定参数 ({{ activePayload.params?.length ?? 0 }})
                </button>
                <button
                  type="button"
                  class="rounded-md px-2.5 py-1 font-medium transition"
                  :class="
                    !sqlUseBound
                      ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                      : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                  "
                  @click="sqlUseBound = false"
                >
                  原始占位符 (?)
                </button>
              </div>

              <!-- Pretty vs Minified -->
              <div
                class="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-100 dark:bg-slate-950 p-0.5 text-[11px]"
              >
                <button
                  type="button"
                  class="rounded-md px-2 py-1 font-medium transition"
                  :class="
                    sqlFormatMode === 'pretty'
                      ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                      : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                  "
                  @click="sqlFormatMode = 'pretty'"
                >
                  美化排版
                </button>
                <button
                  type="button"
                  class="rounded-md px-2 py-1 font-medium transition"
                  :class="
                    sqlFormatMode === 'minified'
                      ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                      : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                  "
                  @click="sqlFormatMode = 'minified'"
                >
                  单行压缩
                </button>
              </div>

              <!-- SQL Search -->
              <div
                class="flex items-center rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-2 py-1 focus-within:border-sky-500"
              >
                <Search class="mr-1.5 h-3.5 w-3.5 shrink-0 text-slate-400" />
                <input
                  ref="searchInputRef"
                  v-model="sqlSearchQuery"
                  type="text"
                  placeholder="高亮表名/字段/条件..."
                  class="w-40 bg-transparent text-[11.5px] text-slate-800 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none"
                />
                <button
                  v-if="sqlSearchQuery"
                  type="button"
                  class="ml-1 rounded p-0.5 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                  @click="sqlSearchQuery = ''"
                >
                  <X class="h-3 w-3" />
                </button>
              </div>
              <span
                v-if="sqlSearchQuery.trim()"
                class="rounded-md bg-amber-100 dark:bg-amber-500/20 px-1.5 py-0.5 font-mono text-[11px] text-amber-800 dark:text-amber-300"
              >
                {{ sqlSearchMatchCount }} 处
              </span>
            </div>

            <div class="flex items-center gap-1.5">
              <button
                v-if="(activePayload.params?.length ?? 0) > 0"
                type="button"
                class="rounded-md border px-2 py-1 text-[11px] transition"
                :class="
                  sqlShowParams
                    ? 'border-emerald-500/50 bg-emerald-50 text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300'
                    : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700'
                "
                @click="sqlShowParams = !sqlShowParams"
              >
                参数明细 ({{ activePayload.params?.length }})
              </button>

              <button
                type="button"
                class="flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition"
                :class="
                  sqlWordWrap
                    ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
                    : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700'
                "
                @click="sqlWordWrap = !sqlWordWrap"
              >
                <WrapText class="h-3 w-3" />
                换行
              </button>

              <button
                type="button"
                class="flex items-center gap-1 rounded-md bg-emerald-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-500"
                @click="handleCopySql"
              >
                <Check v-if="copiedTag === 'sql-copy'" class="h-3 w-3" />
                <Copy v-else class="h-3 w-3" />
                {{ copiedTag === "sql-copy" ? "已复制" : "复制 SQL" }}
              </button>
            </div>
          </div>

          <!-- MyBatis Parameter List Strip -->
          <div
            v-if="sqlShowParams && (activePayload.params?.length ?? 0) > 0"
            class="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-900/50 px-4 py-2 text-[11px]"
          >
            <span class="font-medium text-slate-500 dark:text-slate-400">
              绑定参数：
            </span>
            <button
              v-for="p in activePayload.params"
              :key="p.index"
              type="button"
              :title="`点击复制参数值：${p.rawValue}`"
              class="inline-flex items-center gap-1 rounded-md border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800/90 px-2 py-0.5 font-mono text-[11px] text-slate-700 dark:text-slate-200 hover:border-sky-400 dark:hover:border-sky-500"
              @click="copyText(p.rawValue, `param:${p.index}`, `已复制参数 #${p.index}`)"
            >
              <span class="text-slate-400 dark:text-slate-500">#{{ p.index }}</span>
              <span class="max-w-[200px] truncate text-emerald-700 dark:text-emerald-300">
                {{ p.sqlLiteral }}
              </span>
              <span class="text-[10px] text-slate-400 dark:text-slate-500">
                ({{ p.typeName }})
              </span>
            </button>
          </div>

          <!-- Highlighted SQL Body -->
          <div
            class="flex-1 overflow-auto bg-slate-50/40 dark:bg-slate-950 font-mono text-[12px] leading-6"
          >
            <div class="py-2" :class="sqlWordWrap ? 'w-full' : 'min-w-max'">
              <div
                v-for="line in sqlCodeLines"
                :key="line.lineNumber"
                class="flex items-stretch pr-4 hover:bg-slate-200/40 dark:hover:bg-slate-900/60"
                :class="sqlWordWrap ? 'whitespace-pre-wrap break-all' : 'whitespace-pre'"
              >
                <span
                  class="sticky left-0 z-10 w-14 shrink-0 select-none border-r border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950 pr-3 text-right text-[11px] text-slate-400 dark:text-slate-600"
                >
                  {{ line.lineNumber }}
                </span>
                <span class="min-w-0 flex-1 pl-3 select-text">
                  <span
                    v-for="(tok, tIdx) in line.tokens"
                    :key="tIdx"
                    :class="tokenColorClass(tok.type)"
                  >
                    <template
                      v-for="(seg, sIdx) in splitHighlight(tok.text, sqlSearchQuery)"
                      :key="sIdx"
                    >
                      <mark
                        v-if="seg.hit"
                        class="rounded-sm bg-amber-300/90 px-0.5 text-slate-950 dark:bg-amber-400/90"
                        >{{ seg.text }}</mark
                      >
                      <template v-else>{{ seg.text }}</template>
                    </template>
                  </span>
                </span>
              </div>
            </div>
          </div>
        </template>
      </div>
    </div>
  </Teleport>
</template>
