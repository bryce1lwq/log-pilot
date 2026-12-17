<script setup lang="ts">
import { computed, ref } from "vue";
import {
  AlertTriangle,
  Search,
  Clock,
  Zap,
  ArrowUpRight,
  ArrowDownWideNarrow,
  ArrowUpNarrowWide,
  Sparkles,
  Loader2,
  X,
  ChevronDown,
  ChevronUp,
  ChevronRight,
  Files,
  Archive,
  FolderOpen,
} from "lucide-vue-next";
import type { ErrorCluster, LogScanResult, LogSourceEntry } from "../types";
import {
  fileDotClass,
  filePillClass,
  formatCompressionBadge,
} from "../utils/fileColors";

const props = defineProps<{
  scanResult: LogScanResult | null;
  selectedId: string | null;
  triageAnalyzing?: boolean;
  hasTriageReport?: boolean;
  logSources?: LogSourceEntry[];
  activeScope?: string;
}>();

const emit = defineEmits<{
  (e: "select", cluster: ErrorCluster): void;
  (e: "inspect-in-search", cluster: ErrorCluster): void;
  (e: "global-triage"): void;
  (e: "select-scope", scope: string): void;
  (e: "remove-source", sourceId: string): void;
  (e: "remove-group", groupId: string): void;
  (e: "clear-all-sources"): void;
}>();

const fileListExpanded = ref(true);
const collapsedArchiveGroups = ref<Set<string>>(new Set());

interface SourceDisplayGroup {
  type: "group";
  groupId: string;
  groupName: string;
  groupKind: string;
  items: LogSourceEntry[];
  sizeBytes: number;
  totalLines: number;
  totalErrors: number;
}

interface SourceDisplayStandalone {
  type: "standalone";
  item: LogSourceEntry;
}

type SourceDisplayNode = SourceDisplayGroup | SourceDisplayStandalone;

const isMultiFile = computed(() => (props.logSources?.length ?? 0) > 1);

const hasArchiveGroups = computed(() =>
  (props.logSources ?? []).some((s) => Boolean(s.groupId))
);

const showSourceManager = computed(
  () => isMultiFile.value || hasArchiveGroups.value
);

const groupedSourceNodes = computed<SourceDisplayNode[]>(() => {
  const list = props.logSources ?? [];
  const nodes: SourceDisplayNode[] = [];
  const groupMap = new Map<string, SourceDisplayGroup>();

  for (const src of list) {
    if (src.groupId) {
      let grp = groupMap.get(src.groupId);
      if (!grp) {
        grp = {
          type: "group",
          groupId: src.groupId,
          groupName: src.groupName || "归档分组",
          groupKind: src.groupKind || "zip",
          items: [],
          sizeBytes: 0,
          totalLines: 0,
          totalErrors: 0,
        };
        groupMap.set(src.groupId, grp);
        nodes.push(grp);
      }
      grp.items.push(src);
      grp.sizeBytes += src.scanResult.fileSizeBytes;
      grp.totalLines += src.scanResult.totalLines;
      grp.totalErrors += src.scanResult.totalErrorEvents;
    } else {
      nodes.push({ type: "standalone", item: src });
    }
  }
  return nodes;
});

function toggleArchiveGroupCollapse(groupId: string) {
  const next = new Set(collapsedArchiveGroups.value);
  if (next.has(groupId)) {
    next.delete(groupId);
  } else {
    next.add(groupId);
  }
  collapsedArchiveGroups.value = next;
}

function groupBadgeLabel(kind: string): string {
  switch (kind) {
    case "zip":
      return "ZIP";
    case "targz":
      return "TGZ";
    case "tar":
      return "TAR";
    case "dir":
      return "DIR";
    default:
      return kind.toUpperCase();
  }
}

const singleSource = computed<LogSourceEntry | null>(() => {
  const list = props.logSources ?? [];
  return list.length === 1 ? list[0] : null;
});

const totalSummary = computed(() => {
  const list = props.logSources ?? [];
  let sizeBytes = 0;
  let totalLines = 0;
  let totalErrors = 0;
  for (const item of list) {
    sizeBytes += item.scanResult.fileSizeBytes;
    totalLines += item.scanResult.totalLines;
    totalErrors += item.scanResult.totalErrorEvents;
  }
  return { sizeBytes, totalLines, totalErrors };
});

const keyword = ref("");
type SortField = "count" | "lastSeen";
type SortOrder = "desc" | "asc";
type KindFilter = "all" | "stack" | "soft";

const sortField = ref<SortField>("count");
const sortOrder = ref<SortOrder>("desc");
const kindFilter = ref<KindFilter>("all");

function isSoftCluster(cluster: ErrorCluster): boolean {
  return (
    cluster.clusterKind === "soft_biz_error" ||
    cluster.clusterKind === "app_error" ||
    cluster.exceptionType === "ApplicationErrorLog"
  );
}

const clusterCounts = computed(() => {
  const clusters = props.scanResult?.clusters ?? [];
  let stack = 0;
  let soft = 0;
  for (const c of clusters) {
    if (isSoftCluster(c)) {
      soft += 1;
    } else {
      stack += 1;
    }
  }
  return { all: clusters.length, stack, soft };
});

const TIMESTAMP_PREFIX_RE = /^\d{4}-\d{2}-\d{2}/;

/**
 * 切换左侧异常聚类列表的排序字段或升降序：
 * - 点击当前已激活字段：在降序（desc）与升序（asc）间切换；
 * - 切换到另一字段：默认从降序（desc）开始。
 */
function toggleSort(field: SortField) {
  if (sortField.value === field) {
    sortOrder.value = sortOrder.value === "desc" ? "asc" : "desc";
  } else {
    sortField.value = field;
    sortOrder.value = "desc";
  }
}

/**
 * 比较两条异常聚类的最近出现时间（lastSeen）：
 * - 真实时间戳（YYYY-MM-DD 开头）优先排在占位文案（「实时粘贴」「未知时间」）之前；
 * - 同为真实时间戳时按字符串字典序结合升降序方向（dir）比较。
 */
function compareLastSeen(a: string, b: string, dir: number): number {
  const aValid = TIMESTAMP_PREFIX_RE.test(a);
  const bValid = TIMESTAMP_PREFIX_RE.test(b);
  if (aValid !== bValid) {
    return aValid ? -1 : 1;
  }
  if (a === b) return 0;
  return (a < b ? -1 : 1) * dir;
}

/**
 * 左侧异常列表最终渲染数据（关键字筛选 + 排序）：
 * - 数据源 `scanResult.clusters` 由后端 `log_parser.rs::flush_event` 按指纹聚合而来，
 *   其中 `exceptionType` 为完整根因异常类名，`count` 为该指纹在日志中的出现次数（如 ×5）；
 * - 按「次数」排序时遵循 `count → lastSeen`，按「最近时间」排序时遵循 `lastSeen → count`。
 */
const filteredClusters = computed(() => {
  if (!props.scanResult) return [];
  const q = keyword.value.trim().toLowerCase();
  const byKind = props.scanResult.clusters.filter((c) => {
    if (kindFilter.value === "stack") return !isSoftCluster(c);
    if (kindFilter.value === "soft") return isSoftCluster(c);
    return true;
  });
  const list = q
    ? byKind.filter(
        (c) =>
          c.exceptionType.toLowerCase().includes(q) ||
          c.message.toLowerCase().includes(q) ||
          c.fingerprint.toLowerCase().includes(q) ||
          (c.bizCode?.toLowerCase().includes(q) ?? false) ||
          (c.bizMsg?.toLowerCase().includes(q) ?? false) ||
          (c.sourceLocation?.toLowerCase().includes(q) ?? false)
      )
    : [...byKind];

  const dir = sortOrder.value === "desc" ? -1 : 1;
  return list.sort((a, b) => {
    if (sortField.value === "count") {
      if (a.count !== b.count) return (a.count - b.count) * dir;
      return compareLastSeen(a.lastSeen, b.lastSeen, dir);
    }
    const timeDiff = compareLastSeen(a.lastSeen, b.lastSeen, dir);
    if (timeDiff !== 0) return timeDiff;
    return (a.count - b.count) * dir;
  });
});

/**
 * 将后端返回的完整 Java 异常类名（如 `com.bosssoft...FeignInvokeException`）
 * 截取最后一个 `.` 之后的短类名（如 `FeignInvokeException`），作为左侧卡片的红色标题显示。
 */
function shortException(full: string): string {
  const idx = full.lastIndexOf(".");
  return idx >= 0 ? full.slice(idx + 1) : full;
}

function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}
</script>

<template>
  <div class="flex flex-1 flex-col overflow-hidden">
    <!-- Multi-file / Archive Workspace Switcher -->
    <div
      v-if="showSourceManager && logSources && logSources.length > 0"
      class="mb-2.5 overflow-hidden rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50/90 dark:bg-slate-900/80 text-[11px]"
    >
      <div
        class="flex items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-white/80 dark:bg-slate-950/60 px-2.5 py-1.5"
      >
        <div class="flex items-center gap-1.5 font-semibold text-slate-700 dark:text-slate-200">
          <Files class="h-3.5 w-3.5 text-sky-500" />
          <span>已导入日志</span>
          <span
            class="rounded-full bg-slate-200/80 dark:bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-slate-700 dark:text-slate-300"
          >
            {{ logSources.length }}
          </span>
        </div>
        <div class="flex items-center gap-2 text-[10px]">
          <button
            type="button"
            class="inline-flex items-center gap-0.5 text-sky-600 dark:text-sky-400 hover:underline"
            @click="fileListExpanded = !fileListExpanded"
          >
            {{ fileListExpanded ? "收起" : "展开" }}
            <ChevronUp v-if="fileListExpanded" class="h-3 w-3" />
            <ChevronDown v-else class="h-3 w-3" />
          </button>
          <button
            type="button"
            class="text-slate-400 hover:text-rose-600 dark:hover:text-rose-400"
            @click="emit('clear-all-sources')"
          >
            清空
          </button>
        </div>
      </div>

      <div class="p-1.5 space-y-1">
        <!-- Scope: All Files (Merged) -->
        <button
          v-if="logSources.length > 1"
          type="button"
          class="flex w-full items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-left transition"
          :class="
            (activeScope || 'all') === 'all'
              ? 'border-sky-500/70 bg-sky-50 dark:bg-sky-500/15 text-slate-900 dark:text-slate-100'
              : 'border-transparent hover:bg-slate-100 dark:hover:bg-slate-800/80 text-slate-700 dark:text-slate-300'
          "
          @click="emit('select-scope', 'all')"
        >
          <div class="min-w-0">
            <div class="flex items-center gap-1.5">
              <span class="inline-flex -space-x-1 shrink-0">
                <span
                  v-for="src in logSources.slice(0, 5)"
                  :key="src.id"
                  class="inline-block h-2 w-2 rounded-full ring-1 ring-white dark:ring-slate-900"
                  :class="fileDotClass(src.colorIndex)"
                />
              </span>
              <span class="truncate font-semibold">全部文件（联合视图）</span>
            </div>
            <p class="mt-0.5 truncate font-mono text-[10px] text-slate-500 dark:text-slate-400">
              {{ formatSize(totalSummary.sizeBytes) }} · {{ totalSummary.totalLines.toLocaleString() }} 行
            </p>
          </div>
          <span
            class="shrink-0 rounded bg-rose-100 dark:bg-rose-500/20 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-rose-700 dark:text-rose-300"
          >
            {{ totalSummary.totalErrors }} 错
          </span>
        </button>

        <!-- Grouped Archive/Folder & Standalone File Entries -->
        <div
          v-if="fileListExpanded"
          class="max-h-48 space-y-1 overflow-y-auto pr-0.5"
        >
          <template
            v-for="node in groupedSourceNodes"
            :key="node.type === 'group' ? `grp_${node.groupId}` : node.item.id"
          >
            <!-- Archive / Folder Group -->
            <div
              v-if="node.type === 'group'"
              class="rounded-lg border border-slate-200/90 dark:border-slate-800 bg-white/70 dark:bg-slate-950/50 overflow-hidden"
            >
              <div
                class="group flex items-center justify-between gap-1 px-2 py-1 transition"
                :class="
                  activeScope === `group:${node.groupId}`
                    ? 'bg-sky-50 dark:bg-sky-500/15'
                    : 'hover:bg-slate-100/80 dark:hover:bg-slate-800/60'
                "
              >
                <button
                  type="button"
                  class="shrink-0 rounded p-0.5 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                  :title="collapsedArchiveGroups.has(node.groupId) ? '展开切片' : '折叠切片'"
                  @click.stop="toggleArchiveGroupCollapse(node.groupId)"
                >
                  <ChevronRight
                    v-if="collapsedArchiveGroups.has(node.groupId)"
                    class="h-3 w-3"
                  />
                  <ChevronDown v-else class="h-3 w-3" />
                </button>
                <button
                  type="button"
                  class="min-w-0 flex-1 text-left"
                  :title="`切换至整包范围：${node.groupName}`"
                  @click="emit('select-scope', `group:${node.groupId}`)"
                >
                  <div class="flex items-center gap-1 min-w-0">
                    <FolderOpen
                      v-if="node.groupKind === 'dir'"
                      class="h-3 w-3 shrink-0 text-amber-500"
                    />
                    <Archive
                      v-else
                      class="h-3 w-3 shrink-0 text-indigo-500 dark:text-indigo-400"
                    />
                    <span
                      class="truncate font-semibold text-slate-800 dark:text-slate-100"
                    >
                      {{ node.groupName }}
                    </span>
                    <span
                      class="shrink-0 rounded bg-indigo-100/90 dark:bg-indigo-500/20 px-1 py-0.2 font-mono text-[9px] font-semibold text-indigo-700 dark:text-indigo-300"
                    >
                      {{ groupBadgeLabel(node.groupKind) }}·{{ node.items.length }}
                    </span>
                  </div>
                  <div
                    class="mt-0.5 flex items-center gap-1.5 pl-4 font-mono text-[10px] text-slate-500 dark:text-slate-400"
                  >
                    <span>{{ formatSize(node.sizeBytes) }}</span>
                    <span>·</span>
                    <span>{{ node.totalLines.toLocaleString() }} 行</span>
                    <span>·</span>
                    <span class="text-rose-600 dark:text-rose-400">
                      {{ node.totalErrors }} 错
                    </span>
                  </div>
                </button>
                <button
                  type="button"
                  title="移除整个压缩包/目录及其全部切片"
                  class="shrink-0 rounded p-0.5 text-slate-400 opacity-70 transition hover:bg-rose-100 hover:text-rose-600 dark:hover:bg-rose-500/20 dark:hover:text-rose-300 group-hover:opacity-100"
                  @click.stop="emit('remove-group', node.groupId)"
                >
                  <X class="h-3 w-3" />
                </button>
              </div>

              <!-- Slices inside archive/folder -->
              <div
                v-if="!collapsedArchiveGroups.has(node.groupId)"
                class="border-t border-slate-200/70 dark:border-slate-800/80 bg-slate-50/60 dark:bg-slate-900/40 px-1.5 py-1 space-y-0.5"
              >
                <div
                  v-for="src in node.items"
                  :key="src.id"
                  class="group flex items-center justify-between gap-1 rounded-md border px-2 py-1 transition"
                  :class="
                    activeScope === src.id
                      ? 'border-sky-500/70 bg-sky-50 dark:bg-sky-500/15'
                      : 'border-transparent hover:bg-slate-100 dark:hover:bg-slate-800/70'
                  "
                >
                  <button
                    type="button"
                    class="min-w-0 flex-1 text-left"
                    :title="src.filePath || src.fileName"
                    @click="emit('select-scope', src.id)"
                  >
                    <div class="flex items-center gap-1.5 min-w-0">
                      <span
                        class="h-2 w-2 shrink-0 rounded-full"
                        :class="fileDotClass(src.colorIndex)"
                      />
                      <span
                        class="truncate font-medium text-slate-800 dark:text-slate-200"
                      >
                        {{ src.fileName }}
                      </span>
                      <span
                        v-if="formatCompressionBadge(src.compression)"
                        class="shrink-0 rounded bg-slate-200/90 dark:bg-slate-800 px-1 font-mono text-[9px] text-slate-600 dark:text-slate-300"
                      >
                        {{ formatCompressionBadge(src.compression) }}
                      </span>
                      <span
                        v-if="src.truncatedWarning"
                        :title="src.truncatedWarning"
                        class="shrink-0 text-amber-500 dark:text-amber-400"
                      >
                        <AlertTriangle class="h-3 w-3" />
                      </span>
                    </div>
                    <div
                      class="mt-0.5 flex items-center gap-1.5 pl-3.5 font-mono text-[10px] text-slate-500 dark:text-slate-400"
                    >
                      <span>{{ formatSize(src.scanResult.fileSizeBytes) }}</span>
                      <span>·</span>
                      <span>{{ src.scanResult.totalLines.toLocaleString() }} 行</span>
                      <span>·</span>
                      <span class="text-rose-600 dark:text-rose-400">
                        {{ src.scanResult.totalErrorEvents }} 错
                      </span>
                    </div>
                  </button>
                  <button
                    type="button"
                    title="移除此切片"
                    class="shrink-0 rounded p-0.5 text-slate-400 opacity-70 transition hover:bg-rose-100 hover:text-rose-600 dark:hover:bg-rose-500/20 dark:hover:text-rose-300 group-hover:opacity-100"
                    @click.stop="emit('remove-source', src.id)"
                  >
                    <X class="h-3 w-3" />
                  </button>
                </div>
              </div>
            </div>

            <!-- Standalone File Entry -->
            <div
              v-else
              class="group flex items-center justify-between gap-1 rounded-lg border px-2 py-1 transition"
              :class="
                activeScope === node.item.id
                  ? 'border-sky-500/70 bg-sky-50 dark:bg-sky-500/15'
                  : 'border-transparent hover:bg-slate-100 dark:hover:bg-slate-800/70'
              "
            >
              <button
                type="button"
                class="min-w-0 flex-1 text-left"
                :title="node.item.filePath || node.item.fileName"
                @click="emit('select-scope', node.item.id)"
              >
                <div class="flex items-center gap-1.5 min-w-0">
                  <span
                    class="h-2 w-2 shrink-0 rounded-full"
                    :class="fileDotClass(node.item.colorIndex)"
                  />
                  <span
                    class="truncate font-medium text-slate-800 dark:text-slate-200"
                  >
                    {{ node.item.fileName }}
                  </span>
                  <span
                    v-if="formatCompressionBadge(node.item.compression)"
                    class="shrink-0 rounded bg-indigo-100/90 dark:bg-indigo-500/20 px-1 font-mono text-[9px] text-indigo-700 dark:text-indigo-300"
                  >
                    {{ formatCompressionBadge(node.item.compression) }}
                  </span>
                  <span
                    v-if="node.item.truncatedWarning"
                    :title="node.item.truncatedWarning"
                    class="shrink-0 text-amber-500 dark:text-amber-400"
                  >
                    <AlertTriangle class="h-3 w-3" />
                  </span>
                </div>
                <div
                  class="mt-0.5 flex items-center gap-1.5 pl-3.5 font-mono text-[10px] text-slate-500 dark:text-slate-400"
                >
                  <span>{{ formatSize(node.item.scanResult.fileSizeBytes) }}</span>
                  <span>·</span>
                  <span>{{ node.item.scanResult.totalLines.toLocaleString() }} 行</span>
                  <span>·</span>
                  <span class="text-rose-600 dark:text-rose-400">
                    {{ node.item.scanResult.totalErrorEvents }} 错
                  </span>
                </div>
              </button>
              <button
                type="button"
                title="从列表中移除此文件"
                class="shrink-0 rounded p-0.5 text-slate-400 opacity-70 transition hover:bg-rose-100 hover:text-rose-600 dark:hover:bg-rose-500/20 dark:hover:text-rose-300 group-hover:opacity-100"
                @click.stop="emit('remove-source', node.item.id)"
              >
                <X class="h-3 w-3" />
              </button>
            </div>
          </template>
        </div>
      </div>

      <!-- Global AI Triage Button inside multi-file summary -->
      <div
        v-if="scanResult && scanResult.clusters.length > 0"
        class="group/triage relative border-t border-slate-200 dark:border-slate-800 px-2 py-1.5"
      >
        <button
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-sky-500/35 bg-sky-50/90 dark:bg-sky-500/15 px-2.5 py-1.5 text-[11px] font-semibold text-sky-700 dark:text-sky-300 transition hover:border-sky-500/60 hover:bg-sky-100 dark:hover:bg-sky-500/25"
          @click="emit('global-triage')"
        >
          <Loader2 v-if="triageAnalyzing" class="h-3.5 w-3.5 animate-spin" />
          <Sparkles v-else class="h-3.5 w-3.5" />
          <span>
            {{
              triageAnalyzing
                ? "AI 全局研判生成中..."
                : hasTriageReport
                  ? "查看 AI 全局研判与故障简报"
                  : (activeScope || "all") === "all"
                    ? `AI 跨 ${logSources.length} 个文件全局研判（优先级 + 因果 + 简报）`
                    : "AI 全局研判（优先级 + 因果 + 简报）"
            }}
          </span>
        </button>
      </div>
    </div>

    <!-- Single-file Summary Card (unchanged sleek layout when <= 1 file) -->
    <div
      v-else-if="scanResult"
      class="mb-2.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/80 px-3 py-2 text-[11px]"
    >
      <div class="flex items-center justify-between gap-2 text-slate-700 dark:text-slate-300">
        <div class="flex min-w-0 flex-1 items-center gap-1.5">
          <span class="truncate font-medium" :title="scanResult.fileName">
            {{ scanResult.fileName }}
          </span>
          <span
            v-if="singleSource && formatCompressionBadge(singleSource.compression)"
            class="shrink-0 rounded bg-indigo-100/90 dark:bg-indigo-500/20 px-1 py-0.5 font-mono text-[9px] font-semibold text-indigo-700 dark:text-indigo-300"
          >
            {{ formatCompressionBadge(singleSource.compression) }}
          </span>
          <span
            v-if="singleSource?.truncatedWarning || scanResult.truncatedWarning"
            :title="singleSource?.truncatedWarning || scanResult.truncatedWarning || ''"
            class="shrink-0 text-amber-500 dark:text-amber-400"
          >
            <AlertTriangle class="h-3.5 w-3.5" />
          </span>
        </div>
        <div class="flex shrink-0 items-center gap-1.5">
          <span
            class="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded bg-emerald-50 dark:bg-emerald-500/15 px-1.5 py-0.5 text-emerald-700 dark:text-emerald-300 font-mono"
          >
            <Zap class="h-3 w-3 shrink-0" />
            {{ scanResult.elapsedMs }} ms
          </span>
          <button
            type="button"
            title="清空当前已导入日志"
            class="inline-flex shrink-0 items-center gap-0.5 whitespace-nowrap rounded px-1.5 py-0.5 text-[10px] text-slate-400 transition hover:bg-rose-100 hover:text-rose-600 dark:hover:bg-rose-500/20 dark:hover:text-rose-300"
            @click="emit('clear-all-sources')"
          >
            <X class="h-3 w-3 shrink-0" />
            清空
          </button>
        </div>
      </div>
      <div class="mt-1 flex items-center gap-3 text-slate-500 dark:text-slate-400">
        <span>{{ formatSize(scanResult.fileSizeBytes) }}</span>
        <span>{{ scanResult.totalLines.toLocaleString() }} 行</span>
        <span class="text-rose-600 dark:text-rose-400 font-medium">
          {{ scanResult.totalErrorEvents }} 条报错 → {{ scanResult.clusters.length }} 类
        </span>
      </div>
      <div
        v-if="scanResult.clusters.length > 0"
        class="group/triage relative mt-2"
      >
        <button
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-sky-500/35 bg-sky-50/90 dark:bg-sky-500/15 px-2.5 py-1.5 text-[11px] font-semibold text-sky-700 dark:text-sky-300 transition hover:border-sky-500/60 hover:bg-sky-100 dark:hover:bg-sky-500/25"
          @click="emit('global-triage')"
        >
          <Loader2 v-if="triageAnalyzing" class="h-3.5 w-3.5 animate-spin" />
          <Sparkles v-else class="h-3.5 w-3.5" />
          <span>
            {{
              triageAnalyzing
                ? "AI 全局研判生成中..."
                : hasTriageReport
                  ? "查看 AI 全局研判与故障简报"
                  : "AI 全局研判（优先级 + 因果 + 简报）"
            }}
          </span>
        </button>

        <!-- Hover Explanation Tooltip -->
        <div
          role="tooltip"
          class="pointer-events-none invisible absolute left-0 right-0 top-full z-30 mt-1.5 translate-y-1 rounded-xl border border-slate-200 dark:border-slate-700 bg-white/95 dark:bg-slate-900/95 p-3 text-left text-[11px] leading-relaxed text-slate-600 dark:text-slate-300 opacity-0 shadow-xl backdrop-blur transition-all duration-150 group-hover/triage:visible group-hover/triage:translate-y-0 group-hover/triage:opacity-100"
        >
          <div class="flex items-center gap-1.5 font-semibold text-slate-900 dark:text-slate-100">
            <Sparkles class="h-3.5 w-3.5 text-sky-500" />
            <span>全文件 AI 故障全局研判</span>
          </div>
          <p class="mt-1 text-[10.5px] text-slate-500 dark:text-slate-400">
            面对几十类报错不知先查哪条时，综合全文件异常频次与起止时间快速定调：
          </p>
          <ul class="mt-1.5 space-y-1 text-[10.5px]">
            <li>• 划分 <strong class="text-rose-600 dark:text-rose-300">P0 / P1 / P2</strong> 排查优先级</li>
            <li>• 推断跨异常的<strong class="text-slate-800 dark:text-slate-200">源头与级联因果关系</strong></li>
            <li>• 生成一键可发群的<strong class="text-sky-700 dark:text-sky-300">《线上异常排查简报》</strong></li>
          </ul>
          <p class="mt-2 border-t border-slate-200/80 dark:border-slate-800 pt-1.5 text-[10px] text-emerald-700 dark:text-emerald-400">
            仅发送本地脱敏后的聚合摘要，不上传原始日志。
          </p>
        </div>
      </div>
    </div>

    <div v-if="scanResult" class="mb-2.5 space-y-2">
      <div class="relative">
        <Search
          class="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-slate-400 dark:text-slate-500"
        />
        <input
          v-model="keyword"
          type="text"
          placeholder="筛选异常类型、业务码、类名或关键字..."
          class="w-full rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900 py-1.5 pl-8 pr-3 text-xs text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
        />
      </div>

      <!-- Kind Filter Tabs (shown when soft / non-stack errors are present) -->
      <div
        v-if="clusterCounts.soft > 0"
        class="grid grid-cols-3 gap-1 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-100/80 dark:bg-slate-900/80 p-0.5 text-[10.5px]"
      >
        <button
          type="button"
          class="rounded-md px-2 py-1 font-medium transition"
          :class="
            kindFilter === 'all'
              ? 'bg-white text-slate-900 shadow-sm dark:bg-slate-800 dark:text-slate-100'
              : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="kindFilter = 'all'"
        >
          全部 ({{ clusterCounts.all }})
        </button>
        <button
          type="button"
          class="rounded-md px-2 py-1 font-medium transition"
          :class="
            kindFilter === 'stack'
              ? 'bg-white text-rose-700 shadow-sm dark:bg-slate-800 dark:text-rose-300'
              : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="kindFilter = 'stack'"
        >
          堆栈 ({{ clusterCounts.stack }})
        </button>
        <button
          type="button"
          class="rounded-md px-2 py-1 font-medium transition"
          :class="
            kindFilter === 'soft'
              ? 'bg-white text-amber-700 shadow-sm dark:bg-slate-800 dark:text-amber-300'
              : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="kindFilter = 'soft'"
        >
          软报错 ({{ clusterCounts.soft }})
        </button>
      </div>

      <div class="flex items-center justify-between gap-1.5 text-[11px]">
        <span class="text-slate-400 dark:text-slate-500">
          排序 · {{ sortOrder === "desc" ? "降序" : "升序" }}
        </span>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-medium transition"
            :class="
              sortField === 'count'
                ? 'border-sky-500/50 bg-sky-50 text-sky-700 dark:border-sky-500/40 dark:bg-sky-500/15 dark:text-sky-300'
                : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 dark:border-slate-800 dark:bg-slate-900/70 dark:text-slate-400 dark:hover:border-slate-700 dark:hover:text-slate-200'
            "
            :title="
              sortField === 'count'
                ? sortOrder === 'desc'
                  ? '当前：次数降序 → 最近时间降序（点击切换升序）'
                  : '当前：次数升序 → 最近时间升序（点击切换降序）'
                : '按出现次数 → 最近时间排序'
            "
            @click="toggleSort('count')"
          >
            <span>次数</span>
            <ArrowDownWideNarrow
              v-if="sortField === 'count' && sortOrder === 'desc'"
              class="h-3 w-3"
            />
            <ArrowUpNarrowWide
              v-else-if="sortField === 'count' && sortOrder === 'asc'"
              class="h-3 w-3"
            />
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-medium transition"
            :class="
              sortField === 'lastSeen'
                ? 'border-sky-500/50 bg-sky-50 text-sky-700 dark:border-sky-500/40 dark:bg-sky-500/15 dark:text-sky-300'
                : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 dark:border-slate-800 dark:bg-slate-900/70 dark:text-slate-400 dark:hover:border-slate-700 dark:hover:text-slate-200'
            "
            :title="
              sortField === 'lastSeen'
                ? sortOrder === 'desc'
                  ? '当前：最近时间降序 → 次数降序（点击切换升序）'
                  : '当前：最近时间升序 → 次数升序（点击切换降序）'
                : '按最近出现时间 → 次数排序'
            "
            @click="toggleSort('lastSeen')"
          >
            <span>最近时间</span>
            <ArrowDownWideNarrow
              v-if="sortField === 'lastSeen' && sortOrder === 'desc'"
              class="h-3 w-3"
            />
            <ArrowUpNarrowWide
              v-else-if="sortField === 'lastSeen' && sortOrder === 'asc'"
              class="h-3 w-3"
            />
          </button>
        </div>
      </div>
    </div>

    <div class="flex-1 space-y-2 overflow-y-auto pr-1">
      <div
        v-if="!scanResult"
        class="flex h-40 flex-col items-center justify-center rounded-xl border border-slate-200 dark:border-slate-800/70 bg-slate-50/70 dark:bg-slate-900/30 p-4 text-center text-xs text-slate-500"
      >
        <AlertTriangle class="mb-2 h-6 w-6 text-slate-400 dark:text-slate-600" />
        <p>请拖入日志文件，或点击「一键演示样例」</p>
        <p class="mt-1 text-[11px]">自动按业务堆栈指纹聚合高频异常</p>
      </div>

      <div
        v-else-if="filteredClusters.length === 0"
        class="py-8 text-center text-xs text-slate-500"
      >
        未匹配到符合条件的异常聚类
      </div>

      <div
        v-for="cluster in filteredClusters"
        :key="cluster.id"
        role="button"
        tabindex="0"
        class="w-full cursor-pointer rounded-xl border p-3 text-left transition focus:outline-none focus:ring-1 focus:ring-sky-500/60"
        :class="
          selectedId === cluster.id
            ? 'border-sky-500 bg-sky-50/90 dark:border-sky-500/80 dark:bg-sky-500/10 shadow-sm'
            : 'border-slate-200 bg-white hover:border-slate-300 hover:bg-slate-50 dark:border-slate-800 dark:bg-slate-900/70 dark:hover:border-slate-700 dark:hover:bg-slate-900'
        "
        @click="emit('select', cluster)"
        @keydown.enter.self="emit('select', cluster)"
        @keydown.space.prevent.self="emit('select', cluster)"
      >
        <div class="flex items-start justify-between gap-2">
          <div
            v-if="isSoftCluster(cluster)"
            class="flex min-w-0 flex-wrap items-center gap-1.5"
          >
            <span
              class="shrink-0 rounded border border-amber-400/50 bg-amber-100/90 dark:border-amber-500/35 dark:bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800 dark:text-amber-300"
            >
              {{ cluster.clusterKind === "soft_biz_error" ? "业务软报错" : "非堆栈报错" }}
            </span>
            <span
              v-if="cluster.bizCode"
              class="max-w-[140px] truncate rounded border border-orange-300/70 bg-orange-50 dark:border-orange-500/35 dark:bg-orange-500/15 px-1.5 py-0.5 font-mono text-[10.5px] font-semibold text-orange-700 dark:text-orange-300"
              :title="`业务错误码: ${cluster.bizCode}`"
            >
              code: {{ cluster.bizCode }}
            </span>
            <span
              v-else
              class="truncate text-xs font-semibold text-amber-700 dark:text-amber-300"
            >
              {{ cluster.sourceLocation || shortException(cluster.exceptionType) }}
            </span>
          </div>
          <span
            v-else
            class="truncate text-xs font-semibold text-rose-600 dark:text-rose-300"
          >
            {{ shortException(cluster.exceptionType) }}
          </span>
          <button
            type="button"
            :title="`在日志关键字检索中查看这 ${cluster.count} 条报错及上下文`"
            class="group/badge inline-flex shrink-0 items-center gap-0.5 rounded-full border px-2 py-0.5 font-mono text-[11px] font-semibold transition"
            :class="
              isSoftCluster(cluster)
                ? 'border-amber-300/90 dark:border-amber-500/35 bg-amber-100 dark:bg-amber-500/20 text-amber-800 dark:text-amber-300 hover:border-amber-500 hover:bg-amber-200 dark:hover:border-amber-400/70 dark:hover:bg-amber-500/35'
                : 'border-rose-200/80 dark:border-rose-500/30 bg-rose-100 dark:bg-rose-500/20 text-rose-700 dark:text-rose-300 hover:border-rose-400 hover:bg-rose-200 dark:hover:border-rose-400/70 dark:hover:bg-rose-500/35'
            "
            @click.stop="emit('inspect-in-search', cluster)"
          >
            <span>×{{ cluster.count }}</span>
            <ArrowUpRight
              class="h-3 w-3 opacity-70 transition-transform group-hover/badge:translate-x-0.5 group-hover/badge:-translate-y-0.5 group-hover/badge:opacity-100"
            />
          </button>
        </div>

        <p
          v-if="cluster.businessFrame"
          class="mt-1 truncate font-mono text-[11px] text-sky-600 dark:text-sky-300"
        >
          {{ cluster.businessFrame.fileName }}:{{
            cluster.businessFrame.lineNumber ?? "?"
          }}{{
            cluster.businessFrame.methodName
              ? ` · ${cluster.businessFrame.methodName}()`
              : ""
          }}
        </p>
        <p
          v-else-if="cluster.sourceLocation"
          class="mt-1 truncate font-mono text-[11px] text-sky-600 dark:text-sky-300"
        >
          {{ cluster.sourceLocation }}
        </p>

        <p class="mt-1 line-clamp-2 text-[11px] text-slate-600 dark:text-slate-400">
          {{ (isSoftCluster(cluster) ? cluster.bizMsg || cluster.message : cluster.message) || cluster.fingerprint }}
        </p>

        <div class="mt-2 flex flex-wrap items-center justify-between gap-1.5 text-[10px] text-slate-500">
          <div class="flex items-center gap-1.5 min-w-0">
            <Clock class="h-3 w-3 shrink-0" />
            <span class="truncate">{{ cluster.lastSeen }}</span>
            <span
              v-if="isSoftCluster(cluster) && cluster.logLevel"
              class="shrink-0 rounded bg-slate-200/80 dark:bg-slate-800 px-1 py-0.2 font-mono text-[9.5px] font-semibold text-slate-600 dark:text-slate-400"
            >
              {{ cluster.logLevel }}
            </span>
          </div>
          <span
            v-if="
              isMultiFile &&
              (activeScope || 'all') === 'all' &&
              cluster.fileSources &&
              cluster.fileSources.length > 1
            "
            class="inline-flex shrink-0 items-center gap-1 rounded border border-slate-200 dark:border-slate-700 bg-slate-100/90 dark:bg-slate-800/80 px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-300"
            :title="cluster.fileSources.map((s) => `${s.fileName} (${s.count}次)`).join('\n')"
          >
            <span class="inline-flex -space-x-0.5">
              <span
                v-for="src in cluster.fileSources.slice(0, 4)"
                :key="src.fileId"
                class="inline-block h-1.5 w-1.5 rounded-full"
                :class="fileDotClass(src.colorIndex)"
              />
            </span>
            <span>跨 {{ cluster.fileSources.length }} 文件</span>
          </span>
          <span
            v-else-if="
              isMultiFile &&
              (activeScope || 'all') === 'all' &&
              cluster.fileSources &&
              cluster.fileSources.length === 1
            "
            class="inline-flex max-w-[140px] shrink-0 items-center gap-1 rounded border px-1.5 py-0.5 text-[10px]"
            :class="filePillClass(cluster.fileSources[0].colorIndex)"
            :title="cluster.fileSources[0].fileName"
          >
            <span
              class="h-1.5 w-1.5 shrink-0 rounded-full"
              :class="fileDotClass(cluster.fileSources[0].colorIndex)"
            />
            <span class="truncate">{{ cluster.fileSources[0].fileName }}</span>
          </span>
        </div>
      </div>
    </div>
  </div>
</template>
