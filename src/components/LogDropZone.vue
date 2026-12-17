<script setup lang="ts">
import { ref } from "vue";
import { UploadCloud, ClipboardPaste, Sparkles, Loader2, FolderOpen } from "lucide-vue-next";
import type { ScanProgressEvent } from "../types";

defineProps<{
  scanning: boolean;
  progress: ScanProgressEvent | null;
  dragging: boolean;
  hasFiles?: boolean;
  scanningLabel?: string | null;
}>();

const emit = defineEmits<{
  (e: "pick-file"): void;
  (e: "pick-folder"): void;
  (e: "parse-paste", rawText: string): void;
  (e: "load-demo"): void;
}>();

const showPaste = ref(false);
const pastedText = ref("");

function submitPaste() {
  if (!pastedText.value.trim()) return;
  emit("parse-paste", pastedText.value);
  showPaste.value = false;
}

function formatMB(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(2) + " MB";
}
</script>

<template>
  <div
    class="rounded-xl border-2 border-dashed p-4 transition-colors"
    :class="
      dragging
        ? 'border-sky-500 bg-sky-50 dark:border-sky-400 dark:bg-sky-500/10'
        : 'border-slate-300 bg-slate-50/80 hover:border-slate-400 dark:border-slate-700/80 dark:bg-slate-900/60 dark:hover:border-slate-600'
    "
  >
    <div v-if="scanning" class="flex flex-col items-center py-3 text-center">
      <Loader2 class="mb-2 h-6 w-6 animate-spin text-sky-500 dark:text-sky-400" />
      <p class="text-xs font-medium text-slate-700 dark:text-slate-200">
        {{ scanningLabel || "Rust 引擎正在高速流式扫描大日志..." }}
      </p>
      <p v-if="progress" class="mt-1 text-[11px] text-slate-500 dark:text-slate-400">
        已扫描 {{ progress.linesScanned.toLocaleString() }} 行（{{
          formatMB(progress.bytesRead)
        }}<template v-if="progress.totalBytes > progress.bytesRead">
          / {{ formatMB(progress.totalBytes) }}</template
        >）· 已聚合
        {{ progress.clustersFound }} 类异常
      </p>
    </div>

    <div v-else class="space-y-3">
      <div class="flex items-center justify-between gap-2">
        <div class="flex min-w-0 items-center gap-2.5">
          <div
            class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-sky-100 text-sky-600 dark:bg-sky-500/15 dark:text-sky-400"
          >
            <UploadCloud class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <p class="text-xs font-semibold text-slate-800 dark:text-slate-100">
              拖入日志 / .gz / .zip / .tar.gz 或文件夹
            </p>
            <p class="text-[11px] text-slate-500 dark:text-slate-400">
              {{
                hasFiles
                  ? "支持嵌套压缩包免解压直读，新拖入切片将自动自然序追加与去重"
                  : "Rust 纯流式解压与聚合，零落盘明文、支持多切片联合检索"
              }}
            </p>
          </div>
        </div>
      </div>

      <div class="flex flex-nowrap items-center gap-1.5">
        <button
          class="min-w-0 flex-1 whitespace-nowrap rounded-lg bg-sky-600 px-2 py-1.5 text-[11px] font-medium text-white hover:bg-sky-500 transition"
          @click="emit('pick-file')"
        >
          {{ hasFiles ? "+ 追加文件/压缩包" : "选择日志/压缩包" }}
        </button>
        <button
          title="选择包含多个日志或压缩切片的文件夹"
          class="flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1.5 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700 transition"
          @click="emit('pick-folder')"
        >
          <FolderOpen class="h-3 w-3 shrink-0" />
          目录
        </button>
        <button
          class="flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2 py-1.5 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700 transition"
          @click="showPaste = !showPaste"
        >
          <ClipboardPaste class="h-3 w-3 shrink-0" />
          粘贴
        </button>
        <button
          class="flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg border border-amber-500/40 bg-amber-50 dark:bg-amber-500/10 px-2 py-1.5 text-[11px] text-amber-700 dark:text-amber-300 hover:bg-amber-100 dark:hover:bg-amber-500/20 transition"
          @click="emit('load-demo')"
        >
          <Sparkles class="h-3 w-3 shrink-0" />
          演示
        </button>
      </div>

      <div v-if="showPaste" class="space-y-2 pt-1">
        <textarea
          v-model="pastedText"
          rows="5"
          placeholder="直接粘贴线上 Java 报错堆栈（支持完整日志或单条异常）..."
          class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 p-2.5 font-mono text-[11px] text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
        />
        <div class="flex justify-end gap-2">
          <button
            class="rounded-md px-2.5 py-1 text-xs text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
            @click="showPaste = false"
          >
            收起
          </button>
          <button
            class="rounded-md bg-sky-600 px-3 py-1 text-xs font-medium text-white hover:bg-sky-500"
            @click="submitPaste"
          >
            立即解析
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
