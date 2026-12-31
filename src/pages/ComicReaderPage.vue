<script setup lang="ts">
/**
 * 漫画阅读页：支持本地与在线来源、纵向滚动与仿真横滑翻页两种模式，
 * 包含双指捏合缩放、双击缩放、阅读进度持久化、目录抽屉与 VIP 章节购买。
 */
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import {
  ChevronLeft,
  ChevronRight,
  Columns2,
  Images,
  ListTree,
  LoaderCircle,
  LockKeyholeOpen,
  MapPin,
  Maximize,
  ScrollText,
  ZoomIn,
  ZoomOut,
} from "@lucide/vue";
import { useRouter } from "vue-router";
import DrawerShell from "../components/DrawerShell.vue";
import ChapterPurchaseCard from "../components/ChapterPurchaseCard.vue";
import ChapterPurchaseModal from "../components/ChapterPurchaseModal.vue";
import BackButton from "../components/ui/BackButton.vue";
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
import type { DisplayMode } from "../types";
import {
  readReadingProgress,
  readingProgressKey,
  writeReadingProgress,
} from "../utils/cache";

import { useAuth, useLibrary, useOnline, useWorkspace } from "../desk";

const auth = useAuth();
const library = useLibrary();
const reading = useOnline();
const workspace = useWorkspace();

const router = useRouter();
const readerElement = ref<HTMLElement>();
const pageViewport = ref<HTMLElement>();
const book = computed(() => library.localBook.value);
const online = computed(() => workspace.readerSource.value === "online");
const comicChapter = computed(() =>
  online.value ? reading.comicChapter.value : library.localComicChapter.value,
);
const bookName = computed(() =>
  online.value
    ? reading.onlineBook.value?.novelName || "在线漫画"
    : book.value?.name || "本地漫画",
);
const bookCover = computed(() =>
  online.value
    ? reading.onlineBook.value?.novelCover || ""
    : book.value?.comic?.cover || "",
);
const bookProgressKey = computed(() => {
  if (online.value) {
    const novelId = reading.onlineBook.value?.novelId;
    return novelId ? readingProgressKey("online", `comic:${novelId}`) : "";
  }
  const name = book.value?.name;
  return name ? readingProgressKey("local", `comic:${name}`) : "";
});
type ComicChapterEntry = {
  id: number;
  title: string;
  cover?: string;
  isVip?: boolean;
  isUnlocked?: boolean | "unknown";
  needFireMoney?: number;
  originNeedFireMoney?: number;
};
const chapters = computed<ComicChapterEntry[]>(() => {
  if (online.value)
    return reading.comicChapters.value.map((chapter) => ({
      id: chapter.id,
      title: chapter.title,
      isVip: chapter.isVip,
      isUnlocked: chapter.isUnlocked,
      needFireMoney: chapter.needFireMoney,
      originNeedFireMoney: chapter.originNeedFireMoney,
      // 在线目录的预览图来自上游 `expand.chapCover`，本地章节取首图兜底。
      cover: chapter.cover,
    }));
  return (book.value?.comicChapters || []).map((chapter) => ({
    id: chapter.id,
    title: chapter.title,
    cover: chapter.cover,
  }));
});
const lockedChapterId = ref<number | null>(null);

/** 查询指定在线漫画章节是否处于未解锁 VIP 锁章状态。 */
function findLockedComicChapter(
  chapterId?: number,
): LockedChapterItem | undefined {
  if (!online.value || !chapterId) return undefined;
  const target = chapters.value.find((item) => item.id === chapterId);
  if (!target || target.isUnlocked !== false) return undefined;
  const price = Math.max(0, target.needFireMoney || 0);
  return {
    id: target.id,
    title: target.title,
    price,
    originPrice: Math.max(price, target.originNeedFireMoney || 0),
  };
}

const allLockedChapters = computed<LockedChapterItem[]>(() =>
  online.value
    ? chapters.value
        .filter((item) => item.isUnlocked === false && item.id > 0)
        .map((item) => {
          const price = Math.max(0, item.needFireMoney || 0);
          return {
            id: item.id,
            title: item.title,
            price,
            originPrice: Math.max(price, item.originNeedFireMoney || 0),
          };
        })
    : [],
);

const {
  purchaseRequest,
  purchasing: purchasingChapter,
  allLockedCount,
  allLockedPrice,
  requestPurchase,
  confirmPurchase: confirmComicPurchase,
  clearPurchaseRequest,
} = useChapterPurchase({
  mediaType: "comic",
  lockedChapters: () => allLockedChapters.value,
  onPurchased: async (request) => {
    lockedChapterId.value = null;
    await openChapter(request.resumeChapterId);
  },
});

const lockedChapter = computed<LockedChapterItem | null>(() =>
  lockedChapterId.value
    ? (findLockedComicChapter(lockedChapterId.value) ?? null)
    : null,
);

/** 发起当前锁定漫画章节的单章或全本购买确认。 */
function requestComicPurchase(scope: "single" | "all" = "single") {
  const target = lockedChapter.value;
  if (!target) return;
  requestPurchase(target, scope);
}
const directoryRows = computed(() => [
  { kind: "header" as const, key: "header", height: DIRECTORY_GROUP_HEIGHT },
  ...chapters.value.map((item, index) => ({
    kind: "chapter" as const,
    key: `chapter-${item.id}`,
    index,
    item,
    height: 68,
  })),
]);
const {
  container: directoryList,
  windowed: directoryWindow,
  handleScroll: handleDirectoryScroll,
} = useVirtualRows(() => directoryRows.value);
const activeComicChapterId = computed(
  () => lockedChapter.value?.id ?? comicChapter.value?.id,
);
const chapterIndex = computed(() =>
  chapters.value.findIndex((item) => item.id === activeComicChapterId.value),
);
const previousChapter = computed(() => chapters.value[chapterIndex.value - 1]);
const nextChapter = computed(() => chapters.value[chapterIndex.value + 1]);
const controlsVisible = ref(true);
const directoryOpen = ref(false);
const displayMode = ref<DisplayMode>("vertical");
type ComicPanel = "zoom" | "mode";
/** null 表示坞里显示翻页进度条。 */
const activePanel = ref<ComicPanel | null>(null);
const pageIndex = ref(0);
/** 竖屏模式下的滚动进度，与翻页模式的页码进度共用同一条进度条。 */
const scrollProgress = ref(0);
const chapterLoading = ref(false);
const pageCount = computed(() => comicChapter.value?.pages.length || 0);
const progressPercent = computed(() => {
  if (displayMode.value === "paged")
    return pageCount.value
      ? Math.round(((pageIndex.value + 1) / pageCount.value) * 100)
      : 0;
  return Math.round(scrollProgress.value);
});
const canGoPrevious = computed(
  () =>
    Boolean(previousChapter.value) ||
    (!lockedChapter.value &&
      displayMode.value === "paged" &&
      pageIndex.value > 0),
);
const canGoNext = computed(
  () =>
    Boolean(nextChapter.value) ||
    (!lockedChapter.value &&
      displayMode.value === "paged" &&
      pageIndex.value < pageCount.value - 1),
);
const requestedChapterId = ref<number>();
const onlineError = computed(() =>
  online.value ? reading.chapterError.value || reading.directoryError.value : "",
);
const onlineLoading = computed(
  () =>
    online.value && (reading.chapterLoading.value || reading.directoryLoading.value),
);
const onlineNeedsAuth = computed(
  () => online.value && !auth.auth.value.webAuthenticated,
);
const firstPageReady = ref(false);
const firstPageError = ref("");
const comicFirstPageLoading = computed(
  () =>
    online.value &&
    Boolean(comicChapter.value) &&
    !firstPageReady.value &&
    !firstPageError.value,
);
const comicStateTitle = computed(() => {
  if (
    chapterLoading.value ||
    onlineLoading.value ||
    comicFirstPageLoading.value
  )
    return "正在加载漫画页面";
  if (onlineError.value || firstPageError.value) return "加载失败";
  return "从目录选择一章开始阅读";
});
/** 判定水平拖拽的最小位移阈值（CSS 像素），避免轻触抖动误触发滑页过渡。 */
const DRAG_THRESHOLD = 6;
const carouselOffset = ref(0);
const carouselTransitioning = ref(false);
const imageScale = ref(1);
const imageOffset = ref({ x: 0, y: 0 });
let flipPointerStart: { x: number; y: number } | undefined;
let ignoreNextReaderClick = false;
const activePointers = new Map<number, { x: number; y: number }>();
let pinchStartDistance = 0;
let pinchStartScale = 1;
let panStart:
  | { x: number; y: number; offsetX: number; offsetY: number }
  | undefined;
let firstPageProbe: HTMLImageElement | undefined;
let carouselTimer: number | undefined;
let ignoreClickTimer: number | undefined;
/** 竖屏模式待恢复的滚动比例（0 ~ 1），图片加载撑开高度后持续校准，用户手动滚动或切章时清除。 */
let pendingVerticalRestoreRatio: number | null = null;
let verticalRestoreTimer: number | undefined;
/** 标记当前滚动来自程序恢复，避免触发用户滚动分支提前清除待恢复比例。 */
let restoringVerticalScroll = false;
let progressSaveTimer: number | undefined;
/** 轮播动画代数：切章或重置时递增，淘汰挂起的 240ms 翻页定时器。 */
let carouselGeneration = 0;
/** 单调递增的章节切换请求令牌，确保连续点击切章时以最新请求为准。 */
let chapterRequestToken = 0;
let unmounted = false;

const carouselPages = computed(() => {
  const pages = comicChapter.value?.pages || [];
  return [pageIndex.value - 1, pageIndex.value, pageIndex.value + 1].map(
    (index) => ({ index, src: pages[index] }),
  );
});

const imageTransform = computed(
  () =>
    `translate3d(${imageOffset.value.x}px, ${imageOffset.value.y}px, 0) scale(${imageScale.value})`,
);

/** 清理挂起的轮播复位定时器。 */
function clearCarouselTimer() {
  window.clearTimeout(carouselTimer);
  carouselTimer = undefined;
}

/** 清理抑制下一次点击的定时器。 */
function clearIgnoreClickTimer() {
  window.clearTimeout(ignoreClickTimer);
  ignoreClickTimer = undefined;
}

/** 停止并释放首图预加载探针，避免卸载或切章后残留回调。 */
function clearFirstPageProbe() {
  if (!firstPageProbe) return;
  firstPageProbe.onload = null;
  firstPageProbe.onerror = null;
  firstPageProbe.removeAttribute("src");
  firstPageProbe = undefined;
}

/** 将缩放后的拖拽偏移限制在视口允许的溢出边界内。 */
function clampImageOffset(offset: { x: number; y: number }): {
  x: number;
  y: number;
} {
  const scale = imageScale.value;
  if (scale <= 1) return { x: 0, y: 0 };
  const viewport = pageViewport.value;
  const width = viewport?.clientWidth || window.innerWidth;
  const height = viewport?.clientHeight || window.innerHeight;
  const maxX = ((scale - 1) * width) / 2;
  const maxY = ((scale - 1) * height) / 2;
  return {
    x: Math.min(maxX, Math.max(-maxX, offset.x)),
    y: Math.min(maxY, Math.max(-maxY, offset.y)),
  };
}

function resetImageView() {
  imageScale.value = 1;
  imageOffset.value = { x: 0, y: 0 };
}

/** 重置翻页轮播偏移与过渡态，并递增代数取消任何挂起的翻页定时器。 */
function resetCarouselPosition() {
  carouselGeneration += 1;
  clearCarouselTimer();
  carouselOffset.value = 0;
  carouselTransitioning.value = false;
}

/** 预加载在线漫画章节首图，就绪后解除过渡遮罩。 */
function preloadComicFirstPage(src?: string) {
  clearFirstPageProbe();
  firstPageReady.value = false;
  firstPageError.value = "";
  if (!src) {
    firstPageError.value = "漫画首图地址无效";
    return;
  }
  const probe = new Image();
  firstPageProbe = probe;
  probe.decoding = "async";
  probe.onload = () => {
    if (unmounted || firstPageProbe !== probe) return;
    firstPageReady.value = true;
  };
  probe.onerror = () => {
    if (unmounted || firstPageProbe !== probe) return;
    firstPageError.value = "漫画首图加载失败，请重试";
  };
  probe.src = src;
}

/** 设置画面缩放倍率，并将偏移钳位回可见边界内。 */
function setImageScale(nextScale: number) {
  imageScale.value = Math.min(3, Math.max(1, nextScale));
  imageOffset.value = clampImageOffset(imageOffset.value);
}

function zoomImage(delta: number) {
  setImageScale(imageScale.value + delta);
}

/** 双击视口在 1x 与 2x 之间切换缩放。 */
function toggleDoubleClickZoom() {
  if (imageScale.value > 1) resetImageView();
  else setImageScale(2);
}

/**
 * 持久化当前漫画阅读进度；锁定章节不写入。
 *
 * @param immediate 为 `true` 时立即写入，否则防抖 250ms。
 */
function persistComicProgress(immediate = false) {
  if (lockedChapter.value) return;
  const key = bookProgressKey.value;
  const current = comicChapter.value;
  if (!key || !current) return;
  const save = () => {
    if (lockedChapter.value) return;
    writeReadingProgress(key, {
      chapterId: current.id,
      chapterTitle: current.title,
      scrollRatio:
        displayMode.value === "vertical" ? scrollProgress.value / 100 : 0,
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

/** 执行翻页模式的水平滑页动画，并通过代数令牌避免切章后旧定时器覆写页码。 */
function animateCarousel(direction: "forward" | "back") {
  if (carouselTransitioning.value) return;
  const pages = comicChapter.value?.pages || [];
  const target = pageIndex.value + (direction === "forward" ? 1 : -1);
  const generation = ++carouselGeneration;
  clearCarouselTimer();
  if (target < 0 || target >= pages.length) {
    if (Math.abs(carouselOffset.value) > 0) {
      carouselTransitioning.value = true;
      carouselOffset.value = 0;
      carouselTimer = window.setTimeout(() => {
        if (unmounted || generation !== carouselGeneration) return;
        carouselTimer = undefined;
        carouselTransitioning.value = false;
      }, 220);
    }
    return;
  }
  carouselTransitioning.value = true;
  const width = pageViewport.value?.clientWidth || window.innerWidth;
  carouselOffset.value = direction === "forward" ? -width : width;
  carouselTimer = window.setTimeout(() => {
    if (unmounted || generation !== carouselGeneration) return;
    carouselTimer = undefined;
    pageIndex.value = target;
    carouselOffset.value = 0;
    carouselTransitioning.value = false;
    resetImageView();
    persistComicProgress();
  }, 240);
}

function distanceBetweenPointers() {
  const points = [...activePointers.values()];
  if (points.length < 2) return 0;
  return Math.hypot(points[0].x - points[1].x, points[0].y - points[1].y);
}

/** 释放指定指针的捕获，吞掉浏览器对已结束指针抛出的异常。 */
function releasePointerCaptureSafely(target: EventTarget | null, pointerId: number) {
  if (!(target instanceof HTMLElement)) return;
  try {
    if (target.hasPointerCapture(pointerId)) {
      target.releasePointerCapture(pointerId);
    }
  } catch {
    // 指针已失效时忽略。
  }
}

/** 取消竖屏滚动自动恢复及超时定时器。 */
function cancelVerticalRestore() {
  pendingVerticalRestoreRatio = null;
  window.clearTimeout(verticalRestoreTimer);
  verticalRestoreTimer = undefined;
}

/** 将待恢复的竖屏滚动比例应用到当前已撑开的滚动容器。 */
function applyPendingVerticalRestore() {
  if (pendingVerticalRestoreRatio === null || displayMode.value !== "vertical") {
    return;
  }
  const container = readerElement.value;
  if (!container) return;
  const scrollable = Math.max(0, container.scrollHeight - container.clientHeight);
  if (scrollable <= 0) return;
  restoringVerticalScroll = true;
  container.scrollTo({ top: Math.round(scrollable * pendingVerticalRestoreRatio) });
  scrollProgress.value = pendingVerticalRestoreRatio * 100;
  window.requestAnimationFrame(() => {
    restoringVerticalScroll = false;
  });
}

/**
 * 打开指定漫画章节；使用单调递增令牌保证最新点击始终胜出，并取消挂起的翻页动画。
 *
 * @param chapterId 目标章节标识。
 * @param showLastPage 翻页模式下是否直接定位到末页（从下一章回退时使用）。
 * @param restoreProgress 是否按缓存恢复页码或纵向滚动比例。
 */
async function openChapter(
  chapterId?: number,
  showLastPage = false,
  restoreProgress = false,
) {
  if (!chapterId) return;
  const token = ++chapterRequestToken;
  resetCarouselPosition();
  const locked = findLockedComicChapter(chapterId);
  if (locked) {
    chapterLoading.value = false;
    requestedChapterId.value = chapterId;
    lockedChapterId.value = chapterId;
    directoryOpen.value = false;
    controlsVisible.value = true;
    if (auth.auth.value.appAuthenticated) {
      void auth.loadAccountProfile(true);
    }
    return;
  }
  lockedChapterId.value = null;
  chapterLoading.value = true;
  requestedChapterId.value = chapterId;
  try {
    if (online.value) await reading.openOnlineComicChapter(chapterId);
    else await library.openLocalComicChapter(chapterId);
    if (unmounted || token !== chapterRequestToken) return;
    if (comicChapter.value?.id !== chapterId) return;
    const saved = restoreProgress
      ? readReadingProgress(bookProgressKey.value)
      : undefined;
    const matchedSaved = saved?.chapterId === chapterId ? saved : undefined;
    const maxPageIndex = Math.max(0, (comicChapter.value.pages.length || 1) - 1);
    pageIndex.value = showLastPage
      ? maxPageIndex
      : matchedSaved
        ? Math.min(matchedSaved.pageIndex, maxPageIndex)
        : 0;
    resetImageView();
    resetCarouselPosition();
    cancelVerticalRestore();
    pendingVerticalRestoreRatio =
      displayMode.value === "vertical" &&
      matchedSaved &&
      matchedSaved.scrollRatio > 0
        ? matchedSaved.scrollRatio
        : null;
    if (pendingVerticalRestoreRatio !== null) {
      verticalRestoreTimer = window.setTimeout(cancelVerticalRestore, 3000);
    }
    scrollProgress.value =
      pendingVerticalRestoreRatio !== null
        ? pendingVerticalRestoreRatio * 100
        : 0;
    directoryOpen.value = false;
    await nextTick();
    if (unmounted || token !== chapterRequestToken) return;
    const container = readerElement.value;
    if (container) {
      if (pendingVerticalRestoreRatio !== null) {
        applyPendingVerticalRestore();
      } else {
        container.scrollTo({ top: 0 });
      }
    }
    persistComicProgress(true);
  } finally {
    if (token === chapterRequestToken) chapterLoading.value = false;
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
    if (targetId) {
      const previousChapter = comicChapter.value;
      await openChapter(targetId);
      if (
        !unmounted &&
        comicChapter.value &&
        comicChapter.value === previousChapter &&
        firstPageError.value
      ) {
        preloadComicFirstPage(comicChapter.value.pages[0]);
      }
    }
  } catch {
    // 目录错误会继续展示在页面中。
  }
}

function previous() {
  if (lockedChapter.value) {
    void openChapter(previousChapter.value?.id, displayMode.value === "paged");
    return;
  }
  if (displayMode.value === "paged" && pageIndex.value > 0) {
    animateCarousel("back");
    return;
  }
  void openChapter(previousChapter.value?.id, displayMode.value === "paged");
}

function next() {
  if (lockedChapter.value) {
    void openChapter(nextChapter.value?.id);
    return;
  }
  if (displayMode.value === "paged" && pageIndex.value < pageCount.value - 1) {
    animateCarousel("forward");
    return;
  }
  void openChapter(nextChapter.value?.id);
}

/** 纵向滚动时更新进度条并防抖保存进度，不再自动跳转下一章。 */
function handleReaderScroll() {
  if (restoringVerticalScroll) return;
  const element = readerElement.value;
  if (!element || displayMode.value !== "vertical") return;
  cancelVerticalRestore();
  const scrollable = element.scrollHeight - element.clientHeight;
  scrollProgress.value =
    scrollable > 0 ? Math.min(100, (element.scrollTop / scrollable) * 100) : 0;
  persistComicProgress();
}

function setDisplayMode(mode: DisplayMode) {
  if (displayMode.value === mode) return;
  cancelVerticalRestore();
  displayMode.value = mode;
  resetImageView();
  resetCarouselPosition();
  scrollProgress.value = 0;
  void nextTick(() => {
    readerElement.value?.scrollTo({ top: 0 });
    persistComicProgress(true);
  });
}

function toggleControls() {
  controlsVisible.value = !controlsVisible.value;
  if (!controlsVisible.value) activePanel.value = null;
}

function handleReaderClick(event: MouseEvent) {
  if (ignoreNextReaderClick) {
    ignoreNextReaderClick = false;
    return;
  }
  // 购买卡片状态：点击卡片与工具栏外的任意空白区域都可切换工具栏。
  if (lockedChapter.value) {
    toggleControls();
    return;
  }
  const rect = readerElement.value?.getBoundingClientRect();
  if (!rect) return;
  if (displayMode.value === "paged") {
    // 与小说翻页一致：左右三分区翻页，中间切换菜单（阈值同 pagedEngine）。
    const ratio = (event.clientX - rect.left) / Math.max(1, rect.width);
    if (ratio < 0.3) previous();
    else if (ratio > 0.7) next();
    else toggleControls();
    return;
  }
  const localY = event.clientY - rect.top;
  if (localY < rect.height * 0.25 || localY > rect.height * 0.75) return;
  toggleControls();
}

/** 在多指降为单指时重新锚定拖拽或平移起点，避免画面瞬间跳变。 */
function reanchorSinglePointer() {
  const remaining = [...activePointers.values()][0];
  pinchStartDistance = 0;
  if (!remaining) {
    panStart = undefined;
    flipPointerStart = undefined;
    return;
  }
  if (imageScale.value > 1) {
    panStart = {
      x: remaining.x,
      y: remaining.y,
      offsetX: imageOffset.value.x,
      offsetY: imageOffset.value.y,
    };
    flipPointerStart = undefined;
  } else {
    panStart = undefined;
    flipPointerStart = { x: remaining.x, y: remaining.y };
    carouselOffset.value = 0;
  }
}

function handleFlipPointerDown(event: PointerEvent) {
  if (displayMode.value !== "paged" || carouselTransitioning.value) return;
  // 从按钮上开始的按下不接管翻页手势：一旦在舞台容器上 setPointerCapture，
  // pointerup 会被改派到这里，顺带把 click 改派成容器，按钮自己的 click 收不到。
  if (
    event.target instanceof Element &&
    event.target.closest("button, a, [role='button']")
  )
    return;
  activePointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  if (event.currentTarget instanceof HTMLElement) {
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // 指针已失效时忽略捕获异常。
    }
  }
  if (activePointers.size >= 2) {
    pinchStartDistance = distanceBetweenPointers();
    pinchStartScale = imageScale.value;
    panStart = undefined;
    flipPointerStart = undefined;
    carouselOffset.value = 0;
    return;
  }
  flipPointerStart = { x: event.clientX, y: event.clientY };
  carouselOffset.value = 0;
  if (imageScale.value > 1) {
    panStart = {
      x: event.clientX,
      y: event.clientY,
      offsetX: imageOffset.value.x,
      offsetY: imageOffset.value.y,
    };
  }
}

function handleFlipPointerMove(event: PointerEvent) {
  if (displayMode.value !== "paged" || !activePointers.has(event.pointerId))
    return;
  activePointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  if (activePointers.size >= 2) {
    const distance = distanceBetweenPointers();
    if (pinchStartDistance > 0)
      setImageScale(pinchStartScale * (distance / pinchStartDistance));
    return;
  }
  if (panStart && imageScale.value > 1) {
    imageOffset.value = clampImageOffset({
      x: panStart.offsetX + event.clientX - panStart.x,
      y: panStart.offsetY + event.clientY - panStart.y,
    });
  } else if (
    imageScale.value === 1 &&
    activePointers.size === 1 &&
    flipPointerStart
  ) {
    const dx = event.clientX - flipPointerStart.x;
    if (Math.abs(carouselOffset.value) > 0 || Math.abs(dx) >= DRAG_THRESHOLD) {
      carouselOffset.value = dx;
    }
  }
}

function handleFlipPointerUp(event: PointerEvent) {
  releasePointerCaptureSafely(event.currentTarget, event.pointerId);
  activePointers.delete(event.pointerId);
  if (activePointers.size === 1) {
    reanchorSinglePointer();
    return;
  }
  if (activePointers.size > 1) return;
  const start = flipPointerStart;
  flipPointerStart = undefined;
  const wasPanning = Boolean(panStart);
  panStart = undefined;
  pinchStartDistance = 0;
  if (
    !start ||
    displayMode.value !== "paged" ||
    imageScale.value > 1 ||
    wasPanning
  ) {
    return;
  }
  const deltaX = event.clientX - start.x;
  const deltaY = Math.abs(event.clientY - start.y);
  if (Math.abs(deltaX) < 36 || Math.abs(deltaX) < deltaY * 1.2) {
    // 仅在存在实际拖拽位移时回弹，零位移点击直接放行给 click 处理。
    if (Math.abs(carouselOffset.value) > 0) {
      const generation = ++carouselGeneration;
      clearCarouselTimer();
      carouselTransitioning.value = true;
      carouselOffset.value = 0;
      carouselTimer = window.setTimeout(() => {
        if (unmounted || generation !== carouselGeneration) return;
        carouselTimer = undefined;
        carouselTransitioning.value = false;
      }, 180);
      ignoreNextReaderClick = true;
      clearIgnoreClickTimer();
      ignoreClickTimer = window.setTimeout(() => {
        ignoreNextReaderClick = false;
        ignoreClickTimer = undefined;
      }, 350);
    }
    return;
  }
  ignoreNextReaderClick = true;
  clearIgnoreClickTimer();
  ignoreClickTimer = window.setTimeout(() => {
    ignoreNextReaderClick = false;
    ignoreClickTimer = undefined;
  }, 350);
  if (deltaX < 0) next();
  else previous();
}

function handleFlipPointerCancel(event: PointerEvent) {
  releasePointerCaptureSafely(event.currentTarget, event.pointerId);
  activePointers.delete(event.pointerId);
  if (activePointers.size === 1) {
    reanchorSinglePointer();
    return;
  }
  if (activePointers.size > 1) return;
  flipPointerStart = undefined;
  panStart = undefined;
  pinchStartDistance = 0;
  resetCarouselPosition();
}

/** 底部控制栏的三个入口；顺序与小说阅读器一致。 */
const comicActions = computed<ReaderAction[]>(() => [
  { key: "directory", label: "目录" },
  { key: "zoom", label: "缩放", active: activePanel.value === "zoom" },
  { key: "mode", label: "阅读方式", active: activePanel.value === "mode" },
]);

function toggleComicPanel(panel: ComicPanel) {
  activePanel.value = activePanel.value === panel ? null : panel;
}

function handleComicAction(key: string) {
  if (key === "directory") showDirectory();
  else if (key === "zoom" || key === "mode") toggleComicPanel(key);
}

function showDirectory() {
  directoryOpen.value = true;
  activePanel.value = null;
}

function setDirectoryBody(element: HTMLElement | null) {
  directoryList.value = element ?? undefined;
}

async function revealCurrentChapter() {
  if (!directoryOpen.value || (online.value && reading.directoryLoading.value))
    return;
  await nextTick();
  const list = directoryList.value;
  if (!list) return;
  if (chapterIndex.value >= 0)
    list.scrollTop = Math.max(
      0,
      DIRECTORY_GROUP_HEIGHT +
        chapterIndex.value * 68 -
        (list.clientHeight - 68) / 2,
    );
  handleDirectoryScroll();
}

onMounted(async () => {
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
        reading.comicChapter.value?.id ||
        reading.pendingChapterId.value ||
        savedId ||
        chapters.value[0]?.id;
      if (targetId && reading.comicChapter.value?.id !== targetId) {
        await openChapter(targetId, false, true);
      } else if (reading.comicChapter.value && saved?.chapterId === targetId) {
        const maxPageIndex = Math.max(
          0,
          (reading.comicChapter.value.pages.length || 1) - 1,
        );
        pageIndex.value = Math.min(saved.pageIndex, maxPageIndex);
        if (displayMode.value === "vertical" && saved.scrollRatio > 0) {
          pendingVerticalRestoreRatio = saved.scrollRatio;
          scrollProgress.value = saved.scrollRatio * 100;
          await nextTick();
          if (!unmounted) applyPendingVerticalRestore();
        }
      }
    } catch {
      // 错误已保存在共享状态中并由页面展示。
    }
    return;
  }
  if (!book.value || !comicChapter.value) {
    void router.replace("/library");
    return;
  }
  workspace.navigate("comicReader");
  const saved = readReadingProgress(bookProgressKey.value);
  if (saved && saved.chapterId === comicChapter.value.id) {
    const maxPageIndex = Math.max(
      0,
      (comicChapter.value.pages.length || 1) - 1,
    );
    pageIndex.value = Math.min(saved.pageIndex, maxPageIndex);
    if (displayMode.value === "vertical" && saved.scrollRatio > 0) {
      pendingVerticalRestoreRatio = saved.scrollRatio;
      scrollProgress.value = saved.scrollRatio * 100;
      await nextTick();
      if (!unmounted) applyPendingVerticalRestore();
    }
  }
  persistComicProgress(true);
});

watch(
  () => reading.pendingChapterId.value,
  (chapterId) => {
    if (
      online.value &&
      chapterId &&
      reading.comicChapter.value?.id !== chapterId
    ) {
      void openChapter(chapterId, false, true);
    }
  },
);

watch(
  [directoryOpen, () => reading.directoryLoading.value, activeComicChapterId],
  () => void revealCurrentChapter(),
);

watch(
  () => auth.auth.value.appAuthenticated,
  async (authenticated) => {
    if (!authenticated || !online.value || !lockedChapterId.value) return;
    void auth.loadAccountProfile(true);
    try {
      await reading.loadDirectory(true);
      if (unmounted) return;
      if (
        lockedChapterId.value &&
        !findLockedComicChapter(lockedChapterId.value)
      ) {
        const unlockedId = lockedChapterId.value;
        lockedChapterId.value = null;
        await openChapter(unlockedId);
      }
    } catch {
      // 目录刷新失败时保留当前购买卡片。
    }
  },
);

watch(
  () => comicChapter.value,
  (chapter) => {
    if (!online.value) {
      firstPageReady.value = Boolean(chapter);
      firstPageError.value = "";
      return;
    }
    if (!chapter) {
      clearFirstPageProbe();
      firstPageReady.value = false;
      firstPageError.value = "";
      return;
    }
    preloadComicFirstPage(chapter.pages[0]);
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  persistComicProgress(true);
  unmounted = true;
  cancelVerticalRestore();
  clearCarouselTimer();
  clearIgnoreClickTimer();
  window.clearTimeout(progressSaveTimer);
  clearFirstPageProbe();
  activePointers.clear();
  directoryOpen.value = false;
});
</script>

<template>
  <article
    v-if="lockedChapter || comicChapter"
    ref="readerElement"
    class="comic-reader"
    @scroll.passive="handleReaderScroll"
    @wheel.passive="cancelVerticalRestore"
    @touchmove.passive="cancelVerticalRestore"
    @click="handleReaderClick"
  >
    <div v-if="onlineError && !lockedChapter" class="comic-error-banner" @click.stop>
      <span>{{ onlineError }}</span>
      <button
        v-if="onlineNeedsAuth"
        type="button"
        @click="auth.openCredentials()"
      >
        连接网站登录
      </button>
      <button type="button" @click="retryOnlineLoad">重试</button>
    </div>

    <main
      class="comic-stage"
      :class="{ paged: displayMode === 'paged' && !lockedChapter }"
    >
      <div v-if="lockedChapter" class="comic-purchase-stage">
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
          @purchase="requestComicPurchase"
          @login="auth.openAppCredentials()"
          @refresh-balance="auth.loadAccountProfile(true)"
        />
      </div>
      <template v-else-if="displayMode === 'vertical' && comicChapter">
        <img
          v-for="(page, index) in comicChapter.pages"
          :key="`${comicChapter.id}-${index}`"
          class="comic-page-image"
          :src="page"
          :alt="`第 ${index + 1} 页`"
          :loading="index === 0 ? 'eager' : 'lazy'"
          decoding="async"
          :fetchpriority="index === 0 ? 'high' : 'auto'"
          @load="applyPendingVerticalRestore"
        />
        <nav class="comic-vertical-nav" aria-label="章节切换" @click.stop>
          <button
            type="button"
            :disabled="!previousChapter || chapterLoading"
            @click="openChapter(previousChapter?.id)"
          >
            <ChevronLeft :size="16" />上一章
          </button>
          <button
            type="button"
            :disabled="!nextChapter || chapterLoading"
            @click="openChapter(nextChapter?.id)"
          >
            下一章<ChevronRight :size="16" />
          </button>
        </nav>
      </template>
      <div
        v-else-if="comicChapter"
        class="comic-single-page"
        @pointerdown="handleFlipPointerDown"
        @pointermove="handleFlipPointerMove"
        @pointerup="handleFlipPointerUp"
        @pointercancel="handleFlipPointerCancel"
      >
        <header
          v-show="!controlsVisible"
          class="comic-page-chrome comic-page-topbar"
          @click.stop
        >
          <button
            type="button"
            class="comic-page-back"
            title="返回书籍详情"
            aria-label="返回书籍详情"
            @click="goBack"
          >
            <ChevronLeft :size="26" />
          </button>
          <strong>{{ comicChapter.title }}</strong>
        </header>
        <div
          ref="pageViewport"
          class="comic-image-viewport"
          @wheel.prevent="
            setImageScale(imageScale + ($event.deltaY < 0 ? 0.15 : -0.15))
          "
          @dblclick.stop="toggleDoubleClickZoom"
        >
          <div
            class="comic-carousel-track"
            :class="{ transitioning: carouselTransitioning }"
            :style="{
              transform: `translate3d(calc(-33.333333% + ${carouselOffset}px), 0, 0)`,
            }"
          >
            <div
              v-for="page in carouselPages"
              :key="page.index"
              class="comic-carousel-slide"
            >
              <img
                v-if="page.src"
                class="comic-paged-image"
                :src="page.src"
                :alt="`第 ${page.index + 1} 页`"
                :loading="page.index === pageIndex ? 'eager' : 'lazy'"
                decoding="async"
                draggable="false"
                :style="{ transform: imageTransform }"
              />
            </div>
          </div>
        </div>
        <div
          v-show="!controlsVisible"
          class="comic-page-chrome comic-page-bottom-meta"
          aria-label="书名和页数"
        >
          <span>{{ bookName }}</span>
          <span>{{ pageIndex + 1 }} / {{ pageCount }}</span>
        </div>
      </div>
    </main>

    <Transition name="comic-overlay">
      <div
        v-if="
          online &&
          !lockedChapter &&
          (chapterLoading || comicFirstPageLoading || firstPageError)
        "
        class="comic-transition-overlay"
        role="status"
        aria-live="polite"
      >
        <LoaderCircle
          v-if="chapterLoading || comicFirstPageLoading"
          class="spin"
          :size="28"
        />
        <Images v-else :size="28" />
        <strong>{{ comicStateTitle }}</strong>
        <span v-if="firstPageError">{{ firstPageError }}</span>
        <div v-if="firstPageError" class="comic-state-actions" @click.stop>
          <button type="button" @click="retryOnlineLoad">重试</button>
          <button type="button" @click="goBack">返回</button>
        </div>
      </div>
    </Transition>

    <ReaderChrome
      :visible="controlsVisible"
      :subtitle="chapterIndex >= 0 ? `第 ${chapterIndex + 1} 章` : undefined"
      :title="lockedChapter?.title || comicChapter?.title || ''"
      :actions="comicActions"
      @back="goBack"
      @action="handleComicAction"
    >
      <template #panel>
        <Transition name="reader-swap" mode="out-in">
          <section
            v-if="activePanel === 'zoom'"
            key="zoom"
            class="reader-panel"
            aria-label="画面缩放"
          >
            <div class="reader-setting-row">
              <span class="reader-setting-label">缩放</span>
              <div class="reader-stepper">
                <button
                  type="button"
                  title="缩小"
                  aria-label="缩小"
                  :disabled="imageScale <= 1"
                  @click="zoomImage(-0.25)"
                >
                  <ZoomOut :size="16" />
                </button>
                <span class="reader-stepper-value"
                  >{{ Math.round(imageScale * 100) }}%</span
                >
                <button
                  type="button"
                  title="放大"
                  aria-label="放大"
                  :disabled="imageScale >= 3"
                  @click="zoomImage(0.25)"
                >
                  <ZoomIn :size="16" />
                </button>
                <span class="reader-stepper-divider" aria-hidden="true"></span>
                <button
                  type="button"
                  title="适应屏幕"
                  aria-label="适应屏幕"
                  :disabled="imageScale === 1"
                  @click="resetImageView()"
                >
                  <Maximize :size="15" />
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
      <template #zoom><ZoomIn :size="20" /></template>
      <template #mode>
        <ScrollText v-if="displayMode === 'vertical'" :size="20" />
        <Columns2 v-else :size="20" />
      </template>
    </ReaderChrome>
  </article>

  <section v-else class="comic-reader-state">
    <BackButton
      class="comic-state-back"
      title="返回书籍详情"
      @click="goBack"
    />
    <LoaderCircle
      v-if="chapterLoading || onlineLoading || comicFirstPageLoading"
      class="spin"
      :size="31"
    />
    <Images v-else :size="32" />
    <strong>{{ comicStateTitle }}</strong>
    <span v-if="onlineError">{{ onlineError }}</span>
    <span v-else-if="firstPageError">{{ firstPageError }}</span>
    <span v-else-if="chapterLoading || onlineLoading || comicFirstPageLoading"
      >首图加载完成后立即显示，后续页面会随阅读按需加载</span
    >
    <div class="comic-state-actions">
      <button
        v-if="onlineNeedsAuth"
        type="button"
        @click="auth.openCredentials()"
      >
        连接网站登录
      </button>
      <button
        v-if="
          online && !onlineLoading && !chapterLoading && !comicFirstPageLoading
        "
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
    @close="directoryOpen = false"
    @scroll="handleDirectoryScroll"
  >
    <template #actions>
      <span v-if="chapters.length" class="directory-count"
        >{{ chapters.length }} 章</span
      >
    </template>
    <div v-if="online && reading.directoryLoading.value" class="drawer-state">
      <LoaderCircle class="spin" :size="24" />正在读取目录
    </div>
    <div v-else-if="online && reading.directoryError.value" class="drawer-state error">
      <span>{{ reading.directoryError.value }}</span>
      <button type="button" @click="retryOnlineLoad">重试</button>
    </div>
    <template v-else-if="chapters.length">
      <div
        :style="{ height: `${directoryWindow.top}px` }"
        aria-hidden="true"
      ></div>
      <template v-for="row in directoryWindow.rows" :key="row.key">
        <DirectoryGroupTitle v-if="row.kind === 'header'" label="全部章节" />
        <button
          v-else
          type="button"
          class="directory-item directory-chapter"
          :class="{ active: row.item.id === activeComicChapterId }"
          @click="openChapter(row.item.id)"
        >
          <img
            v-if="row.item.cover"
            class="directory-cover"
            :src="row.item.cover"
            :alt="`${row.item.title} 首图`"
          />
          <strong>{{ row.item.title }}</strong>
          <span class="directory-row-meta">
            <small
              v-if="row.item.isVip"
              class="vip-badge"
              :class="{ unlocked: row.item.isUnlocked === true }"
              ><LockKeyholeOpen
                v-if="row.item.isUnlocked === true"
                :size="11"
                aria-label="已解锁"
              />{{
                row.item.isUnlocked === true
                  ? "VIP"
                  : row.item.needFireMoney
                    ? `${row.item.needFireMoney} 火券`
                    : "VIP"
              }}</small
            >
            <MapPin
              v-if="row.item.id === activeComicChapterId"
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
    :open="Boolean(purchaseRequest)"
    :title="
      purchaseRequest?.scope === 'all'
        ? '确认购买全部漫画章节'
        : '确认购买漫画章节'
    "
    :book-title="bookName"
    :chapter-count="purchaseRequest?.chapterCount ?? 1"
    :chapter-title="purchaseRequest?.chapterTitle"
    :total-price="purchaseRequest?.totalPrice ?? 0"
    :origin-total-price="purchaseRequest?.originTotalPrice ?? 0"
    :profile="auth.accountProfile.value"
    :profile-loading="auth.accountProfileLoading.value"
    :purchasing="purchasingChapter"
    @close="clearPurchaseRequest"
    @confirm="confirmComicPurchase"
  />
</template>

<style scoped>
.comic-reader {
  position: fixed;
  inset: 0;
  overflow-y: auto;
  background: var(--background-color);
  color: var(--ink);
}
.comic-stage {
  display: flex;
  width: min(900px, 100%);
  min-height: 100%;
  flex-direction: column;
  align-items: center;
  margin: 0 auto;
}
.comic-purchase-stage {
  display: grid;
  width: 100%;
  min-height: 100dvh;
  padding: 96px 12px 136px;
  place-items: center;
}
.comic-page-image {
  display: block;
  width: min(100%, 760px);
  height: auto;
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.3);
  cursor: default;
  pointer-events: none;
}
.comic-stage.paged {
  box-sizing: border-box;
  height: 100dvh;
  min-height: 100dvh;
  justify-content: center;
}
.comic-single-page {
  position: relative;
  display: flex;
  width: 100%;
  height: 100%;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  overflow: hidden;
  touch-action: none;
}
.comic-image-viewport {
  position: relative;
  width: 100%;
  height: 100%;
  overflow: hidden;
}
.comic-carousel-track {
  display: flex;
  width: 300%;
  height: 100%;
  transform: translate3d(-33.333333%, 0, 0);
  will-change: transform;
}
.comic-carousel-track.transitioning {
  transition: transform 240ms cubic-bezier(0.22, 0.61, 0.36, 1);
}
.comic-carousel-slide {
  display: flex;
  width: 33.333333%;
  height: 100%;
  flex: 0 0 33.333333%;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}
.comic-page-chrome {
  position: absolute;
  z-index: 20;
  color: var(--theme-color-dark);
  /* 仅按钮本身开启命中，容器不遮挡翻页手势。 */
  pointer-events: none;
}
.comic-page-topbar {
  top: max(12px, env(safe-area-inset-top));
  right: 0;
  left: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 42px;
  padding: 0 54px;
}
.comic-page-topbar strong {
  max-width: min(72%, 680px);
  overflow: hidden;
  font-size: 14px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.comic-page-back {
  position: absolute;
  left: max(10px, env(safe-area-inset-left));
  display: inline-flex;
  width: 42px;
  height: 42px;
  align-items: center;
  justify-content: center;
  border: 0;
  border-radius: 50%;
  color: var(--theme-color-dark);
  background: transparent;
  pointer-events: auto;
}
.comic-page-back:hover {
  background: var(--theme-color-light);
}
.comic-page-bottom-meta {
  right: max(14px, env(safe-area-inset-right));
  bottom: max(14px, env(safe-area-inset-bottom));
  display: flex;
  max-width: min(60%, 360px);
  gap: 8px;
  align-items: center;
  color: var(--muted);
  font-size: 11px;
  line-height: 1.2;
}
.comic-page-bottom-meta span:first-child {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.comic-single-page img {
  display: block;
  max-width: 100%;
  max-height: 100dvh;
  object-fit: contain;
  cursor: default;
  pointer-events: none;
}
.comic-paged-image {
  width: auto;
  max-width: 100%;
  pointer-events: none;
  user-select: none;
  touch-action: none;
  will-change: transform;
}

.directory-count {
  padding: 5px 9px;
  border-radius: 999px;
  color: #b8664e;
  background: #fff0e7;
  font-size: 11px;
  font-weight: 600;
  white-space: nowrap;
}
.directory-item {
  display: flex;
  width: 100%;
  height: 68px;
  min-height: 68px;
  align-items: center;
  gap: 12px;
  padding: 9px 20px;
  border: 0;
  border-top: 1px solid #f0ebdf;
  color: #504a41;
  background: transparent;
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  transition:
    color 0.16s ease,
    background 0.16s ease;
}
.directory-item:hover {
  color: #bd6548;
  background: #fff9f1;
}
.directory-item.active {
  color: #b85e42;
  background: #fff4ea;
  box-shadow: inset 3px 0 0 #e67c55;
  font-weight: 600;
}
.directory-cover {
  width: 64px;
  height: 46px;
  flex: 0 0 auto;
  border: 1px solid #eaded1;
  border-radius: 6px;
  object-fit: cover;
}
.directory-item strong {
  min-width: 0;
  flex: 1 1 auto;
  overflow: hidden;
  font-weight: inherit;
  text-overflow: ellipsis;
  white-space: nowrap;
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
  color: #d87a56;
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
.comic-error-banner {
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
  border: 1px solid rgba(224, 176, 154, 0.7);
  border-radius: 8px;
  color: #8f4b36;
  background: rgba(255, 247, 241, 0.96);
  box-shadow: 0 8px 24px rgba(137, 76, 55, 0.12);
  font-size: 12px;
}
.comic-error-banner span {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.comic-error-banner button,
.comic-state-actions button {
  flex: 0 0 auto;
  padding: 6px 10px;
  border: 1px solid rgba(214, 143, 113, 0.56);
  border-radius: 6px;
  color: var(--theme-color-dark);
  background: #fffaf7;
  font-size: 12px;
}
.comic-error-banner button:hover,
.comic-state-actions button:hover {
  color: #fff;
  background: var(--theme-color);
}
.comic-reader-state {
  position: fixed;
  inset: 0;
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 10px;
  padding: 32px;
  color: var(--theme-color-dark);
  background: var(--background-color);
  text-align: center;
}
.comic-state-back {
  position: fixed;
  z-index: 32;
  top: max(12px, env(safe-area-inset-top));
  left: 14px;
}
.comic-reader-state strong {
  font-size: 16px;
}
.comic-reader-state > span {
  max-width: min(560px, 86vw);
  color: var(--muted);
  font-size: 12px;
  line-height: 1.6;
}
.comic-state-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
  margin-top: 6px;
}
.spin {
  animation: comic-spin 0.9s linear infinite;
}
@keyframes comic-spin {
  to {
    transform: rotate(360deg);
  }
}
@media (max-width: 760px) {
  .comic-stage {
    gap: 4px;
  }
  .comic-page-image {
    width: 100%;
  }
  .comic-single-page img {
    max-height: 100dvh;
    cursor: default;
    pointer-events: none;
  }
  .comic-single-page .comic-paged-image {
    cursor: default;
    pointer-events: none;
  }
}
.comic-vertical-nav {
  display: grid;
  width: min(100%, 760px);
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  padding: 20px 16px calc(92px + env(safe-area-inset-bottom));
}
.comic-vertical-nav button {
  display: inline-flex;
  min-height: 44px;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0 16px;
  border: 1px solid rgba(214, 143, 113, 0.56);
  border-radius: 12px;
  color: var(--theme-color-dark);
  background: #fffaf7;
  font-size: 14px;
  font-weight: 500;
  transition:
    color 150ms ease,
    border-color 150ms ease,
    background-color 150ms ease;
}
.comic-vertical-nav button:hover:not(:disabled) {
  border-color: var(--theme-color);
  color: #fff;
  background: var(--theme-color);
}
.comic-vertical-nav button:disabled {
  opacity: 0.4;
  cursor: default;
}
.comic-transition-overlay {
  position: fixed;
  z-index: 25;
  inset: 0;
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 10px;
  padding: 32px;
  color: var(--theme-color-dark);
  background: rgba(255, 250, 247, 0.88);
  backdrop-filter: blur(12px);
  text-align: center;
}
.comic-transition-overlay strong {
  font-size: 16px;
}
.comic-transition-overlay > span {
  max-width: min(560px, 86vw);
  color: var(--muted);
  font-size: 12px;
  line-height: 1.6;
}
.comic-overlay-enter-active {
  transition: opacity 250ms ease-out;
}
.comic-overlay-leave-active {
  transition: opacity 200ms ease-in;
}
.comic-overlay-enter-from,
.comic-overlay-leave-to {
  opacity: 0;
}
</style>
