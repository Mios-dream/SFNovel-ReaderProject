<script setup lang="ts">
/**
 * 小说阅读页：支持本地与在线来源、纵向无限流滚动与 Canvas 仿真翻页两种模式，
 * 并集成目录抽屉、字体/外观偏好持久化、阅读进度恢复与 VIP 章节购买。
 */
import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import {
  ALargeSmall,
  ChevronLeft,
  ChevronRight,
  Columns2,
  ListTree,
  LoaderCircle,
  LockKeyholeOpen,
  MapPin,
  ScrollText,
  Sun,
  SunDim,
  SunMoon,
} from "@lucide/vue";
import { useRouter } from "vue-router";
import BackButton from "../components/ui/BackButton.vue";
import {
  parseLocalChapterParts,
  parseOnlineChapterParts,
  usePagedReader,
  type ReaderChapterPart,
  type ReaderStyle,
} from "../reader";
import type { DisplayMode } from "../types";
import {
  APP_CACHE_KEYS,
  readReadingProgress,
  readingProgressKey,
  writeReadingProgress,
} from "../utils/cache";
import {
  asRecord,
  readPreference,
  writePreference,
} from "../utils/preferences";
import DrawerShell from "../components/DrawerShell.vue";
import ChapterPurchaseCard from "../components/ChapterPurchaseCard.vue";
import ChapterPurchaseModal from "../components/ChapterPurchaseModal.vue";
import DirectoryGroupTitle, {
  DIRECTORY_GROUP_HEIGHT,
} from "../components/DirectoryGroupTitle.vue";
import ReaderChrome, {
  type ReaderAction,
} from "../components/ReaderChrome.vue";
import {
  useChapterPurchase,
  type LockedChapterItem,
} from "../composables/useChapterPurchase";
import { useVirtualRows } from "../composables/useVirtualRows";

import { useAuth, useLibrary, useOnline, useWorkspace } from "../desk";

const auth = useAuth();
const library = useLibrary();
const reading = useOnline();
const workspace = useWorkspace();

type ReaderPanel = "font" | "mode" | "appearance";
type ReaderTheme = "paper" | "gray" | "parchment" | "sage" | "night";

type ReaderThemePreset = {
  id: ReaderTheme;
  label: string;
  background: string;
  surface: string;
  border: string;
  ink: string;
  muted: string;
  dark: boolean;
};

const READER_PREFERENCES_KEY = APP_CACHE_KEYS.readerPreferences;
const MIN_FONT_SIZE = 14;
const MAX_FONT_SIZE = 24;
const MIN_BRIGHTNESS = 40;
const MAX_BRIGHTNESS = 100;
const lineHeightOptions = [
  { value: 1.7, label: "紧凑" },
  { value: 2, label: "标准" },
  { value: 2.3, label: "宽松" },
] as const;

const readerThemes: readonly ReaderThemePreset[] = [
  {
    id: "paper",
    label: "暖纸",
    background: "#fcede6",
    surface: "rgba(255, 250, 247, 0.76)",
    border: "rgba(224, 176, 154, 0.56)",
    ink: "#553b37",
    muted: "#987972",
    dark: false,
  },
  {
    id: "gray",
    label: "灰白",
    background: "#efeeec",
    surface: "#f6f5f3",
    border: "#dfdedb",
    ink: "#2d2c2b",
    muted: "#706e6b",
    dark: false,
  },
  {
    id: "parchment",
    label: "羊皮",
    background: "#f3ebd8",
    surface: "#f9f3e5",
    border: "#dfd3ba",
    ink: "#4a3f30",
    muted: "#877a66",
    dark: false,
  },
  {
    id: "sage",
    label: "青绿",
    background: "#e1ede3",
    surface: "#edf5ee",
    border: "#c4d9c8",
    ink: "#2d3f33",
    muted: "#647a6b",
    dark: false,
  },
  {
    id: "night",
    label: "夜间",
    background: "#191918",
    surface: "#222221",
    border: "#3b3a37",
    ink: "#d5d3cc",
    muted: "#b5b3ad",
    dark: true,
  },
];

type ReaderPreferences = {
  displayMode: DisplayMode;
  fontSize: number;
  lineHeight: number;
  theme: ReaderTheme;
  eyeCare: boolean;
  brightness: number;
};

const defaultReaderPreferences: ReaderPreferences = {
  displayMode: "paged",
  fontSize: typeof window !== "undefined" && window.innerWidth <= 760 ? 15 : 16,
  lineHeight: 2,
  theme: "paper",
  eyeCare: false,
  brightness: MAX_BRIGHTNESS,
};

function clampFontSize(value: number) {
  return Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, value));
}

function clampBrightness(value: number) {
  return Math.min(MAX_BRIGHTNESS, Math.max(MIN_BRIGHTNESS, value));
}

/** 校验存量偏好：选项集合变化后旧值要被丢弃，而不是带进渲染。 */
function sanitizeReaderPreferences(raw: unknown): ReaderPreferences {
  const parsed = asRecord(raw) as Partial<ReaderPreferences>;
  return {
    displayMode:
      parsed.displayMode === "vertical" || parsed.displayMode === "paged"
        ? parsed.displayMode
        : defaultReaderPreferences.displayMode,
    fontSize:
      typeof parsed.fontSize === "number" && Number.isFinite(parsed.fontSize)
        ? clampFontSize(Math.round(parsed.fontSize))
        : defaultReaderPreferences.fontSize,
    lineHeight:
      lineHeightOptions.find((option) => option.value === parsed.lineHeight)
        ?.value ?? defaultReaderPreferences.lineHeight,
    theme:
      readerThemes.find((option) => option.id === parsed.theme)?.id ??
      defaultReaderPreferences.theme,
    eyeCare:
      typeof parsed.eyeCare === "boolean"
        ? parsed.eyeCare
        : defaultReaderPreferences.eyeCare,
    brightness:
      typeof parsed.brightness === "number" &&
      Number.isFinite(parsed.brightness)
        ? clampBrightness(Math.round(parsed.brightness))
        : defaultReaderPreferences.brightness,
  };
}

function readReaderPreferences(): ReaderPreferences {
  return readPreference(
    READER_PREFERENCES_KEY,
    sanitizeReaderPreferences,
    () => ({ ...defaultReaderPreferences }),
  );
}

const router = useRouter();
const readerElement = ref<HTMLElement>();
const readerCanvas = ref<HTMLCanvasElement>();
const online = computed(() => workspace.readerSource.value === "online");
const book = computed(() => library.localBook.value);
const chapter = computed(() =>
  online.value ? reading.textChapter.value : library.localChapter.value,
);
const bookName = computed(() =>
  online.value
    ? reading.onlineBook.value?.novelName || "在线小说"
    : book.value?.name || "本地阅读",
);
const bookCover = computed(() =>
  online.value
    ? reading.onlineBook.value?.novelCover || ""
    : book.value?.novel?.cover || "",
);
const imageDirectory = computed(() => book.value?.imageDirectory || "");
const chapters = computed(() => {
  if (online.value) return reading.textChapters.value;
  return (book.value?.chapterVolumes || []).flatMap((volume) =>
    volume.chapters.map((item) => ({ ...item, volume: volume.volume })),
  );
});
type DirectoryChapter = {
  id: number;
  title: string;
  isVip?: boolean;
  isUnlocked?: boolean;
  needFireMoney?: number;
};
type DirectoryVolume = { title: string; chapters: DirectoryChapter[] };
const directoryVolumes = computed<DirectoryVolume[]>(() => {
  if (online.value) {
    return reading.textVolumes.value.map((volume) => ({
      title: volume.title,
      chapters: volume.chapters.map((item) => ({
        id: item.chapId,
        title: item.title,
        isVip: item.isVip,
        isUnlocked: item.accessState === "available",
        needFireMoney: item.needFireMoney,
      })),
    }));
  }
  return (book.value?.chapterVolumes || []).map((volume) => ({
    title: volume.volume,
    chapters: volume.chapters.map((item) => ({
      id: item.id,
      title: item.title,
    })),
  }));
});
type DirectoryRow =
  | { kind: "volume"; key: string; title: string; height: number }
  | {
      kind: "chapter";
      key: string;
      id: number;
      title: string;
      isVip?: boolean;
      isUnlocked?: boolean;
      needFireMoney?: number;
      height: number;
    };
const DIRECTORY_VOLUME_HEIGHT = DIRECTORY_GROUP_HEIGHT;
const DIRECTORY_CHAPTER_HEIGHT = 48;
const DIRECTORY_OVERSCAN = 6;
const directoryRows = computed<DirectoryRow[]>(() =>
  directoryVolumes.value.flatMap((volume, volumeIndex) => [
    {
      kind: "volume" as const,
      key: `volume-${volumeIndex}`,
      title: volume.title,
      height: DIRECTORY_VOLUME_HEIGHT,
    },
    ...volume.chapters.map((item) => ({
      kind: "chapter" as const,
      key: `chapter-${volumeIndex}-${item.id}`,
      id: item.id,
      title: item.title,
      isVip: item.isVip,
      isUnlocked: item.isUnlocked,
      needFireMoney: item.needFireMoney,
      height: DIRECTORY_CHAPTER_HEIGHT,
    })),
  ]),
);
const {
  container: directoryList,
  windowed: directoryWindow,
  handleScroll: handleDirectoryScroll,
} = useVirtualRows(() => directoryRows.value, DIRECTORY_OVERSCAN);
type VerticalChapterItem = {
  id: number;
  title: string;
  volume?: string;
  parts: ReaderChapterPart[];
};

const VERTICAL_STREAM_LIMIT = 10;
const verticalChapters = ref<VerticalChapterItem[]>([]);
const activeVerticalChapterId = ref<number>();
const loadingNextVertical = ref(false);
const loadingPrevVertical = ref(false);
let verticalStreamToken = 0;
let lastVerticalScrollTop = 0;
let progressSaveTimer: number | undefined;
/** 初始纵向滚动恢复目标：待该章内嵌图片加载稳定后再开放进度写入。 */
let restoringVerticalTarget: { chapterId: number; ratio: number } | null = null;
let restoringVerticalTimer: number | undefined;

const bookProgressKey = computed(() => {
  if (online.value) {
    const novelId = reading.onlineBook.value?.novelId;
    return novelId ? readingProgressKey("online", novelId) : "";
  }
  const name = book.value?.name;
  return name ? readingProgressKey("local", name) : "";
});

const lockedChapterId = ref<number | null>(null);

/** 查询指定在线文字章节是否处于未解锁 VIP 锁章状态。 */
function findLockedTextChapter(
  chapterId?: number,
): LockedChapterItem | undefined {
  if (!online.value || !chapterId) return undefined;
  const target = reading.textChapters.value.find(
    (item) => item.id === chapterId,
  );
  if (!target || !target.isVip || target.isUnlocked) return undefined;
  const price = Math.max(0, target.needFireMoney || 0);
  return {
    id: target.id,
    title: target.title,
    volume: target.volume,
    price,
    originPrice: Math.max(price, target.originNeedFireMoney || 0),
  };
}

const allLockedChapters = computed<LockedChapterItem[]>(() =>
  online.value
    ? reading.textChapters.value
        .filter((item) => item.isVip && !item.isUnlocked && item.id > 0)
        .map((item) => {
          const price = Math.max(0, item.needFireMoney || 0);
          return {
            id: item.id,
            title: item.title,
            volume: item.volume,
            price,
            originPrice: Math.max(price, item.originNeedFireMoney || 0),
          };
        })
    : [],
);

const {
  purchaseRequest: purchaseTarget,
  purchasing: purchasingChapter,
  allLockedCount,
  allLockedPrice,
  requestPurchase: requestChapterPurchase,
  confirmPurchase: confirmChapterPurchase,
  clearPurchaseRequest,
} = useChapterPurchase({
  mediaType: "novel",
  lockedChapters: () => allLockedChapters.value,
  onPurchased: async (request) => {
    if (lockedChapterId.value === request.resumeChapterId) {
      lockedChapterId.value = null;
      await openChapter(request.resumeChapterId);
    } else if (displayMode.value === "vertical") {
      void appendNextVerticalChapter();
    }
  },
});

const lockedChapter = computed<LockedChapterItem | null>(() =>
  lockedChapterId.value
    ? (findLockedTextChapter(lockedChapterId.value) ?? null)
    : null,
);

const nextLockedVerticalChapter = computed<LockedChapterItem | null>(() => {
  if (
    !online.value ||
    displayMode.value !== "vertical" ||
    lockedChapter.value ||
    !verticalChapters.value.length
  ) {
    return null;
  }
  const last = verticalChapters.value[verticalChapters.value.length - 1];
  const idx = chapters.value.findIndex((item) => item.id === last.id);
  const nextMeta = idx >= 0 ? chapters.value[idx + 1] : undefined;
  return nextMeta ? (findLockedTextChapter(nextMeta.id) ?? null) : null;
});

const activeChapter = computed(() => {
  if (lockedChapter.value) return lockedChapter.value;
  if (displayMode.value === "vertical" && activeVerticalChapterId.value) {
    const found = verticalChapters.value.find(
      (item) => item.id === activeVerticalChapterId.value,
    );
    if (found) return found;
  }
  return chapter.value;
});

const chapterIndex = computed(() =>
  chapters.value.findIndex((item) => item.id === activeChapter.value?.id),
);
const previousChapter = computed(() => chapters.value[chapterIndex.value - 1]);
const nextChapter = computed(() => chapters.value[chapterIndex.value + 1]);
const controlsVisible = ref(true);
const directoryOpen = ref(false);
const initialPreferences = readReaderPreferences();
const displayMode = ref<DisplayMode>(initialPreferences.displayMode);
const fontSize = ref(initialPreferences.fontSize);
const lineHeight = ref(initialPreferences.lineHeight);
const theme = ref<ReaderTheme>(initialPreferences.theme);
const eyeCare = ref(initialPreferences.eyeCare);
const brightness = ref(initialPreferences.brightness);
const currentTheme = computed(
  () => readerThemes.find((item) => item.id === theme.value) ?? readerThemes[0],
);
const isDark = computed(() => currentTheme.value.dark);
const readerThemeVars = computed(() => ({
  "--reader-bg": currentTheme.value.background,
  "--reader-surface": currentTheme.value.surface,
  "--reader-border": currentTheme.value.border,
  "--reader-ink": currentTheme.value.ink,
  "--reader-muted": currentTheme.value.muted,
}));
const brightnessPercent = computed(() =>
  Math.round(
    ((brightness.value - MIN_BRIGHTNESS) / (MAX_BRIGHTNESS - MIN_BRIGHTNESS)) *
      100,
  ),
);
const brightnessDimOpacity = computed(() =>
  Number(((MAX_BRIGHTNESS - brightness.value) / 100).toFixed(2)),
);
const activePanel = ref<ReaderPanel | null>(null);
const verticalProgress = ref(0);
const chapterLoading = ref(false);
const requestedChapterId = ref<number>();
/** 单调递增的章节切换请求令牌，确保后发起的切换始终覆盖旧响应。 */
let chapterRequestToken = 0;
type PagedToast = { message: string; tone: "info" | "error" };
const pagedToast = ref<PagedToast | null>(null);
let pagedToastTimer: number | undefined;
let loadingToastTimer: number | undefined;
let unmounted = false;

function clearPagedToast() {
  window.clearTimeout(pagedToastTimer);
  pagedToastTimer = undefined;
  pagedToast.value = null;
}

function showPagedToast(
  message: string,
  tone: "info" | "error" = "info",
  duration = tone === "error" ? 2200 : 1800,
) {
  if (unmounted) return;
  window.clearTimeout(pagedToastTimer);
  pagedToastTimer = undefined;
  pagedToast.value = { message, tone };
  if (duration > 0) {
    pagedToastTimer = window.setTimeout(() => {
      pagedToast.value = null;
      pagedToastTimer = undefined;
    }, duration);
  }
}
const onlineError = computed(() =>
  online.value
    ? reading.chapterError.value || reading.directoryError.value
    : "",
);
const onlineLoading = computed(
  () =>
    online.value &&
    (reading.chapterLoading.value || reading.directoryLoading.value),
);
const onlineNeedsAuth = computed(
  () => online.value && !auth.auth.value.authenticated,
);
const readerStatusTitle = computed(() => {
  if (chapterLoading.value || onlineLoading.value)
    return online.value ? "正在读取在线章节" : "正在打开章节";
  if (onlineError.value) return "加载失败";
  return "从目录选择一章开始阅读";
});

function chapterImageSource(relativePath: string) {
  const fileName = relativePath.slice("imgs/".length).replace(/\\/g, "/");
  const separator = imageDirectory.value.includes("\\") ? "\\" : "/";
  const imagePath = `${imageDirectory.value.replace(/[\\/]+$/, "")}${separator}${fileName.replace(/\//g, separator)}`;
  return isTauri() ? convertFileSrc(imagePath) : imagePath;
}

/**
 * 把章节 markdown 内容拆分为文本段与插图，两种显示模式共用。
 * 同时用于当前章节与预渲染的相邻章节。
 */
const chapterParts = computed<ReaderChapterPart[]>(() => {
  if (!chapter.value) return [];
  if (online.value && reading.textChapter.value)
    return parseOnlineChapterParts(reading.textChapter.value);
  return parseLocalChapterParts(chapter.value.content, chapterImageSource);
});

/**
 * 读取安全区尺寸。canvas 无法直接使用 CSS 的 env()，
 * 故通过一个临时探针元素间接测量；仅在重新分页时调用，开销可忽略。
 */
function readSafeArea(side: "top" | "bottom"): number {
  const probe = document.createElement("div");
  probe.style.cssText = `position:fixed;visibility:hidden;pointer-events:none;padding-${side}:env(safe-area-inset-${side},0px);`;
  document.body.appendChild(probe);
  const value =
    Number.parseFloat(
      getComputedStyle(probe).getPropertyValue(`padding-${side}`),
    ) || 0;
  probe.remove();
  return value;
}

/** 计算画布分页样式，与纵向滚动模式的 CSS 观感保持一致。 */
function readerStyle(): ReaderStyle {
  const mobile = window.innerWidth <= 760;
  const preset = currentTheme.value;
  return {
    fontFamily: '"Microsoft YaHei", sans-serif',
    fontSize: fontSize.value,
    lineHeight: lineHeight.value,
    color: preset.ink,
    background: preset.background,
    padding: mobile
      ? {
          top: 66 + readSafeArea("top"),
          right: 12,
          bottom: 32 + readSafeArea("bottom"),
          left: 12,
        }
      : { top: 76, right: 48, bottom: 32, left: 48 },
  };
}

const { pageIndex, pageCount, relayout, cancelCommit, goNext, goPrev } =
  usePagedReader({
    canvas: readerCanvas,
    parts: () => chapterParts.value,
    title: () => chapter.value?.title || "",
    style: readerStyle,
    prepareNeighbor,
    onReachEnd: () => void handlePagedBoundary("next"),
    onReachStart: () => void handlePagedBoundary("previous"),
    onTap: (zone) => {
      if (zone === "prev") previous();
      else if (zone === "next") next();
      else toggleControls();
    },
  });

/**
 * 处理翻页引擎到达章节首/尾边界的跨章请求。
 *
 * 任何提前返回或加载失败路径都会调用 `cancelCommit()` 回滚提交状态，
 * 避免引擎停留在边界页并永久锁定手势。
 *
 * @param direction 翻页边界方向：`"previous"` 上一章或 `"next"` 下一章。
 */
async function handlePagedBoundary(direction: "previous" | "next") {
  if (chapterLoading.value || onlineLoading.value) {
    cancelCommit();
    window.clearTimeout(loadingToastTimer);
    loadingToastTimer = undefined;
    showPagedToast(
      "小萝正在努力加载中，请稍等",
      "info",
      chapterLoading.value ? 0 : 1800,
    );
    return;
  }
  const target =
    direction === "next" ? nextChapter.value : previousChapter.value;
  if (!target) {
    cancelCommit();
    if (direction === "next") showPagedToast("已经到末尾了~");
    return;
  }
  const opened = await openChapter(target.id, {
    atEnd: direction === "previous",
    adopt: direction,
    pagedTurn: true,
  });
  if (!opened) cancelCommit();
}

const canGoPrevious = computed(() =>
  lockedChapter.value || displayMode.value === "vertical"
    ? Boolean(previousChapter.value)
    : pageIndex.value > 0 || Boolean(previousChapter.value),
);

const canGoNext = computed(() =>
  lockedChapter.value || displayMode.value === "vertical"
    ? Boolean(nextChapter.value)
    : pageIndex.value < pageCount.value - 1 || Boolean(nextChapter.value),
);

const chapterProgress = computed(() =>
  displayMode.value === "paged"
    ? pageCount.value > 0
      ? (pageIndex.value + 1) / pageCount.value
      : 0
    : verticalProgress.value,
);

const progressPercent = computed(() =>
  Math.min(100, Math.max(0, Math.round(chapterProgress.value * 100))),
);

/** 预取相邻章节正文（不改变当前阅读状态），供翻页模式预渲染边界页。 */
async function prepareNeighbor(direction: "previous" | "next") {
  const target =
    direction === "previous" ? previousChapter.value : nextChapter.value;
  if (!target) return undefined;
  if (findLockedTextChapter(target.id)) return undefined;
  if (online.value) {
    const payload = await reading.peekOnlineTextChapter(target.id);
    if (!payload) return undefined;
    return {
      parts: parseOnlineChapterParts(payload),
      title: payload.title,
    };
  }
  const content = await library.peekLocalChapter(target.id);
  if (!content) return undefined;
  return {
    parts: parseLocalChapterParts(content.content, chapterImageSource),
    title: content.title,
  };
}

function currentVerticalChapterItem(): VerticalChapterItem | undefined {
  if (!chapter.value) return undefined;
  return {
    id: chapter.value.id,
    title: chapter.value.title,
    volume: chapter.value.volume,
    parts: chapterParts.value,
  };
}

/** 返回当前章节内的归一化阅读进度（0 ~ 1），用于跨模式与排版变更定位。 */
function currentReadingRatio(): number {
  if (displayMode.value === "paged") {
    return pageCount.value > 1 ? pageIndex.value / (pageCount.value - 1) : 0;
  }
  return verticalProgress.value;
}

/** 取消纵向滚动恢复的挂起状态与定时器。 */
function clearVerticalRestore(): void {
  window.clearTimeout(restoringVerticalTimer);
  restoringVerticalTimer = undefined;
  restoringVerticalTarget = null;
}

/** 结束初始纵向滚动恢复并同步当前进度。 */
function finishVerticalRestore(): void {
  if (!restoringVerticalTarget) return;
  clearVerticalRestore();
  updateScrollProgress();
}

function resetVerticalStream() {
  verticalStreamToken += 1;
  clearVerticalRestore();
  loadingNextVertical.value = false;
  loadingPrevVertical.value = false;
  lastVerticalScrollTop = 0;
  const current = currentVerticalChapterItem();
  verticalChapters.value = current ? [current] : [];
  activeVerticalChapterId.value = current?.id;
}

async function fetchVerticalChapter(
  chapterId: number,
): Promise<VerticalChapterItem | undefined> {
  if (online.value) {
    const payload = await reading.peekOnlineTextChapter(chapterId);
    if (!payload) return undefined;
    return {
      id: payload.id,
      title: payload.title,
      volume: payload.volume,
      parts: parseOnlineChapterParts(payload),
    };
  }
  const content = await library.peekLocalChapter(chapterId);
  if (!content) return undefined;
  return {
    id: content.id,
    title: content.title,
    volume: content.volume,
    parts: parseLocalChapterParts(content.content, chapterImageSource),
  };
}

/**
 * 持久化当前书籍的阅读进度。
 *
 * 处于 VIP 锁定章节或初始纵向插图恢复阶段时跳过写入，防止覆写已有书签。
 *
 * @param immediate 为 `true` 时立即写入，否则防抖 250ms。
 */
function persistReadingProgress(immediate = false) {
  if (lockedChapter.value || restoringVerticalTarget) return;
  const key = bookProgressKey.value;
  const current = activeChapter.value;
  if (!key || !current) return;
  const save = () => {
    if (lockedChapter.value || restoringVerticalTarget) return;
    writeReadingProgress(key, {
      chapterId: current.id,
      chapterTitle: current.title,
      scrollRatio:
        displayMode.value === "vertical" ? verticalProgress.value : 0,
      pageIndex: displayMode.value === "paged" ? pageIndex.value : 0,
    });
  };
  window.clearTimeout(progressSaveTimer);
  if (immediate) {
    save();
    return;
  }
  if (unmounted) return;
  progressSaveTimer = window.setTimeout(save, 250);
}

/** 按比例将纵向阅读容器滚动到指定章节的对应位置。 */
function applyVerticalScrollRatio(chapterId: number, ratio: number) {
  const container = readerElement.value;
  if (!container) return;
  const section = container.querySelector<HTMLElement>(
    `[data-chapter-id="${chapterId}"]`,
  );
  if (!section) return;
  const clamped = Math.min(1, Math.max(0, ratio));
  const maxOffset = Math.max(0, section.offsetHeight - container.clientHeight);
  const targetTop = section.offsetTop + Math.round(maxOffset * clamped);
  container.scrollTo({ top: targetTop, left: 0 });
  lastVerticalScrollTop = container.scrollTop;
  verticalProgress.value = clamped;
}

/**
 * 恢复纵向模式章节的相对滚动位置；若章节含未加载完成的插图，
 * 暂缓进度写入并在插图就绪后重算目标滚动高度。
 *
 * @param chapterId 目标章节标识。
 * @param ratio 目标滚动比例（0 ~ 1）。
 */
function restoreVerticalPosition(chapterId: number, ratio: number) {
  clearVerticalRestore();
  applyVerticalScrollRatio(chapterId, ratio);
  const container = readerElement.value;
  const section = container?.querySelector<HTMLElement>(
    `[data-chapter-id="${chapterId}"]`,
  );
  const pendingImages = section
    ? [...section.querySelectorAll("img")].filter((img) => !img.complete)
    : [];
  if (!pendingImages.length) {
    updateScrollProgress();
    return;
  }
  restoringVerticalTarget = { chapterId, ratio };
  restoringVerticalTimer = window.setTimeout(finishVerticalRestore, 3000);
}

/** 章节插图加载或失败回调：若正处于初始滚动恢复期则补正滚动位置。 */
function handleChapterImageSettled(chapterId: number) {
  const target = restoringVerticalTarget;
  if (!target) {
    updateScrollProgress();
    return;
  }
  if (target.chapterId !== chapterId) return;
  applyVerticalScrollRatio(target.chapterId, target.ratio);
  const section = readerElement.value?.querySelector<HTMLElement>(
    `[data-chapter-id="${target.chapterId}"]`,
  );
  const stillPending = section
    ? [...section.querySelectorAll("img")].some((img) => !img.complete)
    : false;
  if (!stillPending) finishVerticalRestore();
}

/**
 * 打开指定章节；使用单调递增令牌保证连续点击时最新请求胜出。
 *
 * @param chapterId 目标章节标识。
 * @param options 定位选项：支持定位到末页、沿用边界位图、恢复进度、按比例定位与翻页提示。
 * @returns 目标章节成功打开并完成当前模式布局时返回 `true`，否则返回 `false`。
 */
async function openChapter(
  chapterId?: number,
  options: {
    atEnd?: boolean;
    adopt?: "previous" | "next";
    restoreProgress?: boolean;
    progressRatio?: number;
    pagedTurn?: boolean;
  } = {},
): Promise<boolean> {
  if (!chapterId) return false;
  const token = ++chapterRequestToken;
  const locked = findLockedTextChapter(chapterId);
  if (locked) {
    window.clearTimeout(loadingToastTimer);
    loadingToastTimer = undefined;
    clearPagedToast();
    chapterLoading.value = false;
    requestedChapterId.value = chapterId;
    lockedChapterId.value = chapterId;
    directoryOpen.value = false;
    controlsVisible.value = true;
    if (auth.auth.value.appAuthenticated) {
      void auth.loadAccountProfile(true);
    }
    return false;
  }
  lockedChapterId.value = null;
  chapterLoading.value = true;
  requestedChapterId.value = chapterId;
  let failed = false;
  let opened = false;
  if (options.pagedTurn) {
    window.clearTimeout(loadingToastTimer);
    loadingToastTimer = window.setTimeout(() => {
      loadingToastTimer = undefined;
      if (!chapterLoading.value || token !== chapterRequestToken) return;
      showPagedToast("小萝正在努力加载中，请稍等", "info", 0);
    }, 120);
  }
  try {
    if (online.value)
      await reading.openOnlineTextChapter(chapterId, options.pagedTurn);
    else await library.openLocalChapter(chapterId, options.pagedTurn);
    if (unmounted || token !== chapterRequestToken) return false;
    if (chapter.value?.id !== chapterId) {
      failed = true;
      return false;
    }
    directoryOpen.value = false;
    resetVerticalStream();
    const saved = options.restoreProgress
      ? readReadingProgress(bookProgressKey.value)
      : undefined;
    const matchedSaved = saved?.chapterId === chapterId ? saved : undefined;
    await nextTick();
    if (unmounted || token !== chapterRequestToken) return false;
    if (displayMode.value === "vertical") {
      const targetRatio =
        typeof options.progressRatio === "number"
          ? options.progressRatio
          : matchedSaved?.scrollRatio ?? 0;
      if (targetRatio > 0) {
        restoreVerticalPosition(chapterId, targetRatio);
      } else {
        readerElement.value?.scrollTo({ top: 0, left: 0 });
        lastVerticalScrollTop = 0;
        updateScrollProgress();
      }
    } else {
      await relayout({
        atEnd: options.atEnd,
        adopt: options.adopt,
        progressRatio:
          !options.atEnd && !options.adopt ? options.progressRatio : undefined,
        pageIndex:
          !options.atEnd &&
          !options.adopt &&
          options.progressRatio === undefined
            ? matchedSaved?.pageIndex
            : undefined,
      });
    }
    if (unmounted || token !== chapterRequestToken) return false;
    opened = true;
    persistReadingProgress(true);
    return true;
  } catch {
    failed = true;
    return false;
  } finally {
    if (token === chapterRequestToken) {
      window.clearTimeout(loadingToastTimer);
      loadingToastTimer = undefined;
      chapterLoading.value = false;
      if (!unmounted) {
        if (options.pagedTurn && !opened) cancelCommit();
        if (options.pagedTurn && failed)
          showPagedToast("Σ(っ °Д °;)っ唉？！加载失败了", "error");
        else if (pagedToast.value?.message === "小萝正在努力加载中，请稍等")
          clearPagedToast();
      }
    }
  }
}

function goBack() {
  workspace.back();
}

async function retryOnlineLoad() {
  try {
    await reading.loadDirectory(true);
    if (unmounted) return;
    const targetId =
      requestedChapterId.value ||
      reading.pendingChapterId.value ||
      chapters.value[0]?.id;
    if (targetId) await openChapter(targetId);
  } catch {
    // 目录错误会继续展示在页面中。
  }
}

function saveReaderPreferences() {
  writePreference(READER_PREFERENCES_KEY, {
    displayMode: displayMode.value,
    fontSize: fontSize.value,
    lineHeight: lineHeight.value,
    theme: theme.value,
    eyeCare: eyeCare.value,
    brightness: brightness.value,
  } satisfies ReaderPreferences);
}

function setTheme(next: ReaderTheme) {
  if (theme.value === next) return;
  theme.value = next;
  saveReaderPreferences();
  if (displayMode.value === "paged") {
    void nextTick(() => void relayout({ preservePosition: true }));
  }
}

function toggleEyeCare() {
  eyeCare.value = !eyeCare.value;
  saveReaderPreferences();
}

function handleBrightnessInput(event: Event) {
  const value = Number((event.target as HTMLInputElement).value);
  if (!Number.isFinite(value)) return;
  const next = clampBrightness(Math.round(value));
  if (next === brightness.value) return;
  brightness.value = next;
  saveReaderPreferences();
}

/** 调整正文字号，并在重排后保持相对阅读位置。 */
function changeFontSize(delta: number) {
  const next = clampFontSize(fontSize.value + delta);
  if (next === fontSize.value) return;
  const currentId = activeChapter.value?.id;
  const ratio = currentReadingRatio();
  fontSize.value = next;
  saveReaderPreferences();
  void nextTick(() => {
    if (displayMode.value === "paged") {
      void relayout({ preservePosition: true });
    } else if (currentId) {
      applyVerticalScrollRatio(currentId, ratio);
      updateScrollProgress();
    }
  });
}

/** 切换正文行距，并在重排后保持相对阅读位置。 */
function setLineHeight(value: number) {
  if (lineHeight.value === value) return;
  const currentId = activeChapter.value?.id;
  const ratio = currentReadingRatio();
  lineHeight.value = value;
  saveReaderPreferences();
  void nextTick(() => {
    if (displayMode.value === "paged") {
      void relayout({ preservePosition: true });
    } else if (currentId) {
      applyVerticalScrollRatio(currentId, ratio);
      updateScrollProgress();
    }
  });
}

function toggleReaderPanel(panel: ReaderPanel) {
  activePanel.value = activePanel.value === panel ? null : panel;
}

/** 底部控制栏入口；前三个与漫画阅读器顺序一致，第四个收纳外观设置。 */
const readerActions = computed<ReaderAction[]>(() => [
  { key: "directory", label: "目录" },
  { key: "font", label: "字体", active: activePanel.value === "font" },
  { key: "mode", label: "阅读方式", active: activePanel.value === "mode" },
  {
    key: "appearance",
    label: "外观",
    active: activePanel.value === "appearance",
  },
]);

function handleReaderAction(key: string) {
  if (key === "directory") showDirectory();
  else if (key === "font" || key === "mode" || key === "appearance")
    toggleReaderPanel(key);
}

function toggleControls() {
  controlsVisible.value = !controlsVisible.value;
  if (!controlsVisible.value) activePanel.value = null;
}

/**
 * 纵向无限流向下追加下一章；超过上限移除首章时，通过保留章节节点的前后视口坐标差
 * 精确补偿 `scrollTop`，避免新旧章高度不等导致视口跳动。
 */
async function appendNextVerticalChapter() {
  if (displayMode.value !== "vertical" || loadingNextVertical.value) return;
  const last = verticalChapters.value[verticalChapters.value.length - 1];
  if (!last) return;
  const idx = chapters.value.findIndex((item) => item.id === last.id);
  const nextMeta = idx >= 0 ? chapters.value[idx + 1] : undefined;
  if (!nextMeta || findLockedTextChapter(nextMeta.id)) return;
  if (verticalChapters.value.some((item) => item.id === nextMeta.id)) return;

  const token = verticalStreamToken;
  loadingNextVertical.value = true;
  try {
    const loaded = await fetchVerticalChapter(nextMeta.id);
    if (!loaded || unmounted || token !== verticalStreamToken) return;
    if (verticalChapters.value.some((item) => item.id === loaded.id)) return;
    const willEvict = verticalChapters.value.length >= VERTICAL_STREAM_LIMIT;
    const element = readerElement.value;
    let anchorId: number | undefined;
    let anchorBeforeTop = 0;
    if (willEvict && element) {
      const retained = verticalChapters.value.slice(1);
      anchorId = retained.some(
        (item) => item.id === activeVerticalChapterId.value,
      )
        ? activeVerticalChapterId.value
        : retained[0]?.id;
      const anchorEl = anchorId
        ? element.querySelector<HTMLElement>(`[data-chapter-id="${anchorId}"]`)
        : null;
      if (anchorEl) anchorBeforeTop = anchorEl.getBoundingClientRect().top;
      else anchorId = undefined;
    }

    verticalChapters.value.push(loaded);
    if (willEvict) verticalChapters.value.shift();

    if (anchorId !== undefined && element) {
      await nextTick();
      if (unmounted || token !== verticalStreamToken) return;
      const anchorEl = element.querySelector<HTMLElement>(
        `[data-chapter-id="${anchorId}"]`,
      );
      if (anchorEl) {
        const delta = anchorEl.getBoundingClientRect().top - anchorBeforeTop;
        if (Math.abs(delta) > 0.5) {
          element.scrollTop = Math.max(0, element.scrollTop + delta);
          lastVerticalScrollTop = element.scrollTop;
        }
      }
    }
  } finally {
    if (token === verticalStreamToken) loadingNextVertical.value = false;
  }
}

/**
 * 纵向无限流向上前置上一章；使用保留章节节点的前后视口坐标差精确补偿 `scrollTop`，
 * 即使同时淘汰尾章也能保证用户当前阅读位置零跳动。
 */
async function prependPreviousVerticalChapter() {
  if (displayMode.value !== "vertical" || loadingPrevVertical.value) return;
  const first = verticalChapters.value[0];
  if (!first) return;
  const idx = chapters.value.findIndex((item) => item.id === first.id);
  const prevMeta = idx > 0 ? chapters.value[idx - 1] : undefined;
  if (!prevMeta || findLockedTextChapter(prevMeta.id)) return;
  if (verticalChapters.value.some((item) => item.id === prevMeta.id)) return;

  const token = verticalStreamToken;
  loadingPrevVertical.value = true;
  try {
    const loaded = await fetchVerticalChapter(prevMeta.id);
    if (!loaded || unmounted || token !== verticalStreamToken) return;
    if (verticalChapters.value.some((item) => item.id === loaded.id)) return;
    const element = readerElement.value;
    const retained = verticalChapters.value.slice(0, VERTICAL_STREAM_LIMIT - 1);
    let anchorId: number | undefined = retained.some(
      (item) => item.id === activeVerticalChapterId.value,
    )
      ? activeVerticalChapterId.value
      : first.id;
    let anchorBeforeTop = 0;
    const beforeEl =
      element && anchorId !== undefined
        ? element.querySelector<HTMLElement>(`[data-chapter-id="${anchorId}"]`)
        : null;
    if (beforeEl) anchorBeforeTop = beforeEl.getBoundingClientRect().top;
    else anchorId = undefined;

    verticalChapters.value.unshift(loaded);
    if (verticalChapters.value.length > VERTICAL_STREAM_LIMIT) {
      verticalChapters.value.pop();
    }
    await nextTick();
    if (unmounted || token !== verticalStreamToken) return;
    if (element && anchorId !== undefined) {
      const afterEl = element.querySelector<HTMLElement>(
        `[data-chapter-id="${anchorId}"]`,
      );
      if (afterEl) {
        const delta = afterEl.getBoundingClientRect().top - anchorBeforeTop;
        if (Math.abs(delta) > 0.5) {
          element.scrollTop = Math.max(0, element.scrollTop + delta);
          lastVerticalScrollTop = element.scrollTop;
        }
      }
    }
  } finally {
    if (token === verticalStreamToken) loadingPrevVertical.value = false;
  }
}

function updateScrollProgress() {
  if (displayMode.value !== "vertical" || restoringVerticalTarget) return;
  const element = readerElement.value;
  if (!element) {
    verticalProgress.value = 0;
    return;
  }
  const scrollTop = element.scrollTop;
  const sections = element.querySelectorAll<HTMLElement>("[data-chapter-id]");
  if (sections.length) {
    const anchor = scrollTop + element.clientHeight * 0.35;
    let currentSection = sections[0];
    for (const section of sections) {
      if (section.offsetTop <= anchor) currentSection = section;
      else break;
    }
    const id = Number(currentSection.dataset.chapterId);
    if (Number.isFinite(id) && id !== activeVerticalChapterId.value) {
      activeVerticalChapterId.value = id;
    }
    const sectionRange = currentSection.offsetHeight - element.clientHeight;
    const offsetInSection = scrollTop - currentSection.offsetTop;
    verticalProgress.value =
      sectionRange <= 0
        ? 1
        : Math.min(1, Math.max(0, offsetInSection / sectionRange));
  } else {
    const scrollRange = element.scrollHeight - element.clientHeight;
    verticalProgress.value =
      scrollRange <= 0 ? 1 : Math.min(1, Math.max(0, scrollTop / scrollRange));
  }

  const distanceToBottom =
    element.scrollHeight - scrollTop - element.clientHeight;
  if (distanceToBottom < 600) void appendNextVerticalChapter();
  else if (scrollTop < 220 && scrollTop < lastVerticalScrollTop)
    void prependPreviousVerticalChapter();
  lastVerticalScrollTop = scrollTop;
  persistReadingProgress();
}

function previous() {
  if (lockedChapter.value) {
    void openChapter(previousChapter.value?.id, {
      atEnd: displayMode.value === "paged",
    });
    return;
  }
  if (displayMode.value === "paged") {
    goPrev();
    return;
  }
  void openChapter(previousChapter.value?.id);
}

function next() {
  if (lockedChapter.value) {
    void openChapter(nextChapter.value?.id);
    return;
  }
  if (displayMode.value === "paged") {
    goNext();
    return;
  }
  void openChapter(nextChapter.value?.id);
}

/** 切换滚动与翻页模式，并按相对阅读进度对齐新模式的位置。 */
function setDisplayMode(mode: DisplayMode) {
  if (displayMode.value === mode) return;
  window.clearTimeout(loadingToastTimer);
  loadingToastTimer = undefined;
  clearPagedToast();
  const ratio = currentReadingRatio();
  const currentId = activeChapter.value?.id;
  persistReadingProgress(true);
  displayMode.value = mode;
  saveReaderPreferences();
  if (mode === "paged" && currentId && currentId !== chapter.value?.id) {
    void openChapter(currentId, { progressRatio: ratio });
    return;
  }
  if (mode === "vertical") resetVerticalStream();
  void nextTick(async () => {
    if (unmounted) return;
    if (mode === "paged") {
      await relayout({ progressRatio: ratio });
      persistReadingProgress(true);
    } else if (currentId && ratio > 0) {
      restoreVerticalPosition(currentId, ratio);
    } else {
      readerElement.value?.scrollTo({ top: 0, left: 0 });
      lastVerticalScrollTop = 0;
      updateScrollProgress();
    }
  });
}

function handleReaderClick(event: MouseEvent) {
  // 购买卡片状态：卡片居中占满中部区域，点击卡片与工具栏外的任意空白区域都可切换工具栏。
  if (lockedChapter.value) {
    toggleControls();
    return;
  }
  // 翻页模式下的点击（翻页与菜单显隐）由翻页引擎统一处理。
  if (displayMode.value === "paged") return;
  // 滚动模式末尾存在内联购买卡时，点击正文与购买卡外的空白区域也可切换工具栏。
  if (
    nextLockedVerticalChapter.value &&
    !(event.target instanceof Element && event.target.closest(".chapter-content"))
  ) {
    toggleControls();
    return;
  }
  const rect = readerElement.value?.getBoundingClientRect();
  if (!rect) return;
  const localY = event.clientY - rect.top;
  if (localY < rect.height * 0.25 || localY > rect.height * 0.75) return;
  toggleControls();
}

function showDirectory() {
  controlsVisible.value = false;
  activePanel.value = null;
  directoryOpen.value = true;
}

async function revealCurrentChapter() {
  if (!directoryOpen.value || (online.value && reading.directoryLoading.value))
    return;
  await nextTick();
  const list = directoryList.value;
  if (!list) return;
  const rows = directoryRows.value;
  let offset = 0;
  for (const row of rows) {
    if (row.kind === "chapter" && row.id === activeChapter.value?.id) {
      list.scrollTop = Math.max(
        0,
        offset - (list.clientHeight - DIRECTORY_CHAPTER_HEIGHT) / 2,
      );
      break;
    }
    offset += row.height;
  }
  handleDirectoryScroll();
}

function setDirectoryBody(element: HTMLElement | null) {
  directoryList.value = element ?? undefined;
}

let verticalResizeTimer: number | undefined;
let lastVerticalViewportWidth =
  typeof window !== "undefined" ? window.innerWidth : 0;

/** 纵向模式视口宽度变化时按当前相对比例补正滚动位置。 */
function handleWindowResize() {
  if (displayMode.value !== "vertical" || lockedChapter.value) return;
  const nextWidth = window.innerWidth;
  if (nextWidth === lastVerticalViewportWidth) return;
  lastVerticalViewportWidth = nextWidth;
  const currentId = activeChapter.value?.id;
  const ratio = verticalProgress.value;
  window.clearTimeout(verticalResizeTimer);
  verticalResizeTimer = window.setTimeout(() => {
    if (
      unmounted ||
      displayMode.value !== "vertical" ||
      !currentId ||
      lockedChapter.value
    )
      return;
    applyVerticalScrollRatio(currentId, ratio);
  }, 160);
}

onMounted(async () => {
  window.addEventListener("resize", handleWindowResize);
  if (online.value) {
    if (!reading.onlineBook.value) {
      void router.replace("/remote-book");
      return;
    }
    try {
      await reading.loadDirectory();
      if (unmounted) return;
      const saved = readReadingProgress(bookProgressKey.value);
      const savedId =
        saved && chapters.value.some((item) => item.id === saved.chapterId)
          ? saved.chapterId
          : undefined;
      const targetId =
        reading.textChapter.value?.id ||
        reading.pendingChapterId.value ||
        savedId ||
        chapters.value[0]?.id;
      if (targetId && reading.textChapter.value?.id !== targetId) {
        await openChapter(targetId, { restoreProgress: true });
      } else if (reading.textChapter.value) {
        resetVerticalStream();
        await nextTick();
        if (unmounted) return;
        if (displayMode.value === "vertical") {
          if (
            saved &&
            saved.chapterId === reading.textChapter.value.id &&
            saved.scrollRatio > 0
          ) {
            restoreVerticalPosition(saved.chapterId, saved.scrollRatio);
          } else {
            updateScrollProgress();
          }
        } else {
          await relayout({
            pageIndex:
              saved && saved.chapterId === reading.textChapter.value.id
                ? saved.pageIndex
                : undefined,
          });
        }
      }
    } catch {
      // 错误已保存在共享状态中并由页面展示。
    }
    return;
  }
  if (!book.value || !chapter.value) {
    void router.replace("/library");
    return;
  }
  workspace.navigate("reader");
  resetVerticalStream();
  const saved = readReadingProgress(bookProgressKey.value);
  const matchedSaved =
    saved && saved.chapterId === chapter.value.id ? saved : undefined;
  await nextTick();
  if (unmounted) return;
  if (displayMode.value === "vertical") {
    if (matchedSaved && matchedSaved.scrollRatio > 0) {
      restoreVerticalPosition(chapter.value.id, matchedSaved.scrollRatio);
    } else {
      updateScrollProgress();
    }
  } else {
    await relayout({ pageIndex: matchedSaved?.pageIndex });
  }
  if (!unmounted) persistReadingProgress(true);
});

watch(
  () => reading.pendingChapterId.value,
  (chapterId) => {
    if (
      online.value &&
      chapterId &&
      reading.textChapter.value?.id !== chapterId
    ) {
      void openChapter(chapterId, { restoreProgress: true });
    }
  },
);

watch(pageIndex, () => {
  if (displayMode.value === "paged") persistReadingProgress();
});

watch(
  [
    directoryOpen,
    () => reading.directoryLoading.value,
    () => activeChapter.value?.id,
  ],
  () => void revealCurrentChapter(),
);

watch(
  () => nextLockedVerticalChapter.value?.id,
  (id) => {
    if (id && auth.auth.value.appAuthenticated && !auth.accountProfile.value) {
      void auth.loadAccountProfile();
    }
  },
);

watch(
  () => auth.auth.value.appAuthenticated,
  async (authenticated) => {
    if (!authenticated || !online.value) return;
    if (!lockedChapterId.value && !nextLockedVerticalChapter.value) return;
    void auth.loadAccountProfile(true);
    try {
      await reading.loadDirectory(true);
      if (unmounted) return;
      if (
        lockedChapterId.value &&
        !findLockedTextChapter(lockedChapterId.value)
      ) {
        const unlockedId = lockedChapterId.value;
        lockedChapterId.value = null;
        await openChapter(unlockedId);
      }
    } catch {
      // 目录刷新失败时保留当前提示状态。
    }
  },
);

onBeforeUnmount(() => {
  persistReadingProgress(true);
  unmounted = true;
  window.removeEventListener("resize", handleWindowResize);
  window.clearTimeout(verticalResizeTimer);
  clearVerticalRestore();
  window.clearTimeout(loadingToastTimer);
  loadingToastTimer = undefined;
  clearPagedToast();
  window.clearTimeout(progressSaveTimer);
  directoryOpen.value = false;
});
</script>

<template>
  <article
    v-if="chapter || lockedChapter"
    ref="readerElement"
    class="reader"
    :class="{ 'paged-reader': displayMode === 'paged' && !lockedChapter }"
    :data-theme="isDark ? 'dark' : undefined"
    :style="readerThemeVars"
    @click="handleReaderClick"
    @scroll.passive="updateScrollProgress"
    @wheel.passive="finishVerticalRestore"
    @touchmove.passive="finishVerticalRestore"
  >
    <div v-if="onlineError && !lockedChapter" class="reader-error-banner" @click.stop>
      <span>{{ onlineError }}</span>
      <button
        v-if="onlineNeedsAuth"
        type="button"
        @click="auth.openCredentials()"
      >
        连接登录
      </button>
      <button type="button" @click="retryOnlineLoad">重试</button>
    </div>

    <main
      class="reader-stage"
      :class="{ paged: displayMode === 'paged' && !lockedChapter }"
    >
      <div v-if="lockedChapter" class="reader-purchase-stage">
        <ChapterPurchaseCard
          :cover="bookCover"
          :chapter-title="lockedChapter.title"
          :price="lockedChapter.price"
          :all-locked-count="allLockedCount"
          :all-locked-price="allLockedPrice"
          :app-authenticated="auth.auth.value.appAuthenticated"
          :profile="auth.accountProfile.value"
          :profile-loading="auth.accountProfileLoading.value"
          :purchasing="purchasingChapter"
          @purchase="requestChapterPurchase(lockedChapter, $event)"
          @login="auth.openAppCredentials()"
          @refresh-balance="auth.loadAccountProfile(true)"
        />
      </div>
      <div v-else-if="displayMode === 'vertical'" class="vertical-stream">
        <section
          v-for="item in verticalChapters"
          :key="item.id"
          class="chapter-content"
          :data-chapter-id="item.id"
          :style="{ fontSize: `${fontSize}px`, lineHeight }"
        >
          <h1 class="chapter-title">{{ item.title }}</h1>
          <template v-for="(part, index) in item.parts" :key="index">
            <img
              v-if="part.type === 'image'"
              class="chapter-image"
              :src="part.src"
              :alt="part.alt"
              @load="handleChapterImageSettled(item.id)"
              @error="handleChapterImageSettled(item.id)"
            />
            <p v-else class="chapter-text">{{ part.value }}</p>
          </template>
        </section>
        <div v-if="loadingNextVertical" class="vertical-stream-loading">
          <LoaderCircle class="spin" :size="16" />
          <span>正在加载下一章</span>
        </div>
        <div v-else-if="nextLockedVerticalChapter" class="vertical-purchase-wrap">
          <ChapterPurchaseCard
            compact
            :cover="bookCover"
            :chapter-title="nextLockedVerticalChapter.title"
            :price="nextLockedVerticalChapter.price"
            :all-locked-count="allLockedCount"
            :all-locked-price="allLockedPrice"
            :app-authenticated="auth.auth.value.appAuthenticated"
            :profile="auth.accountProfile.value"
            :profile-loading="auth.accountProfileLoading.value"
            :purchasing="purchasingChapter"
            @purchase="requestChapterPurchase(nextLockedVerticalChapter, $event)"
            @login="auth.openAppCredentials()"
            @refresh-balance="auth.loadAccountProfile(true)"
          />
        </div>
      </div>
      <div v-else-if="chapter" class="page-flip-frame">
        <canvas ref="readerCanvas" class="page-flip-canvas" />
        <header
          v-show="!controlsVisible"
          class="page-flip-chrome page-flip-topbar"
          @click.stop
        >
          <button
            type="button"
            class="page-flip-back"
            title="返回书籍详情"
            aria-label="返回书籍详情"
            @click="goBack"
          >
            <ChevronLeft :size="26" />
          </button>
          <strong>{{ chapter.title }}</strong>
        </header>
        <div
          v-show="!controlsVisible"
          class="page-flip-chrome page-flip-bottom-meta"
          aria-label="书名和页数"
        >
          <span>{{ bookName }}</span>
          <span>{{ pageIndex + 1 }} / {{ Math.max(pageCount, 1) }}</span>
        </div>
      </div>
    </main>

    <ReaderChrome
      :visible="controlsVisible"
      :subtitle="activeChapter?.volume"
      :title="activeChapter?.title || chapter?.title || ''"
      :actions="readerActions"
      :dark="isDark"
      @back="goBack"
      @action="handleReaderAction"
    >
      <template #panel>
        <Transition name="reader-swap" mode="out-in">
          <section
            v-if="activePanel === 'font'"
            key="font"
            class="reader-panel"
            aria-label="字体设置"
          >
            <div class="reader-setting-row">
              <span class="reader-setting-label">字号</span>
              <div class="reader-stepper">
                <button
                  type="button"
                  title="减小字号"
                  aria-label="减小字号"
                  :disabled="fontSize <= MIN_FONT_SIZE"
                  @click="changeFontSize(-1)"
                >
                  −
                </button>
                <span class="reader-stepper-value">{{ fontSize }}</span>
                <button
                  type="button"
                  title="增大字号"
                  aria-label="增大字号"
                  :disabled="fontSize >= MAX_FONT_SIZE"
                  @click="changeFontSize(1)"
                >
                  +
                </button>
              </div>
            </div>
            <div class="reader-setting-row">
              <span class="reader-setting-label">行距</span>
              <div class="reader-segment">
                <button
                  v-for="option in lineHeightOptions"
                  :key="option.value"
                  type="button"
                  :class="{ active: lineHeight === option.value }"
                  :aria-pressed="lineHeight === option.value"
                  @click="setLineHeight(option.value)"
                >
                  {{ option.label }}
                </button>
              </div>
            </div>
          </section>
          <section
            v-else-if="activePanel === 'mode'"
            key="mode"
            class="reader-panel"
            aria-label="阅读方式设置"
          >
            <div class="reader-mode-options">
              <button
                type="button"
                :class="{ active: displayMode === 'vertical' }"
                :aria-pressed="displayMode === 'vertical'"
                @click="setDisplayMode('vertical')"
              >
                <ScrollText :size="18" /><span>滚动</span>
              </button>
              <button
                type="button"
                :class="{ active: displayMode === 'paged' }"
                :aria-pressed="displayMode === 'paged'"
                @click="setDisplayMode('paged')"
              >
                <Columns2 :size="18" /><span>翻页</span>
              </button>
            </div>
          </section>
          <section
            v-else-if="activePanel === 'appearance'"
            key="appearance"
            class="reader-panel"
            aria-label="外观设置"
          >
            <div class="reader-setting-row">
              <div class="reader-slider-wrap">
                <SunDim :size="16" aria-hidden="true" />
                <input
                  class="reader-slider"
                  type="range"
                  :min="MIN_BRIGHTNESS"
                  :max="MAX_BRIGHTNESS"
                  step="1"
                  :value="brightness"
                  :style="{ '--slider-percent': `${brightnessPercent}%` }"
                  aria-label="阅读亮度"
                  @input="handleBrightnessInput"
                />
                <Sun :size="16" aria-hidden="true" />
              </div>
            </div>
            <div class="reader-setting-row">
              <div
                class="reader-theme-options"
                role="group"
                aria-label="阅读主题"
              >
                <button
                  v-for="option in readerThemes"
                  :key="option.id"
                  type="button"
                  :class="{ active: theme === option.id }"
                  :title="option.label"
                  :aria-label="option.label"
                  :aria-pressed="theme === option.id"
                  :style="{ background: option.background }"
                  @click="setTheme(option.id)"
                />
              </div>
            </div>
            <div class="reader-setting-row">
              <span class="reader-setting-label">护眼模式</span>
              <button
                type="button"
                class="reader-switch"
                role="switch"
                :class="{ active: eyeCare }"
                :aria-checked="eyeCare"
                aria-label="切换护眼模式"
                @click="toggleEyeCare"
              >
                <span aria-hidden="true" />
              </button>
            </div>
          </section>
          <div v-else key="progress" class="reader-progress-control">
            <button
              type="button"
              class="reader-turn-button"
              title="上一章或上一页"
              aria-label="上一章或上一页"
              :disabled="!canGoPrevious"
              @click="previous"
            >
              <ChevronLeft :size="20" />
            </button>
            <div class="reader-progress-main">
              <div
                class="reader-progress-track"
                role="progressbar"
                aria-label="本章阅读进度"
                aria-valuemin="0"
                aria-valuemax="100"
                :aria-valuenow="progressPercent"
              >
                <span :style="{ width: `${progressPercent}%` }"></span>
              </div>
            </div>
            <button
              type="button"
              class="reader-turn-button"
              title="下一章或下一页"
              aria-label="下一章或下一页"
              :disabled="!canGoNext"
              @click="next"
            >
              <ChevronRight :size="20" />
            </button>
          </div>
        </Transition>
      </template>

      <template #directory><ListTree :size="20" /></template>
      <template #font><ALargeSmall :size="20" /></template>
      <template #mode>
        <ScrollText v-if="displayMode === 'vertical'" :size="20" />
        <Columns2 v-else :size="20" />
      </template>
      <template #appearance><SunMoon :size="20" /></template>
    </ReaderChrome>

    <Transition name="reader-toast">
      <div
        v-if="pagedToast"
        class="reader-toast"
        :class="{
          'reader-toast--error': pagedToast.tone === 'error',
          'reader-toast--lifted': controlsVisible,
        }"
        :role="pagedToast.tone === 'error' ? 'alert' : 'status'"
        aria-live="polite"
      >
        {{ pagedToast.message }}
      </div>
    </Transition>
  </article>

  <section
    v-else
    class="reader-state"
    :data-theme="isDark ? 'dark' : undefined"
    :style="readerThemeVars"
  >
    <BackButton
      class="reader-state-back"
      title="返回书籍详情"
      @click="goBack"
    />
    <LoaderCircle
      v-if="chapterLoading || onlineLoading"
      class="spin"
      :size="30"
    />
    <ListTree v-else :size="30" />
    <strong>{{ readerStatusTitle }}</strong>
    <span v-if="onlineError">{{ onlineError }}</span>
    <span v-else-if="onlineLoading">VIP 正文可能需要识别，请稍候</span>
    <div class="reader-state-actions">
      <button
        v-if="onlineNeedsAuth"
        type="button"
        @click="auth.openCredentials()"
      >
        连接登录
      </button>
      <button
        v-if="online && !onlineLoading"
        type="button"
        @click="retryOnlineLoad"
      >
        重试
      </button>
    </div>
  </section>

  <DrawerShell
    :open="directoryOpen"
    align="start"
    title="章节目录"
    :subtitle="bookName"
    :body-ref="setDirectoryBody"
    :dark="isDark"
    @close="directoryOpen = false"
    @scroll="handleDirectoryScroll"
  >
    <div v-if="online && reading.directoryLoading.value" class="drawer-state">
      <LoaderCircle class="spin" :size="24" />正在读取目录
    </div>
    <div
      v-else-if="online && reading.directoryError.value"
      class="drawer-state error"
    >
      <span>{{ reading.directoryError.value }}</span>
      <button type="button" @click="retryOnlineLoad">重试</button>
    </div>
    <template v-else-if="directoryRows.length">
      <div
        :style="{ height: `${directoryWindow.top}px` }"
        aria-hidden="true"
      ></div>
      <template v-for="row in directoryWindow.rows" :key="row.key">
        <DirectoryGroupTitle v-if="row.kind === 'volume'" :label="row.title" />
        <button
          v-else
          type="button"
          class="directory-chapter"
          :class="{ active: row.id === activeChapter?.id }"
          @click="openChapter(row.id)"
        >
          <strong>{{ row.title }}</strong>
          <span class="directory-row-meta">
            <small
              v-if="row.isVip"
              class="vip-badge"
              :class="{ unlocked: row.isUnlocked === true }"
              ><LockKeyholeOpen
                v-if="row.isUnlocked === true"
                :size="12"
                aria-label="已解锁"
              />{{
                row.isUnlocked === true
                  ? "VIP"
                  : row.needFireMoney
                    ? `${row.needFireMoney} 火券`
                    : "VIP"
              }}</small
            >
            <MapPin
              v-if="row.id === activeChapter?.id"
              class="directory-current-icon"
              :size="16"
              aria-hidden="true"
            />
          </span>
        </button>
      </template>
      <div
        :style="{ height: `${directoryWindow.bottom}px` }"
        aria-hidden="true"
      ></div>
    </template>
    <div v-else class="drawer-state">暂无目录内容</div>
  </DrawerShell>

  <ChapterPurchaseModal
    :open="Boolean(purchaseTarget)"
    :title="
      purchaseTarget?.scope === 'all' ? '确认购买全部章节' : '确认购买章节'
    "
    :book-title="bookName"
    :chapter-count="purchaseTarget?.chapterCount ?? 1"
    :chapter-title="purchaseTarget?.chapterTitle"
    :total-price="purchaseTarget?.totalPrice ?? 0"
    :origin-total-price="purchaseTarget?.originTotalPrice ?? 0"
    :profile="auth.accountProfile.value"
    :profile-loading="auth.accountProfileLoading.value"
    :purchasing="purchasingChapter"
    :dark="isDark"
    @close="clearPurchaseRequest"
    @confirm="confirmChapterPurchase"
  />

  <div
    v-if="eyeCare"
    class="reader-eyecare-overlay"
    :class="{ dark: isDark }"
    aria-hidden="true"
  />
  <div
    v-if="brightness < MAX_BRIGHTNESS"
    class="reader-brightness-overlay"
    :style="{ opacity: brightnessDimOpacity }"
    aria-hidden="true"
  />
</template>

<style scoped>
.reader {
  position: fixed;
  inset: 0;
  overflow-y: auto;
  overflow-x: hidden;
  background: var(--reader-bg, var(--background-color));
  color: var(--reader-ink, var(--gray-12));
  transition:
    background-color 180ms ease,
    color 180ms ease;
}
.reader-stage {
  width: min(820px, 100%);
  min-height: 100%;
  margin: 0 auto;
}
.reader-purchase-stage {
  display: grid;
  min-height: 100dvh;
  padding: 96px 12px 136px;
  place-items: center;
}
.vertical-purchase-wrap {
  padding: 4px 12px 28px;
}
.vertical-stream {
  display: flex;
  flex-direction: column;
  gap: 28px;
  padding: 16px 0 64px;
}
.vertical-stream-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 8px 0 16px;
  color: var(--reader-muted, var(--muted));
  font-size: 12px;
}
.chapter-content {
  margin: 0;
  padding: 30px clamp(18px, 5vw, 58px);
  border: 1px solid var(--reader-border, rgba(224, 176, 154, 0.56));
  border-radius: 8px;
  background: var(--reader-surface, rgba(255, 250, 247, 0.76));
  box-shadow: 0 12px 28px rgba(var(--glass-ink), 0.1);
  font-family: "Microsoft YaHei", sans-serif;
  font-size: 16px;
  line-height: 2;
  transition:
    background-color 180ms ease,
    border-color 180ms ease;
}
.chapter-text {
  margin: 0;
  white-space: pre-wrap;
}
.chapter-image {
  display: block;
  width: auto;
  max-width: 100%;
  max-height: 80vh;
  margin: 20px auto;
  object-fit: contain;
}
.paged-reader {
  overflow: hidden;
}
.reader-stage.paged {
  display: flex;
  width: 100%;
  height: 100dvh;
  min-height: 100dvh;
  align-items: center;
  justify-content: center;
  padding: 0;
  overflow: hidden;
}
.page-flip-frame {
  position: relative;
  display: flex;
  width: 100%;
  height: 100%;
  align-items: center;
  justify-content: center;
  touch-action: none;
}
.page-flip-canvas {
  display: block;
  width: 100%;
  max-width: 820px;
  height: 100%;
}
.page-flip-chrome {
  position: absolute;
  z-index: 20;
  color: var(--brand-10);
  /* 仅按钮本身开启命中，容器不遮挡画布手势。 */
  pointer-events: none;
}
.page-flip-topbar {
  top: max(12px, env(safe-area-inset-top));
  right: 0;
  left: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 42px;
  padding: 0 54px;
}
.page-flip-topbar strong {
  max-width: min(72%, 680px);
  overflow: hidden;
  font-size: 14px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.page-flip-back {
  position: absolute;
  left: max(10px, env(safe-area-inset-left));
  display: inline-flex;
  width: 42px;
  height: 42px;
  align-items: center;
  justify-content: center;
  border: 0;
  border-radius: 50%;
  color: var(--brand-10);
  background: transparent;
  pointer-events: auto;
  transition:
    color 150ms ease,
    background-color 150ms ease;
}
.page-flip-back:hover {
  background: var(--brand-4);
}
.page-flip-back:focus-visible,
.directory-chapter:focus-visible {
  outline: 2px solid color-mix(in srgb, var(--brand-9) 60%, transparent);
  outline-offset: -2px;
}
.page-flip-bottom-meta {
  right: max(14px, env(safe-area-inset-right));
  bottom: max(14px, env(safe-area-inset-bottom));
  display: flex;
  max-width: min(60%, 360px);
  gap: 8px;
  align-items: center;
  color: var(--reader-muted, var(--gray-11));
  font-size: 12px;
  line-height: 1.2;
}
.page-flip-bottom-meta span:first-child {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.chapter-title {
  margin: 0 0 26px;
  color: var(--reader-ink, var(--gray-12));
  font-size: clamp(24px, 5vw, 34px);
  line-height: 1.35;
}
.directory-chapter {
  display: flex;
  width: 100%;
  height: 48px;
  align-items: center;
  gap: 10px;
  padding: 0 18px;
  border: 0;
  border-top: 1px solid var(--gray-4);
  color: var(--gray-12);
  background: transparent;
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  transition:
    color 150ms ease,
    background 150ms ease;
}
.directory-chapter strong {
  min-width: 0;
  flex: 1 1 auto;
  overflow: hidden;
  font-weight: inherit;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.directory-chapter:hover {
  color: var(--brand-11);
  background: var(--brand-2);
}
.directory-chapter.active {
  color: var(--brand-11);
  background: var(--brand-3);
  font-weight: 600;
}
.directory-row-meta {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 7px;
  margin-left: auto;
}
.directory-current-icon {
  flex: 0 0 auto;
  color: var(--brand-11);
}
.vip-badge {
  display: inline-flex;
  min-height: 20px;
  flex: 0 0 auto;
  align-items: center;
  gap: 3px;
  padding: 0 6px;
  border-radius: 999px;
  color: var(--brand-11);
  background: var(--brand-3);
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
}
.vip-badge.unlocked {
  color: var(--success-11);
  background: var(--success-3);
}
.reader-error-banner {
  position: fixed;
  z-index: 31;
  top: calc(max(12px, env(safe-area-inset-top)) + 62px);
  right: 14px;
  left: 14px;
  display: flex;
  align-items: center;
  gap: 8px;
  max-width: 760px;
  margin: 0 auto;
  padding: 9px 12px;
  border: 1px solid var(--gray-6);
  border-radius: 8px;
  color: var(--danger-11);
  background: rgba(var(--glass-tint), 0.94);
  box-shadow: 0 8px 24px rgba(var(--glass-ink), 0.16);
  font-size: 12px;
}
.reader-error-banner span {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.reader-error-banner button,
.reader-state-actions button {
  flex: 0 0 auto;
  padding: 6px 10px;
  border: 1px solid var(--brand-6);
  border-radius: 6px;
  color: var(--brand-11);
  background: var(--gray-2);
  font-size: 12px;
}
.reader-error-banner button:hover,
.reader-state-actions button:hover {
  color: var(--on-brand);
  background: var(--brand-9);
}
.reader-state {
  position: fixed;
  inset: 0;
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 10px;
  padding: 32px;
  color: var(--brand-10);
  background: var(--reader-bg, var(--background-color));
  text-align: center;
}
.reader-state-back {
  position: fixed;
  z-index: 32;
  top: max(12px, env(safe-area-inset-top));
  left: 14px;
}
.reader-state strong {
  font-size: 16px;
}
.reader-state > span {
  max-width: min(560px, 86vw);
  color: var(--gray-11);
  font-size: 12px;
  line-height: 1.6;
}
.reader-state-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
  margin-top: 6px;
}
.spin {
  animation: reader-spin 0.9s linear infinite;
}
@keyframes reader-spin {
  to {
    transform: rotate(360deg);
  }
}

.reader-toast {
  position: fixed;
  left: 50%;
  bottom: max(48px, calc(38px + env(safe-area-inset-bottom)));
  z-index: 35;
  max-width: min(320px, calc(100vw - 32px));
  padding: 9px 18px;
  border: 1px solid var(--glass-border);
  border-radius: 999px;
  color: var(--reader-ink, var(--gray-12));
  background: rgba(var(--glass-tint), 0.92);
  box-shadow:
    0 0 0 1px rgba(var(--glass-ink), 0.06),
    0 10px 26px rgba(var(--glass-ink), 0.16);
  backdrop-filter: blur(18px) saturate(1.1);
  font-size: 13px;
  line-height: 1.4;
  text-align: center;
  pointer-events: none;
  transform: translateX(-50%);
  transition: bottom 220ms cubic-bezier(0.2, 0.8, 0.2, 1);
}
.reader-toast--lifted {
  bottom: calc(126px + env(safe-area-inset-bottom));
}
.reader-toast--error {
  color: var(--danger-11);
}
.reader-toast-enter-active {
  transition:
    opacity 250ms ease-out,
    transform 250ms linear(0, 0.36 14%, 0.78 34%, 0.97 56%, 1.02 74%, 1);
}
.reader-toast-leave-active {
  transition:
    opacity 200ms ease-in,
    transform 200ms ease-in;
}
.reader-toast-enter-from,
.reader-toast-leave-to {
  opacity: 0;
  transform: translate(-50%, 8px) scale(0.96);
}

.reader-eyecare-overlay,
.reader-brightness-overlay {
  position: fixed;
  inset: 0;
  z-index: 120;
  pointer-events: none;
  transition: opacity 150ms ease;
}
.reader-eyecare-overlay {
  background: rgba(255, 178, 86, 0.16);
  mix-blend-mode: multiply;
}
.reader-eyecare-overlay.dark {
  background: rgba(255, 166, 68, 0.08);
  mix-blend-mode: normal;
}
.reader-brightness-overlay {
  background: #000;
}

/* 夜间模式非颜色微调：插图压暗、翻页顶部导航退回中性色避免眩光 */
.reader[data-theme="dark"] .chapter-content {
  box-shadow: 0 12px 28px rgba(0, 0, 0, 0.35);
}
.reader[data-theme="dark"] .chapter-title {
  color: var(--gray-12);
}
.reader[data-theme="dark"] .chapter-image {
  filter: brightness(0.88);
}
.reader[data-theme="dark"] .page-flip-chrome,
.reader[data-theme="dark"] .page-flip-back {
  color: var(--reader-ink);
}
.reader[data-theme="dark"] .page-flip-back:hover {
  color: var(--gray-12);
  background: rgba(255, 255, 255, 0.08);
}

@media (max-width: 760px) {
  .vertical-stream {
    gap: 0;
    padding: 0 0 56px;
  }
  .chapter-content,
  .reader[data-theme="dark"] .chapter-content {
    border: 0;
    background: none;
    box-shadow: none;
  }
  .vertical-stream .chapter-content + .chapter-content {
    margin-top: 24px;
    padding-top: 40px;
    border-top: 1px solid var(--reader-border, rgba(224, 176, 154, 0.42));
  }
  .chapter-image {
    max-height: none;
  }

  .reader-stage.paged {
    height: 100dvh;
    min-height: 100dvh;
    padding-left: 0;
    padding-right: 0;
  }
  .page-flip-topbar {
    top: max(8px, env(safe-area-inset-top));
  }
  .page-flip-bottom-meta {
    right: max(10px, env(safe-area-inset-right));
    bottom: max(12px, env(safe-area-inset-bottom));
    max-width: 62%;
  }
  .reader-toast {
    bottom: max(42px, calc(34px + env(safe-area-inset-bottom)));
    padding: 8px 16px;
    font-size: 12px;
  }
  .reader-toast--lifted {
    bottom: calc(108px + env(safe-area-inset-bottom));
  }
}

@media (prefers-reduced-motion: reduce) {
  .reader,
  .chapter-content,
  .page-flip-back,
  .directory-chapter,
  .reader-toast,
  .reader-toast-enter-active,
  .reader-toast-leave-active,
  .reader-eyecare-overlay,
  .reader-brightness-overlay {
    transition: none;
  }
}
</style>
