<script setup lang="ts">
import { computed, ref } from "vue";
import { Marked } from "marked";
import {
  AlertCircle,
  Bug,
  CheckCircle2,
  Download,
  ExternalLink,
  Globe,
  HelpCircle,
  Loader2,
  RefreshCw,
  Sparkles,
  Star,
  X,
} from "lucide-vue-next";
import { openExternalUrl } from "../api/tauri";
import type { UpdateCheckResult } from "../types";

const GITHUB_REPO_URL = "https://github.com/bryce1lwq/log-pilot";
const GITHUB_RELEASES_URL = `${GITHUB_REPO_URL}/releases`;
const GITHUB_ISSUES_URL = `${GITHUB_REPO_URL}/issues`;
const STAR_BANNER_STORAGE_KEY = "logpilot-star-banner-dismissed";

const props = defineProps<{
  appVersion: string;
  autoCheckUpdate: boolean;
  updateInfo: UpdateCheckResult | null;
  checkingUpdate: boolean;
  updateError: string | null;
}>();

const emit = defineEmits<{
  (e: "check-update"): void;
  (e: "toggle-auto-check-update", enabled: boolean): void;
}>();

function loadStarBannerDismissed(): boolean {
  try {
    return window.localStorage.getItem(STAR_BANNER_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

const starBannerDismissed = ref<boolean>(loadStarBannerDismissed());
const recentUpdatesOpen = ref(false);
const openingLinkError = ref<string | null>(null);

const displayVersion = computed(
  () => props.updateInfo?.currentVersion || props.appVersion || "0.1.2"
);

const latestVersion = computed(() => props.updateInfo?.latestVersion ?? null);
const hasUpdate = computed(() => Boolean(props.updateInfo?.hasUpdate && latestVersion.value));
const recentReleases = computed(() => props.updateInfo?.recentReleases ?? []);

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

const safeMarked = new Marked({
  breaks: true,
  gfm: true,
  renderer: {
    html({ text }) {
      return escapeHtml(text);
    },
  },
});

function renderReleaseMarkdown(md: string): string {
  const trimmed = md.trim();
  if (!trimmed) return "";
  return safeMarked.parse(trimmed, { async: false }) as string;
}

function formatDate(iso?: string | null): string {
  if (!iso) return "";
  const datePart = iso.slice(0, 10);
  return /^\d{4}-\d{2}-\d{2}$/.test(datePart) ? datePart : iso;
}

async function handleOpenUrl(url: string) {
  openingLinkError.value = null;
  try {
    await openExternalUrl(url);
  } catch (err) {
    openingLinkError.value = `打开链接失败：${String(err)}`;
  }
}

function handlePrimaryAction() {
  if (hasUpdate.value) {
    void handleOpenUrl(props.updateInfo?.releaseUrl || GITHUB_RELEASES_URL);
    return;
  }
  emit("check-update");
}

function handleToggleRecentUpdates() {
  recentUpdatesOpen.value = !recentUpdatesOpen.value;
  if (recentUpdatesOpen.value && !props.updateInfo && !props.checkingUpdate) {
    emit("check-update");
  }
}

function handleDismissStarBanner() {
  starBannerDismissed.value = true;
  try {
    window.localStorage.setItem(STAR_BANNER_STORAGE_KEY, "1");
  } catch {
    // ignore storage errors
  }
}

function handleMarkdownLinkClick(e: MouseEvent) {
  const target = e.target as HTMLElement | null;
  const anchor = target?.closest("a") as HTMLAnchorElement | null;
  if (!anchor) return;
  const href = anchor.getAttribute("href")?.trim();
  if (!href) return;
  e.preventDefault();
  if (href.startsWith("https://") || href.startsWith("http://")) {
    void handleOpenUrl(href);
  }
}
</script>

<template>
  <div class="space-y-4">
    <!-- Main About Card (CC Switch inspired, dual light/dark themed) -->
    <div
      class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-slate-900/90 shadow-sm divide-y divide-slate-200 dark:divide-slate-800"
    >
      <!-- Header Row: Logo + Version + Update/Check CTA -->
      <div class="flex flex-wrap items-center justify-between gap-3 px-4 py-4">
        <div class="flex items-center gap-3.5 min-w-0">
          <img
            src="/favicon.svg"
            alt="LogPilot Logo"
            class="h-11 w-11 shrink-0 rounded-xl shadow-sm ring-1 ring-slate-200/80 dark:ring-slate-700/80"
          />
          <div class="min-w-0">
            <h4 class="text-base font-semibold tracking-tight text-slate-900 dark:text-slate-100">
              LogPilot
            </h4>
            <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              版本 v{{ displayVersion }}
            </p>
          </div>
        </div>

        <button
          type="button"
          :disabled="checkingUpdate"
          class="inline-flex shrink-0 items-center gap-1.5 rounded-lg px-3.5 py-2 text-xs font-medium transition disabled:opacity-60"
          :class="
            hasUpdate
              ? 'bg-orange-600 text-white shadow-sm hover:bg-orange-500'
              : 'border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700'
          "
          @click="handlePrimaryAction"
        >
          <Loader2 v-if="checkingUpdate" class="h-3.5 w-3.5 animate-spin" />
          <Download v-else-if="hasUpdate" class="h-3.5 w-3.5" />
          <RefreshCw v-else class="h-3.5 w-3.5" />
          <span v-if="checkingUpdate">检查更新中...</span>
          <span v-else-if="hasUpdate">更新到 v{{ latestVersion }}</span>
          <span v-else>检查更新</span>
        </button>
      </div>

      <!-- Version Status Row -->
      <div class="flex items-center justify-between gap-3 px-4 py-3 text-xs">
        <div class="flex items-center gap-2 min-w-0">
          <template v-if="checkingUpdate">
            <Loader2 class="h-3.5 w-3.5 shrink-0 animate-spin text-sky-500" />
            <span class="text-slate-600 dark:text-slate-300">
              正在连接 GitHub Releases 检查最新版本...
            </span>
          </template>

          <template v-else-if="updateError">
            <AlertCircle class="h-3.5 w-3.5 shrink-0 text-amber-500" />
            <span class="text-amber-700 dark:text-amber-300 break-all">
              {{ updateError }}
            </span>
          </template>

          <template v-else-if="hasUpdate">
            <span class="inline-flex h-2 w-2 shrink-0 rounded-full bg-orange-500" />
            <span class="font-medium text-slate-800 dark:text-slate-100">
              检测到新版本：{{ latestVersion }}
            </span>
            <span
              v-if="updateInfo?.publishedAt"
              class="hidden sm:inline text-[11px] text-slate-500 dark:text-slate-400"
            >
              · 发布于 {{ formatDate(updateInfo.publishedAt) }}
            </span>
          </template>

          <template v-else-if="updateInfo">
            <CheckCircle2 class="h-3.5 w-3.5 shrink-0 text-emerald-500" />
            <span class="text-slate-700 dark:text-slate-300">
              {{ updateInfo.statusMessage }}
            </span>
          </template>

          <template v-else>
            <span class="text-slate-500 dark:text-slate-400">
              点击右上角「检查更新」获取 GitHub 最新发布版本
            </span>
          </template>
        </div>

        <button
          v-if="!checkingUpdate && (updateInfo || updateError)"
          type="button"
          class="shrink-0 text-[11px] font-medium text-sky-600 dark:text-sky-400 hover:underline"
          @click="emit('check-update')"
        >
          {{ updateError ? "重试" : "重新检查" }}
        </button>
      </div>

      <!-- Auto Check Update Toggle Row -->
      <div class="flex items-center justify-between gap-3 px-4 py-3.5">
        <div class="flex items-center gap-1.5">
          <span class="text-xs font-medium text-slate-800 dark:text-slate-200">
            启动时自动检查更新
          </span>
          <span
            class="inline-flex cursor-help text-slate-400 hover:text-slate-600 dark:text-slate-500 dark:hover:text-slate-300"
            title="应用启动时在后台静默查询 GitHub Releases，发现新版本后在顶栏「设置」和「关于」菜单显示提醒红点，不自动下载安装包"
          >
            <HelpCircle class="h-3.5 w-3.5" />
          </span>
        </div>

        <button
          type="button"
          role="switch"
          :aria-checked="autoCheckUpdate"
          aria-label="启动时自动检查更新"
          class="relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors focus:outline-none focus:ring-2 focus:ring-sky-500/40"
          :class="
            autoCheckUpdate
              ? 'bg-sky-600'
              : 'bg-slate-300 dark:bg-slate-700'
          "
          @click="emit('toggle-auto-check-update', !autoCheckUpdate)"
        >
          <span
            class="inline-block h-3.5 w-3.5 transform rounded-full bg-white shadow transition-transform"
            :class="autoCheckUpdate ? 'translate-x-[18px]' : 'translate-x-1'"
          />
        </button>
      </div>

      <!-- Quick Links Row -->
      <div class="flex flex-wrap items-center gap-2 px-4 py-3.5">
        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/70 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition hover:bg-slate-100 dark:hover:bg-slate-800"
          @click="handleOpenUrl(GITHUB_REPO_URL)"
        >
          <Globe class="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
          GitHub 仓库
        </button>

        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/70 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition hover:bg-slate-100 dark:hover:bg-slate-800"
          @click="handleOpenUrl(GITHUB_RELEASES_URL)"
        >
          <ExternalLink class="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
          更新日志
        </button>

        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition"
          :class="
            recentUpdatesOpen
              ? 'border-sky-500/60 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-200'
              : 'border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/70 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800'
          "
          @click="handleToggleRecentUpdates"
        >
          <Sparkles class="h-3.5 w-3.5" :class="recentUpdatesOpen ? 'text-sky-500 dark:text-sky-300' : 'text-slate-500 dark:text-slate-400'" />
          近期更新
        </button>

        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/70 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 transition hover:bg-slate-100 dark:hover:bg-slate-800"
          @click="handleOpenUrl(GITHUB_ISSUES_URL)"
        >
          <Bug class="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
          问题反馈
        </button>
      </div>

      <!-- Dismissible GitHub Star Banner -->
      <div
        v-if="!starBannerDismissed"
        class="flex flex-wrap items-center justify-between gap-3 bg-amber-50/90 dark:bg-[#432c20]/90 px-4 py-3"
      >
        <div class="flex items-center gap-2.5 min-w-0">
          <Star class="h-4 w-4 shrink-0 fill-amber-400 text-amber-500 dark:text-amber-400" />
          <span class="text-xs font-medium text-amber-950 dark:text-amber-100 leading-relaxed">
            如果 LogPilot 帮到了你，请在 GitHub 点个 Star，这对我们意义重大
          </span>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-lg border border-amber-300/80 dark:border-white/15 bg-white/90 dark:bg-slate-900/70 px-3 py-1.5 text-xs font-medium text-amber-950 dark:text-slate-100 shadow-sm transition hover:bg-white dark:hover:bg-slate-800"
            @click="handleOpenUrl(GITHUB_REPO_URL)"
          >
            <svg
              class="h-3.5 w-3.5 shrink-0"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path
                d="M15 22v-4a4.8 4.8 0 0 0-1-3.5c3 0 6-2 6-5.5.08-1.25-.27-2.48-1-3.5.28-1.15.28-2.35 0-3.5 0 0-1 0-3 1.5-2.64-.5-5.36-.5-8 0C6 2 5 2 5 2c-.3 1.15-.3 2.35 0 3.5A5.403 5.403 0 0 0 4 9c0 3.5 3 5.5 6 5.5-.39.49-.68 1.05-.85 1.65-.17.6-.22 1.23-.15 1.85v4"
              />
              <path d="M9 18c-4.51 2-5-2-7-2" />
            </svg>
            去点 Star
          </button>

          <button
            type="button"
            title="不再显示"
            aria-label="关闭 Star 提示横幅"
            class="rounded-md p-1 text-amber-800/70 dark:text-amber-200/70 transition hover:bg-amber-200/60 dark:hover:bg-white/10 hover:text-amber-950 dark:hover:text-amber-100"
            @click="handleDismissStarBanner"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="openingLinkError"
      class="rounded-lg border border-rose-500/40 bg-rose-50 dark:bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-200"
    >
      {{ openingLinkError }}
    </div>

    <!-- In-app Recent Updates Panel -->
    <div
      v-if="recentUpdatesOpen"
      class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-slate-900/90"
    >
      <div
        class="flex items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/60 px-4 py-2.5"
      >
        <div class="flex items-center gap-2">
          <Sparkles class="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
          <span class="text-xs font-semibold text-slate-800 dark:text-slate-200">
            近期更新日志
          </span>
          <span
            v-if="recentReleases.length > 0"
            class="rounded-full bg-slate-200/80 dark:bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-600 dark:text-slate-400"
          >
            最近 {{ recentReleases.length }} 个版本
          </span>
        </div>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            :disabled="checkingUpdate"
            class="inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] text-sky-600 dark:text-sky-400 hover:bg-slate-200/70 dark:hover:bg-slate-800 disabled:opacity-50"
            @click="emit('check-update')"
          >
            <RefreshCw class="h-3 w-3" :class="checkingUpdate ? 'animate-spin' : ''" />
            刷新
          </button>
          <button
            type="button"
            class="rounded p-1 text-slate-500 hover:bg-slate-200/70 dark:hover:bg-slate-800 hover:text-slate-800 dark:hover:text-slate-200"
            @click="recentUpdatesOpen = false"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div class="max-h-72 overflow-y-auto p-4">
        <div
          v-if="checkingUpdate && recentReleases.length === 0"
          class="flex items-center justify-center gap-2 py-8 text-xs text-slate-500 dark:text-slate-400"
        >
          <Loader2 class="h-4 w-4 animate-spin text-sky-500" />
          正在拉取 GitHub Releases 更新日志...
        </div>

        <div
          v-else-if="updateError && recentReleases.length === 0"
          class="flex flex-col items-center justify-center gap-2 py-6 text-center text-xs text-slate-500 dark:text-slate-400"
        >
          <AlertCircle class="h-5 w-5 text-amber-500" />
          <p class="max-w-md text-amber-700 dark:text-amber-300">{{ updateError }}</p>
          <button
            type="button"
            class="mt-1 inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 px-3 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800"
            @click="handleOpenUrl(GITHUB_RELEASES_URL)"
          >
            <ExternalLink class="h-3 w-3" />
            在 GitHub 查看 Releases
          </button>
        </div>

        <div
          v-else-if="recentReleases.length === 0"
          class="flex flex-col items-center justify-center gap-2 py-6 text-center text-xs text-slate-500 dark:text-slate-400"
        >
          <p>当前仓库暂未发布正式 Release，欢迎前往 GitHub 查看最新提交动态。</p>
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 px-3 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800"
            @click="handleOpenUrl(GITHUB_REPO_URL)"
          >
            <ExternalLink class="h-3 w-3" />
            访问 bryce1lwq/log-pilot
          </button>
        </div>

        <div v-else class="space-y-3" @click="handleMarkdownLinkClick">
          <div
            v-for="rel in recentReleases"
            :key="rel.tagName"
            class="rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/60 p-3.5"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <span
                  class="rounded-md bg-sky-100 dark:bg-sky-500/15 px-2 py-0.5 font-mono text-[11px] font-semibold text-sky-700 dark:text-sky-300"
                >
                  {{ rel.tagName }}
                </span>
                <span
                  v-if="rel.name && rel.name !== rel.tagName"
                  class="text-xs font-semibold text-slate-800 dark:text-slate-100"
                >
                  {{ rel.name }}
                </span>
                <span
                  v-if="rel.prerelease"
                  class="rounded-full bg-amber-100 dark:bg-amber-500/15 px-2 py-0.5 text-[10px] font-medium text-amber-700 dark:text-amber-300"
                >
                  Pre-release
                </span>
              </div>
              <div class="flex items-center gap-2.5 text-[11px] text-slate-500 dark:text-slate-400">
                <span v-if="rel.publishedAt">{{ formatDate(rel.publishedAt) }}</span>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 text-sky-600 dark:text-sky-400 hover:underline"
                  @click="handleOpenUrl(rel.htmlUrl)"
                >
                  查看
                  <ExternalLink class="h-3 w-3" />
                </button>
              </div>
            </div>

            <div
              v-if="rel.body"
              class="markdown-body mt-2.5 text-xs"
              v-html="renderReleaseMarkdown(rel.body)"
            />
            <p v-else class="mt-2 text-[11px] text-slate-500 dark:text-slate-400">
              该版本暂无详细更新说明。
            </p>
          </div>
        </div>
      </div>
    </div>

    <!-- Subtle App Summary Footer -->
    <div
      class="flex flex-wrap items-center justify-between gap-2 px-1 text-[11px] text-slate-500 dark:text-slate-400"
    >
      <span>LogPilot · 面向 Java 线上报错场景的本地桌面智能诊断助手</span>
      <button
        type="button"
        class="font-mono hover:text-sky-600 dark:hover:text-sky-400 hover:underline"
        @click="handleOpenUrl(GITHUB_REPO_URL)"
      >
        github.com/bryce1lwq/log-pilot
      </button>
    </div>
  </div>
</template>
