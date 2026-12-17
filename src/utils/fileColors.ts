export const FILE_DOT_CLASSES = [
  "bg-sky-500 dark:bg-sky-400",
  "bg-emerald-500 dark:bg-emerald-400",
  "bg-violet-500 dark:bg-violet-400",
  "bg-amber-500 dark:bg-amber-400",
  "bg-rose-500 dark:bg-rose-400",
  "bg-cyan-500 dark:bg-cyan-400",
] as const;

export const FILE_PILL_CLASSES = [
  "border-sky-500/35 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300",
  "border-emerald-500/35 bg-emerald-50 text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300",
  "border-violet-500/35 bg-violet-50 text-violet-700 dark:bg-violet-500/15 dark:text-violet-300",
  "border-amber-500/35 bg-amber-50 text-amber-800 dark:bg-amber-500/15 dark:text-amber-300",
  "border-rose-500/35 bg-rose-50 text-rose-700 dark:bg-rose-500/15 dark:text-rose-300",
  "border-cyan-500/35 bg-cyan-50 text-cyan-700 dark:bg-cyan-500/15 dark:text-cyan-300",
] as const;

export function fileDotClass(colorIndex: number): string {
  return FILE_DOT_CLASSES[Math.abs(colorIndex) % FILE_DOT_CLASSES.length];
}

export function filePillClass(colorIndex: number): string {
  return FILE_PILL_CLASSES[Math.abs(colorIndex) % FILE_PILL_CLASSES.length];
}

export function extractFileBaseName(path: string): string {
  const virtualTail = path.includes("!/")
    ? path.slice(path.lastIndexOf("!/") + 2)
    : path;
  const normalized = virtualTail.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  return idx >= 0 ? normalized.slice(idx + 1) : virtualTail;
}

export function formatCompressionBadge(compression?: string | null): string | null {
  if (!compression) return null;
  const parts = compression
    .split("+")
    .map((p) => p.trim().toLowerCase())
    .filter(Boolean)
    .map((p) => {
      if (p === "tar.gz" || p === "tgz") return "TGZ";
      return p.toUpperCase();
    });
  if (parts.length === 0) return null;
  return parts.join("→");
}
