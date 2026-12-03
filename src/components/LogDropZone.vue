<script setup lang="ts">
import { ref } from "vue";
import { UploadCloud, ClipboardPaste, Sparkles, Loader2 } from "lucide-vue-next";
import type { ScanProgressEvent } from "../types";

defineProps<{
  scanning: boolean;
  progress: ScanProgressEvent | null;
  dragging: boolean;
}>();

const emit = defineEmits<{
  (e: "pick-file"): void;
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
        ? 'border-sky-400 bg-sky-500/10'
        : 'border-slate-700/80 bg-slate-900/60 hover:border-slate-600'
    "
  >
    <div v-if="scanning" class="flex flex-col items-center py-3 text-center">
      <Loader2 class="mb-2 h-6 w-6 animate-spin text-sky-400" />
      <p class="text-xs font-medium text-slate-200">
        Rust 引擎正在高速流式扫描大日志...
      </p>
      <p v-if="progress" class="mt-1 text-[11px] text-slate-400">
        已扫描 {{ progress.linesScanned.toLocaleString() }} 行（{{
          formatMB(progress.bytesRead)
        }}
        / {{ formatMB(progress.totalBytes) }}）· 已聚合
        {{ progress.clustersFound }} 类异常
      </p>
    </div>

    <div v-else class="space-y-3">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2.5">
          <div
            class="flex h-9 w-9 items-center justify-center rounded-lg bg-sky-500/15 text-sky-400"
          >
            <UploadCloud class="h-5 w-5" />
          </div>
          <div>
            <p class="text-xs font-semibold text-slate-100">
              拖入大型 Java 日志文件（支持百 MB 级）
            </p>
            <p class="text-[11px] text-slate-400">
              Rust 本机流式解析与聚合，零卡顿、不上传原始日志
            </p>
          </div>
        </div>
      </div>

      <div class="flex flex-wrap gap-2">
        <button
          class="flex-1 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500 transition"
          @click="emit('pick-file')"
        >
          选择日志文件
        </button>
        <button
          class="flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-slate-700 transition"
          @click="showPaste = !showPaste"
        >
          <ClipboardPaste class="h-3.5 w-3.5" />
          粘贴堆栈
        </button>
        <button
          class="flex items-center gap-1 rounded-lg border border-amber-500/40 bg-amber-500/10 px-2.5 py-1.5 text-xs text-amber-300 hover:bg-amber-500/20 transition"
          @click="emit('load-demo')"
        >
          <Sparkles class="h-3.5 w-3.5" />
          一键演示样例
        </button>
      </div>

      <div v-if="showPaste" class="space-y-2 pt-1">
        <textarea
          v-model="pastedText"
          rows="5"
          placeholder="直接粘贴线上 Java 报错堆栈（支持完整日志或单条异常）..."
          class="w-full rounded-lg border border-slate-700 bg-slate-950 p-2.5 font-mono text-[11px] text-slate-200 placeholder-slate-500 focus:border-sky-500 focus:outline-none"
        />
        <div class="flex justify-end gap-2">
          <button
            class="rounded-md px-2.5 py-1 text-xs text-slate-400 hover:text-slate-200"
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
