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
  Search,
  Loader2,
  X,
  Copy,
  Check,
  Sparkles,
  ChevronUp,
  ChevronDown,
  ChevronRight,
  AlertCircle,
  FileSearch,
  Files,
  ArrowUp,
  ArrowDown,
  Clock,
  History,
  GitBranch,
  Cpu,
  Filter,
  RotateCcw,
  Ban,
  WrapText,
  CornerDownRight,
  Download,
  Bookmark,
  Layers,
  Trash2,
  Wand2,
  AlertTriangle,
  Braces,
  Database,
} from "lucide-vue-next";
import {
  exportFilteredLog,
  exportLogLinesByNumbers,
  exportLogSnippet,
  generateAiSearchFilter,
  loadLogLinesByNumbers,
  pickSaveLogPath,
  readLogContext,
  searchLogKeywords,
} from "../api/tauri";
import type {
  AiSearchFilterResult,
  AppConfig,
  ErrorCluster,
  FileLineTarget,
  HighlightSpan,
  LogContextResult,
  LogSearchMatch,
  LogSearchResult,
  LogSourceEntry,
  PayloadViewerRequest,
} from "../types";
import {
  extractFileBaseName,
  fileDotClass,
  filePillClass,
} from "../utils/fileColors";
import {
  detectLinePayloadKind,
  isMyBatisSqlLine,
  type PayloadKind,
} from "../utils/payloadFormatter";

interface TextSegment {
  text: string;
  highlight: boolean;
  colorIndex: number;
}

interface SearchHistoryItem {
  id: string;
  query: string;
  caseSensitive: boolean;
  useRegex: boolean;
  level: string;
  excludeQuery: string;
  timeStart: string;
  timeEnd: string;
}

interface ClusterFocusState {
  clusterId: string;
  exceptionType: string;
  shortException: string;
  locationLabel: string;
  totalCount: number;
  occurrenceLines: number[];
  fileTargets: FileLineTarget[];
  highlightQuery: string;
}

interface BookmarkEntry {
  fileKey: string;
  filePath: string | null;
  lineNumber: number;
}

interface MatchGroup {
  key: string;
  filePath: string | null;
  fileName: string;
  sourceId: string | null;
  colorIndex: number;
  items: Array<{ match: LogSearchMatch; flatIndex: number }>;
}

const HISTORY_STORAGE_KEY = "logpilot-search-history-v1";
const MAX_HISTORY_ITEMS = 10;
const BROWSE_PAGE_SIZE = 200;
// 自动装载 条数
const BROWSE_AUTO_LOAD_LIMIT = 1000;

const HIGHLIGHT_CLASSES = [
  "bg-amber-300/90 text-slate-950 dark:bg-amber-400/85 dark:text-slate-950",
  "bg-emerald-300/90 text-slate-950 dark:bg-emerald-400/85 dark:text-slate-950",
  "bg-fuchsia-300/90 text-slate-950 dark:bg-fuchsia-400/85 dark:text-slate-950",
  "bg-sky-300/90 text-slate-950 dark:bg-sky-400/85 dark:text-slate-950",
  "bg-violet-300/90 text-slate-950 dark:bg-violet-400/85 dark:text-slate-950",
] as const;

const LEVEL_OPTIONS = [
  { value: "", label: "全部" },
  { value: "ERROR", label: "ERROR" },
  { value: "WARN", label: "WARN" },
  { value: "INFO", label: "INFO" },
  { value: "DEBUG", label: "DEBUG" },
] as const;

const IGNORED_TRACE_VALUES = new Set([
  "ignored_trace",
  "n/a",
  "null",
  "none",
  "undefined",
  "-",
]);

interface AiFilterExampleItem {
  id: string;
  title: string;
  prompt: string;
  tag: string;
  category: "combo" | "regex";
}

const AI_FILTER_EXAMPLES: AiFilterExampleItem[] = [
  {
    id: "combo-timeout-feign",
    title: "时间窗 + 超时 / Feign + 排除噪音",
    prompt:
      "查找 10:30 到 10:45 之间报销单超时或 Feign 失败的错误日志，排除心跳和缓存刷新",
    tag: "组合",
    category: "combo",
  },
  {
    id: "combo-npe-sql",
    title: "空指针与数据库异常",
    prompt: "排查空指针或数据库 SQL 异常的 ERROR 日志",
    tag: "ERROR",
    category: "combo",
  },
  {
    id: "combo-warn-retry",
    title: "慢请求与重试告警",
    prompt: "查找 WARN 级别的慢请求或重试日志，排除缓存和健康检查",
    tag: "WARN",
    category: "combo",
  },
  {
    id: "combo-pool-deadlock",
    title: "连接池耗尽与数据库死锁",
    prompt: "查找数据库连接池耗尽、死锁或锁等待超时的错误日志",
    tag: "DB / 并发",
    category: "combo",
  },
  {
    id: "regex-slow-5xx",
    title: "耗时阈值与 5xx 状态码",
    prompt: "用正则查找耗时超过 3000ms 或返回 5xx 状态码的日志，排除心跳",
    tag: "正则",
    category: "regex",
  },
  {
    id: "regex-bill-no",
    title: "单据号 / 业务编码规则",
    prompt: "用正则查找单号以 BX2026 开头、后接 6 位以上数字的日志",
    tag: "正则",
    category: "regex",
  },
  {
    id: "regex-same-line-and",
    title: "同行先后组合（AND 匹配）",
    prompt:
      "用正则查找同一行里先出现 Feign 再出现 timeout 或 504 的 ERROR 日志",
    tag: "正则",
    category: "regex",
  },
  {
    id: "regex-json-biz-code",
    title: "业务 JSON 非正常返回码",
    prompt: "用正则查找日志中 JSON 返回 code 不等于 200 且不等于 0 的记录",
    tag: "正则",
    category: "regex",
  },
];

const AI_COMBO_EXAMPLES = AI_FILTER_EXAMPLES.filter(
  (item) => item.category === "combo"
);
const AI_REGEX_EXAMPLES = AI_FILTER_EXAMPLES.filter(
  (item) => item.category === "regex"
);

const props = defineProps<{
  filePath: string | null;
  rawText: string | null;
  fileName: string | null;
  logSources?: LogSourceEntry[];
  activeScope?: string;
  config: AppConfig;
  clusters?: ErrorCluster[];
}>();

const emit = defineEmits<{
  (e: "update:scope", scope: string): void;
  (
    e: "diagnose-snippet",
    payload: {
      snippetText: string;
      targetLine: number;
      startLine: number;
      keyword: string;
    }
  ): void;
  (e: "analyze-trace", traceId: string): void;
  (e: "open-payload-viewer", payload: PayloadViewerRequest): void;
  (e: "toast", message: string): void;
}>();

const query = ref("");
const caseSensitive = ref(false);
const useRegex = ref(false);
const levelFilter = ref<string>("");
const excludeQuery = ref("");
const timeStart = ref("");
const timeEnd = ref("");
const goToLineInput = ref("");

const wordWrap = ref(false);
const historyItems = ref<SearchHistoryItem[]>(loadHistory());

const searching = ref(false);
const exporting = ref(false);
const searchError = ref<string | null>(null);
const searchResult = ref<LogSearchResult | null>(null);
const activeClusterFocus = ref<ClusterFocusState | null>(null);

const selectedMatchIdx = ref<number>(-1);
const inspectedLineNumber = ref<number | null>(null);
const selectedSelectionText = ref<string>("");
const selectedRawSnippet = ref<string>("");

// Line-range selection (click start line + Shift+click end line)
const rangeStartLine = ref<number | null>(null);
const rangeEndLine = ref<number | null>(null);

// Bookmarked entries (file + lineNumber) for cross-file comparison / quick jumping
const bookmarkedEntries = ref<BookmarkEntry[]>([]);
const activeBookmarkCursor = ref<number>(-1);

const contextLoading = ref(false);
const contextError = ref<string | null>(null);
const contextResult = ref<LogContextResult | null>(null);
const currentContextTarget = ref<number | null>(null);
const activeContextFilePath = ref<string | null>(null);
const activeContextRawText = ref<string | null>(null);
const browseMode = ref(false);
const browseFileId = ref<string>("");
const collapsedGroups = ref<Set<string>>(new Set());
const searchViewMode = ref<"grouped" | "timeline">("grouped");
const beforeLines = ref(30);
const afterLines = ref(50);
let contextRequestSeq = 0;

const copiedContext = ref(false);
const splitPercent = ref(38);
const draggingSplit = ref(false);

const splitContainerRef = ref<HTMLElement | null>(null);
const contextScrollRef = ref<HTMLElement | null>(null);
const matchListRef = ref<HTMLElement | null>(null);
const aiFilterInputRef = ref<HTMLInputElement | null>(null);
const aiExampleMenuRef = ref<HTMLElement | null>(null);

const aiFilterOpen = ref(false);
const aiExampleMenuOpen = ref(false);
const aiFilterPrompt = ref("");
const aiFilterLoading = ref(false);
const aiFilterError = ref<string | null>(null);
const aiFilterResult = ref<AiSearchFilterResult | null>(null);

const allSources = computed<LogSourceEntry[]>(() => props.logSources ?? []);

const isMultiFileLoaded = computed(() => allSources.value.length > 1);

const GROUP_SCOPE_PREFIX = "group:";

const scopedSources = computed<LogSourceEntry[]>(() => {
  const list = allSources.value;
  if (list.length === 0) return [];
  const scope = props.activeScope || "all";
  if (scope === "all") return list;
  if (scope.startsWith(GROUP_SCOPE_PREFIX)) {
    const gid = scope.slice(GROUP_SCOPE_PREFIX.length);
    const matched = list.filter((s) => s.groupId === gid);
    return matched.length > 0 ? matched : list;
  }
  const found = list.find((s) => s.id === scope);
  return found ? [found] : list;
});

interface ScopeDropdownGroup {
  groupId: string;
  groupName: string;
  items: LogSourceEntry[];
}

const scopeDropdownStructure = computed(() => {
  const groups: ScopeDropdownGroup[] = [];
  const byId = new Map<string, ScopeDropdownGroup>();
  const standalone: LogSourceEntry[] = [];
  for (const src of allSources.value) {
    if (src.groupId) {
      let grp = byId.get(src.groupId);
      if (!grp) {
        grp = {
          groupId: src.groupId,
          groupName: src.groupName || "归档分组",
          items: [],
        };
        byId.set(src.groupId, grp);
        groups.push(grp);
      }
      grp.items.push(src);
    } else {
      standalone.push(src);
    }
  }
  return { groups, standalone };
});

const scopedFilePaths = computed<string[]>(() =>
  scopedSources.value
    .map((s) => s.filePath)
    .filter((p): p is string => Boolean(p && p.trim()))
);

const hasLogSource = computed(
  () =>
    scopedSources.value.length > 0 ||
    Boolean(props.filePath?.trim()) ||
    Boolean(props.rawText?.length)
);

function findSourceByFilePath(path: string | null | undefined): LogSourceEntry | null {
  if (!path) return null;
  return allSources.value.find((s) => s.filePath === path) ?? null;
}

const activeContextFileName = computed<string>(() => {
  if (activeContextFilePath.value) {
    const src = findSourceByFilePath(activeContextFilePath.value);
    return src?.fileName ?? extractFileBaseName(activeContextFilePath.value);
  }
  const pasteSrc = scopedSources.value.find(
    (s) => s.kind === "paste" && s.rawText === activeContextRawText.value
  );
  if (pasteSrc) return pasteSrc.fileName;
  return props.fileName || "粘贴日志文本";
});

const activeContextColorIndex = computed<number>(() => {
  const src = findSourceByFilePath(activeContextFilePath.value);
  if (src) return src.colorIndex;
  const first = scopedSources.value[0];
  return first?.colorIndex ?? 0;
});

const groupedMatches = computed<MatchGroup[]>(() => {
  const res = searchResult.value;
  if (!res || res.matches.length === 0) return [];

  const groups: MatchGroup[] = [];
  const byKey = new Map<string, MatchGroup>();

  res.matches.forEach((m, flatIndex) => {
    const key = m.filePath || "__single__";
    let group = byKey.get(key);
    if (!group) {
      const src = findSourceByFilePath(m.filePath);
      const fallbackSrc = !m.filePath ? scopedSources.value[0] : null;
      const fname =
        m.fileName ||
        src?.fileName ||
        (m.filePath ? extractFileBaseName(m.filePath) : fallbackSrc?.fileName || props.fileName || "当前日志");
      group = {
        key,
        filePath: m.filePath ?? null,
        fileName: fname,
        sourceId: src?.id ?? fallbackSrc?.id ?? null,
        colorIndex: src?.colorIndex ?? fallbackSrc?.colorIndex ?? groups.length,
        items: [],
      };
      byKey.set(key, group);
      groups.push(group);
    }
    group.items.push({ match: m, flatIndex });
  });

  return groups;
});

const showFileGroups = computed(
  () =>
    groupedMatches.value.length > 1 ||
    (isMultiFileLoaded.value && scopedSources.value.length > 1)
);

interface TimelineMatchRow {
  match: LogSearchMatch;
  flatIndex: number;
  fileName: string;
  shortLabel: string;
  colorIndex: number;
  sliceOrder: number;
}

function buildShortSliceLabel(fileName: string): string {
  const stripped = fileName.replace(/(\.gz|\.log|\.txt|\.out)+$/i, "");
  if (stripped.length <= 18) return stripped;
  return `…${stripped.slice(-17)}`;
}

const timelineMatches = computed<TimelineMatchRow[]>(() => {
  const res = searchResult.value;
  if (!res || res.matches.length === 0) return [];

  const orderByPath = new Map<string, number>();
  scopedSources.value.forEach((src, i) => {
    if (src.filePath) orderByPath.set(src.filePath, i);
  });

  const rows: TimelineMatchRow[] = res.matches.map((m, flatIndex) => {
    const src = findSourceByFilePath(m.filePath);
    const fname =
      m.fileName ||
      src?.fileName ||
      (m.filePath ? extractFileBaseName(m.filePath) : props.fileName || "当前日志");
    const sliceOrder = m.filePath ? (orderByPath.get(m.filePath) ?? 9999) : 0;
    return {
      match: m,
      flatIndex,
      fileName: fname,
      shortLabel: buildShortSliceLabel(fname),
      colorIndex: src?.colorIndex ?? sliceOrder,
      sliceOrder,
    };
  });

  rows.sort((a, b) => {
    const ta = a.match.timestamp ?? "";
    const tb = b.match.timestamp ?? "";
    if (ta && tb && ta !== tb) {
      return ta < tb ? -1 : 1;
    }
    if (a.sliceOrder !== b.sliceOrder) {
      return a.sliceOrder - b.sliceOrder;
    }
    if (a.match.lineNumber !== b.match.lineNumber) {
      return a.match.lineNumber - b.match.lineNumber;
    }
    return a.flatIndex - b.flatIndex;
  });

  return rows;
});

const adjacentSlices = computed<{
  prev: LogSourceEntry | null;
  next: LogSourceEntry | null;
}>(() => {
  const curPath = activeContextFilePath.value;
  if (!curPath) return { prev: null, next: null };
  const fileSlices = scopedSources.value.filter((s) => Boolean(s.filePath));
  if (fileSlices.length < 2) return { prev: null, next: null };
  const idx = fileSlices.findIndex((s) => s.filePath === curPath);
  if (idx < 0) return { prev: null, next: null };
  return {
    prev: idx > 0 ? fileSlices[idx - 1] : null,
    next: idx < fileSlices.length - 1 ? fileSlices[idx + 1] : null,
  };
});

async function jumpToAdjacentSlice(
  target: LogSourceEntry,
  edge: "start" | "end"
) {
  if (!target.filePath) return;
  activeContextFilePath.value = target.filePath;
  activeContextRawText.value = null;
  if (browseMode.value) {
    browseFileId.value = target.id;
  }
  const targetLine =
    edge === "end" ? Math.max(1, target.scanResult.totalLines) : 1;
  currentContextTarget.value = targetLine;
  inspectedLineNumber.value = targetLine;
  clearRangeSelection();
  beforeLines.value = edge === "end" ? 60 : 0;
  afterLines.value = edge === "end" ? 20 : browseMode.value ? BROWSE_PAGE_SIZE - 1 : 80;
  await loadContext(targetLine, true);
}

const allGroupsCollapsed = computed(
  () =>
    groupedMatches.value.length > 0 &&
    groupedMatches.value.every((g) => collapsedGroups.value.has(g.key))
);

function toggleGroupCollapse(key: string) {
  const next = new Set(collapsedGroups.value);
  if (next.has(key)) {
    next.delete(key);
  } else {
    next.add(key);
  }
  collapsedGroups.value = next;
}

function toggleAllGroupsCollapse() {
  if (allGroupsCollapsed.value) {
    collapsedGroups.value = new Set();
  } else {
    collapsedGroups.value = new Set(groupedMatches.value.map((g) => g.key));
  }
}

function handleScopeDropdownChange(e: Event) {
  const value = (e.target as HTMLSelectElement).value;
  emit("update:scope", value);
}

function handleBrowseFileDropdownChange(e: Event) {
  const id = (e.target as HTMLSelectElement).value;
  void loadFullLogFromStart(id);
}

const isOnlineAiConfigured = computed(() => {
  if (props.config?.apiKey?.trim()) return true;
  const base = props.config?.apiBaseUrl || "";
  return /localhost|127\.0\.0\.1|\[::1\]/i.test(base);
});

const topExceptionNames = computed<string[]>(() => {
  const list = props.clusters ?? [];
  const names: string[] = [];
  for (const c of list) {
    const short = shortExceptionName(c.exceptionType).trim();
    if (!short || short === "ApplicationErrorLog") continue;
    if (!names.some((existing) => existing.toLowerCase() === short.toLowerCase())) {
      names.push(short);
      if (names.length >= 10) break;
    }
  }
  return names;
});

const hasActiveFilters = computed(
  () =>
    Boolean(levelFilter.value) ||
    Boolean(excludeQuery.value.trim()) ||
    Boolean(timeStart.value.trim()) ||
    Boolean(timeEnd.value.trim())
);

const normalizedRange = computed<{ start: number; end: number } | null>(() => {
  if (rangeStartLine.value === null || rangeEndLine.value === null) return null;
  const start = Math.min(rangeStartLine.value, rangeEndLine.value);
  const end = Math.max(rangeStartLine.value, rangeEndLine.value);
  return { start, end };
});

const selectedRangeLines = computed(() => {
  const range = normalizedRange.value;
  if (!range || !contextResult.value) return [];
  return contextResult.value.lines.filter(
    (l) => l.lineNumber >= range.start && l.lineNumber <= range.end
  );
});

const sortedBookmarks = computed(() =>
  [...bookmarkedEntries.value].sort((a, b) => {
    if (a.fileKey !== b.fileKey) return a.fileKey.localeCompare(b.fileKey);
    return a.lineNumber - b.lineNumber;
  })
);

const currentContextFileKey = computed(
  () => activeContextFilePath.value || "__raw__"
);

const bookmarkSet = computed(
  () =>
    new Set(
      bookmarkedEntries.value
        .filter((b) => b.fileKey === currentContextFileKey.value)
        .map((b) => b.lineNumber)
    )
);

const showUpperMatchList = computed(
  () => Boolean(searchResult.value && searchResult.value.matches.length > 0)
);

// Detect TraceId and Thread Name from the inspected context line (or nearest header line above it)
const detectedIdentifiers = computed(() => {
  const result = contextResult.value;
  if (!result || result.lines.length === 0) {
    return { traceId: null as string | null, threadName: null as string | null };
  }

  const focusLineNum = inspectedLineNumber.value ?? result.targetLine;
  const focusIdx = result.lines.findIndex((l) => l.lineNumber === focusLineNum);
  if (focusIdx < 0) {
    return { traceId: null as string | null, threadName: null as string | null };
  }

  let traceId: string | null = null;
  let threadName: string | null = null;

  const minIdx = Math.max(0, focusIdx - 6);
  for (let i = focusIdx; i >= minIdx; i--) {
    const text = result.lines[i].content;
    if (!traceId) {
      traceId = extractTraceId(text);
    }
    if (!threadName) {
      threadName = extractThreadName(text);
    }
    if (traceId && threadName) break;
  }

  return { traceId, threadName };
});

function highlightClass(colorIndex: number): string {
  return HIGHLIGHT_CLASSES[colorIndex % HIGHLIGHT_CLASSES.length];
}

function extractTraceId(line: string): string | null {
  const match = line.match(
    /(?:traceId|trace_id|X-Trace-Id|TID)\s*[:=]\s*([A-Za-z0-9._-]{4,80})/i
  );
  if (!match) return null;
  const val = match[1].trim();
  if (!val || IGNORED_TRACE_VALUES.has(val.toLowerCase())) {
    return null;
  }
  return val;
}

function extractThreadName(line: string): string | null {
  const match = line.match(
    /\[((?:http|https|nio|XNIO|Dubbo|pool|async|task|scheduling|xxl-job|lettuce|redisson|kafka|rocketmq|reactor|ForkJoinPool|Catalina|ajp|grpc|undertow)[^\]\s]{0,60}|[\w-]+-(?:exec|thread|worker|pool)-\d[\w-]{0,30}|main)\]/i
  );
  if (!match) return null;
  return match[1].trim() || null;
}

function loadHistory(): SearchHistoryItem[] {
  try {
    const raw = window.localStorage.getItem(HISTORY_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.slice(0, MAX_HISTORY_ITEMS);
  } catch {
    return [];
  }
}

function persistHistory(items: SearchHistoryItem[]) {
  try {
    window.localStorage.setItem(HISTORY_STORAGE_KEY, JSON.stringify(items));
  } catch {
    // ignore storage errors
  }
}

function recordHistory() {
  const q = query.value.trim();
  const lvl = levelFilter.value;
  const ex = excludeQuery.value.trim();
  const ts = timeStart.value.trim();
  const te = timeEnd.value.trim();
  if (!q && !lvl && !ex && !ts && !te) return;

  const signature = `${q}|${caseSensitive.value}|${useRegex.value}|${lvl}|${ex}|${ts}|${te}`;
  const next: SearchHistoryItem[] = [
    {
      id: signature,
      query: q,
      caseSensitive: caseSensitive.value,
      useRegex: useRegex.value,
      level: lvl,
      excludeQuery: ex,
      timeStart: ts,
      timeEnd: te,
    },
    ...historyItems.value.filter((item) => item.id !== signature),
  ].slice(0, MAX_HISTORY_ITEMS);

  historyItems.value = next;
  persistHistory(next);
}

function formatHistoryLabel(item: SearchHistoryItem): string {
  const parts: string[] = [];
  if (item.query) parts.push(item.query);
  if (item.level) parts.push(`[${item.level}]`);
  if (item.timeStart || item.timeEnd) {
    parts.push(`${item.timeStart || ".."}~${item.timeEnd || ".."}`);
  }
  if (item.excludeQuery) parts.push(`-${item.excludeQuery}`);
  return parts.join(" ");
}

function applyHistoryItem(item: SearchHistoryItem) {
  activeClusterFocus.value = null;
  query.value = item.query;
  caseSensitive.value = item.caseSensitive;
  useRegex.value = item.useRegex;
  levelFilter.value = item.level;
  excludeQuery.value = item.excludeQuery;
  timeStart.value = item.timeStart;
  timeEnd.value = item.timeEnd;
  handleSearch();
}

function removeHistoryItem(id: string) {
  const next = historyItems.value.filter((item) => item.id !== id);
  historyItems.value = next;
  persistHistory(next);
}

function clearHistory() {
  historyItems.value = [];
  persistHistory([]);
}

function resetFilters() {
  levelFilter.value = "";
  excludeQuery.value = "";
  timeStart.value = "";
  timeEnd.value = "";
  aiFilterResult.value = null;
  if (!hasLogSource.value) return;
  if (query.value.trim()) {
    void handleSearch();
  } else {
    void loadFullLogFromStart();
  }
}

function toggleAiFilterPanel() {
  aiFilterOpen.value = !aiFilterOpen.value;
  aiExampleMenuOpen.value = false;
  aiFilterError.value = null;
  if (aiFilterOpen.value) {
    nextTick(() => {
      aiFilterInputRef.value?.focus();
    });
  }
}

function toggleAiExampleMenu() {
  aiExampleMenuOpen.value = !aiExampleMenuOpen.value;
}

watch(aiFilterOpen, (open) => {
  if (!open) {
    aiExampleMenuOpen.value = false;
  }
});

function handleDocumentClick(e: MouseEvent) {
  if (!aiExampleMenuOpen.value) return;
  const menuEl = aiExampleMenuRef.value;
  if (menuEl && !menuEl.contains(e.target as Node)) {
    aiExampleMenuOpen.value = false;
  }
}

function fillAiExample(example: string) {
  aiFilterPrompt.value = example;
  aiExampleMenuOpen.value = false;
  aiFilterError.value = null;
  nextTick(() => {
    aiFilterInputRef.value?.focus();
  });
}

async function runAiExample(example: string) {
  aiFilterPrompt.value = example;
  aiExampleMenuOpen.value = false;
  await handleGenerateAiFilter();
}

async function handleGenerateAiFilter() {
  aiExampleMenuOpen.value = false;
  const prompt = aiFilterPrompt.value.trim();
  if (!prompt) {
    aiFilterError.value = "请输入自然语言描述，例如：查找 10:30 到 10:45 之间超时的 ERROR 日志";
    return;
  }
  if (!hasLogSource.value) {
    aiFilterError.value = "请先在左侧拖入日志文件、粘贴堆栈或加载演示样例";
    return;
  }

  aiFilterLoading.value = true;
  aiFilterError.value = null;
  searchError.value = null;

  try {
    const res = await generateAiSearchFilter({
      filePath: scopedFilePaths.value.length === 1 ? scopedFilePaths.value[0] : props.filePath,
      filePaths: scopedFilePaths.value.length > 0 ? scopedFilePaths.value : null,
      rawText: scopedFilePaths.value.length === 0 ? props.rawText : null,
      naturalQuery: prompt,
      topExceptions: topExceptionNames.value,
      config: props.config,
    });

    aiFilterResult.value = res;
    activeClusterFocus.value = null;
    query.value = res.query;
    levelFilter.value = res.level;
    excludeQuery.value = res.excludeQuery;
    timeStart.value = res.timeStart;
    timeEnd.value = res.timeEnd;
    useRegex.value = res.useRegex;
    caseSensitive.value = res.caseSensitive;

    await handleSearch();
  } catch (err) {
    aiFilterError.value = String(err);
  } finally {
    aiFilterLoading.value = false;
  }
}

function handleSelectLevel(lvl: string) {
  levelFilter.value = lvl;
  if (!hasLogSource.value) return;
  if (query.value.trim() || hasActiveFilters.value) {
    void handleSearch();
  } else {
    void loadFullLogFromStart();
  }
}

function trackIdentifier(term: string) {
  activeClusterFocus.value = null;
  query.value = term;
  useRegex.value = false;
  caseSensitive.value = false;
  levelFilter.value = "";
  excludeQuery.value = "";
  selectedSelectionText.value = "";
  handleSearch();
}

function shortExceptionName(full: string): string {
  const idx = full.lastIndexOf(".");
  return idx >= 0 ? full.slice(idx + 1) : full;
}

function clearClusterFocus() {
  activeClusterFocus.value = null;
  searchResult.value = null;
  searchError.value = null;
  selectedMatchIdx.value = -1;
  inspectedLineNumber.value = null;
  currentContextTarget.value = null;
  selectedSelectionText.value = "";
  clearRangeSelection();
  contextResult.value = null;
  contextError.value = null;
  if (hasLogSource.value && !query.value.trim() && !hasActiveFilters.value) {
    void loadFullLogFromStart();
  }
}

/** 清空当前搜索结果并回到从第 1 行浏览全文（保留关键字与筛选条件，便于调整后重新检索） */
function clearSearchResults() {
  activeClusterFocus.value = null;
  searchResult.value = null;
  searchError.value = null;
  selectedMatchIdx.value = -1;
  inspectedLineNumber.value = null;
  currentContextTarget.value = null;
  selectedSelectionText.value = "";
  clearRangeSelection();
  aiFilterResult.value = null;
  aiFilterError.value = null;
  bookmarkedEntries.value = [];
  activeBookmarkCursor.value = -1;
  collapsedGroups.value = new Set();
  contextError.value = null;
  if (hasLogSource.value) {
    void loadFullLogFromStart();
  } else {
    browseMode.value = false;
    contextResult.value = null;
  }
}

async function loadFullLogFromStart(preferredSourceId?: string) {
  if (!hasLogSource.value) return;
  const sources = scopedSources.value;
  let targetSource: LogSourceEntry | null = null;
  if (sources.length > 0) {
    targetSource =
      (preferredSourceId
        ? sources.find((s) => s.id === preferredSourceId)
        : null) ??
      sources.find((s) => s.id === browseFileId.value) ??
      sources[0];
    browseFileId.value = targetSource.id;
    activeContextFilePath.value = targetSource.filePath;
    activeContextRawText.value = targetSource.rawText;
  } else {
    activeContextFilePath.value = props.filePath;
    activeContextRawText.value = props.rawText;
  }

  browseMode.value = true;
  activeClusterFocus.value = null;
  searchResult.value = null;
  searchError.value = null;
  selectedMatchIdx.value = -1;
  currentContextTarget.value = 1;
  inspectedLineNumber.value = null;
  selectedSelectionText.value = "";
  clearRangeSelection();
  beforeLines.value = 0;
  afterLines.value = BROWSE_PAGE_SIZE - 1;
  await loadContext(1, false);
  await nextTick();
  if (browseMode.value && contextScrollRef.value) {
    contextScrollRef.value.scrollTop = 0;
    contextScrollRef.value.scrollLeft = 0;
  }
}

async function inspectCluster(cluster: ErrorCluster) {
  if (!hasLogSource.value) {
    searchError.value = "请先在左侧拖入日志文件、粘贴堆栈或加载演示样例";
    return;
  }

  const shortExc = shortExceptionName(cluster.exceptionType);
  const isSoft =
    cluster.clusterKind === "soft_biz_error" ||
    cluster.clusterKind === "app_error" ||
    shortExc === "ApplicationErrorLog";
  const highlightQuery = isSoft
    ? (cluster.bizCode?.trim() || cluster.sourceLocation?.trim() || "")
    : !shortExc.trim()
      ? ""
      : shortExc;
  const locationLabel = cluster.businessFrame
    ? `${cluster.businessFrame.fileName}:${cluster.businessFrame.lineNumber ?? "?"}`
    : (cluster.sourceLocation ?? "");
  const fileTargets: FileLineTarget[] = (cluster.fileSources ?? [])
    .filter((s) => Boolean(s.filePath) && s.occurrenceLines.length > 0)
    .map((s) => ({
      filePath: s.filePath!,
      lineNumbers: s.occurrenceLines,
    }));
  const occurrenceLines =
    fileTargets.length > 0
      ? fileTargets.flatMap((t) => t.lineNumbers)
      : cluster.occurrenceLines ?? [];

  // Option A: keep search box empty, show dedicated cluster focus banner, highlight exception name
  query.value = "";
  caseSensitive.value = false;
  useRegex.value = false;
  levelFilter.value = "";
  excludeQuery.value = "";
  timeStart.value = "";
  timeEnd.value = "";
  aiFilterResult.value = null;
  aiFilterError.value = null;
  searchError.value = null;
  contextError.value = null;
  selectedSelectionText.value = "";
  collapsedGroups.value = new Set();
  clearRangeSelection();

  if (occurrenceLines.length === 0 && fileTargets.length === 0) {
    activeClusterFocus.value = null;
    if (highlightQuery) {
      query.value = highlightQuery;
      await handleSearch();
    } else {
      searchError.value = "该异常聚类未记录原始日志行号，请尝试使用关键字检索";
    }
    return;
  }

  activeClusterFocus.value = {
    clusterId: cluster.id,
    exceptionType: cluster.exceptionType,
    shortException: shortExc,
    locationLabel,
    totalCount: cluster.count,
    occurrenceLines,
    fileTargets,
    highlightQuery,
  };
  browseMode.value = false;

  searching.value = true;
  try {
    const res = await loadLogLinesByNumbers({
      filePath: fileTargets.length === 0 ? props.filePath : null,
      fileTargets: fileTargets.length > 0 ? fileTargets : null,
      rawText: fileTargets.length === 0 ? props.rawText : null,
      lineNumbers: fileTargets.length === 0 ? occurrenceLines : [],
      highlightQuery: highlightQuery || null,
      totalCount: cluster.count,
    });
    searchResult.value = res;
    if (res.matches.length > 0) {
      await selectMatch(0);
    } else {
      selectedMatchIdx.value = -1;
      inspectedLineNumber.value = null;
      currentContextTarget.value = null;
      contextResult.value = null;
    }
  } catch (err) {
    searchError.value = String(err);
    searchResult.value = null;
    selectedMatchIdx.value = -1;
    inspectedLineNumber.value = null;
    currentContextTarget.value = null;
    contextResult.value = null;
  } finally {
    searching.value = false;
  }
}

async function searchByKeyword(keyword: string) {
  const trimmed = keyword.trim();
  if (!trimmed) return;
  activeClusterFocus.value = null;
  query.value = trimmed;
  useRegex.value = false;
  caseSensitive.value = false;
  levelFilter.value = "";
  excludeQuery.value = "";
  timeStart.value = "";
  timeEnd.value = "";
  selectedSelectionText.value = "";
  await handleSearch();
}

const linePayloadKindMap = computed<Map<number, PayloadKind>>(() => {
  const map = new Map<number, PayloadKind>();
  const lines = contextResult.value?.lines ?? [];
  for (const line of lines) {
    const kind = detectLinePayloadKind(line.content);
    if (kind) map.set(line.lineNumber, kind);
  }
  return map;
});

const hasAnyLinePayload = computed<boolean>(() => linePayloadKindMap.value.size > 0);

function buildPayloadForLine(lineNumber: number): PayloadViewerRequest | null {
  const lines = contextResult.value?.lines ?? [];
  const idx = lines.findIndex((l) => l.lineNumber === lineNumber);
  if (idx < 0) return null;

  const target = lines[idx];
  const fileTag = activeContextFileName.value || "当前日志";
  const mbKind = isMyBatisSqlLine(target.content);

  if (mbKind === "preparing") {
    for (let k = idx + 1; k < Math.min(lines.length, idx + 7); k++) {
      const nextKind = isMyBatisSqlLine(lines[k].content);
      if (nextKind === "preparing") break;
      if (nextKind === "parameters") {
        return {
          rawText: `${target.content}\n${lines[k].content}`,
          sourceLabel: `L${target.lineNumber}+L${lines[k].lineNumber} · ${fileTag}`,
          preferredKind: "sql",
        };
      }
    }
  } else if (mbKind === "parameters") {
    for (let k = idx - 1; k >= Math.max(0, idx - 6); k--) {
      const prevKind = isMyBatisSqlLine(lines[k].content);
      if (prevKind === "parameters") break;
      if (prevKind === "preparing") {
        return {
          rawText: `${lines[k].content}\n${target.content}`,
          sourceLabel: `L${lines[k].lineNumber}+L${target.lineNumber} · ${fileTag}`,
          preferredKind: "sql",
        };
      }
    }
  }

  return {
    rawText: target.content,
    sourceLabel: `L${target.lineNumber} · ${fileTag}`,
    preferredKind: linePayloadKindMap.value.get(target.lineNumber) ?? "auto",
  };
}

function getInspectablePayload(): PayloadViewerRequest | null {
  const fileTag = activeContextFileName.value || "当前日志";
  const rawSel = selectedRawSnippet.value.trim();
  if (rawSel) {
    return {
      rawText: rawSel,
      sourceLabel: `选中文本 · ${fileTag}`,
      preferredKind: "auto",
    };
  }
  if (normalizedRange.value && selectedRangeLines.value.length > 0) {
    return {
      rawText: selectedRangeLines.value.map((l) => l.content).join("\n"),
      sourceLabel: `L${normalizedRange.value.start}~L${normalizedRange.value.end} · ${fileTag}`,
      preferredKind: "auto",
    };
  }
  const activeLine =
    inspectedLineNumber.value ?? contextResult.value?.targetLine ?? null;
  if (activeLine !== null) {
    return buildPayloadForLine(activeLine);
  }
  return null;
}

function handleOpenLinePayload(lineNumber: number) {
  const req = buildPayloadForLine(lineNumber);
  if (!req) return;
  emit("open-payload-viewer", req);
}

function handleFormatSelection() {
  const rawSel = selectedRawSnippet.value.trim();
  if (!rawSel) return;
  const fileTag = activeContextFileName.value || "当前日志";
  emit("open-payload-viewer", {
    rawText: rawSel,
    sourceLabel: `选中文本 · ${fileTag}`,
    preferredKind: "auto",
  });
}

function handleFormatCurrentContext() {
  const req = getInspectablePayload();
  if (req) {
    emit("open-payload-viewer", req);
  } else {
    emit("open-payload-viewer", {
      rawText: "",
      sourceLabel: "手动粘贴分析",
      openEditor: true,
    });
  }
}

defineExpose({
  inspectCluster,
  searchByKeyword,
  jumpToLineNumber,
  getInspectablePayload,
});

function handleContextMouseUp() {
  const sel = window.getSelection();
  const text = sel?.toString().trim() ?? "";
  if (text.length >= 2 && text.length <= 512_000) {
    selectedRawSnippet.value = text;
  } else {
    selectedRawSnippet.value = "";
  }
  if (
    text.length >= 2 &&
    text.length <= 100 &&
    !text.includes("\n") &&
    !text.includes("\r")
  ) {
    selectedSelectionText.value = text;
  } else {
    selectedSelectionText.value = "";
  }
}

function clearRangeSelection() {
  rangeStartLine.value = null;
  rangeEndLine.value = null;
}

function handleLineClick(lineNumber: number, e: MouseEvent) {
  if (e.shiftKey) {
    e.preventDefault();
    const anchor =
      rangeStartLine.value ??
      inspectedLineNumber.value ??
      contextResult.value?.targetLine ??
      lineNumber;
    rangeStartLine.value = anchor;
    rangeEndLine.value = lineNumber;
    inspectedLineNumber.value = lineNumber;
    return;
  }
  inspectedLineNumber.value = lineNumber;
  rangeStartLine.value = lineNumber;
  rangeEndLine.value = null;
}

function isLineInSelectedRange(lineNumber: number): boolean {
  const range = normalizedRange.value;
  if (!range) return false;
  return lineNumber >= range.start && lineNumber <= range.end;
}

function toggleBookmark(lineNumber: number) {
  const fileKey = currentContextFileKey.value;
  if (bookmarkSet.value.has(lineNumber)) {
    bookmarkedEntries.value = bookmarkedEntries.value.filter(
      (b) => !(b.fileKey === fileKey && b.lineNumber === lineNumber)
    );
  } else {
    bookmarkedEntries.value = [
      ...bookmarkedEntries.value,
      {
        fileKey,
        filePath: activeContextFilePath.value,
        lineNumber,
      },
    ];
  }
}

async function jumpToBookmark(delta: number) {
  const list = sortedBookmarks.value;
  if (list.length === 0) return;
  const nextIdx =
    activeBookmarkCursor.value < 0
      ? 0
      : (activeBookmarkCursor.value + delta + list.length) % list.length;
  activeBookmarkCursor.value = nextIdx;
  const target = list[nextIdx];
  await jumpToLineNumber(target.lineNumber, target.filePath);
}

function clearBookmarks() {
  bookmarkedEntries.value = [];
  activeBookmarkCursor.value = -1;
}

async function handleGoToLine() {
  if (!hasLogSource.value) {
    searchError.value = "请先在左侧导入日志文件或粘贴日志内容";
    return;
  }
  const parsed = Number.parseInt(goToLineInput.value.trim(), 10);
  if (!Number.isFinite(parsed) || parsed < 1) {
    searchError.value = "请输入有效的正整数行号（例如 65148）";
    return;
  }
  searchError.value = null;
  await jumpToLineNumber(parsed, activeContextFilePath.value);
}

async function jumpToLineNumber(
  targetLine: number,
  targetFilePath?: string | null
) {
  if (targetFilePath) {
    activeContextFilePath.value = targetFilePath;
    activeContextRawText.value = null;
  } else if (!activeContextFilePath.value && !activeContextRawText.value) {
    const first = scopedSources.value[0];
    activeContextFilePath.value = first?.filePath ?? props.filePath;
    activeContextRawText.value = first?.rawText ?? props.rawText;
  }
  browseMode.value = false;
  currentContextTarget.value = targetLine;
  inspectedLineNumber.value = targetLine;
  clearRangeSelection();
  beforeLines.value = 30;
  afterLines.value = 50;
  await loadContext(targetLine, true);
}

watch(
  () => [
    props.activeScope ?? "all",
    scopedSources.value.map((s) => s.id).join("|"),
    props.filePath,
    props.rawText,
  ],
  () => {
    contextRequestSeq += 1;
    selectedSelectionText.value = "";
    selectedRawSnippet.value = "";
    clearRangeSelection();
    collapsedGroups.value = new Set();
    contextError.value = null;

    if (!hasLogSource.value) {
      activeClusterFocus.value = null;
      searchResult.value = null;
      searchError.value = null;
      selectedMatchIdx.value = -1;
      inspectedLineNumber.value = null;
      currentContextTarget.value = null;
      activeContextFilePath.value = null;
      activeContextRawText.value = null;
      clearBookmarks();
      aiFilterResult.value = null;
      aiFilterError.value = null;
      contextResult.value = null;
      browseMode.value = false;
      return;
    }

    // If user already has an active search query/filters (not browsing or cluster focusing), re-run search in the new scope!
    if (
      !browseMode.value &&
      !activeClusterFocus.value &&
      searchResult.value &&
      (query.value.trim() || hasActiveFilters.value)
    ) {
      void handleSearch();
      return;
    }

    activeClusterFocus.value = null;
    searchResult.value = null;
    searchError.value = null;
    selectedMatchIdx.value = -1;
    inspectedLineNumber.value = null;
    currentContextTarget.value = null;
    aiFilterResult.value = null;
    aiFilterError.value = null;
    contextResult.value = null;
    void loadFullLogFromStart();
  },
  { immediate: true }
);

function buildSegments(
  content: string,
  ranges: HighlightSpan[]
): TextSegment[] {
  if (!ranges || ranges.length === 0) {
    return [{ text: content, highlight: false, colorIndex: 0 }];
  }
  const segments: TextSegment[] = [];
  let cursor = 0;
  for (const span of ranges) {
    const safeStart = Math.max(cursor, Math.min(span.start, content.length));
    const safeEnd = Math.max(safeStart, Math.min(span.end, content.length));
    if (safeStart > cursor) {
      segments.push({
        text: content.slice(cursor, safeStart),
        highlight: false,
        colorIndex: 0,
      });
    }
    if (safeEnd > safeStart) {
      segments.push({
        text: content.slice(safeStart, safeEnd),
        highlight: true,
        colorIndex: span.colorIndex ?? 0,
      });
    }
    cursor = safeEnd;
  }
  if (cursor < content.length) {
    segments.push({
      text: content.slice(cursor),
      highlight: false,
      colorIndex: 0,
    });
  }
  return segments;
}

async function handleSearch() {
  const q = query.value;
  if (!hasLogSource.value) {
    searchError.value = "请先在左侧拖入日志文件、粘贴堆栈或加载演示样例";
    return;
  }
  if (!q.trim() && !hasActiveFilters.value) {
    await loadFullLogFromStart();
    return;
  }

  searching.value = true;
  browseMode.value = false;
  activeClusterFocus.value = null;
  searchError.value = null;
  contextError.value = null;
  selectedSelectionText.value = "";
  collapsedGroups.value = new Set();
  clearRangeSelection();

  try {
    const filePaths = scopedFilePaths.value;
    const pasteSrc =
      filePaths.length === 0
        ? scopedSources.value.find((s) => s.kind === "paste" && s.rawText)
        : null;
    const res = await searchLogKeywords({
      filePath: filePaths.length === 1 ? filePaths[0] : null,
      filePaths: filePaths.length > 0 ? filePaths : null,
      rawText:
        filePaths.length === 0 ? pasteSrc?.rawText ?? props.rawText : null,
      query: q,
      caseSensitive: caseSensitive.value,
      useRegex: useRegex.value,
      maxResults: filePaths.length > 1 ? 1000 : 500,
      level: levelFilter.value || null,
      excludeQuery: excludeQuery.value.trim() || null,
      timeStart: timeStart.value.trim() || null,
      timeEnd: timeEnd.value.trim() || null,
    });
    recordHistory();
    searchResult.value = res;
    if (res.matches.length > 0) {
      await selectMatch(0);
    } else {
      selectedMatchIdx.value = -1;
      inspectedLineNumber.value = null;
      currentContextTarget.value = null;
      contextResult.value = null;
    }
  } catch (err) {
    searchError.value = String(err);
    searchResult.value = null;
    selectedMatchIdx.value = -1;
    inspectedLineNumber.value = null;
    currentContextTarget.value = null;
    contextResult.value = null;
  } finally {
    searching.value = false;
  }
}

function isHighlightedTargetLine(line: {
  lineNumber: number;
  isTarget: boolean;
}): boolean {
  return !browseMode.value && line.isTarget;
}

/** 下半部分日志行：整行底色 + 文字色 */
function lineRowClass(line: { lineNumber: number; isTarget: boolean }): string {
  if (isLineInSelectedRange(line.lineNumber))
    return "bg-sky-500/15 text-slate-950 dark:bg-sky-500/20 dark:text-white";
  if (isHighlightedTargetLine(line))
    return "bg-rose-500/15 text-slate-950 dark:bg-rose-500/20 dark:text-white";
  if (bookmarkSet.value.has(line.lineNumber))
    return "bg-amber-500/10 text-slate-950 dark:bg-amber-500/15 dark:text-slate-100";
  if (inspectedLineNumber.value === line.lineNumber)
    return "bg-slate-200/50 text-slate-950 dark:bg-slate-800/70 dark:text-slate-100";
  return "text-slate-700 dark:text-slate-300 hover:bg-slate-200/40 dark:hover:bg-slate-900/70";
}

/** 下半部分固定列（书签 + 行号）：左侧状态色条 + 叠加底色（外层有不透明底，避免滚动文字透出） */
function lineGutterClass(line: { lineNumber: number; isTarget: boolean }): string {
  if (isLineInSelectedRange(line.lineNumber))
    return "border-sky-500 bg-sky-500/15 dark:bg-sky-500/20";
  if (isHighlightedTargetLine(line))
    return "border-rose-500 bg-rose-500/15 dark:bg-rose-500/20";
  if (bookmarkSet.value.has(line.lineNumber))
    return "border-amber-500 bg-amber-500/10 dark:bg-amber-500/15";
  if (inspectedLineNumber.value === line.lineNumber)
    return "border-slate-400 bg-slate-200/50 dark:border-slate-500 dark:bg-slate-800/70";
  return "border-transparent group-hover:bg-slate-200/40 dark:group-hover:bg-slate-900/70";
}

/** 下半部分固定列宽度：border 2 + pl 8 + 书签 16 + mr 4 + 行号 56 + mr 12 */
const CONTEXT_STICKY_WIDTH = 98;
/** 存在 JSON/SQL 徽标固定列时的额外宽度（w-[56px]） */
const CONTEXT_PAYLOAD_COL_WIDTH = 56;

/** 行号列（sticky）占用的宽度，需与模板中 w-[100px] 保持一致 */
const MATCH_STICKY_WIDTH = 100;

/** 横向滚动匹配列表，使选中行的第一个高亮关键字进入可视区（已可见则不动） */
function revealFirstKeyword(
  list: HTMLElement,
  row: HTMLElement,
  stickyWidth: number = MATCH_STICKY_WIDTH
) {
  const mark = row.querySelector<HTMLElement>("mark");
  if (!mark) return;
  const listRect = list.getBoundingClientRect();
  const markRect = mark.getBoundingClientRect();
  const markLeft = markRect.left - listRect.left + list.scrollLeft;
  const markRight = markLeft + markRect.width;
  const viewLeft = list.scrollLeft + stickyWidth;
  const viewRight = list.scrollLeft + list.clientWidth;
  if (markLeft >= viewLeft && markRight <= viewRight) return;
  // 关键字放在可视区靠左约 1/5 处，保留前文上下文
  const visibleWidth = list.clientWidth - stickyWidth;
  list.scrollLeft = Math.max(
    0,
    markLeft - stickyWidth - visibleWidth * 0.2
  );
}

async function selectMatch(idx: number) {
  if (!searchResult.value) return;
  if (idx < 0 || idx >= searchResult.value.matches.length) return;
  browseMode.value = false;
  selectedMatchIdx.value = idx;
  const match = searchResult.value.matches[idx];
  const groupKey = match.filePath || "__single__";
  if (collapsedGroups.value.has(groupKey)) {
    const next = new Set(collapsedGroups.value);
    next.delete(groupKey);
    collapsedGroups.value = next;
  }
  if (match.filePath) {
    activeContextFilePath.value = match.filePath;
    activeContextRawText.value = null;
  } else {
    const first = scopedSources.value[0];
    activeContextFilePath.value = first?.filePath ?? props.filePath;
    activeContextRawText.value = first?.rawText ?? props.rawText;
  }
  const targetLine = match.lineNumber;
  currentContextTarget.value = targetLine;
  inspectedLineNumber.value = targetLine;
  selectedSelectionText.value = "";
  selectedRawSnippet.value = "";
  clearRangeSelection();
  beforeLines.value = 30;
  afterLines.value = 50;

  nextTick(() => {
    const list = matchListRef.value;
    const row = list?.querySelector<HTMLElement>(`[data-match-idx="${idx}"]`);
    row?.scrollIntoView({ block: "nearest" });
    if (list && row) revealFirstKeyword(list, row);
  });

  await loadContext(targetLine, true);
}

/**
 * 下半部分定位到目标行的关键字：
 * - 换行模式：长行会被撑高，改为把第一个高亮词垂直居中（无高亮词则居中整行）；
 * - 不换行：整行垂直居中后，再横向滚到关键字。
 */
function revealContextTarget(
  container: HTMLElement | null,
  targetEl: HTMLElement
) {
  if (wordWrap.value) {
    if (container) container.scrollLeft = 0;
    const mark = targetEl.querySelector<HTMLElement>("mark");
    (mark ?? targetEl).scrollIntoView({ block: "center" });
    return;
  }
  targetEl.scrollIntoView({ block: "center" });
  if (container) {
    const stickyWidth = hasAnyLinePayload.value
      ? CONTEXT_STICKY_WIDTH + CONTEXT_PAYLOAD_COL_WIDTH
      : CONTEXT_STICKY_WIDTH;
    revealFirstKeyword(container, targetEl, stickyWidth);
  }
}

// 切换「换行」后布局重排，重新定位到目标行关键字
watch(wordWrap, async () => {
  if (browseMode.value) return;
  await nextTick();
  const container = contextScrollRef.value;
  const targetEl = container?.querySelector<HTMLElement>(
    "[data-target-line='true']"
  );
  if (container && targetEl) revealContextTarget(container, targetEl);
});

async function loadContext(targetLine: number, scrollToTarget: boolean) {
  const reqId = ++contextRequestSeq;
  contextLoading.value = true;
  contextError.value = null;
  const clusterFocus = activeClusterFocus.value;
  const inBrowseMode = browseMode.value;
  try {
    const targetFilePath = activeContextFilePath.value ?? props.filePath;
    const targetRawText = targetFilePath
      ? null
      : activeContextRawText.value ?? props.rawText;
    const res = await readLogContext({
      filePath: targetFilePath,
      rawText: targetRawText,
      targetLine,
      beforeLines: beforeLines.value,
      afterLines: afterLines.value,
      query: inBrowseMode
        ? null
        : clusterFocus
          ? clusterFocus.highlightQuery || null
          : (searchResult.value?.query ?? query.value),
      caseSensitive: inBrowseMode || clusterFocus ? false : caseSensitive.value,
      useRegex: inBrowseMode || clusterFocus ? false : useRegex.value,
    });
    if (reqId !== contextRequestSeq) return;
    contextResult.value = res;
    if (scrollToTarget) {
      await nextTick();
      const container = contextScrollRef.value;
      const targetEl = container?.querySelector<HTMLElement>(
        "[data-target-line='true']"
      );
      if (targetEl) {
        revealContextTarget(container, targetEl);
      }
    }
  } catch (err) {
    if (reqId !== contextRequestSeq) return;
    contextError.value = String(err);
  } finally {
    if (reqId === contextRequestSeq) {
      contextLoading.value = false;
    }
  }
}

async function loadMoreBefore() {
  const target = currentContextTarget.value ?? contextResult.value?.targetLine;
  if (!target || contextLoading.value) return;
  beforeLines.value += 60;
  await loadContext(target, false);
}

async function loadMoreAfter() {
  const target = currentContextTarget.value ?? contextResult.value?.targetLine;
  if (!target || contextLoading.value) return;
  afterLines.value += browseMode.value ? BROWSE_PAGE_SIZE : 60;
  await loadContext(target, false);
}

function handleContextScroll() {
  if (!browseMode.value || contextLoading.value) return;
  const res = contextResult.value;
  if (!res || !res.hasMoreAfter) return;
  if (res.lines.length >= BROWSE_AUTO_LOAD_LIMIT) return;
  const el = contextScrollRef.value;
  if (!el) return;
  if (el.scrollHeight - el.scrollTop - el.clientHeight < 120) {
    void loadMoreAfter();
  }
}

function stepMatch(delta: number) {
  if (!searchResult.value || searchResult.value.matches.length === 0) return;
  if (showFileGroups.value && searchViewMode.value === "timeline") {
    const ordered = timelineMatches.value;
    if (ordered.length === 0) return;
    const curPos = ordered.findIndex((r) => r.flatIndex === selectedMatchIdx.value);
    const nextPos =
      curPos < 0 ? 0 : (curPos + delta + ordered.length) % ordered.length;
    selectMatch(ordered[nextPos].flatIndex);
    return;
  }
  const total = searchResult.value.matches.length;
  const next =
    selectedMatchIdx.value < 0
      ? 0
      : (selectedMatchIdx.value + delta + total) % total;
  selectMatch(next);
}

function handleListKeydown(e: KeyboardEvent) {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    stepMatch(1);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    stepMatch(-1);
  }
}

function getEffectiveSnippetLines() {
  if (selectedRangeLines.value.length > 0) {
    return selectedRangeLines.value;
  }
  return contextResult.value?.lines ?? [];
}

async function handleCopyContext() {
  const lines = getEffectiveSnippetLines();
  if (lines.length === 0) return;
  const text = lines.map((l) => l.content).join("\n");
  try {
    await navigator.clipboard.writeText(text);
    copiedContext.value = true;
    setTimeout(() => {
      copiedContext.value = false;
    }, 1500);
  } catch (err) {
    console.error("copy failed:", err);
  }
}

function handleDiagnoseContext() {
  const lines = getEffectiveSnippetLines();
  if (lines.length === 0 || !contextResult.value) return;
  const snippetText = lines.map((l) => l.content).join("\n");
  const targetLine = normalizedRange.value
    ? normalizedRange.value.start
    : contextResult.value.targetLine;
  emit("diagnose-snippet", {
    snippetText,
    targetLine,
    startLine: lines[0].lineNumber,
    keyword:
      activeClusterFocus.value?.shortException ||
      searchResult.value?.query ||
      levelFilter.value ||
      `L${targetLine}`,
  });
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

async function handleExportMatches() {
  if (!searchResult.value || searchResult.value.matchedLines === 0) return;
  const baseName = (props.fileName || "log").replace(/\.[^.]+$/, "");
  const clusterFocus = activeClusterFocus.value;
  const defaultFileName = clusterFocus
    ? `${baseName}-${clusterFocus.shortException.replace(/[^A-Za-z0-9._-]/g, "_") || "cluster"}.log`
    : `${baseName}-filtered.log`;
  const outputPath = await pickSaveLogPath(defaultFileName);
  if (!outputPath) return;

  exporting.value = true;
  try {
    const filePaths = scopedFilePaths.value;
    const res =
      clusterFocus &&
      (clusterFocus.fileTargets.length > 0 ||
        clusterFocus.occurrenceLines.length > 0)
        ? await exportLogLinesByNumbers({
            filePath:
              clusterFocus.fileTargets.length === 0 ? props.filePath : null,
            fileTargets:
              clusterFocus.fileTargets.length > 0
                ? clusterFocus.fileTargets
                : null,
            rawText:
              clusterFocus.fileTargets.length === 0 ? props.rawText : null,
            lineNumbers:
              clusterFocus.fileTargets.length === 0
                ? clusterFocus.occurrenceLines
                : [],
            contextRadius: 5,
            outputPath,
          })
        : await exportFilteredLog({
            filePath: filePaths.length === 1 ? filePaths[0] : null,
            filePaths: filePaths.length > 0 ? filePaths : null,
            rawText: filePaths.length === 0 ? props.rawText : null,
            query: searchResult.value.query,
            caseSensitive: caseSensitive.value,
            useRegex: useRegex.value,
            level: levelFilter.value || null,
            excludeQuery: excludeQuery.value.trim() || null,
            timeStart: timeStart.value.trim() || null,
            timeEnd: timeEnd.value.trim() || null,
            contextRadius: 5,
            outputPath,
          });
    emit(
      "toast",
      `已导出 ${res.exportedLines} 行精简日志（${formatBytes(res.fileSizeBytes)}）`
    );
  } catch (err) {
    emit("toast", `导出失败：${String(err)}`);
  } finally {
    exporting.value = false;
  }
}

async function handleExportContextSnippet() {
  const lines = getEffectiveSnippetLines();
  if (lines.length === 0) return;
  const baseName = (props.fileName || "log").replace(/\.[^.]+$/, "");
  const suffix = normalizedRange.value
    ? `L${normalizedRange.value.start}-L${normalizedRange.value.end}`
    : `L${contextResult.value?.targetLine ?? 1}`;
  const outputPath = await pickSaveLogPath(`${baseName}-${suffix}.log`);
  if (!outputPath) return;

  exporting.value = true;
  try {
    const text = lines.map((l) => `[L${l.lineNumber}] ${l.content}`).join("\n");
    const res = await exportLogSnippet(text, outputPath);
    emit(
      "toast",
      `已导出 ${res.exportedLines} 行日志片段（${formatBytes(res.fileSizeBytes)}）`
    );
  } catch (err) {
    emit("toast", `导出片段失败：${String(err)}`);
  } finally {
    exporting.value = false;
  }
}

function startDragSplit(e: MouseEvent) {
  e.preventDefault();
  draggingSplit.value = true;
  document.addEventListener("mousemove", onDragSplit);
  document.addEventListener("mouseup", stopDragSplit);
}

function onDragSplit(e: MouseEvent) {
  const container = splitContainerRef.value;
  if (!container) return;
  const rect = container.getBoundingClientRect();
  if (rect.height <= 0) return;
  const pct = ((e.clientY - rect.top) / rect.height) * 100;
  splitPercent.value = Math.max(18, Math.min(75, pct));
}

function stopDragSplit() {
  draggingSplit.value = false;
  document.removeEventListener("mousemove", onDragSplit);
  document.removeEventListener("mouseup", stopDragSplit);
}

onMounted(() => {
  document.addEventListener("mousedown", handleDocumentClick);
});

onBeforeUnmount(() => {
  document.removeEventListener("mousedown", handleDocumentClick);
  stopDragSplit();
});
</script>

<template>
  <div class="flex h-full flex-col overflow-hidden">
    <!-- Top Search Toolbar -->
    <div
      class="shrink-0 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/80 px-4 py-2.5 space-y-2"
    >
      <!-- Row 1: Main Keyword Input & Search Button -->
      <div class="flex flex-wrap items-center gap-2">
        <div
          class="flex flex-1 min-w-[240px] items-center gap-2 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-3 py-1.5 focus-within:border-sky-500 focus-within:ring-1 focus-within:ring-sky-500/30"
        >
          <Search class="h-4 w-4 shrink-0 text-slate-400 dark:text-slate-500" />
          <input
            v-model="query"
            type="text"
            placeholder="输入关键字（| 或匹配，& 同行且匹配，如 TraceId & 经济事项）或正则..."
            class="w-full min-w-0 bg-transparent text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
            @keydown.enter="handleSearch"
          />
          <button
            v-if="query"
            type="button"
            class="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
            @click="query = ''"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>

        <button
          type="button"
          title="区分大小写"
          class="rounded-lg border px-2.5 py-1.5 font-mono text-xs font-medium transition"
          :class="
            caseSensitive
              ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
              : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700'
          "
          @click="caseSensitive = !caseSensitive"
        >
          Aa
        </button>

        <button
          type="button"
          title="启用正则表达式"
          class="rounded-lg border px-2.5 py-1.5 font-mono text-xs font-medium transition"
          :class="
            useRegex
              ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
              : 'border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700'
          "
          @click="useRegex = !useRegex"
        >
          .*
        </button>

        <button
          type="button"
          :disabled="searching || !hasLogSource"
          class="flex items-center gap-1.5 rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
          @click="handleSearch"
        >
          <Loader2 v-if="searching" class="h-3.5 w-3.5 animate-spin" />
          <Search v-else class="h-3.5 w-3.5" />
          {{ searching ? "检索中..." : "查找全部" }}
        </button>

        <button
          type="button"
          title="用自然语言描述筛选意图，AI 自动翻译为检索条件并回填"
          :disabled="!hasLogSource"
          class="flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition disabled:opacity-50"
          :class="
            aiFilterOpen
              ? 'border-violet-500 bg-violet-600 text-white shadow-sm hover:bg-violet-500'
              : 'border-violet-300 dark:border-violet-500/45 bg-violet-50 dark:bg-violet-500/15 text-violet-700 dark:text-violet-300 hover:bg-violet-100 dark:hover:bg-violet-500/25'
          "
          @click="toggleAiFilterPanel"
        >
          <Loader2 v-if="aiFilterLoading" class="h-3.5 w-3.5 animate-spin" />
          <Wand2 v-else class="h-3.5 w-3.5" />
          AI 生成筛选
        </button>

        <button
          v-if="
            searchResult ||
            searchError ||
            activeClusterFocus ||
            (contextResult && !browseMode)
          "
          type="button"
          title="清空搜索结果，回到从第 1 行浏览全文"
          :disabled="searching"
          class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-600 dark:text-slate-300 transition hover:border-rose-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:border-rose-500/60 dark:hover:bg-rose-500/10 dark:hover:text-rose-300 disabled:opacity-50"
          @click="clearSearchResults"
        >
          <Trash2 class="h-3.5 w-3.5" />
          清空
        </button>

        <!-- Go to Line Input -->
        <div
          class="flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-2 py-1"
        >
          <input
            v-model="goToLineInput"
            type="text"
            inputmode="numeric"
            placeholder="跳行号"
            class="w-16 bg-transparent font-mono text-xs text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
            @keydown.enter="handleGoToLine"
          />
          <button
            type="button"
            title="跳转到指定行号"
            :disabled="!hasLogSource"
            class="rounded p-0.5 text-slate-500 hover:bg-slate-200 hover:text-sky-600 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-sky-300 disabled:opacity-40"
            @click="handleGoToLine"
          >
            <CornerDownRight class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <!-- AI Natural Language Filter Bar -->
      <div
        v-if="aiFilterOpen"
        class="rounded-lg border border-violet-200 dark:border-violet-500/35 bg-violet-50/70 dark:bg-violet-950/25 p-2.5 space-y-2"
      >
        <div class="flex flex-wrap items-center justify-between gap-2 text-[11px]">
          <div class="flex flex-wrap items-center gap-1.5">
            <Sparkles class="h-3.5 w-3.5 text-violet-600 dark:text-violet-400" />
            <span class="font-semibold text-violet-800 dark:text-violet-200">
              AI 帮写检索表达式
            </span>
            <span
              class="rounded-full px-2 py-0.5 text-[10px] font-medium"
              :class="
                isOnlineAiConfigured
                  ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300'
                  : 'bg-amber-100 text-amber-800 dark:bg-amber-500/15 dark:text-amber-300'
              "
            >
              {{
                isOnlineAiConfigured
                  ? `AI 语义翻译 · ${config.modelName || "已配置模型"}`
                  : "离线规则兜底（配置 API Key 可启用完整 AI）"
              }}
            </span>
          </div>
          <div class="flex items-center gap-2">
            <span
              class="hidden xl:inline text-[10px] text-slate-500 dark:text-slate-400"
            >
              仅发送时间范围、高频异常名与脱敏日志头，不上传原始日志正文
            </span>
            <button
              type="button"
              title="收起 AI 筛选条"
              class="rounded p-0.5 text-slate-400 hover:bg-violet-100 hover:text-slate-700 dark:hover:bg-violet-900/40 dark:hover:text-slate-200"
              @click="aiFilterOpen = false"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <div
            class="flex flex-1 min-w-[240px] items-center gap-2 rounded-lg border border-violet-300/90 dark:border-violet-500/40 bg-white dark:bg-slate-950 px-3 py-1.5 focus-within:border-violet-500 focus-within:ring-1 focus-within:ring-violet-500/30"
          >
            <Wand2 class="h-3.5 w-3.5 shrink-0 text-violet-500 dark:text-violet-400" />
            <input
              ref="aiFilterInputRef"
              v-model="aiFilterPrompt"
              type="text"
              placeholder="描述想查的日志，如：查找 10:30 到 10:45 之间报销单超时或 Feign 失败的错误日志，排除心跳和缓存刷新"
              class="w-full min-w-0 bg-transparent text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
              :disabled="aiFilterLoading"
              @keydown.enter="handleGenerateAiFilter"
              @keydown.esc="aiFilterOpen = false"
            />
            <button
              v-if="aiFilterPrompt && !aiFilterLoading"
              type="button"
              class="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
              @click="aiFilterPrompt = ''"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>

          <div ref="aiExampleMenuRef" class="relative">
            <button
              type="button"
              :disabled="aiFilterLoading || !hasLogSource"
              class="flex items-center gap-1 rounded-lg border border-violet-300 dark:border-violet-500/40 bg-white dark:bg-slate-900 px-2.5 py-1.5 text-xs font-medium text-violet-700 dark:text-violet-300 transition hover:bg-violet-100/70 dark:hover:bg-violet-500/20 disabled:opacity-50"
              @click="toggleAiExampleMenu"
            >
              <span>示例模板</span>
              <span
                class="rounded bg-violet-100 dark:bg-violet-500/25 px-1 font-mono text-[10px]"
              >
                {{ AI_FILTER_EXAMPLES.length }}
              </span>
              <ChevronDown
                class="h-3.5 w-3.5 transition-transform"
                :class="aiExampleMenuOpen ? 'rotate-180' : ''"
              />
            </button>

            <div
              v-if="aiExampleMenuOpen"
              class="absolute right-0 top-full z-40 mt-1.5 w-[460px] max-w-[85vw] overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl"
            >
              <div
                class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/70 px-3 py-2 text-[11px]"
              >
                <span class="font-medium text-slate-700 dark:text-slate-200">
                  选择检索示例模板
                </span>
                <span class="text-[10px] text-slate-400 dark:text-slate-500">
                  点击填入微调 · 点右侧按钮直接生成
                </span>
              </div>

              <div class="max-h-80 overflow-y-auto p-1.5 space-y-2">
                <!-- Group 1: Combo Filters -->
                <div>
                  <div
                    class="px-2 py-1 text-[10px] font-semibold tracking-wide text-slate-500 dark:text-slate-400"
                  >
                    常用组合筛选（| 或 · & 同行且 · 级别 · 时间 · 排除）
                  </div>
                  <div class="space-y-0.5">
                    <div
                      v-for="item in AI_COMBO_EXAMPLES"
                      :key="item.id"
                      class="group flex items-start justify-between gap-2 rounded-lg px-2.5 py-1.5 transition hover:bg-violet-50 dark:hover:bg-violet-500/15"
                    >
                      <button
                        type="button"
                        class="min-w-0 flex-1 text-left"
                        @click="fillAiExample(item.prompt)"
                      >
                        <div class="flex items-center gap-1.5">
                          <span
                            class="text-xs font-medium text-slate-800 dark:text-slate-100"
                          >
                            {{ item.title }}
                          </span>
                          <span
                            class="rounded bg-sky-100 dark:bg-sky-500/20 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 dark:text-sky-300"
                          >
                            {{ item.tag }}
                          </span>
                        </div>
                        <p
                          class="mt-0.5 text-[11px] leading-snug text-slate-500 dark:text-slate-400"
                        >
                          {{ item.prompt }}
                        </p>
                      </button>
                      <button
                        type="button"
                        title="填入并立即生成检索"
                        class="mt-0.5 shrink-0 rounded-md border border-violet-200 dark:border-violet-500/35 bg-white dark:bg-slate-800 px-2 py-1 text-[10px] font-medium text-violet-700 dark:text-violet-300 opacity-85 transition hover:border-violet-500 hover:bg-violet-600 hover:text-white group-hover:opacity-100"
                        @click.stop="runAiExample(item.prompt)"
                      >
                        生成
                      </button>
                    </div>
                  </div>
                </div>

                <div class="border-t border-slate-200 dark:border-slate-800" />

                <!-- Group 2: Regex Filters -->
                <div>
                  <div
                    class="px-2 py-1 text-[10px] font-semibold tracking-wide text-slate-500 dark:text-slate-400"
                  >
                    正则精准匹配（自动开启 .*）
                  </div>
                  <div class="space-y-0.5">
                    <div
                      v-for="item in AI_REGEX_EXAMPLES"
                      :key="item.id"
                      class="group flex items-start justify-between gap-2 rounded-lg px-2.5 py-1.5 transition hover:bg-violet-50 dark:hover:bg-violet-500/15"
                    >
                      <button
                        type="button"
                        class="min-w-0 flex-1 text-left"
                        @click="fillAiExample(item.prompt)"
                      >
                        <div class="flex items-center gap-1.5">
                          <span
                            class="text-xs font-medium text-slate-800 dark:text-slate-100"
                          >
                            {{ item.title }}
                          </span>
                          <span
                            class="rounded bg-violet-100 dark:bg-violet-500/25 px-1.5 py-0.5 font-mono text-[10px] font-medium text-violet-700 dark:text-violet-300"
                          >
                            .* {{ item.tag }}
                          </span>
                        </div>
                        <p
                          class="mt-0.5 text-[11px] leading-snug text-slate-500 dark:text-slate-400"
                        >
                          {{ item.prompt }}
                        </p>
                      </button>
                      <button
                        type="button"
                        title="填入并立即生成检索"
                        class="mt-0.5 shrink-0 rounded-md border border-violet-200 dark:border-violet-500/35 bg-white dark:bg-slate-800 px-2 py-1 text-[10px] font-medium text-violet-700 dark:text-violet-300 opacity-85 transition hover:border-violet-500 hover:bg-violet-600 hover:text-white group-hover:opacity-100"
                        @click.stop="runAiExample(item.prompt)"
                      >
                        生成
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <button
            type="button"
            :disabled="aiFilterLoading || !hasLogSource || !aiFilterPrompt.trim()"
            class="flex items-center gap-1.5 rounded-lg bg-violet-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-violet-500 disabled:opacity-50"
            @click="handleGenerateAiFilter"
          >
            <Loader2 v-if="aiFilterLoading" class="h-3.5 w-3.5 animate-spin" />
            <Sparkles v-else class="h-3.5 w-3.5" />
            {{ aiFilterLoading ? "生成中..." : "生成并检索" }}
          </button>
        </div>

        <div
          v-if="aiFilterError"
          class="flex items-center gap-1.5 rounded-md border border-rose-300/80 dark:border-rose-500/40 bg-rose-50 dark:bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-700 dark:text-rose-300"
        >
          <AlertCircle class="h-3.5 w-3.5 shrink-0" />
          <span class="min-w-0 flex-1 break-words">{{ aiFilterError }}</span>
        </div>
      </div>

      <!-- Row 2: Combo Filters (Level + Exclude + Time Range) -->
      <div class="flex flex-wrap items-center gap-2 text-[11px]">
        <div
          class="inline-flex items-center rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-100/80 dark:bg-slate-950 p-0.5"
        >
          <Filter class="mx-1.5 h-3 w-3 text-slate-400 dark:text-slate-500" />
          <button
            v-for="opt in LEVEL_OPTIONS"
            :key="opt.value || 'ALL'"
            type="button"
            class="rounded-md px-2 py-0.5 font-medium transition"
            :class="
              levelFilter === opt.value
                ? opt.value === 'ERROR'
                  ? 'bg-rose-600 text-white shadow-sm'
                  : opt.value === 'WARN'
                    ? 'bg-amber-500 text-white shadow-sm'
                    : 'bg-sky-600 text-white shadow-sm'
                : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
            "
            @click="handleSelectLevel(opt.value)"
          >
            {{ opt.label }}
          </button>
        </div>

        <div
          class="flex min-w-[150px] flex-1 max-w-[230px] items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950 px-2.5 py-1 focus-within:border-sky-500"
        >
          <Ban class="h-3 w-3 shrink-0 text-slate-400 dark:text-slate-500" />
          <input
            v-model="excludeQuery"
            type="text"
            placeholder="排除词（逗号分隔，如 heartbeat）"
            class="w-full min-w-0 bg-transparent text-[11px] text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
            @keydown.enter="handleSearch"
          />
        </div>

        <div
          class="flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950 px-2.5 py-1"
        >
          <Clock class="h-3 w-3 shrink-0 text-slate-400 dark:text-slate-500" />
          <input
            v-model="timeStart"
            type="text"
            placeholder="起 10:30"
            class="w-[70px] bg-transparent font-mono text-[11px] text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
            @keydown.enter="handleSearch"
          />
          <span class="text-slate-400">~</span>
          <input
            v-model="timeEnd"
            type="text"
            placeholder="止 10:40"
            class="w-[70px] bg-transparent font-mono text-[11px] text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
            @keydown.enter="handleSearch"
          />
        </div>

        <button
          v-if="hasActiveFilters"
          type="button"
          class="flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-slate-500 hover:bg-slate-100 hover:text-slate-800 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-200"
          @click="resetFilters"
        >
          <RotateCcw class="h-3 w-3" />
          重置筛选
        </button>

        <!-- Multi-File Search Scope Switcher -->
        <div
          v-if="isMultiFileLoaded"
          class="ml-auto flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950 px-2 py-1"
        >
          <Files class="h-3 w-3 shrink-0 text-sky-500" />
          <select
            :value="activeScope || 'all'"
            title="切换检索与聚类作用域"
            class="max-w-[240px] truncate bg-transparent font-mono text-[11px] text-slate-700 dark:text-slate-200 focus:outline-none cursor-pointer"
            @change="handleScopeDropdownChange"
          >
            <option
              value="all"
              class="bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100"
            >
              全部文件 ({{ allSources.length }}) · 联合检索
            </option>
            <optgroup
              v-for="grp in scopeDropdownStructure.groups"
              :key="grp.groupId"
              :label="`${grp.groupName} (${grp.items.length} 切片)`"
              class="bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100"
            >
              <option
                v-if="grp.items.length > 1"
                :value="`group:${grp.groupId}`"
                class="bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100"
              >
                整包：{{ grp.groupName }} ({{ grp.items.length }} 切片)
              </option>
              <option
                v-for="src in grp.items"
                :key="src.id"
                :value="src.id"
                class="bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100"
              >
                {{ src.fileName }}
              </option>
            </optgroup>
            <option
              v-for="src in scopeDropdownStructure.standalone"
              :key="src.id"
              :value="src.id"
              class="bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100"
            >
              {{ src.fileName }}
            </option>
          </select>
        </div>
      </div>

      <!-- Row 3: Search History Pills -->
      <div
        v-if="historyItems.length > 0"
        class="scrollbar-slim flex shrink-0 items-center gap-1.5 overflow-x-auto pb-1.5 text-[11px]"
      >
        <span
          class="flex shrink-0 items-center gap-1 text-slate-400 dark:text-slate-500"
        >
          <History class="h-3 w-3" />
          历史：
        </span>
        <div
          v-for="item in historyItems"
          :key="item.id"
          class="group flex shrink-0 items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700/80 bg-slate-100/80 dark:bg-slate-800/80 pl-2.5 pr-1 py-0.5 text-slate-700 dark:text-slate-300 hover:border-sky-500/50 hover:bg-sky-50 dark:hover:bg-sky-500/10"
        >
          <button
            type="button"
            class="max-w-[180px] truncate text-left"
            :title="formatHistoryLabel(item)"
            @click="applyHistoryItem(item)"
          >
            {{ formatHistoryLabel(item) }}
          </button>
          <button
            type="button"
            title="删除此条记录"
            class="rounded-full p-0.5 text-slate-400 hover:bg-slate-200 hover:text-slate-700 dark:hover:bg-slate-700 dark:hover:text-slate-200"
            @click.stop="removeHistoryItem(item.id)"
          >
            <X class="h-2.5 w-2.5" />
          </button>
        </div>
        <button
          type="button"
          class="ml-auto shrink-0 text-[10px] text-slate-400 hover:text-rose-600 dark:text-slate-500 dark:hover:text-rose-400"
          @click="clearHistory"
        >
          清空
        </button>
      </div>

      <!-- AI Backfill Explanation Banner (Human-in-the-loop transparency) -->
      <div
        v-if="aiFilterResult"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-violet-500/35 bg-violet-50/85 dark:bg-violet-500/10 px-3 py-1.5 text-[11px]"
      >
        <div
          class="flex min-w-0 flex-wrap items-center gap-1.5 text-violet-900 dark:text-violet-200"
        >
          <Sparkles
            class="h-3.5 w-3.5 shrink-0 text-violet-600 dark:text-violet-400"
          />
          <span
            class="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold"
            :class="
              aiFilterResult.offlineFallback
                ? 'bg-amber-100 text-amber-800 dark:bg-amber-500/20 dark:text-amber-300'
                : 'bg-violet-100 text-violet-700 dark:bg-violet-500/25 dark:text-violet-200'
            "
          >
            {{ aiFilterResult.offlineFallback ? "离线规则已回填" : "AI 已回填" }}
          </span>
          <span class="break-words">{{ aiFilterResult.explanation }}</span>
          <span
            v-for="(warn, wIdx) in aiFilterResult.warnings"
            :key="wIdx"
            class="inline-flex items-center gap-1 rounded bg-amber-100 dark:bg-amber-500/20 px-1.5 py-0.5 text-[10px] text-amber-800 dark:text-amber-300"
          >
            <AlertTriangle class="h-3 w-3 shrink-0" />
            {{ warn }}
          </span>
          <span
            class="hidden xl:inline text-[10px] text-violet-600/75 dark:text-violet-300/70"
          >
            · 可随时微调上方条件并回车重查
          </span>
        </div>
        <button
          type="button"
          title="关闭说明"
          class="inline-flex shrink-0 items-center rounded-md p-0.5 text-violet-600 dark:text-violet-300 transition hover:bg-violet-100 dark:hover:bg-violet-500/20"
          @click="aiFilterResult = null"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>

      <!-- Active Cluster Focus Banner (Option A: dedicated source pill while search box stays empty) -->
      <div
        v-if="activeClusterFocus"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-rose-500/35 bg-rose-50/90 dark:bg-rose-500/10 px-3 py-1.5 text-[11px]"
      >
        <div class="flex min-w-0 flex-wrap items-center gap-1.5 text-rose-800 dark:text-rose-200">
          <Layers class="h-3.5 w-3.5 shrink-0 text-rose-600 dark:text-rose-400" />
          <span class="font-medium">异常聚类精准定位：</span>
          <span
            class="max-w-[260px] truncate rounded bg-rose-100 dark:bg-rose-500/20 px-1.5 py-0.5 font-mono font-semibold text-rose-700 dark:text-rose-200"
            :title="activeClusterFocus.exceptionType"
          >
            {{ activeClusterFocus.shortException }}
          </span>
          <span
            v-if="activeClusterFocus.locationLabel"
            class="rounded bg-white/80 dark:bg-slate-900/70 px-1.5 py-0.5 font-mono text-[10px] text-sky-700 dark:text-sky-300"
          >
            {{ activeClusterFocus.locationLabel }}
          </span>
          <span class="text-rose-700/80 dark:text-rose-300/80">
            共 {{ activeClusterFocus.totalCount }} 次
          </span>
          <span
            v-if="activeClusterFocus.totalCount > activeClusterFocus.occurrenceLines.length"
            class="rounded bg-amber-100 dark:bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-800 dark:text-amber-300"
          >
            已加载前 {{ activeClusterFocus.occurrenceLines.length }} 条
          </span>
          <span class="hidden xl:inline text-[10px] text-rose-600/75 dark:text-rose-300/70">
            · 输入关键字或切换筛选将切回全文检索
          </span>
        </div>
        <button
          type="button"
          class="inline-flex shrink-0 items-center gap-1 rounded-md border border-rose-300/80 dark:border-rose-500/35 bg-white/80 dark:bg-slate-900/60 px-2 py-0.5 text-[11px] font-medium text-rose-700 dark:text-rose-200 transition hover:bg-rose-100 dark:hover:bg-rose-500/20"
          @click="clearClusterFocus"
        >
          <X class="h-3 w-3" />
          清除定位
        </button>
      </div>

      <!-- Row 4: Status / Multi-Color Legend / Export / Step Controls -->
      <div class="flex flex-wrap items-center justify-between gap-2 text-[11px]">
        <div
          class="flex flex-wrap items-center gap-2 text-slate-500 dark:text-slate-400"
        >
          <span v-if="!hasLogSource">
            请先在左侧选择日志文件、粘贴堆栈或点击「一键演示样例」
          </span>
          <span v-else-if="searchResult && activeClusterFocus">
            已在
            <span class="font-mono text-slate-700 dark:text-slate-200">{{
              fileName || "当前日志"
            }}</span>
            中定位该聚类
            <strong class="text-rose-600 dark:text-rose-300">{{
              searchResult.matchedLines
            }}</strong>
            次报错 ·
            <span class="font-mono">{{ searchResult.elapsedMs }} ms</span>
            <span
              v-if="searchResult.truncated"
              class="ml-1.5 rounded bg-amber-100 dark:bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-700 dark:text-amber-300"
            >
              列表展示前 {{ searchResult.matches.length }} 条
            </span>
          </span>
          <span v-else-if="searchResult">
            在
            <span class="font-mono text-slate-700 dark:text-slate-200">{{
              scopedSources.length > 1
                ? `${scopedSources.length} 个文件`
                : fileName || "当前日志"
            }}</span>
            中共命中
            <strong class="text-amber-600 dark:text-amber-300">{{
              searchResult.totalMatches
            }}</strong>
            处（{{ searchResult.matchedLines }} 行<template
              v-if="groupedMatches.length > 1"
            >，分布在 {{ groupedMatches.length }} 个切片 ·
              {{ searchViewMode === "timeline" ? "按时间线合并" : "按文件分组" }}</template
            >）·
            <span class="font-mono">{{ searchResult.elapsedMs }} ms</span>
            <span
              v-if="searchResult.truncated"
              :title="
                searchResult.fairQuotaApplied
                  ? '多切片命中数超过展示上限，已按水位线公平配额确保每个切片均保留代表性结果'
                  : '命中数超过单次列表展示上限，可通过收窄时间段或关键字精准过滤'
              "
              class="ml-1.5 rounded bg-amber-100 dark:bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-700 dark:text-amber-300"
            >
              {{
                searchResult.fairQuotaApplied
                  ? `跨切片均衡展示 ${searchResult.matches.length} 行`
                  : `列表展示前 ${searchResult.matches.length} 行`
              }}
            </span>
          </span>
          <span v-else-if="contextResult && browseMode">
            正在浏览
            <span class="font-mono text-slate-700 dark:text-slate-200">{{
              activeContextFileName
            }}</span>
            全文 · 已加载
            <span class="font-mono text-slate-700 dark:text-slate-200"
              >L{{ contextResult.startLine }}~L{{ contextResult.endLine }}</span
            >
            <span v-if="contextResult.hasMoreAfter">
              （向下滚动或点击底部继续加载，输入条件可精准过滤）
            </span>
          </span>
          <span v-else-if="contextResult">
            已直达
            <span class="font-mono text-slate-700 dark:text-slate-200"
              >第 {{ contextResult.targetLine }} 行</span
            >
          </span>
          <span v-else>
            当前日志源：
            <span class="font-mono text-slate-700 dark:text-slate-200">{{
              fileName || "粘贴日志文本"
            }}</span>
            · 支持 <code class="font-mono">|</code> 或匹配、<code class="font-mono">&amp;</code> 同行且匹配分色高亮与行号直达
          </span>

          <!-- Multi-term Color Legend -->
          <div
            v-if="searchResult && searchResult.terms.length > 1"
            class="flex flex-wrap items-center gap-1"
          >
            <span
              v-for="(term, tIdx) in searchResult.terms"
              :key="`${term}-${tIdx}`"
              class="rounded px-1.5 py-0.5 font-mono text-[10px] font-medium"
              :class="highlightClass(tIdx)"
            >
              {{ term }}
            </span>
          </div>
        </div>

        <div
          v-if="searchResult && searchResult.matches.length > 0"
          class="flex items-center gap-1.5"
        >
          <!-- Dual View Toggle: Grouped vs Timeline -->
          <div
            v-if="showFileGroups"
            class="inline-flex rounded border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-900 p-0.5 text-[10px]"
          >
            <button
              type="button"
              class="rounded px-1.5 py-0.5 font-medium transition"
              :class="
                searchViewMode === 'grouped'
                  ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                  : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
              "
              @click="searchViewMode = 'grouped'"
            >
              按文件分组
            </button>
            <button
              type="button"
              class="rounded px-1.5 py-0.5 font-medium transition"
              :class="
                searchViewMode === 'timeline'
                  ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                  : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
              "
              @click="searchViewMode = 'timeline'"
            >
              按时间线合并
            </button>
          </div>

          <button
            v-if="showFileGroups && searchViewMode === 'grouped'"
            type="button"
            class="rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-0.5 text-[11px] text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="toggleAllGroupsCollapse"
          >
            {{ allGroupsCollapsed ? "展开全部分组" : "折叠全部分组" }}
          </button>

          <button
            type="button"
            :disabled="exporting"
            :title="
              groupedMatches.length > 1
                ? '按文件分节导出全部命中行（含前后各 5 行上下文）为精简 .log 文件'
                : '导出全部命中行（含前后各 5 行上下文）为精简 .log 文件'
            "
            class="flex items-center gap-1 rounded border border-emerald-500/35 bg-emerald-50 dark:bg-emerald-500/10 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300 hover:bg-emerald-100 dark:hover:bg-emerald-500/20 disabled:opacity-50"
            @click="handleExportMatches"
          >
            <Download class="h-3 w-3" />
            {{ exporting ? "导出中..." : "导出精简日志" }}
          </button>

          <span class="ml-1 font-mono text-slate-500">
            {{ selectedMatchIdx + 1 }} / {{ searchResult.matches.length }}
          </span>
          <button
            type="button"
            title="上一条命中 (↑)"
            class="rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 p-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="stepMatch(-1)"
          >
            <ChevronUp class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            title="下一条命中 (↓)"
            class="rounded border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 p-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="stepMatch(1)"
          >
            <ChevronDown class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div
        v-if="searchError"
        class="flex items-center gap-1.5 rounded-lg border border-rose-500/35 bg-rose-50 dark:bg-rose-500/10 px-3 py-1.5 text-xs text-rose-700 dark:text-rose-200"
      >
        <AlertCircle class="h-3.5 w-3.5 shrink-0" />
        <span>{{ searchError }}</span>
      </div>
    </div>

    <!-- Empty State (no search result AND no direct Go-to-Line context) -->
    <div
      v-if="!searchResult && !contextResult"
      class="flex flex-1 flex-col items-center justify-center p-8 text-center text-slate-500"
    >
      <FileSearch class="mb-3 h-10 w-10 text-slate-300 dark:text-slate-700" />
      <p class="text-sm font-medium text-slate-700 dark:text-slate-300">
        大日志关键字全文检索与链路追踪
      </p>
      <p class="mt-1.5 max-w-lg text-xs text-slate-500 leading-relaxed">
        支持 <code class="font-mono">|</code> 多关键字分色高亮（如 <code class="font-mono">595628126|ERROR</code>）、级别/排除词/时间段过滤，也可直接在右上角输入行号跳转。在下方上下文中支持 <code class="font-mono">Shift+点击行号</code> 精准框选片段、书签对比、自动换行与一键导出精简日志。
      </p>
    </div>

    <!-- No Matches (only when searched with 0 matches and no context loaded) -->
    <div
      v-else-if="searchResult && searchResult.matches.length === 0 && !contextResult"
      class="flex flex-1 flex-col items-center justify-center p-8 text-center text-xs text-slate-500"
    >
      <p class="text-sm font-medium text-slate-700 dark:text-slate-300">
        未找到符合当前条件的日志行
      </p>
      <p class="mt-1">可尝试放宽日志级别/时间范围、减少排除词或关闭大小写敏感</p>
    </div>

    <!-- Main Split / Context Workspace -->
    <div
      v-else
      ref="splitContainerRef"
      class="flex flex-1 flex-col overflow-hidden"
      :class="draggingSplit ? 'select-none' : ''"
    >
      <!-- Upper Pane: Matched Lines List (grouped by file order in multi-file mode) -->
      <template v-if="showUpperMatchList && searchResult">
        <div
          ref="matchListRef"
          tabindex="0"
          :style="{ height: `${splitPercent}%` }"
          class="shrink-0 overflow-auto bg-white dark:bg-slate-950 focus:outline-none"
          @keydown="handleListKeydown"
        >
          <!-- Unified Chronological Timeline View (Multi-Slice) -->
          <div
            v-if="showFileGroups && searchViewMode === 'timeline'"
            class="min-w-max divide-y divide-slate-100 dark:divide-slate-900"
          >
            <div
              v-for="row in timelineMatches"
              :key="`tl-${row.flatIndex}-${row.match.lineNumber}`"
              :data-match-idx="row.flatIndex"
              role="button"
              class="group/row flex cursor-pointer items-baseline px-3 py-1 font-mono text-[11px] leading-5 transition-colors whitespace-nowrap"
              :class="
                row.flatIndex === selectedMatchIdx
                  ? 'bg-sky-100/90 text-slate-950 dark:bg-sky-500/20 dark:text-slate-100'
                  : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-slate-900'
              "
              @click="selectMatch(row.flatIndex)"
            >
              <span
                class="sticky left-0 z-10 -ml-3 flex shrink-0 select-none items-center gap-1.5 pl-3 pr-2.5 transition-colors"
                :class="
                  row.flatIndex === selectedMatchIdx
                    ? 'bg-sky-100 dark:bg-[#07263f]'
                    : 'bg-white group-hover/row:bg-slate-100 dark:bg-slate-950 dark:group-hover/row:bg-slate-900'
                "
              >
                <span
                  class="inline-flex max-w-[136px] items-center gap-1 truncate rounded border px-1.5 py-0 text-[10px] font-medium"
                  :class="filePillClass(row.colorIndex)"
                  :title="row.match.filePath || row.fileName"
                >
                  <span
                    class="h-1.5 w-1.5 shrink-0 rounded-full"
                    :class="fileDotClass(row.colorIndex)"
                  />
                  <span class="truncate">{{ row.shortLabel }}</span>
                </span>
                <span
                  class="w-[56px] text-right font-semibold"
                  :class="
                    row.flatIndex === selectedMatchIdx
                      ? 'text-sky-700 dark:text-sky-300'
                      : 'text-slate-400 dark:text-slate-500'
                  "
                >
                  L{{ row.match.lineNumber }}:
                </span>
              </span>
              <span>
                <template
                  v-for="(seg, sIdx) in buildSegments(row.match.content, row.match.ranges)"
                  :key="sIdx"
                >
                  <mark
                    v-if="seg.highlight"
                    class="rounded-sm px-0.5 font-medium"
                    :class="highlightClass(seg.colorIndex)"
                    >{{ seg.text }}</mark
                  >
                  <template v-else>{{ seg.text }}</template>
                </template>
              </span>
            </div>
          </div>

          <!-- Grouped by File Order -->
          <div v-else-if="showFileGroups" class="min-w-max divide-y divide-slate-200 dark:divide-slate-800">
            <div v-for="group in groupedMatches" :key="group.key">
              <!-- Sticky File Group Header -->
              <div
                class="sticky left-0 top-0 z-20 flex items-center justify-between gap-3 border-b border-slate-200/80 dark:border-slate-800 bg-slate-100/95 dark:bg-slate-900/95 px-3 py-1.5 text-[11px] backdrop-blur-sm"
              >
                <button
                  type="button"
                  class="flex min-w-0 items-center gap-2 text-left"
                  @click="toggleGroupCollapse(group.key)"
                >
                  <ChevronRight
                    v-if="collapsedGroups.has(group.key)"
                    class="h-3.5 w-3.5 shrink-0 text-slate-400"
                  />
                  <ChevronDown
                    v-else
                    class="h-3.5 w-3.5 shrink-0 text-slate-400"
                  />
                  <span
                    class="h-2 w-2 shrink-0 rounded-full"
                    :class="fileDotClass(group.colorIndex)"
                  />
                  <span
                    class="max-w-[420px] truncate font-mono font-semibold text-slate-800 dark:text-slate-100"
                    :title="group.filePath || group.fileName"
                  >
                    {{ group.fileName }}
                  </span>
                  <span
                    class="shrink-0 rounded-full border px-2 py-0.5 font-mono text-[10px] font-medium"
                    :class="filePillClass(group.colorIndex)"
                  >
                    命中 {{ group.items.length }} 行
                  </span>
                </button>
                <button
                  v-if="group.sourceId && (activeScope || 'all') === 'all' && isMultiFileLoaded"
                  type="button"
                  class="shrink-0 text-[11px] font-medium text-sky-600 hover:underline dark:text-sky-400"
                  @click="emit('update:scope', group.sourceId)"
                >
                  仅看此文件
                </button>
              </div>

              <!-- Group Matched Rows -->
              <div
                v-if="!collapsedGroups.has(group.key)"
                class="divide-y divide-slate-100 dark:divide-slate-900"
              >
                <div
                  v-for="{ match: item, flatIndex: idx } in group.items"
                  :key="`${group.key}-${item.lineNumber}-${idx}`"
                  :data-match-idx="idx"
                  role="button"
                  class="group/row flex cursor-pointer items-baseline px-3 py-1 font-mono text-[11px] leading-5 transition-colors whitespace-nowrap"
                  :class="
                    idx === selectedMatchIdx
                      ? 'bg-sky-100/90 text-slate-950 dark:bg-sky-500/20 dark:text-slate-100'
                      : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-slate-900'
                  "
                  @click="selectMatch(idx)"
                >
                  <span
                    class="sticky left-0 z-10 -ml-3 w-[100px] shrink-0 select-none pl-3 pr-2 text-right font-semibold transition-colors"
                    :class="
                      idx === selectedMatchIdx
                        ? 'bg-sky-100 text-sky-700 dark:bg-[#07263f] dark:text-sky-300'
                        : 'bg-white text-slate-400 group-hover/row:bg-slate-100 dark:bg-slate-950 dark:text-slate-500 dark:group-hover/row:bg-slate-900'
                    "
                  >
                    Line {{ item.lineNumber }}:
                  </span>
                  <span>
                    <template
                      v-for="(seg, sIdx) in buildSegments(item.content, item.ranges)"
                      :key="sIdx"
                    >
                      <mark
                        v-if="seg.highlight"
                        class="rounded-sm px-0.5 font-medium"
                        :class="highlightClass(seg.colorIndex)"
                        >{{ seg.text }}</mark
                      >
                      <template v-else>{{ seg.text }}</template>
                    </template>
                  </span>
                </div>
              </div>
            </div>
          </div>

          <!-- Flat List (Single File) -->
          <div v-else class="min-w-max divide-y divide-slate-100 dark:divide-slate-900">
            <div
              v-for="(item, idx) in searchResult.matches"
              :key="`${item.filePath || 'single'}-${item.lineNumber}-${idx}`"
              :data-match-idx="idx"
              role="button"
              class="group/row flex cursor-pointer items-baseline px-3 py-1 font-mono text-[11px] leading-5 transition-colors whitespace-nowrap"
              :class="
                idx === selectedMatchIdx
                  ? 'bg-sky-100/90 text-slate-950 dark:bg-sky-500/20 dark:text-slate-100'
                  : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-slate-900'
              "
              @click="selectMatch(idx)"
            >
              <span
                class="sticky left-0 z-10 -ml-3 w-[100px] shrink-0 select-none pl-3 pr-2 text-right font-semibold transition-colors"
                :class="
                  idx === selectedMatchIdx
                    ? 'bg-sky-100 text-sky-700 dark:bg-[#07263f] dark:text-sky-300'
                    : 'bg-white text-slate-400 group-hover/row:bg-slate-100 dark:bg-slate-950 dark:text-slate-500 dark:group-hover/row:bg-slate-900'
                "
              >
                Line {{ item.lineNumber }}:
              </span>
              <span>
                <template
                  v-for="(seg, sIdx) in buildSegments(item.content, item.ranges)"
                  :key="sIdx"
                >
                  <mark
                    v-if="seg.highlight"
                    class="rounded-sm px-0.5 font-medium"
                    :class="highlightClass(seg.colorIndex)"
                    >{{ seg.text }}</mark
                  >
                  <template v-else>{{ seg.text }}</template>
                </template>
              </span>
            </div>
          </div>
        </div>

        <!-- Resizable Horizontal Split Divider -->
        <div
          title="上下拖拽调整区域高度"
          class="group flex h-2 shrink-0 cursor-row-resize items-center justify-center border-y border-slate-200 dark:border-slate-800 bg-slate-100 dark:bg-slate-900 hover:bg-sky-500/20"
          @mousedown="startDragSplit"
        >
          <div
            class="h-0.5 w-12 rounded-full bg-slate-300 dark:bg-slate-700 group-hover:bg-sky-500"
          />
        </div>
      </template>

      <!-- Lower Pane: Line-Numbered Log Context Viewer -->
      <div class="flex flex-1 flex-col overflow-hidden bg-slate-50 dark:bg-slate-950">
        <!-- Context Toolbar + Trace/Thread + Range Selection + Bookmarks + Wrap -->
        <div
          class="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/80 px-3.5 py-2 text-[11px]"
        >
          <div class="flex flex-wrap items-center gap-1.5 text-slate-600 dark:text-slate-300">
            <!-- Active Context File Badge (Multi-File Search / Jump Mode) -->
            <span
              v-if="!browseMode && isMultiFileLoaded && contextResult"
              class="inline-flex max-w-[240px] items-center gap-1.5 rounded-md border px-2 py-0.5 font-mono text-[10.5px] font-medium"
              :class="filePillClass(activeContextColorIndex)"
              :title="activeContextFilePath || activeContextFileName"
            >
              <span
                class="h-2 w-2 shrink-0 rounded-full"
                :class="fileDotClass(activeContextColorIndex)"
              />
              <span class="truncate">{{ activeContextFileName }}</span>
            </span>

            <!-- Browse Mode File Switcher (when in "all" scope with multiple files) -->
            <select
              v-if="browseMode && scopedSources.length > 1"
              :value="browseFileId"
              title="切换当前全文浏览的日志文件"
              class="max-w-[200px] truncate rounded-md border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-2 py-0.5 font-mono text-[10.5px] text-slate-700 dark:text-slate-200 focus:border-sky-500 focus:outline-none cursor-pointer"
              @change="handleBrowseFileDropdownChange"
            >
              <option
                v-for="src in scopedSources"
                :key="src.id"
                :value="src.id"
                class="bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100"
              >
                浏览：{{ src.fileName }}
              </option>
            </select>

            <span v-if="!browseMode && contextResult" class="font-mono">
              L{{ contextResult.startLine }}~{{ contextResult.endLine }}
              <span
                class="ml-1 text-rose-600 dark:text-rose-400 font-semibold"
              >
                (定位 L{{ contextResult.targetLine }})
              </span>
            </span>
            <Loader2
              v-if="contextLoading"
              class="h-3.5 w-3.5 animate-spin text-sky-500"
            />

            <!-- Selected Range Indicator -->
            <span
              v-if="normalizedRange"
              class="inline-flex items-center gap-1 rounded-md border border-sky-500/40 bg-sky-50 dark:bg-sky-500/15 px-2 py-0.5 font-medium text-sky-700 dark:text-sky-200"
            >
              已框选 L{{ normalizedRange.start }}~L{{ normalizedRange.end }}（{{
                selectedRangeLines.length
              }}
              行）
              <button
                type="button"
                title="取消行范围框选"
                class="rounded hover:bg-sky-200/70 dark:hover:bg-sky-500/30"
                @click="clearRangeSelection"
              >
                <X class="h-3 w-3" />
              </button>
            </span>

            <!-- Auto-Detected TraceId Tracking Button -->
            <button
              v-if="detectedIdentifiers.traceId"
              type="button"
              :title="`按 TraceId 串联完整请求链路：${detectedIdentifiers.traceId}`"
              class="flex items-center gap-1 rounded-md border border-violet-500/35 bg-violet-50 dark:bg-violet-500/10 px-2 py-0.5 text-left text-[11px] font-medium text-violet-700 dark:text-violet-300 hover:bg-violet-100 dark:hover:bg-violet-500/20"
              @click="trackIdentifier(detectedIdentifiers.traceId)"
            >
              <GitBranch class="h-3 w-3 shrink-0" />
              <span class="break-all">
                追踪 TraceId: {{ detectedIdentifiers.traceId }}
              </span>
            </button>

            <!-- Auto-Detected Thread Tracking Button -->
            <button
              v-if="detectedIdentifiers.threadName"
              type="button"
              :title="`按线程名串联上下文日志：${detectedIdentifiers.threadName}`"
              class="flex items-center gap-1 rounded-md border border-emerald-500/35 bg-emerald-50 dark:bg-emerald-500/10 px-2 py-0.5 text-left text-[11px] font-medium text-emerald-700 dark:text-emerald-300 hover:bg-emerald-100 dark:hover:bg-emerald-500/20"
              @click="trackIdentifier(detectedIdentifiers.threadName)"
            >
              <Cpu class="h-3 w-3 shrink-0" />
              <span class="break-all">
                追踪线程: {{ detectedIdentifiers.threadName }}
              </span>
            </button>

            <!-- Quick Search for Selected Text -->
            <button
              v-if="selectedSelectionText"
              type="button"
              class="flex items-center gap-1 rounded-md border border-amber-500/40 bg-amber-50 dark:bg-amber-500/10 px-2 py-0.5 text-[11px] font-medium text-amber-800 dark:text-amber-300 hover:bg-amber-100 dark:hover:bg-amber-500/20"
              @click="trackIdentifier(selectedSelectionText)"
            >
              <Search class="h-3 w-3 shrink-0" />
              <span class="max-w-[140px] truncate">
                搜选中: {{ selectedSelectionText }}
              </span>
            </button>

            <!-- Quick Format for Selected Text (supports multi-line & super-long selections) -->
            <button
              v-if="selectedRawSnippet"
              type="button"
              title="将当前选中的文本送入 JSON / SQL 格式化查看器"
              class="flex items-center gap-1 rounded-md border border-sky-500/40 bg-sky-50 dark:bg-sky-500/10 px-2 py-0.5 text-[11px] font-medium text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-500/20"
              @click="handleFormatSelection"
            >
              <Braces class="h-3 w-3 shrink-0" />
              <span>格式化选中</span>
            </button>

            <!-- Bookmark Navigation Pill -->
            <div
              v-if="sortedBookmarks.length > 0"
              class="inline-flex items-center gap-0.5 rounded-md border border-amber-500/35 bg-amber-50 dark:bg-amber-500/10 px-1.5 py-0.5 text-amber-700 dark:text-amber-300"
            >
              <Bookmark class="h-3 w-3 fill-current" />
              <span class="font-mono text-[10px]">{{
                sortedBookmarks.length
              }}</span>
              <button
                type="button"
                title="上一个书签"
                class="rounded p-0.5 hover:bg-amber-200/70 dark:hover:bg-amber-500/20"
                @click="jumpToBookmark(-1)"
              >
                <ChevronUp class="h-3 w-3" />
              </button>
              <button
                type="button"
                title="下一个书签"
                class="rounded p-0.5 hover:bg-amber-200/70 dark:hover:bg-amber-500/20"
                @click="jumpToBookmark(1)"
              >
                <ChevronDown class="h-3 w-3" />
              </button>
              <button
                type="button"
                title="清空全部书签"
                class="rounded p-0.5 hover:bg-amber-200/70 dark:hover:bg-amber-500/20"
                @click="clearBookmarks"
              >
                <X class="h-3 w-3" />
              </button>
            </div>
          </div>

          <div
            v-if="contextResult && contextResult.lines.length > 0"
            class="flex flex-wrap items-center gap-1.5"
          >
            <span
              v-if="!normalizedRange"
              class="hidden xl:inline text-[10px] text-slate-400 dark:text-slate-500 mr-1"
            >
              Shift+点行号可框选精准区间
            </span>

            <button
              type="button"
              title="一键格式化当前定位行 / 框选区间内的 JSON 或 SQL（自动配对 MyBatis 参数行）"
              class="flex items-center gap-1 rounded-md border border-sky-300 dark:border-sky-500/40 bg-sky-50 dark:bg-sky-500/10 px-2 py-1 text-[11px] font-medium text-sky-700 dark:text-sky-300 transition hover:bg-sky-100 dark:hover:bg-sky-500/20"
              @click="handleFormatCurrentContext"
            >
              <Braces class="h-3 w-3" />
              JSON/SQL
            </button>

            <button
              type="button"
              :title="wordWrap ? '关闭自动换行' : '开启自动换行（适合长 JSON / SQL）'"
              class="flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition"
              :class="
                wordWrap
                  ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
                  : 'border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700'
              "
              @click="wordWrap = !wordWrap"
            >
              <WrapText class="h-3 w-3" />
              换行
            </button>

            <button
              type="button"
              :disabled="exporting"
              class="flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700 disabled:opacity-50"
              @click="handleExportContextSnippet"
            >
              <Download class="h-3 w-3" />
              {{ normalizedRange ? "导出选中" : "导出片段" }}
            </button>

            <button
              type="button"
              class="flex items-center gap-1 rounded-md border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
              @click="handleCopyContext"
            >
              <Check v-if="copiedContext" class="h-3 w-3 text-emerald-500" />
              <Copy v-else class="h-3 w-3" />
              {{
                copiedContext
                  ? "已复制"
                  : normalizedRange
                    ? `复制选中 (${selectedRangeLines.length})`
                    : "复制"
              }}
            </button>

            <div class="group/diag-ai relative">
              <button
                type="button"
                class="flex items-center gap-1 rounded-md bg-sky-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-sky-500"
                @click="handleDiagnoseContext"
              >
                <Sparkles class="h-3 w-3" />
                {{
                  normalizedRange
                    ? `选中 ${selectedRangeLines.length} 行送入 AI`
                    : "送入 AI 诊断"
                }}
              </button>

              <!-- Hover Explanation Tooltip -->
              <div
                role="tooltip"
                class="pointer-events-none invisible absolute right-0 top-full z-30 mt-1.5 w-72 translate-y-1 rounded-xl border border-slate-200 dark:border-slate-700 bg-white/95 dark:bg-slate-900/95 p-3 text-left text-[11px] leading-relaxed text-slate-600 dark:text-slate-300 opacity-0 shadow-xl backdrop-blur transition-all duration-150 group-hover/diag-ai:visible group-hover/diag-ai:translate-y-0 group-hover/diag-ai:opacity-100"
              >
                <div class="flex items-center gap-1.5 font-semibold text-slate-900 dark:text-slate-100">
                  <Sparkles class="h-3.5 w-3.5 text-sky-500" />
                  <span>片段送入 AI 深度诊断</span>
                </div>
                <p class="mt-1 text-[10.5px] text-slate-500 dark:text-slate-400">
                  {{
                    normalizedRange
                      ? `将已框选的 L${normalizedRange.start}~L${normalizedRange.end}（${selectedRangeLines.length} 行）送入诊断页：`
                      : "将当前展开的日志上下文（或 Shift+点击行号框选区间）送入诊断页："
                  }}
                </p>
                <ul class="mt-1.5 space-y-1 text-[10.5px]">
                  <li>• 自动识别堆栈并跨项目关联本地<strong class="text-slate-800 dark:text-slate-200"> Java 源码与表 DDL</strong></li>
                  <li>• 流式生成根因假设、<strong class="text-emerald-700 dark:text-emerald-300">只读核查 SQL</strong> 与回复话术</li>
                  <li>• 支持后续<strong class="text-sky-700 dark:text-sky-300">多轮追问</strong>（修复 Diff / 优化 SQL / 改写话术）</li>
                </ul>
                <p class="mt-2 border-t border-slate-200/80 dark:border-slate-800 pt-1.5 text-[10px] text-emerald-700 dark:text-emerald-400">
                  发往大模型前自动经本地脱敏引擎处理。
                </p>
              </div>
            </div>

            <!-- AI Trace Chain Causal Analysis Button (grouped with AI actions on the right) -->
            <div
              v-if="detectedIdentifiers.traceId"
              class="group/trace-ai relative"
            >
              <button
                type="button"
                class="flex items-center gap-1 rounded-md bg-violet-600 px-2.5 py-1 text-[11px] font-medium text-white shadow-sm transition hover:bg-violet-500"
                @click="emit('analyze-trace', detectedIdentifiers.traceId)"
              >
                <GitBranch class="h-3 w-3 shrink-0" />
                <span>AI 链路因果分析</span>
              </button>

              <!-- Hover Explanation Tooltip -->
              <div
                role="tooltip"
                class="pointer-events-none invisible absolute right-0 top-full z-30 mt-1.5 w-72 translate-y-1 rounded-xl border border-slate-200 dark:border-slate-700 bg-white/95 dark:bg-slate-900/95 p-3 text-left text-[11px] leading-relaxed text-slate-600 dark:text-slate-300 opacity-0 shadow-xl backdrop-blur transition-all duration-150 group-hover/trace-ai:visible group-hover/trace-ai:translate-y-0 group-hover/trace-ai:opacity-100"
              >
                <div class="flex items-center gap-1.5 font-semibold text-slate-900 dark:text-slate-100">
                  <GitBranch class="h-3.5 w-3.5 text-violet-500" />
                  <span>TraceId 链路级 AI 因果分析</span>
                </div>
                <p class="mt-1 text-[10.5px] text-slate-500 dark:text-slate-400">
                  同一请求出现连环报错时，自动串联整条链路找出第一推动力：
                </p>
                <ul class="mt-1.5 space-y-1 text-[10.5px]">
                  <li>• 流式抽取该 TraceId 全部日志及<strong class="text-slate-800 dark:text-slate-200">关联多行堆栈</strong></li>
                  <li>• 按时间线区分<strong class="text-rose-600 dark:text-rose-300">源头根因</strong>与<strong class="text-slate-800 dark:text-slate-200">次生级联报错</strong></li>
                  <li>• 输出只读核查 SQL，并可一键定位首次报错行</li>
                </ul>
                <p class="mt-2 border-t border-slate-200/80 dark:border-slate-800 pt-1.5 text-[10px] text-emerald-700 dark:text-emerald-400">
                  Rust 本地自动脱敏与裁剪后发往大模型。
                </p>
              </div>
            </div>
          </div>
        </div>

        <div
          v-if="contextError"
          class="p-4 text-xs text-rose-600 dark:text-rose-300"
        >
          {{ contextError }}
        </div>

        <!-- Context Code Lines -->
        <div
          v-else-if="contextResult"
          ref="contextScrollRef"
          class="flex-1 overflow-auto font-mono text-[11px] leading-5"
          @mouseup="handleContextMouseUp"
          @scroll="handleContextScroll"
        >
          <div
            v-if="contextResult.hasMoreBefore"
            class="border-b border-slate-200 dark:border-slate-800 bg-slate-100/70 dark:bg-slate-900/60 px-4 py-1 text-center"
          >
            <button
              type="button"
              :disabled="contextLoading"
              class="inline-flex items-center gap-1 text-[11px] text-sky-600 dark:text-sky-400 hover:underline disabled:opacity-50"
              @click="loadMoreBefore"
            >
              <ArrowUp class="h-3 w-3" />
              向上加载更多 60 行
            </button>
          </div>
          <div
            v-else-if="adjacentSlices.prev"
            class="border-b border-slate-200 dark:border-slate-800 bg-indigo-50/70 dark:bg-indigo-500/10 px-4 py-1.5 text-center"
          >
            <button
              type="button"
              :disabled="contextLoading"
              class="inline-flex max-w-full items-center gap-1.5 text-[11px] font-medium text-indigo-700 dark:text-indigo-300 hover:underline disabled:opacity-50"
              :title="`跳转到上一切片尾部：${adjacentSlices.prev.fileName}`"
              @click="jumpToAdjacentSlice(adjacentSlices.prev, 'end')"
            >
              <ArrowUp class="h-3 w-3 shrink-0" />
              <span class="truncate">
                已达切片顶部 · 衔接上一切片尾部：{{ adjacentSlices.prev.fileName }}
              </span>
            </button>
          </div>

          <div class="py-1" :class="wordWrap ? 'w-full' : 'min-w-max'">
            <div
              v-for="line in contextResult.lines"
              :key="line.lineNumber"
              :data-target-line="line.isTarget ? 'true' : undefined"
              class="group flex items-stretch pr-2 cursor-pointer"
              :class="[
                wordWrap ? 'whitespace-pre-wrap break-all' : 'whitespace-pre',
                lineRowClass(line),
              ]"
              @click="handleLineClick(line.lineNumber, $event)"
            >
              <!-- Sticky Gutter: Bookmark + Line Number (横向滚动时固定在左侧) -->
              <div
                class="sticky left-0 z-10 shrink-0 bg-white dark:bg-slate-950"
              >
                <div
                  class="flex h-full items-start border-l-2 py-0.5 pl-2"
                  :class="lineGutterClass(line)"
                >
                  <!-- Bookmark Toggle Gutter -->
                  <button
                    type="button"
                    :title="
                      bookmarkSet.has(line.lineNumber)
                        ? '取消书签标记'
                        : '添加书签标记（方便多行对比跳转）'
                    "
                    class="mr-1 mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded transition"
                    :class="
                      bookmarkSet.has(line.lineNumber)
                        ? 'text-amber-500 dark:text-amber-400 opacity-100'
                        : 'text-slate-400 opacity-0 group-hover:opacity-100 hover:text-amber-500'
                    "
                    @click.stop="toggleBookmark(line.lineNumber)"
                  >
                    <Bookmark
                      class="h-3 w-3"
                      :class="bookmarkSet.has(line.lineNumber) ? 'fill-current' : ''"
                    />
                  </button>

                  <!-- Line Number Gutter -->
                  <span
                    class="w-14 shrink-0 select-none text-right"
                    :class="[
                      hasAnyLinePayload
                        ? 'pr-2'
                        : 'mr-3 border-r border-slate-200 dark:border-slate-800 pr-2.5',
                      isLineInSelectedRange(line.lineNumber)
                        ? 'font-bold text-sky-600 dark:text-sky-400'
                        : isHighlightedTargetLine(line)
                          ? 'font-bold text-rose-600 dark:text-rose-400'
                          : bookmarkSet.has(line.lineNumber)
                            ? 'font-semibold text-amber-600 dark:text-amber-400'
                            : 'text-slate-400 dark:text-slate-600',
                    ]"
                  >
                    {{ line.lineNumber }}
                  </span>

                  <!-- Sticky JSON / SQL Payload Badge Column (仅当前窗口存在载荷时显示) -->
                  <span
                    v-if="hasAnyLinePayload"
                    class="mr-3 flex h-5 w-[56px] shrink-0 select-none items-center justify-center border-r border-slate-200 dark:border-slate-800 pr-2"
                  >
                    <button
                      v-if="linePayloadKindMap.has(line.lineNumber)"
                      type="button"
                      :title="
                        linePayloadKindMap.get(line.lineNumber) === 'sql'
                          ? '一键格式化此行 SQL（自动配对 MyBatis 参数）'
                          : '一键格式化查看此行 JSON 折叠树'
                      "
                      class="inline-flex items-center gap-0.5 whitespace-nowrap rounded border px-1 py-0 font-sans text-[9.5px] font-semibold leading-4 transition"
                      :class="
                        linePayloadKindMap.get(line.lineNumber) === 'sql'
                          ? 'border-emerald-300/80 bg-emerald-50 text-emerald-700 hover:bg-emerald-100 dark:border-emerald-500/40 dark:bg-emerald-500/15 dark:text-emerald-300 dark:hover:bg-emerald-500/30'
                          : 'border-sky-300/80 bg-sky-50 text-sky-700 hover:bg-sky-100 dark:border-sky-500/40 dark:bg-sky-500/15 dark:text-sky-300 dark:hover:bg-sky-500/30'
                      "
                      @click.stop="handleOpenLinePayload(line.lineNumber)"
                    >
                      <Database
                        v-if="linePayloadKindMap.get(line.lineNumber) === 'sql'"
                        class="h-2.5 w-2.5 shrink-0"
                      />
                      <Braces v-else class="h-2.5 w-2.5 shrink-0" />
                      <span>{{
                        linePayloadKindMap.get(line.lineNumber) === "sql"
                          ? "SQL"
                          : "JSON"
                      }}</span>
                    </button>
                  </span>
                </div>
              </div>

              <!-- Line Content -->
              <span class="min-w-0 flex-1 select-text py-0.5">
                <template
                  v-for="(seg, sIdx) in buildSegments(line.content, line.ranges)"
                  :key="sIdx"
                >
                  <mark
                    v-if="seg.highlight"
                    class="rounded-sm px-0.5 font-medium"
                    :class="highlightClass(seg.colorIndex)"
                    >{{ seg.text }}</mark
                  >
                  <template v-else>{{ seg.text }}</template>
                </template>
              </span>
            </div>
          </div>

          <div
            v-if="contextResult.hasMoreAfter"
            class="border-t border-slate-200 dark:border-slate-800 bg-slate-100/70 dark:bg-slate-900/60 px-4 py-1 text-center"
          >
            <button
              type="button"
              :disabled="contextLoading"
              class="inline-flex items-center gap-1 text-[11px] text-sky-600 dark:text-sky-400 hover:underline disabled:opacity-50"
              @click="loadMoreAfter"
            >
              <ArrowDown class="h-3 w-3" />
              向下加载更多 {{ browseMode ? BROWSE_PAGE_SIZE : 60 }} 行
            </button>
          </div>
          <div
            v-else-if="adjacentSlices.next"
            class="border-t border-slate-200 dark:border-slate-800 bg-indigo-50/70 dark:bg-indigo-500/10 px-4 py-1.5 text-center"
          >
            <button
              type="button"
              :disabled="contextLoading"
              class="inline-flex max-w-full items-center gap-1.5 text-[11px] font-medium text-indigo-700 dark:text-indigo-300 hover:underline disabled:opacity-50"
              :title="`跳转到下一切片开头：${adjacentSlices.next.fileName}`"
              @click="jumpToAdjacentSlice(adjacentSlices.next, 'start')"
            >
              <ArrowDown class="h-3 w-3 shrink-0" />
              <span class="truncate">
                已达切片末尾 · 衔接下一切片开头：{{ adjacentSlices.next.fileName }}
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
