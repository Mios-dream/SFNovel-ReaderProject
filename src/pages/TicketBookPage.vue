<script setup lang="ts">
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import {
  BookOpen,
  Calendar,
  Check,
  ChevronRight,
  Download,
  Headphones,
  Image as ImageIcon,
  LoaderCircle,
  Maximize2,
  RefreshCw,
  Ticket,
} from "@lucide/vue";
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  watch,
} from "vue";
import ModalShell from "../components/ModalShell.vue";
import BackButton from "../components/ui/BackButton.vue";
import { reportError, showToast } from "../composables/useToast";
import { useBackLayer } from "../desk/backLayers";
import { useAuth, useWorkspace } from "../desk";
import { APP_CACHE_KEYS } from "../utils/cache";
import { nativeErrorMessage } from "../utils/native";
import {
  formatTicketDate,
  formatTicketMonth,
  groupTicketLogs,
  matchTicketWork,
  ticketFileName,
} from "../utils/ticketAlbum";
import {
  DEFAULT_TICKET_OPTIONS,
  paintTicket,
  paintTicketBack,
  TICKET_COLORS,
  TICKET_STYLES,
  ticketSize,
  type TicketCardData,
  type TicketOptions,
  type TicketOrientation,
} from "../utils/ticketCard";
import type {
  Novel,
  NovelCoverKind,
  NovelCoverOption,
  TicketLog,
  TicketWork,
  TicketWorkResolution,
} from "../types";

const MAX_QUOTE_LENGTH = 90;
const QUOTE_SAVE_DELAY_MS = 300;
const isAndroid = /Android/i.test(navigator.userAgent);
const COVER_KIND_LABELS: Record<NovelCoverKind, string> = {
  portrait: "竖版",
  banner: "横版",
};

const auth = useAuth();
const workspace = useWorkspace();

const works = ref<TicketWork[]>([]);
const selectedKey = ref("");
const loading = ref(false);
const error = ref("");
const saving = ref(false);
const pickerOpen = ref(false);
const zoomOpen = ref(false);
const activeSide = ref<"front" | "back">("front");
const dragging = ref(false);
const cardOptions = reactive<TicketOptions>({ ...DEFAULT_TICKET_OPTIONS });
const resolutions = reactive<Record<string, TicketWorkResolution>>({});
const selectedCovers = reactive<Record<string, string>>({});
const quotes = reactive<Record<string, string>>({});
const stageViewport = ref<HTMLElement>();
const previewCanvas = ref<HTMLCanvasElement>();
const backCanvas = ref<HTMLCanvasElement>();
const zoomCanvas = ref<HTMLCanvasElement>();
const attempted = new Set<string>();
const inflight = new Map<string, Promise<TicketWorkResolution>>();
const coverImages = new Map<string, Promise<HTMLImageElement | null>>();
let loadGeneration = 0;
let previewGeneration = 0;
let backDrawFrame: number | undefined;
let quoteSaveTimer: number | undefined;
let dragPointer: number | null = null;
let dragStartX = 0;
let dragStartLeft = 0;
let dragMoved = false;
let dragResetTimer: number | undefined;
let programmaticScrollTarget: "front" | "back" | null = null;
let programmaticScrollTimer: number | undefined;

useBackLayer(
  () => pickerOpen.value,
  () => {
    pickerOpen.value = false;
  },
);

/** 安全读取 localStorage 中的普通键值对象；数组或非法 JSON 返回 undefined。 */
function readStorageMap(key: string): Record<string, unknown> | undefined {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(key) || "{}");
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
    return raw as Record<string, unknown>;
  } catch {
    return undefined;
  }
}

function restoreCardOptions() {
  const record = readStorageMap(APP_CACHE_KEYS.ticketOptions);
  if (!record) return;
  const style = TICKET_STYLES.find((item) => item.id === record.style);
  const color = TICKET_COLORS.find((item) => item.id === record.color);
  if (style) cardOptions.style = style.id;
  if (color) cardOptions.color = color.id;
  if (typeof record.showCoverTitle === "boolean") {
    cardOptions.showCoverTitle = record.showCoverTitle;
  }
}

function persistCardOptions() {
  try {
    localStorage.setItem(
      APP_CACHE_KEYS.ticketOptions,
      JSON.stringify(cardOptions),
    );
  } catch {
    // 本地偏好写入失败不影响当前会话。
  }
}

function setStyle(value: TicketOptions["style"]) {
  cardOptions.style = value;
  persistCardOptions();
}

function setColor(value: TicketOptions["color"]) {
  cardOptions.color = value;
  persistCardOptions();
}

function setShowCoverTitle(value: boolean) {
  cardOptions.showCoverTitle = value;
  persistCardOptions();
}

/** 读取上次匹配过的封面与作者，减少重复搜索。 */
function restoreResolutionCache() {
  const raw = readStorageMap(APP_CACHE_KEYS.ticketResolution);
  if (!raw) return;
  for (const [key, value] of Object.entries(raw)) {
    if (!value || typeof value !== "object" || Array.isArray(value)) continue;
    const record = value as Record<string, unknown>;
    const resolution: TicketWorkResolution = {};
    if (typeof record.cover === "string" && record.cover)
      resolution.cover = record.cover;
    if (typeof record.author === "string" && record.author)
      resolution.author = record.author;
    if (Array.isArray(record.covers)) {
      const covers: NovelCoverOption[] = [];
      for (const item of record.covers) {
        if (!item || typeof item !== "object" || Array.isArray(item)) continue;
        const entry = item as Record<string, unknown>;
        if (
          typeof entry.url === "string" &&
          entry.url &&
          (entry.kind === "portrait" || entry.kind === "banner")
        ) {
          covers.push({ url: entry.url, kind: entry.kind });
        }
      }
      if (covers.length) resolution.covers = covers;
    }
    if (resolution.cover || resolution.author) resolutions[key] = resolution;
  }
}

function restoreCoverChoices() {
  const raw = readStorageMap(APP_CACHE_KEYS.ticketCovers);
  if (!raw) return;
  for (const [key, value] of Object.entries(raw)) {
    if (typeof value === "string" && value) selectedCovers[key] = value;
  }
}

function persistCoverChoice(key: string, url: string) {
  if (!key) return;
  selectedCovers[key] = url;
  try {
    localStorage.setItem(
      APP_CACHE_KEYS.ticketCovers,
      JSON.stringify(selectedCovers),
    );
  } catch {
    // 本地偏好写入失败不影响当前会话。
  }
}

function restoreQuotes() {
  const raw = readStorageMap(APP_CACHE_KEYS.ticketQuotes);
  if (!raw) return;
  for (const [key, value] of Object.entries(raw)) {
    if (typeof value === "string" && value.trim()) {
      quotes[key] = value.slice(0, MAX_QUOTE_LENGTH);
    }
  }
}

/** 立即将当前全部背面语录写回 localStorage。 */
function flushQuoteStorage() {
  if (quoteSaveTimer !== undefined) {
    window.clearTimeout(quoteSaveTimer);
    quoteSaveTimer = undefined;
  }
  try {
    localStorage.setItem(APP_CACHE_KEYS.ticketQuotes, JSON.stringify(quotes));
  } catch {
    // 本地语录写入失败不影响当前会话。
  }
}

/** 防抖写入背面语录，避免每次击键同步序列化 localStorage。 */
function scheduleQuoteSave() {
  if (quoteSaveTimer !== undefined) window.clearTimeout(quoteSaveTimer);
  quoteSaveTimer = window.setTimeout(flushQuoteStorage, QUOTE_SAVE_DELAY_MS);
}

const activeQuote = computed({
  get: () => (selectedWork.value ? (quotes[selectedWork.value.key] ?? "") : ""),
  set: (value: string) => {
    const work = selectedWork.value;
    if (!work) return;
    const next = value.slice(0, MAX_QUOTE_LENGTH);
    if (next.trim()) quotes[work.key] = next;
    else delete quotes[work.key];
    scheduleQuoteSave();
    scheduleBackDraw();
  },
});

const saveLabel = computed(() => {
  if (saving.value) return "正在生成";
  const back = activeSide.value === "back";
  if (isAndroid) return back ? "保存背面到相册" : "保存到相册";
  return back ? "保存背面" : "保存纪念票";
});

function persistResolution(key: string, resolution: TicketWorkResolution) {
  resolutions[key] = resolution;
  try {
    const existing = readStorageMap(APP_CACHE_KEYS.ticketResolution) ?? {};
    const cache: Record<string, TicketWorkResolution> = {
      ...(existing as Record<string, TicketWorkResolution>),
      [key]: resolution,
    };
    localStorage.setItem(
      APP_CACHE_KEYS.ticketResolution,
      JSON.stringify(cache),
    );
  } catch {
    // 本地缓存写入失败不影响当前会话。
  }
}

/** 按标题搜索作品并匹配同名、同类型的封面与作者。 */
function resolveWork(work: TicketWork): Promise<TicketWorkResolution> {
  const cached = resolutions[work.key];
  if (cached && (cached.cover || cached.author)) return Promise.resolve(cached);
  if (attempted.has(work.key)) return Promise.resolve({});
  const pending = inflight.get(work.key);
  if (pending) return pending;
  const request = (async () => {
    try {
      const candidates = await invoke<Novel[]>("search_novels", {
        query: work.title,
      });
      const matched = matchTicketWork(
        work,
        Array.isArray(candidates) ? candidates : [],
      );
      if (matched && (matched.cover || matched.author)) {
        persistResolution(work.key, matched);
        attempted.delete(work.key);
        return matched;
      }
      attempted.add(work.key);
      return {};
    } catch (err) {
      attempted.add(work.key);
      console.error("[SF Novel Flow] 月票作品信息匹配失败", err);
      return {};
    } finally {
      inflight.delete(work.key);
    }
  })();
  inflight.set(work.key, request);
  return request;
}

async function resolveRemaining(generation: number) {
  for (const work of works.value) {
    if (generation !== loadGeneration) return;
    if (resolutions[work.key] || attempted.has(work.key)) continue;
    await resolveWork(work);
  }
}

/** 按 CORS 匿名模式加载封面图；加载失败时移除缓存条目，允许后续重试。 */
function loadCover(url?: string) {
  if (!url) return Promise.resolve<HTMLImageElement | null>(null);
  const cached = coverImages.get(url);
  if (cached) return cached;
  const request = new Promise<HTMLImageElement | null>((resolve) => {
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.onload = () => resolve(image);
    image.onerror = () => {
      if (coverImages.get(url) === request) coverImages.delete(url);
      resolve(null);
    };
    image.src = url;
  });
  coverImages.set(url, request);
  return request;
}

const selectedWork = computed(
  () =>
    works.value.find((work) => work.key === selectedKey.value) ??
    works.value[0],
);
const previewLabel = computed(() =>
  selectedWork.value ? `${selectedWork.value.title} 月票纪念票` : "月票纪念票",
);

function formatPickerDate(date: string) {
  return date.replace(/-/g, ".");
}

function coverOptionsFor(work: TicketWork): NovelCoverOption[] {
  const resolution = resolutions[work.key];
  if (!resolution) return [];
  const covers = resolution.covers ?? [];
  const seen = new Set<string>();
  const options: NovelCoverOption[] = [];
  for (const item of covers) {
    if (!item.url || seen.has(item.url)) continue;
    seen.add(item.url);
    options.push(item);
  }
  if (!options.length && resolution.cover) {
    options.push({ url: resolution.cover, kind: "portrait" });
  }
  return options;
}

const selectedCoverOptions = computed(() =>
  selectedWork.value ? coverOptionsFor(selectedWork.value) : [],
);

const activeCoverUrl = computed<string | undefined>(() => {
  const work = selectedWork.value;
  if (!work) return undefined;
  const options = coverOptionsFor(work);
  const chosen = selectedCovers[work.key];
  if (chosen && options.some((item) => item.url === chosen)) return chosen;
  return (
    options.find((item) => item.kind === "portrait")?.url ??
    options[0]?.url ??
    resolutions[work.key]?.cover
  );
});

const activeCoverOption = computed(() =>
  selectedCoverOptions.value.find((item) => item.url === activeCoverUrl.value),
);

/** 竖版封面使用竖版票面，横版封面使用横版票面。 */
const previewOrientation = computed<TicketOrientation>(() =>
  activeCoverOption.value?.kind === "banner" ? "landscape" : "portrait",
);

function coverKindLabel(kind: NovelCoverKind) {
  return COVER_KIND_LABELS[kind];
}

function setCover(url: string) {
  const work = selectedWork.value;
  if (!work) return;
  persistCoverChoice(work.key, url);
}

/** 按指定作品构造票面绘制数据，直接按 `work.key` 读取对应语录，避免跨作品串用。 */
function buildCardData(work: TicketWork): TicketCardData {
  return {
    title: work.title,
    author: resolutions[work.key]?.author,
    mediaType: work.mediaType,
    voterName: auth.accountProfile.value?.nickName?.trim() || "SF 用户",
    totalTickets: work.totalTickets,
    firstDateLabel: formatTicketDate(work.firstDate),
    numberLabel: `No.${String(work.number).padStart(6, "0")}`,
    quote: (quotes[work.key] ?? "").trim() || undefined,
  };
}

/** 将已绘制好的正/反面画布直接位图拷贝到放大弹窗画布，避免重复全量绘制。 */
function syncZoomCanvas() {
  const zoom = zoomCanvas.value;
  const source =
    activeSide.value === "back" ? backCanvas.value : previewCanvas.value;
  if (!zoom || !source || !source.width || !source.height) return;
  zoom.width = source.width;
  zoom.height = source.height;
  const context = zoom.getContext("2d");
  if (!context) return;
  context.clearRect(0, 0, zoom.width, zoom.height);
  context.drawImage(source, 0, 0);
}

/** 仅重绘背面画布（以及已打开的背面放大画布），用于语录编辑的高频更新。 */
async function drawBackOnly() {
  const work = selectedWork.value;
  const back = backCanvas.value;
  if (!work || !back) return;
  const generation = previewGeneration;
  const cover = await loadCover(activeCoverUrl.value);
  if (generation !== previewGeneration || backCanvas.value !== back) return;
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  const orientation = previewOrientation.value;
  const size = ticketSize(cardOptions, cover, orientation);
  back.width = size.width * ratio;
  back.height = size.height * ratio;
  const context = back.getContext("2d");
  if (!context) return;
  context.setTransform(ratio, 0, 0, ratio, 0, 0);
  paintTicketBack(context, buildCardData(work), cover, cardOptions, orientation);
  if (zoomOpen.value && activeSide.value === "back") syncZoomCanvas();
}

/** 使用 rAF 合并连续语录输入，每帧最多重绘一次背面。 */
function scheduleBackDraw() {
  if (backDrawFrame !== undefined) return;
  backDrawFrame = window.requestAnimationFrame(() => {
    backDrawFrame = undefined;
    void drawBackOnly();
  });
}

async function drawPreview() {
  const work = selectedWork.value;
  const front = previewCanvas.value;
  const back = backCanvas.value;
  if (!work || !front || !back) return;
  const generation = ++previewGeneration;
  await resolveWork(work);
  const cover = await loadCover(activeCoverUrl.value);
  if (
    generation !== previewGeneration ||
    previewCanvas.value !== front ||
    backCanvas.value !== back
  ) {
    return;
  }
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  const orientation = previewOrientation.value;
  const size = ticketSize(cardOptions, cover, orientation);
  const data = buildCardData(work);
  for (const target of [
    { canvas: front, back: false },
    { canvas: back, back: true },
  ]) {
    const canvas = target.canvas;
    canvas.width = size.width * ratio;
    canvas.height = size.height * ratio;
    const context = canvas.getContext("2d");
    if (!context) continue;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    if (target.back) {
      paintTicketBack(context, data, cover, cardOptions, orientation);
    } else {
      paintTicket(context, data, cover, cardOptions, orientation);
    }
  }
  if (zoomOpen.value) syncZoomCanvas();
}

async function loadLogs() {
  const generation = ++loadGeneration;
  loading.value = true;
  error.value = "";
  attempted.clear();
  coverImages.clear();
  try {
    const list = await invoke<TicketLog[]>("get_ticket_logs");
    if (generation !== loadGeneration) return;
    works.value = groupTicketLogs(Array.isArray(list) ? list : []);
    if (!works.value.some((work) => work.key === selectedKey.value)) {
      selectedKey.value = works.value[0]?.key ?? "";
    }
    void resolveRemaining(generation);
  } catch (err) {
    if (generation !== loadGeneration) return;
    const message = nativeErrorMessage(err, "读取月票记录失败");
    if (works.value.length) showToast(message, "error");
    else error.value = message;
  } finally {
    if (generation === loadGeneration) loading.value = false;
  }
}

function clearProgrammaticScroll() {
  programmaticScrollTarget = null;
  if (programmaticScrollTimer !== undefined) {
    window.clearTimeout(programmaticScrollTimer);
    programmaticScrollTimer = undefined;
  }
}

function selectWork(work: TicketWork) {
  clearProgrammaticScroll();
  selectedKey.value = work.key;
  activeSide.value = "front";
  stageViewport.value?.scrollTo({ left: 0 });
  void resolveWork(work);
}

function scrollToSide(side: "front" | "back") {
  const viewport = stageViewport.value;
  activeSide.value = side;
  if (!viewport) return;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  clearProgrammaticScroll();
  if (!reduced) {
    programmaticScrollTarget = side;
    programmaticScrollTimer = window.setTimeout(clearProgrammaticScroll, 450);
  }
  viewport.scrollTo({
    left: side === "back" ? viewport.clientWidth : 0,
    behavior: reduced ? "auto" : "smooth",
  });
}

function onStageScroll() {
  const viewport = stageViewport.value;
  if (!viewport || dragging.value) return;
  const width = viewport.clientWidth || 1;
  if (programmaticScrollTarget !== null) {
    const arrived =
      programmaticScrollTarget === "front"
        ? viewport.scrollLeft <= 2
        : Math.abs(viewport.scrollLeft - width) <= 2;
    if (arrived) clearProgrammaticScroll();
    return;
  }
  activeSide.value = viewport.scrollLeft > width / 2 ? "back" : "front";
}

function onStageClick(event: MouseEvent) {
  if (dragMoved) {
    dragMoved = false;
    return;
  }
  if (!window.matchMedia("(max-width: 860px)").matches) return;
  if ((event.target as HTMLElement).closest(".side-indicator")) return;
  if (!previewCanvas.value) return;
  zoomOpen.value = true;
}

function onStagePointerDown(event: PointerEvent) {
  if (event.pointerType !== "mouse" || event.button !== 0) return;
  if ((event.target as HTMLElement).closest(".side-indicator")) return;
  clearProgrammaticScroll();
  if (dragResetTimer !== undefined) {
    window.clearTimeout(dragResetTimer);
    dragResetTimer = undefined;
  }
  const viewport = event.currentTarget as HTMLElement;
  dragging.value = true;
  dragMoved = false;
  dragPointer = event.pointerId;
  dragStartX = event.clientX;
  dragStartLeft = viewport.scrollLeft;
  viewport.style.scrollSnapType = "none";
  viewport.setPointerCapture(event.pointerId);
}

function onStagePointerMove(event: PointerEvent) {
  if (!dragging.value || event.pointerId !== dragPointer) return;
  if (Math.abs(event.clientX - dragStartX) > 4) dragMoved = true;
  const viewport = event.currentTarget as HTMLElement;
  viewport.scrollLeft = dragStartLeft - (event.clientX - dragStartX);
}

function onStagePointerEnd(event: PointerEvent) {
  if (!dragging.value || event.pointerId !== dragPointer) return;
  const viewport = event.currentTarget as HTMLElement;
  dragging.value = false;
  dragPointer = null;
  viewport.style.scrollSnapType = "";
  if (viewport.hasPointerCapture(event.pointerId)) {
    viewport.releasePointerCapture(event.pointerId);
  }
  if (dragMoved) {
    if (dragResetTimer !== undefined) window.clearTimeout(dragResetTimer);
    dragResetTimer = window.setTimeout(() => {
      dragMoved = false;
      dragResetTimer = undefined;
    }, 0);
  }
  const width = viewport.clientWidth || 1;
  scrollToSide(viewport.scrollLeft > width / 2 ? "back" : "front");
}

function chooseWork(work: TicketWork) {
  selectWork(work);
  pickerOpen.value = false;
}

function canvasToBlob(canvas: HTMLCanvasElement) {
  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob((blob) => {
      if (blob) resolve(blob);
      else reject(new Error("纪念票生成失败"));
    }, "image/png");
  });
}

function blobToBase64(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const index = result.indexOf(",");
      if (index >= 0) resolve(result.slice(index + 1));
      else reject(new Error("纪念票编码失败"));
    };
    reader.onerror = () => reject(reader.error ?? new Error("纪念票读取失败"));
    reader.readAsDataURL(blob);
  });
}

/**
 * 导出当前纪念票为 2 倍分辨率 PNG。
 *
 * 异步开始前完整快照作品、正反面、样式、方向、封面与票面数据，防止导出期间切换
 * 作品拼出跨作品混血图片；结束时在 `finally` 清零临时画布尺寸以释放显存。
 */
async function saveTicket() {
  const work = selectedWork.value;
  if (!work || saving.value) return;
  const snapshot = {
    work: { ...work },
    side: activeSide.value,
    options: { ...cardOptions },
    orientation: previewOrientation.value,
    coverUrl: activeCoverUrl.value,
    data: buildCardData(work),
  };
  saving.value = true;
  let exportCanvas: HTMLCanvasElement | undefined;
  try {
    const resolution = await resolveWork(snapshot.work);
    const coverUrl = snapshot.coverUrl ?? resolution.cover;
    const data: TicketCardData = {
      ...snapshot.data,
      author: snapshot.data.author ?? resolution.author,
    };
    const cover = await loadCover(coverUrl);
    exportCanvas = document.createElement("canvas");
    const size = ticketSize(snapshot.options, cover, snapshot.orientation);
    const scale = 2;
    exportCanvas.width = size.width * scale;
    exportCanvas.height = size.height * scale;
    const context = exportCanvas.getContext("2d");
    if (!context) throw new Error("当前设备无法生成纪念票");
    context.scale(scale, scale);
    if (snapshot.side === "front") {
      paintTicket(context, data, cover, snapshot.options, snapshot.orientation);
    } else {
      paintTicketBack(
        context,
        data,
        cover,
        snapshot.options,
        snapshot.orientation,
      );
    }
    const dataUrl = await blobToBase64(await canvasToBlob(exportCanvas));
    const fileName = ticketFileName(snapshot.work, snapshot.side === "back");
    if (isAndroid) {
      await invoke("save_ticket_to_gallery", { fileName, data: dataUrl });
      showToast("已保存到相册", "success");
      return;
    }
    const target = await save({
      title: snapshot.side === "back" ? "保存纪念票背面" : "保存纪念票",
      defaultPath: fileName,
      filters: [{ name: "PNG 图片", extensions: ["png"] }],
    });
    if (!target) return;
    const path = target.toLowerCase().endsWith(".png")
      ? target
      : `${target}.png`;
    await invoke("write_ticket_image", { path, data: dataUrl });
    showToast(
      snapshot.side === "back" ? "纪念票背面已保存" : "纪念票已保存",
      "success",
    );
  } catch (err) {
    reportError(err, "保存纪念票失败");
  } finally {
    if (exportCanvas) {
      exportCanvas.width = 0;
      exportCanvas.height = 0;
    }
    saving.value = false;
  }
}

onMounted(() => {
  restoreCardOptions();
  restoreResolutionCache();
  restoreCoverChoices();
  restoreQuotes();
  if (!auth.accountProfile.value) void auth.loadAccountProfile();
  void loadLogs();
});

onBeforeUnmount(() => {
  loadGeneration += 1;
  previewGeneration += 1;
  if (backDrawFrame !== undefined) {
    window.cancelAnimationFrame(backDrawFrame);
    backDrawFrame = undefined;
  }
  if (quoteSaveTimer !== undefined) flushQuoteStorage();
  if (dragResetTimer !== undefined) {
    window.clearTimeout(dragResetTimer);
    dragResetTimer = undefined;
  }
  clearProgrammaticScroll();
  coverImages.clear();
});

watch(
  [
    selectedWork,
    previewCanvas,
    backCanvas,
    () => auth.accountProfile.value?.nickName,
    () => activeCoverUrl.value,
    () =>
      selectedWork.value
        ? resolutions[selectedWork.value.key]?.author
        : undefined,
    () => previewOrientation.value,
    () => cardOptions.style,
    () => cardOptions.color,
    () => cardOptions.showCoverTitle,
  ],
  () => {
    void drawPreview();
  },
  { flush: "post" },
);

watch(
  zoomOpen,
  async (open) => {
    if (!open) return;
    await nextTick();
    syncZoomCanvas();
  },
  { flush: "post" },
);
</script>

<template>
  <main class="ticket-page">
    <header class="ticket-topbar">
      <div class="topbar-inner">
        <BackButton iconOnly title="返回" @click="workspace.back()" />
        <div class="topbar-title">
          <h1>月票纪念册</h1>
        </div>
        <button
          class="refresh-button"
          title="刷新记录"
          :disabled="loading"
          @click="loadLogs"
        >
          <RefreshCw :class="{ spin: loading }" :size="17" />
        </button>
      </div>
    </header>

    <div v-if="loading && !works.length" class="ticket-state">
      <LoaderCircle class="spin" :size="24" /><span>正在读取月票记录</span>
    </div>
    <div v-else-if="error && !works.length" class="ticket-state error">
      <div class="state-icon"><Ticket :size="24" /></div>
      <strong>读取失败</strong>
      <span>{{ error }}</span>
      <button @click="loadLogs">重试</button>
    </div>
    <div v-else-if="!works.length" class="ticket-state">
      <div class="state-icon"><Ticket :size="24" /></div>
      <strong>还没有投递过月票</strong>
    </div>
    <div v-else class="ticket-layout">
      <aside class="album-panel" aria-label="投递过的作品">
        <div class="album-list">
          <button
            v-for="work in works"
            :key="work.key"
            class="album-item"
            :class="{ active: work.key === selectedWork?.key }"
            @click="selectWork(work)"
          >
            <span class="album-cover">
              <img
                v-if="resolutions[work.key]?.cover"
                :src="resolutions[work.key]?.cover"
                alt=""
                crossorigin="anonymous"
                loading="lazy"
              />
              <BookOpen v-else-if="work.mediaType === 'novel'" :size="18" />
              <Headphones v-else-if="work.mediaType === 'audio'" :size="18" />
              <ImageIcon v-else :size="18" />
            </span>
            <span class="album-copy">
              <strong>{{ work.title }}</strong>
              <span class="album-meta">
                <span>{{ work.totalTickets }} 张</span>
                <span>{{ formatTicketMonth(work.lastDate.slice(0, 7)) }}</span>
              </span>
            </span>
            <ChevronRight :size="15" />
          </button>
        </div>
      </aside>

      <section class="preview-panel" aria-label="纪念票预览">
        <button
          v-if="selectedWork"
          type="button"
          class="mobile-work-bar"
          aria-label="选择作品"
          @click="pickerOpen = true"
        >
          <span class="bar-cover">
            <img
              v-if="resolutions[selectedWork.key]?.cover"
              :src="resolutions[selectedWork.key]?.cover"
              alt=""
              crossorigin="anonymous"
            />
            <BookOpen
              v-else-if="selectedWork.mediaType === 'novel'"
              :size="18"
            />
            <Headphones
              v-else-if="selectedWork.mediaType === 'audio'"
              :size="18"
            />
            <ImageIcon v-else :size="18" />
          </span>
          <span class="bar-copy">
            <strong>{{ selectedWork.title }}</strong>
            <span class="bar-meta">
              <span class="bar-tickets"
                >{{ selectedWork.totalTickets }} 张月票</span
              >
              <span class="bar-date">{{
                formatPickerDate(selectedWork.firstDate)
              }}</span>
            </span>
          </span>
          <span class="bar-action">切换<ChevronRight :size="15" /></span>
        </button>

        <div class="ticket-stage">
          <div
            ref="stageViewport"
            class="ticket-viewport"
            :class="{ dragging }"
            @click="onStageClick"
            @scroll.passive="onStageScroll"
            @pointerdown="onStagePointerDown"
            @pointermove="onStagePointerMove"
            @pointerup="onStagePointerEnd"
            @pointercancel="onStagePointerEnd"
            @lostpointercapture="onStagePointerEnd"
          >
            <div class="ticket-track">
              <div class="ticket-slide">
                <canvas
                  ref="previewCanvas"
                  class="ticket-canvas"
                  :class="{ landscape: previewOrientation === 'landscape' }"
                  role="img"
                  :aria-label="`${previewLabel} 正面`"
                ></canvas>
              </div>
              <div class="ticket-slide">
                <canvas
                  ref="backCanvas"
                  class="ticket-canvas"
                  :class="{ landscape: previewOrientation === 'landscape' }"
                  role="img"
                  :aria-label="`${previewLabel} 背面`"
                ></canvas>
              </div>
            </div>
          </div>
          <span class="stage-zoom-hint" aria-hidden="true">
            <Maximize2 :size="15" />
          </span>
          <div class="side-indicator" aria-label="切换正反面">
            <button
              type="button"
              :class="{ active: activeSide === 'front' }"
              aria-label="正面"
              :aria-current="activeSide === 'front' ? 'true' : undefined"
              @click="scrollToSide('front')"
            ></button>
            <button
              type="button"
              :class="{ active: activeSide === 'back' }"
              aria-label="背面"
              :aria-current="activeSide === 'back' ? 'true' : undefined"
              @click="scrollToSide('back')"
            ></button>
          </div>
        </div>

        <div class="control-panel">
          <div
            v-if="selectedCoverOptions.length > 1"
            class="control-row covers"
          >
            <span class="control-label">封面</span>
            <div class="cover-options" role="radiogroup" aria-label="封面">
              <button
                v-for="option in selectedCoverOptions"
                :key="option.url"
                type="button"
                role="radio"
                :aria-checked="activeCoverUrl === option.url"
                :aria-label="`${coverKindLabel(option.kind)}封面`"
                :class="{ active: activeCoverUrl === option.url }"
                @click="setCover(option.url)"
              >
                <span class="cover-thumb">
                  <img
                    :src="option.url"
                    alt=""
                    crossorigin="anonymous"
                    loading="lazy"
                  />
                </span>
                <span>{{ coverKindLabel(option.kind) }}</span>
              </button>
            </div>
          </div>
          <div class="control-row">
            <span class="control-label">书名</span>
            <button
              type="button"
              class="title-switch"
              :class="{ active: cardOptions.showCoverTitle }"
              role="switch"
              aria-label="封面显示书名与作者"
              :aria-checked="cardOptions.showCoverTitle"
              @click="setShowCoverTitle(!cardOptions.showCoverTitle)"
            >
              <span />
            </button>
          </div>
          <div class="control-row">
            <span class="control-label">样式</span>
            <div class="segmented" role="radiogroup" aria-label="卡片样式">
              <button
                v-for="item in TICKET_STYLES"
                :key="item.id"
                type="button"
                role="radio"
                :aria-checked="cardOptions.style === item.id"
                :class="{ active: cardOptions.style === item.id }"
                @click="setStyle(item.id)"
              >
                {{ item.label }}
              </button>
            </div>
          </div>
          <div class="control-row colors">
            <span class="control-label">背景</span>
            <div class="swatches" role="radiogroup" aria-label="背景颜色">
              <button
                v-for="color in TICKET_COLORS"
                :key="color.id"
                type="button"
                role="radio"
                :aria-checked="cardOptions.color === color.id"
                :aria-label="color.label"
                :title="color.label"
                :style="{ background: color.swatch }"
                :class="{
                  active: cardOptions.color === color.id,
                  light: color.darkCheck,
                }"
                @click="setColor(color.id)"
              >
                <Check v-if="cardOptions.color === color.id" :size="13" />
              </button>
            </div>
          </div>
          <div class="control-row">
            <span class="control-label">语录</span>
            <textarea
              v-model="activeQuote"
              class="quote-input"
              rows="2"
              :maxlength="MAX_QUOTE_LENGTH"
              placeholder="写一句留在背面"
              aria-label="背面语录"
              spellcheck="false"
            ></textarea>
          </div>
        </div>

        <button
          class="save-button"
          :disabled="saving || !selectedWork"
          @click="saveTicket"
        >
          <LoaderCircle v-if="saving" class="spin" :size="18" />
          <Download v-else :size="18" />
          <span>{{ saveLabel }}</span>
        </button>
      </section>
    </div>

    <Transition name="picker">
      <section v-if="pickerOpen" class="picker-page" aria-label="选择作品">
        <header class="picker-topbar">
          <div class="picker-topbar-inner">
            <BackButton iconOnly title="返回" @click="pickerOpen = false" />
            <div class="picker-title">
              <h1>选择作品</h1>
              <span class="picker-count">{{ works.length }} 部</span>
            </div>
          </div>
        </header>
        <div class="picker-list">
          <button
            v-for="work in works"
            :key="work.key"
            type="button"
            class="work-card"
            :class="{ active: work.key === selectedWork?.key }"
            :aria-pressed="work.key === selectedWork?.key"
            @click="chooseWork(work)"
          >
            <span class="work-card-main">
              <span class="work-card-cover">
                <img
                  v-if="resolutions[work.key]?.cover"
                  :src="resolutions[work.key]?.cover"
                  alt=""
                  crossorigin="anonymous"
                  loading="lazy"
                />
                <BookOpen v-else-if="work.mediaType === 'novel'" :size="22" />
                <Headphones
                  v-else-if="work.mediaType === 'audio'"
                  :size="22"
                />
                <ImageIcon v-else :size="22" />
              </span>
              <span class="work-card-copy">
                <strong class="work-card-title">{{ work.title }}</strong>
                <span class="work-card-date">
                  <Calendar :size="12" aria-hidden="true" />
                  <time :datetime="work.firstDate">{{
                    formatPickerDate(work.firstDate)
                  }}</time>
                </span>
              </span>
            </span>
            <span
              class="work-card-stub"
              :aria-label="`共投 ${work.totalTickets} 张月票`"
            >
              <span
                v-if="work.key === selectedWork?.key"
                class="work-card-check"
                aria-hidden="true"
              >
                <Check :size="11" />
              </span>
              <strong class="work-card-tickets">{{ work.totalTickets }}</strong>
              <span class="work-card-unit">
                <Ticket :size="12" aria-hidden="true" />
                <span>张</span>
              </span>
            </span>
          </button>
        </div>
      </section>
    </Transition>

    <ModalShell :open="zoomOpen" align="center" @close="zoomOpen = false">
      <div class="zoom-panel">
        <canvas
          ref="zoomCanvas"
          class="zoom-canvas"
          :class="{ landscape: previewOrientation === 'landscape' }"
          role="img"
          :aria-label="`${previewLabel} ${activeSide === 'front' ? '正面' : '背面'}`"
        ></canvas>
      </div>
    </ModalShell>
  </main>
</template>

<style scoped>
.ticket-page {
  display: flex;
  height: 100dvh;
  flex-direction: column;
  overflow: hidden;
  color: var(--gray-12);
  background: var(--background-color);
}
.ticket-topbar {
  position: relative;
  z-index: 4;
  flex: none;
  border-bottom: 1px solid var(--gray-5);
  background: rgba(var(--glass-tint), 0.88);
  backdrop-filter: blur(18px);
}
.topbar-inner {
  display: flex;
  width: min(1180px, calc(100% - 56px));
  min-height: 66px;
  align-items: center;
  gap: 14px;
  margin: 0 auto;
}
.topbar-title {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: baseline;
  gap: 14px;
}
.topbar-title h1 {
  margin: 0;
  color: var(--gray-12);
  font:
    20px KaTongFont,
    "Microsoft YaHei",
    sans-serif;
  white-space: nowrap;
}
.refresh-button {
  display: grid;
  width: 36px;
  height: 36px;
  flex: none;
  border: 1px solid var(--gray-5);
  border-radius: 12px;
  color: var(--gray-11);
  background: none;
  place-items: center;
  transition:
    border-color 160ms ease,
    background-color 160ms ease,
    color 160ms ease;
}
.refresh-button:hover:not(:disabled) {
  border-color: var(--brand-6);
  color: var(--brand-11);
  background: var(--brand-2);
}
.refresh-button:disabled {
  opacity: 0.5;
}
.ticket-state {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: var(--gray-11);
  font-size: 12px;
}
.ticket-state strong {
  color: var(--gray-12);
  font-size: 14px;
  font-weight: 600;
}
.ticket-state > span {
  max-width: 320px;
  text-align: center;
  line-height: 1.5;
}
.state-icon {
  display: grid;
  width: 52px;
  height: 52px;
  margin-bottom: 2px;
  border: 1px solid var(--gray-5);
  border-radius: 18px;
  color: var(--brand-10);
  background: var(--gray-2);
  box-shadow: 0 8px 20px rgba(var(--glass-ink), 0.08);
  place-items: center;
}
.ticket-state.error {
  color: var(--danger-11);
}
.ticket-state button {
  min-height: 34px;
  margin-top: 2px;
  padding: 0 16px;
  border: 1px solid var(--gray-6);
  border-radius: 10px;
  color: var(--gray-11);
  background: var(--gray-1);
  font: inherit;
  font-size: 12px;
  font-weight: 600;
}
.ticket-state button:hover {
  border-color: var(--brand-7);
  color: var(--brand-11);
  background: var(--brand-2);
}
.ticket-layout {
  display: grid;
  width: min(1180px, calc(100% - 56px));
  flex: 1;
  min-height: 0;
  grid-template-columns: 300px minmax(0, 1fr);
  gap: 22px;
  margin: 0 auto;
  padding: 22px 0 24px;
}
.album-panel {
  min-height: 0;
  overflow: hidden;
  border: 1px solid var(--glass-border);
  border-radius: 22px;
  background: rgba(var(--glass-tint), 0.72);
  box-shadow: 0 14px 38px rgba(var(--glass-ink), 0.08);
  backdrop-filter: blur(18px);
}
.album-list {
  height: 100%;
  padding: 10px;
  overflow-y: auto;
  scrollbar-width: thin;
}
.album-item {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  padding: 9px 10px;
  border: 1px solid transparent;
  border-radius: 12px;
  color: inherit;
  background: transparent;
  text-align: left;
  transition:
    background 150ms ease,
    border-color 150ms ease,
    box-shadow 160ms ease;
}
.album-item + .album-item {
  margin-top: 2px;
}
.album-item:hover {
  background: var(--gray-3);
}
.album-item.active {
  border-color: var(--brand-6);
  background: var(--brand-2);
  box-shadow: 0 5px 14px -8px rgba(var(--glass-ink), 0.35);
}
.album-cover {
  display: grid;
  flex: 0 0 auto;
  width: 40px;
  height: 54px;
  overflow: hidden;
  border-radius: 8px;
  color: var(--gray-11);
  background: linear-gradient(160deg, var(--gray-3), var(--gray-5));
  place-items: center;
}
.album-cover img {
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.album-copy {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  gap: 3px;
}
.album-copy strong {
  display: -webkit-box;
  overflow: hidden;
  color: var(--gray-12);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.35;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.album-meta {
  display: flex;
  gap: 8px;
  color: var(--gray-11);
  font-size: 12px;
}
.album-item > svg:last-child {
  flex: none;
  color: var(--gray-6);
}
.album-item.active > svg:last-child {
  color: var(--brand-10);
}
.preview-panel {
  display: flex;
  min-width: 0;
  min-height: 0;
  flex-direction: column;
  gap: 14px;
}
.mobile-work-bar {
  display: none;
}
.ticket-stage {
  position: relative;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  border-radius: 22px;
  background: radial-gradient(circle at 50% 34%, #2f2a47 0%, #191625 70%);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.07),
    0 16px 34px -18px rgba(31, 20, 40, 0.55);
}
.ticket-viewport {
  height: 100%;
  overflow-x: auto;
  overflow-y: hidden;
  overscroll-behavior-x: contain;
  scroll-snap-type: x mandatory;
  scrollbar-width: none;
  cursor: grab;
  user-select: none;
  -webkit-user-select: none;
}
.ticket-viewport::-webkit-scrollbar {
  display: none;
}
.ticket-viewport.dragging {
  cursor: grabbing;
}
.ticket-track {
  display: flex;
  height: 100%;
}
.ticket-slide {
  display: flex;
  height: 100%;
  flex: 0 0 100%;
  align-items: center;
  justify-content: center;
  padding: 20px 20px 34px;
  box-sizing: border-box;
  scroll-snap-align: center;
}
.ticket-canvas {
  display: block;
  width: auto;
  height: auto;
  max-width: 100%;
  max-height: 100%;
  filter: drop-shadow(0 18px 26px rgba(0, 0, 0, 0.36));
}
.stage-zoom-hint {
  display: none;
}
.side-indicator {
  position: absolute;
  bottom: 9px;
  left: 50%;
  display: flex;
  gap: 2px;
  transform: translateX(-50%);
}
.side-indicator button {
  position: relative;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  background: transparent;
  cursor: pointer;
}
.side-indicator button::after {
  position: absolute;
  inset: 8px;
  border-radius: 50%;
  background: rgba(255, 255, 255, 0.28);
  content: "";
  transition:
    background-color 160ms ease,
    transform 160ms ease;
}
.side-indicator button:hover::after {
  background: rgba(255, 255, 255, 0.55);
}
.side-indicator button.active::after {
  background: #fff;
  transform: scale(1.16);
}
.side-indicator button:focus-visible {
  border-radius: 50%;
  outline: 2px solid #fff;
  outline-offset: 0;
}
.control-panel {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: 10px;
  padding: 13px 16px;
  border: 1px solid var(--glass-border);
  border-radius: 18px;
  background: rgba(var(--glass-tint), 0.76);
  box-shadow: 0 10px 26px rgba(var(--glass-ink), 0.06);
  backdrop-filter: blur(16px);
}
.control-row {
  display: flex;
  min-width: 0;
  align-items: flex-start;
  gap: 12px;
}
.control-label {
  flex: none;
  width: 30px;
  padding-top: 8px;
  color: var(--gray-11);
  font-size: 12px;
  line-height: 1.2;
}
.title-switch {
  display: inline-flex;
  width: 44px;
  height: 26px;
  flex: none;
  align-items: center;
  margin-top: 4px;
  padding: 3px;
  border: 0;
  border-radius: 999px;
  background: var(--gray-6);
  transition: background-color 150ms ease;
}
.title-switch span {
  display: block;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: var(--gray-1);
  box-shadow: 0 2px 5px rgba(var(--glass-ink), 0.2);
  transition: transform 160ms ease;
}
.title-switch.active {
  background: var(--brand-9);
}
.title-switch.active span {
  transform: translateX(18px);
}
.segmented {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 3px;
  border: 1px solid var(--gray-5);
  border-radius: 11px;
  background: var(--gray-3);
}
.segmented button {
  min-height: 28px;
  padding: 0 12px;
  border: 0;
  border-radius: 8px;
  color: var(--gray-11);
  background: transparent;
  font: inherit;
  font-size: 12px;
  font-weight: 500;
  transition:
    background-color 150ms ease,
    color 150ms ease,
    box-shadow 150ms ease;
}
.segmented button:hover {
  color: var(--gray-12);
}
.segmented button.active {
  color: var(--gray-12);
  background: var(--gray-1);
  box-shadow: 0 1px 3px rgba(var(--glass-ink), 0.16);
}
.swatches {
  display: grid;
  grid-template-columns: repeat(6, 28px);
  gap: 8px;
}
.swatches button {
  display: grid;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  border-radius: 50%;
  color: #fff;
  box-shadow:
    inset 0 0 0 1px rgba(var(--glass-ink), 0.14),
    0 1px 3px rgba(var(--glass-ink), 0.16);
  place-items: center;
  transition:
    transform 150ms ease,
    box-shadow 150ms ease;
}
.swatches button.light {
  color: #2f2722;
}
.swatches button:hover {
  transform: translateY(-1px);
}
.swatches button.active {
  box-shadow:
    0 0 0 2px var(--gray-1),
    0 0 0 4px var(--brand-10);
}
.quote-input {
  flex: 1;
  min-width: 0;
  min-height: 42px;
  padding: 8px 10px;
  border: 1px solid var(--gray-5);
  border-radius: 10px;
  outline: none;
  color: var(--gray-12);
  background: var(--gray-1);
  font: inherit;
  font-size: 14px;
  line-height: 1.45;
  resize: none;
  transition:
    border-color 150ms ease,
    background-color 150ms ease;
}
.quote-input::placeholder {
  color: var(--gray-11);
  opacity: 0.72;
}
.quote-input:focus {
  border-color: var(--brand-9);
  background: var(--gray-1);
}
.cover-options {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.cover-options button {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  min-width: 54px;
  padding: 5px 7px 6px;
  border: 1px solid transparent;
  border-radius: 12px;
  color: var(--gray-11);
  background: transparent;
  font: inherit;
  font-size: 12px;
  line-height: 1.2;
  transition:
    border-color 160ms ease,
    background-color 160ms ease,
    color 160ms ease;
}
.cover-options button:hover {
  color: var(--gray-12);
  background: var(--gray-3);
}
.cover-options button.active {
  border-color: var(--brand-6);
  color: var(--gray-12);
  background: var(--brand-2);
  box-shadow: 0 4px 10px -7px rgba(var(--glass-ink), 0.4);
}
.cover-thumb {
  display: grid;
  width: 44px;
  height: 44px;
  overflow: hidden;
  border-radius: 8px;
  background: linear-gradient(160deg, var(--gray-3), var(--gray-5));
  box-shadow: inset 0 0 0 1px rgba(var(--glass-ink), 0.08);
  place-items: center;
}
.cover-thumb img {
  display: block;
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
}
.save-button {
  display: inline-flex;
  flex: none;
  align-self: center;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-width: 210px;
  min-height: 44px;
  padding: 0 22px;
  border: 0;
  border-radius: 14px;
  color: var(--on-brand);
  background: var(--brand-9);
  font: inherit;
  font-size: 14px;
  font-weight: 600;
  box-shadow: 0 12px 22px -12px color-mix(in srgb, var(--brand-10) 85%, transparent);
  transition:
    transform 160ms ease,
    background-color 160ms ease;
}
.save-button:hover:not(:disabled) {
  background: var(--brand-10);
  transform: translateY(-1px);
}
.save-button:active:not(:disabled) {
  transform: translateY(0);
}
.save-button:disabled {
  cursor: default;
  opacity: 0.68;
}
.refresh-button:focus-visible,
.album-item:focus-visible,
.title-switch:focus-visible,
.segmented button:focus-visible,
.swatches button:focus-visible,
.cover-options button:focus-visible,
.mobile-work-bar:focus-visible,
.save-button:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.picker-page {
  position: fixed;
  inset: 0;
  z-index: 80;
  display: flex;
  flex-direction: column;
  color: var(--gray-12);
  background: var(--background-color);
}
.picker-topbar {
  flex: none;
  border-bottom: 1px solid var(--gray-5);
  background: rgba(var(--glass-tint), 0.88);
  backdrop-filter: blur(18px);
}
.picker-topbar-inner {
  display: flex;
  width: min(640px, 100%);
  min-height: 59px;
  align-items: center;
  gap: 10px;
  margin: 0 auto;
  padding: calc(5px + env(safe-area-inset-top)) 14px 9px;
  box-sizing: border-box;
}
.picker-title {
  display: flex;
  min-width: 0;
  flex: 1;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
}
.picker-title h1 {
  margin: 0;
  color: var(--gray-12);
  font:
    20px KaTongFont,
    "Microsoft YaHei",
    sans-serif;
  white-space: nowrap;
}
.picker-count {
  color: var(--gray-11);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.picker-list {
  display: flex;
  width: min(640px, 100%);
  flex: 1;
  min-height: 0;
  flex-direction: column;
  gap: 12px;
  margin: 0 auto;
  padding: 14px 14px calc(30px + env(safe-area-inset-bottom));
  overflow-y: auto;
  overscroll-behavior: contain;
  box-sizing: border-box;
}
.work-card {
  position: relative;
  display: flex;
  width: 100%;
  min-width: 0;
  flex: none;
  align-items: stretch;
  padding: 0;
  border: 1px solid var(--gray-5);
  border-radius: 18px;
  color: inherit;
  background: var(--gray-2);
  box-shadow: 0 10px 22px -14px rgba(var(--glass-ink), 0.22);
  text-align: left;
  transition:
    transform var(--duration-fast) var(--ease-out),
    border-color var(--duration-fast) var(--ease-out),
    box-shadow var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out);
}
.work-card:hover {
  transform: translateY(-1px);
  border-color: var(--brand-6);
  box-shadow: 0 14px 26px -14px rgba(var(--glass-ink), 0.28);
}
.work-card:active {
  transform: scale(0.985);
}
.work-card:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.work-card.active {
  border-color: var(--brand-9);
  background: linear-gradient(to right, var(--gray-1) 50%, var(--brand-9) 50%);
  box-shadow: 0 14px 26px -14px color-mix(in srgb, var(--brand-10) 36%, transparent);
}
.work-card-main {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: center;
  gap: 12px;
  padding: 10px 12px 10px 10px;
  border-radius: 17px 0 0 17px;
  background: var(--gray-2);
  transition: background-color var(--duration-fast) var(--ease-out);
}
.work-card.active .work-card-main {
  background: var(--gray-1);
}
.work-card-cover {
  display: grid;
  width: 58px;
  height: 78px;
  flex: none;
  overflow: hidden;
  border-radius: var(--radius-sm);
  color: var(--gray-11);
  background: linear-gradient(155deg, var(--gray-3), var(--gray-5));
  box-shadow:
    0 6px 14px -8px rgba(var(--glass-ink), 0.35),
    inset 0 0 0 1px var(--glass-border);
  place-items: center;
}
.work-card-cover img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.work-card-copy {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 78px;
  flex-direction: column;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 0;
}
.work-card-title {
  display: -webkit-box;
  overflow: hidden;
  color: var(--gray-12);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.38;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  transition: color var(--duration-fast) var(--ease-out);
}
.work-card.active .work-card-title {
  color: var(--brand-11);
}
.work-card-date {
  display: inline-flex;
  align-items: center;
  align-self: flex-start;
  gap: 5px;
  padding: 3px 8px;
  border-radius: 6px;
  color: var(--gray-12);
  background: var(--gray-3);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.25;
  font-variant-numeric: tabular-nums;
  letter-spacing: 0.01em;
  white-space: nowrap;
  transition:
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out);
}
.work-card-date svg {
  flex: none;
  color: var(--brand-10);
}
.work-card.active .work-card-date {
  color: var(--brand-11);
  background: var(--brand-3);
}
.work-card-stub {
  position: relative;
  display: flex;
  width: 84px;
  flex: none;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  padding: 10px 8px;
  border-left: 1px solid var(--gray-4);
  border-radius: 0 17px 17px 0;
  background: var(--brand-2);
  white-space: nowrap;
  transition:
    border-color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out);
}
.work-card-check {
  position: absolute;
  top: 7px;
  right: 7px;
  display: grid;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  color: var(--on-brand);
  background: color-mix(in srgb, var(--on-brand) 24%, transparent);
  place-items: center;
  animation:
    picker-check-fade 160ms ease-out both,
    picker-check-scale 240ms
      linear(0, 0.56 18%, 0.9 38%, 1.04 62%, 0.995 82%, 1) both;
}
.work-card-tickets {
  color: var(--brand-11);
  font-size: 20px;
  font-weight: 700;
  line-height: 1;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.02em;
}
.work-card-unit {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: var(--gray-11);
  font-size: 12px;
  font-weight: 500;
  line-height: 1.2;
}
.work-card-unit svg {
  flex: none;
  color: var(--brand-9);
}
.work-card.active .work-card-stub {
  border-left-color: transparent;
  background: var(--brand-9);
}
.work-card.active .work-card-tickets {
  color: var(--on-brand);
}
.work-card.active .work-card-unit,
.work-card.active .work-card-unit svg {
  color: color-mix(in srgb, var(--on-brand) 92%, transparent);
}
@keyframes picker-check-fade {
  from {
    opacity: 0;
  }
}
@keyframes picker-check-scale {
  from {
    transform: scale(0.7);
  }
}
.picker-enter-active {
  transition:
    transform 250ms ease-out,
    opacity 250ms ease-out;
}
.picker-leave-active {
  transition:
    transform 200ms ease-in,
    opacity 200ms ease-in;
}
.picker-enter-from,
.picker-leave-to {
  opacity: 0;
  transform: translateX(24px);
}
.zoom-panel {
  display: flex;
  max-width: 100%;
  max-height: 100%;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}
.zoom-canvas {
  display: block;
  width: auto;
  height: auto;
  max-width: calc(100vw - 36px);
  max-height: calc(100dvh - 36px);
  filter: drop-shadow(0 18px 30px rgba(0, 0, 0, 0.42));
  pointer-events: none;
}
@media (max-width: 860px) {
  .ticket-page {
    height: auto;
    min-height: 100dvh;
    overflow: visible;
  }
  .ticket-topbar {
    position: sticky;
    top: 0;
  }
  .topbar-inner {
    width: 100%;
    min-height: 59px;
    gap: 10px;
    padding: calc(5px + env(safe-area-inset-top)) 14px 9px;
  }
  .topbar-title {
    align-items: baseline;
    gap: 10px;
  }
  .refresh-button {
    width: 38px;
    height: 38px;
    border: 0;
    border-radius: 50%;
  }
  .ticket-layout {
    display: flex;
    width: 100%;
    flex: none;
    flex-direction: column;
    gap: 12px;
    padding: 10px 14px calc(26px + env(safe-area-inset-bottom));
  }
  .album-panel {
    display: none;
  }
  .mobile-work-bar {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border: 1px solid var(--gray-5);
    border-radius: 16px;
    color: inherit;
    background: rgba(var(--glass-tint), 0.86);
    box-shadow: 0 10px 24px -18px rgba(var(--glass-ink), 0.4);
    font: inherit;
    text-align: left;
    transition:
      border-color 160ms ease,
      background-color 160ms ease;
  }
  .mobile-work-bar:hover {
    background: var(--gray-1);
  }
  .bar-cover {
    display: grid;
    width: 44px;
    height: 58px;
    flex: none;
    overflow: hidden;
    border-radius: 10px;
    color: var(--gray-11);
    background: linear-gradient(160deg, var(--gray-3), var(--gray-5));
    place-items: center;
  }
  .bar-cover img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .bar-copy {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 4px;
  }
  .bar-copy strong {
    display: -webkit-box;
    overflow: hidden;
    color: var(--gray-12);
    font-size: 14px;
    font-weight: 600;
    line-height: 1.35;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
  }
  .bar-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .bar-tickets {
    color: var(--brand-11);
    font-weight: 600;
  }
  .bar-date {
    color: var(--gray-11);
  }
  .bar-action {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 1px;
    color: var(--brand-10);
    font-size: 12px;
  }
  .preview-panel {
    gap: 12px;
  }
  .ticket-stage {
    flex: none;
    height: 200px;
    border-radius: 20px;
  }
  .ticket-viewport,
  .ticket-track {
    height: 100%;
  }
  .ticket-slide {
    height: 100%;
    padding: 8px 14px 24px;
  }
  .ticket-canvas,
  .ticket-canvas.landscape {
    width: auto;
    max-width: 100%;
    max-height: 100%;
  }
  .stage-zoom-hint {
    position: absolute;
    top: 10px;
    right: 10px;
    display: grid;
    width: 28px;
    height: 28px;
    border-radius: 9px;
    color: rgba(255, 255, 255, 0.86);
    background: rgba(255, 255, 255, 0.14);
    place-items: center;
    pointer-events: none;
  }
  .control-panel {
    gap: 9px;
    padding: 12px;
    border-radius: 16px;
  }
  .control-row {
    gap: 8px;
  }
  .control-label {
    width: 26px;
    padding-top: 9px;
  }
  .segmented button {
    padding: 0 10px;
  }
  .save-button {
    width: 100%;
    align-self: stretch;
  }
  .zoom-canvas {
    max-width: calc(100vw - 24px);
    max-height: calc(100dvh - 48px);
  }
}
@media (prefers-reduced-motion: reduce) {
  .refresh-button,
  .album-item,
  .segmented button,
  .swatches button,
  .title-switch,
  .title-switch span,
  .cover-options button,
  .side-indicator button::after,
  .quote-input,
  .mobile-work-bar,
  .work-card,
  .work-card-main,
  .work-card-title,
  .work-card-date,
  .work-card-stub,
  .save-button,
  .picker-enter-active,
  .picker-leave-active {
    transition: none;
  }
  .work-card-check,
  .spin {
    animation: none;
  }
}
</style>
