<script setup lang="ts">
import { computed, ref } from "vue";
import { marked } from "marked";
import {
  X,
  Sparkles,
  Loader2,
  Copy,
  Check,
  RefreshCw,
  AlertTriangle,
  Share2,
  Activity,
  ArrowUpRight,
} from "lucide-vue-next";
import type { ErrorCluster, LogScanResult } from "../types";

const props = defineProps<{
  open: boolean;
  scanResult: LogScanResult | null;
  analyzing: boolean;
  markdown: string;
  error: string | null;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "reanalyze"): void;
  (e: "select-cluster", cluster: ErrorCluster): void;
}>();

const copiedFull = ref(false);
const copiedBrief = ref(false);

const renderedHtml = computed(() => {
  if (!props.markdown) return "";
  return marked.parse(props.markdown, { async: false }) as string;
});

const topClusters = computed(() => {
  if (!props.scanResult) return [];
  const total = Math.max(1, props.scanResult.totalErrorEvents);
  return props.scanResult.clusters.slice(0, 6).map((cluster) => ({
    cluster,
    shortName: shortException(cluster.exceptionType),
    ratio: ((cluster.count / total) * 100).toFixed(1),
  }));
});

const extractedBrief = computed(() => {
  if (!props.markdown) return "";
  const idx = props.markdown.search(/线上异常排查简报|排查简报|故障简报/);
  const section = idx >= 0 ? props.markdown.slice(idx) : props.markdown;
  const quoteLines = section
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.startsWith(">"))
    .map((line) => line.replace(/^>\s?/, ""));
  const joined = quoteLines.join("\n").trim();
  return joined || props.markdown.trim();
});

function shortException(full: string): string {
  const idx = full.lastIndexOf(".");
  return idx >= 0 ? full.slice(idx + 1) : full;
}

function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

async function copyBrief() {
  if (!extractedBrief.value) return;
  await navigator.clipboard.writeText(extractedBrief.value);
  copiedBrief.value = true;
  setTimeout(() => {
    copiedBrief.value = false;
  }, 1500);
}

async function copyFullReport() {
  if (!props.markdown) return;
  await navigator.clipboard.writeText(props.markdown);
  copiedFull.value = true;
  setTimeout(() => {
    copiedFull.value = false;
  }, 1500);
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex justify-end bg-slate-950/50 backdrop-blur-[1px]"
    @mousedown.self="emit('close')"
  >
    <div
      class="flex h-full w-full max-w-3xl flex-col border-l border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 shadow-2xl"
    >
      <!-- Header -->
      <div
        class="flex shrink-0 items-start justify-between gap-3 border-b border-slate-200 dark:border-slate-800 bg-slate-50/90 dark:bg-slate-900/90 px-5 py-3.5"
      >
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <span
              class="inline-flex items-center gap-1 rounded-md bg-sky-100 dark:bg-sky-500/20 px-2 py-0.5 text-xs font-semibold text-sky-700 dark:text-sky-300"
            >
              <Activity class="h-3.5 w-3.5" />
              全文件 AI 故障全局研判
            </span>
            <span
              v-if="scanResult"
              class="truncate max-w-[240px] rounded bg-slate-200/80 dark:bg-slate-800 px-2 py-0.5 font-mono text-xs text-slate-800 dark:text-slate-200"
              :title="scanResult.fileName"
            >
              {{ scanResult.fileName }}
            </span>
          </div>

          <div
            v-if="scanResult"
            class="mt-2 flex flex-wrap items-center gap-2 text-[11px] text-slate-600 dark:text-slate-400"
          >
            <span>{{ formatSize(scanResult.fileSizeBytes) }}</span>
            <span>{{ scanResult.totalLines.toLocaleString() }} 行</span>
            <span
              class="rounded bg-rose-100 dark:bg-rose-500/20 px-1.5 py-0.5 font-mono font-semibold text-rose-700 dark:text-rose-300"
            >
              {{ scanResult.totalErrorEvents }} 条报错 → {{ scanResult.clusters.length }} 类异常
            </span>
          </div>
        </div>

        <div class="flex shrink-0 items-center gap-1.5">
          <button
            v-if="markdown && !analyzing"
            type="button"
            title="仅复制发群/值班日报专用的精炼故障简报"
            class="inline-flex items-center gap-1 rounded-lg bg-sky-600 px-2.5 py-1.5 text-xs font-medium text-white transition hover:bg-sky-500"
            @click="copyBrief"
          >
            <Check v-if="copiedBrief" class="h-3.5 w-3.5" />
            <Share2 v-else class="h-3.5 w-3.5" />
            {{ copiedBrief ? "已复制简报" : "复制发群简报" }}
          </button>
          <button
            v-if="markdown && !analyzing"
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="copyFullReport"
          >
            <Check v-if="copiedFull" class="h-3.5 w-3.5 text-emerald-500" />
            <Copy v-else class="h-3.5 w-3.5" />
            {{ copiedFull ? "已复制" : "复制全文" }}
          </button>
          <button
            v-if="scanResult && !analyzing"
            type="button"
            title="重新执行 AI 全局研判"
            class="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="emit('reanalyze')"
          >
            <RefreshCw class="h-3.5 w-3.5" />
            重研判
          </button>
          <button
            type="button"
            class="rounded-lg p-1.5 text-slate-500 hover:bg-slate-200 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-100"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>
      </div>

      <!-- Body -->
      <div class="flex-1 overflow-y-auto p-5 space-y-4">
        <!-- Quick Jump Top Clusters Strip -->
        <div
          v-if="topClusters.length > 0"
          class="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/50 p-3.5"
        >
          <div class="mb-2 flex items-center justify-between text-[11px] text-slate-500 dark:text-slate-400">
            <span class="font-medium text-slate-700 dark:text-slate-300">
              高频 Top {{ topClusters.length }} 异常分布（点击直达单类诊断）
            </span>
            <span>占比按全文件报错事件计算</span>
          </div>
          <div class="flex flex-wrap gap-1.5">
            <button
              v-for="(item, idx) in topClusters"
              :key="item.cluster.id"
              type="button"
              class="group inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-950 px-2.5 py-1 text-[11px] transition hover:border-sky-500 hover:bg-sky-50 dark:hover:border-sky-500/70 dark:hover:bg-sky-500/10"
              @click="emit('select-cluster', item.cluster)"
            >
              <span
                class="rounded px-1 py-0.5 font-mono text-[10px] font-bold"
                :class="
                  idx < 2
                    ? 'bg-rose-100 text-rose-700 dark:bg-rose-500/20 dark:text-rose-300'
                    : 'bg-amber-100 text-amber-700 dark:bg-amber-500/20 dark:text-amber-300'
                "
              >
                #{{ idx + 1 }}
              </span>
              <span class="max-w-[180px] truncate font-medium text-slate-800 dark:text-slate-200">
                {{ item.shortName }}
              </span>
              <span class="font-mono text-[10px] text-slate-500 dark:text-slate-400">
                ×{{ item.cluster.count }} ({{ item.ratio }}%)
              </span>
              <ArrowUpRight class="h-3 w-3 text-slate-400 group-hover:text-sky-500" />
            </button>
          </div>
        </div>

        <div
          v-if="error"
          class="flex items-start gap-2 rounded-xl border border-rose-500/35 bg-rose-50 dark:bg-rose-500/10 p-4 text-xs text-rose-700 dark:text-rose-200"
        >
          <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
          <span>{{ error }}</span>
        </div>

        <div
          v-else-if="analyzing && !markdown"
          class="flex items-center justify-center rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 py-14 text-xs text-slate-500 dark:text-slate-400"
        >
          <Loader2 class="mr-2 h-4 w-4 animate-spin text-sky-500" />
          AI 正在综合全文件异常频次与时间先后关系，生成 P0/P1/P2 优先级、因果关联与排查简报...
        </div>

        <div
          v-else-if="markdown"
          class="markdown-body rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 p-5"
          v-html="renderedHtml"
        />

        <div
          v-else
          class="flex flex-col items-center justify-center rounded-xl border border-slate-200 dark:border-slate-800 py-12 text-xs text-slate-500"
        >
          <Sparkles class="mb-2 h-6 w-6 text-sky-400" />
          <span>点击右上角「重研判」开始全局故障分析。</span>
        </div>
      </div>
    </div>
  </div>
</template>
