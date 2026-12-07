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
} from "lucide-vue-next";
import type { ErrorCluster, LogScanResult } from "../types";

const props = defineProps<{
  scanResult: LogScanResult | null;
  selectedId: string | null;
  triageAnalyzing?: boolean;
  hasTriageReport?: boolean;
}>();

const emit = defineEmits<{
  (e: "select", cluster: ErrorCluster): void;
  (e: "inspect-in-search", cluster: ErrorCluster): void;
  (e: "global-triage"): void;
}>();

const keyword = ref("");
type SortField = "count" | "lastSeen";
type SortOrder = "desc" | "asc";

const sortField = ref<SortField>("count");
const sortOrder = ref<SortOrder>("desc");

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
  const list = q
    ? props.scanResult.clusters.filter(
        (c) =>
          c.exceptionType.toLowerCase().includes(q) ||
          c.message.toLowerCase().includes(q) ||
          c.fingerprint.toLowerCase().includes(q)
      )
    : [...props.scanResult.clusters];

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
    <div
      v-if="scanResult"
      class="mb-2.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/80 px-3 py-2 text-[11px]"
    >
      <div class="flex items-center justify-between text-slate-700 dark:text-slate-300">
        <span class="truncate font-medium" :title="scanResult.fileName">
          {{ scanResult.fileName }}
        </span>
        <span
          class="flex items-center gap-1 rounded bg-emerald-50 dark:bg-emerald-500/15 px-1.5 py-0.5 text-emerald-700 dark:text-emerald-300 font-mono"
        >
          <Zap class="h-3 w-3" />
          {{ scanResult.elapsedMs }} ms
        </span>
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
          placeholder="筛选异常类型、类名或关键字..."
          class="w-full rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900 py-1.5 pl-8 pr-3 text-xs text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
        />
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
          <span class="truncate text-xs font-semibold text-rose-600 dark:text-rose-300">
            {{ shortException(cluster.exceptionType) }}
          </span>
          <button
            type="button"
            :title="`在日志关键字检索中查看这 ${cluster.count} 条报错及上下文`"
            class="group/badge inline-flex shrink-0 items-center gap-0.5 rounded-full border border-rose-200/80 dark:border-rose-500/30 bg-rose-100 dark:bg-rose-500/20 px-2 py-0.5 font-mono text-[11px] font-semibold text-rose-700 dark:text-rose-300 transition hover:border-rose-400 hover:bg-rose-200 dark:hover:border-rose-400/70 dark:hover:bg-rose-500/35"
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
          }}
          · {{ cluster.businessFrame.methodName }}()
        </p>

        <p class="mt-1 line-clamp-2 text-[11px] text-slate-600 dark:text-slate-400">
          {{ cluster.message || cluster.fingerprint }}
        </p>

        <div class="mt-2 flex items-center gap-2 text-[10px] text-slate-500">
          <Clock class="h-3 w-3" />
          <span class="truncate">{{ cluster.lastSeen }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
