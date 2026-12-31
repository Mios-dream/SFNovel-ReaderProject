<script setup lang="ts">
/**
 * 有声书播放页：支持本地与在线音频流式播放、倍速与音量偏好持久化、
 * 基于墙上时钟校准的睡眠定时、播放进度记忆、MediaSession 系统媒体控制、
 * 虚拟化章节目录抽屉与 VIP 章节购买。
 */
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
  type ComponentPublicInstance,
} from "vue";
import { useRouter } from "vue-router";
import {
  ChevronRight,
  Check,
  Headphones,
  ListMusic,
  LoaderCircle,
  LockKeyhole,
  LockKeyholeOpen,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
  Timer,
  TimerOff,
  Volume2,
  X,
} from "@lucide/vue";
import ChapterPurchaseCard from "../components/ChapterPurchaseCard.vue";
import ChapterPurchaseModal from "../components/ChapterPurchaseModal.vue";
import DrawerShell from "../components/DrawerShell.vue";
import ModalShell from "../components/ModalShell.vue";
import BackButton from "../components/ui/BackButton.vue";
import IconButton from "../components/ui/IconButton.vue";
import {
  useChapterPurchase,
  type LockedChapterItem,
} from "../composables/useChapterPurchase";
import { useVirtualRows } from "../composables/useVirtualRows";
import { reportError, showToast } from "../composables/useToast";
import {
  APP_CACHE_KEYS,
  readReadingProgress,
  readingProgressKey,
  writeReadingProgress,
} from "../utils/cache";
import { asRecord, readPreference, writePreference } from "../utils/preferences";

import { useAuth, useLibrary, useOnline, useWorkspace } from "../desk";
import { useBackLayer } from "../desk/backLayers";

const auth = useAuth();
const library = useLibrary();
const reading = useOnline();
const workspace = useWorkspace();

const AUDIO_PLAYER_PREFERENCES_KEY = APP_CACHE_KEYS.audioPreferences;
const playbackRates = [1, 1.25, 1.5, 2] as const;
const defaultAudioPreferences = {
  volume: 0.8,
  playbackRate: 1,
  autoPlayNext: true,
};
const sleepTimerOptions = [
  { kind: "chapters", amount: 1, label: "播放完 1 章" },
  { kind: "chapters", amount: 2, label: "播放完 2 章" },
  { kind: "chapters", amount: 3, label: "播放完 3 章" },
  { kind: "minutes", amount: 30, label: "播放 30 分钟" },
  { kind: "minutes", amount: 60, label: "播放 1 小时" },
  { kind: "minutes", amount: 120, label: "播放 2 小时" },
  { kind: "minutes", amount: 180, label: "播放 3 小时" },
] as const;

type AudioPlayerPreferences = typeof defaultAudioPreferences;
type SleepTimerOption = (typeof sleepTimerOptions)[number];
type SleepTimerState =
  | { kind: "chapters"; total: number; remaining: number }
  | { kind: "minutes"; total: number; remaining: number; endsAt: number };

/** 校验存量偏好：倍速必须是预设值，音量必须落在 [0, 1]。 */
function sanitizeAudioPreferences(raw: unknown): AudioPlayerPreferences {
  const parsed = asRecord(raw) as Partial<AudioPlayerPreferences>;
  return {
    volume:
      typeof parsed.volume === "number" && Number.isFinite(parsed.volume)
        ? Math.min(1, Math.max(0, parsed.volume))
        : defaultAudioPreferences.volume,
    playbackRate: playbackRates.includes(
      parsed.playbackRate as (typeof playbackRates)[number],
    )
      ? parsed.playbackRate!
      : defaultAudioPreferences.playbackRate,
    autoPlayNext:
      typeof parsed.autoPlayNext === "boolean"
        ? parsed.autoPlayNext
        : defaultAudioPreferences.autoPlayNext,
  };
}

function readAudioPreferences(): AudioPlayerPreferences {
  return readPreference(
    AUDIO_PLAYER_PREFERENCES_KEY,
    sanitizeAudioPreferences,
    () => ({ ...defaultAudioPreferences }),
  );
}

const router = useRouter();
const online = computed(() => workspace.readerSource.value === "online");
const bookName = computed(() =>
  online.value
    ? reading.onlineBook.value?.novelName || "在线有声书"
    : library.localBook.value?.audio?.title ||
      library.localBook.value?.name ||
      "本地有声书",
);
const author = computed(() =>
  online.value
    ? reading.onlineBook.value?.authorName || "未知作者"
    : library.localBook.value?.audio?.author || "",
);
const cover = computed(() =>
  online.value
    ? reading.onlineBook.value?.novelCover
    : library.localBook.value?.audio?.cover,
);
const bookProgressKey = computed(() => {
  if (online.value) {
    const id =
      reading.onlineBook.value?.mediaId || reading.onlineBook.value?.novelId;
    return id ? readingProgressKey("online", `audio:${id}`) : "";
  }
  const name = library.localBook.value?.name;
  return name ? readingProgressKey("local", `audio:${name}`) : "";
});

type ReaderAudioTrack = {
  key: string;
  id?: number;
  title: string;
  href?: string;
  volume?: string;
  isVip?: boolean;
  isUnlocked?: boolean;
  needFireMoney?: number;
  originNeedFireMoney?: number;
};

const tracks = computed<ReaderAudioTrack[]>(() => {
  if (online.value)
    return reading.audioChapters.value.map((chapter) => ({
      key: `online-${chapter.id}`,
      id: chapter.id,
      title: chapter.title,
      volume: chapter.volume,
      isVip: chapter.isVip === true,
      isUnlocked: chapter.isUnlocked === true,
      needFireMoney: chapter.needFireMoney ?? 0,
      originNeedFireMoney: chapter.originNeedFireMoney ?? 0,
    }));
  return (library.localBook.value?.audioTracks || []).map((track, index) => ({
    key: `local-${index}-${track.href}`,
    title: track.title,
    href: track.href,
  }));
});

const initialTrackIndex = computed(() => library.localAudioTrackIndex.value);
const onlineDirectoryReady = ref(false);

watch(
  () => ({
    ready: onlineDirectoryReady.value,
    loading: reading.directoryLoading.value,
    error: reading.directoryError.value,
    count: tracks.value.length,
  }),
  ({ ready, loading, error, count }) => {
    if (!online.value || !ready || loading) return;
    if (error) {
      showToast(error, "error");
      return;
    }
    if (!count) showToast("暂时没有可播放的章节", "warning");
  },
  { immediate: true },
);

const audio = ref<HTMLAudioElement>();
const trackIndex = ref(0);
const playing = ref(false);
const startingPlayback = ref(false);
const currentTime = ref(0);
const timelinePosition = ref(0);
const seeking = ref(false);
const duration = ref(0);
const savedAudioPreferences = readAudioPreferences();
const volume = ref(savedAudioPreferences.volume);
const playbackRate = ref(savedAudioPreferences.playbackRate);
const autoPlayNext = ref(savedAudioPreferences.autoPlayNext);
const timerMenuOpen = ref(false);
const desktopSettingsOpen = ref(false);
const mobileSettingsOpen = ref(false);
const playlistOpen = ref(false);

/** 播放列表行高，必须与 `.track-row` 的 CSS 及虚拟列表保持一致。 */
const TRACK_ROW_HEIGHT = 54;
/** 虚拟列表上下各多渲染的行数，用于抵消快速滚动时的空白。 */
const TRACK_ROW_OVERSCAN = 8;

const trackRows = computed(() =>
  tracks.value.map((track, index) => ({
    key: track.key,
    index,
    track,
    height: TRACK_ROW_HEIGHT,
  })),
);
const {
  container: trackList,
  windowed: trackWindow,
  handleScroll: handleTrackListScroll,
} = useVirtualRows(() => trackRows.value, TRACK_ROW_OVERSCAN);
const desktopSettingsButton = ref<HTMLButtonElement>();
const desktopSettingsPanel = ref<HTMLElement>();
const desktopSettingsStyle = ref<Record<string, string>>({
  visibility: "hidden",
});

const sleepTimer = ref<SleepTimerState>();
const sleepTimerSelection = ref<SleepTimerOption>(sleepTimerOptions[0]);
const chapterTimerOptions = sleepTimerOptions.filter(
  (option) => option.kind === "chapters",
);
const durationTimerOptions = sleepTimerOptions.filter(
  (option) => option.kind === "minutes",
);
const compactViewport = ref(
  typeof window !== "undefined" &&
    window.matchMedia("(max-width: 800px)").matches,
);

const currentTrack = computed(() => tracks.value[trackIndex.value]);
const purchaseSheetOpen = ref(false);

/** 判断音轨是否为未解锁的在线 VIP 章节。 */
function isTrackLocked(track?: ReaderAudioTrack) {
  return Boolean(online.value && track?.isVip && !track.isUnlocked);
}

const currentTrackLocked = computed(() => isTrackLocked(currentTrack.value));
const allLockedTracks = computed<LockedChapterItem[]>(() =>
  tracks.value
    .filter(
      (track): track is ReaderAudioTrack & { id: number } =>
        isTrackLocked(track) && typeof track.id === "number" && track.id > 0,
    )
    .map((track) => {
      const price = Math.max(0, track.needFireMoney ?? 0);
      return {
        id: track.id,
        title: track.title,
        price,
        originPrice: Math.max(price, track.originNeedFireMoney ?? 0),
      };
    }),
);

const {
  purchaseRequest,
  purchasing: purchasingTrack,
  allLockedCount,
  allLockedPrice,
  requestPurchase,
  confirmPurchase: confirmAudioPurchase,
  clearPurchaseRequest,
} = useChapterPurchase({
  mediaType: "audio",
  lockedChapters: () => allLockedTracks.value,
  onPurchased: async () => {
    purchaseSheetOpen.value = false;
    await selectTrack(trackIndex.value, true);
  },
});

function openAudioPurchaseSheet() {
  if (!currentTrackLocked.value) return;
  desktopSettingsOpen.value = false;
  mobileSettingsOpen.value = false;
  playlistOpen.value = false;
  timerMenuOpen.value = false;
  purchaseSheetOpen.value = true;
  if (auth.auth.value.appAuthenticated) {
    void auth.loadAccountProfile(true);
  }
}

/** 发起当前锁定有声章节的单章或全本购买确认。 */
function requestAudioPurchase(scope: "single" | "all" = "single") {
  const track = currentTrack.value;
  if (!currentTrackLocked.value || !track?.id) return;
  if (!auth.auth.value.appAuthenticated) {
    auth.openAppCredentials();
    return;
  }
  const price = Math.max(0, track.needFireMoney ?? 0);
  requestPurchase(
    {
      id: track.id,
      title: track.title,
      price,
      originPrice: Math.max(price, track.originNeedFireMoney ?? 0),
    },
    scope,
  );
}

watch(currentTrackLocked, (locked) => {
  if (!locked) {
    purchaseSheetOpen.value = false;
    clearPurchaseRequest();
  }
});

const currentTrackHref = computed(() => {
  const track = currentTrack.value;
  if (!track) return undefined;
  if (!online.value) return track.href;
  const onlineTrack = reading.audioTrack.value;
  if (!onlineTrack || !track.id || onlineTrack.id !== track.id)
    return undefined;
  return onlineTrack.url;
});

const onlineLoading = computed(
  () =>
    online.value &&
    (reading.directoryLoading.value || reading.audioTrackLoading.value),
);
const playbackLoading = computed(
  () => onlineLoading.value || startingPlayback.value,
);

let compactViewportQuery: MediaQueryList | undefined;
let pendingPlay = false;
let sleepTimerInterval: number | undefined;
let progressSaveTimer: number | undefined;
let unmounted = false;
/** 单调递增的播放请求令牌，丢弃被切轨或暂停打断的旧 `play()` 承诺。 */
let playToken = 0;
/** 单调递增的切轨请求令牌，确保连续切歌时以最后一次选择为准。 */
let selectTrackToken = 0;
/** 待恢复播放位置的目标音轨与秒数；元数据就绪后生效一次。 */
let pendingRestoreTarget: { trackKey: string; seconds: number } | null = null;

const sleepTimerLabel = computed(() => {
  const timer = sleepTimer.value;
  if (!timer) return "";
  if (timer.kind === "chapters") return `${timer.remaining} 章`;
  if (timer.remaining >= 3600) {
    const hours = Math.ceil(timer.remaining / 3600);
    return `${hours} 小时`;
  }
  return `${Math.max(1, Math.ceil(timer.remaining / 60))} 分钟`;
});

function applyAudioPreferences() {
  if (!audio.value) return;
  audio.value.volume = volume.value;
  audio.value.playbackRate = playbackRate.value;
}

function saveAudioPreferences() {
  writePreference(AUDIO_PLAYER_PREFERENCES_KEY, {
    volume: volume.value,
    playbackRate: playbackRate.value,
    autoPlayNext: autoPlayNext.value,
  } satisfies AudioPlayerPreferences);
}

/**
 * 持久化当前有声书的章节与播放进度（秒数写入 `pageIndex`，比例写入 `scrollRatio`）。
 *
 * @param immediate 为 `true` 时立即写入，否则按 2 秒节流防抖。
 */
function persistAudioProgress(immediate = false) {
  if (currentTrackLocked.value) return;
  const key = bookProgressKey.value;
  const track = currentTrack.value;
  if (!key || !track) return;
  const chapterId = track.id ?? trackIndex.value;
  const effectiveTime =
    pendingRestoreTarget && pendingRestoreTarget.trackKey === track.key
      ? pendingRestoreTarget.seconds
      : currentTime.value;
  const seconds = Math.max(0, Math.floor(effectiveTime));
  const ratio = duration.value > 0 ? effectiveTime / duration.value : 0;
  const save = () => {
    if (currentTrackLocked.value) return;
    writeReadingProgress(key, {
      chapterId,
      chapterTitle: track.title,
      scrollRatio: ratio,
      pageIndex: seconds,
    });
  };
  if (immediate) {
    window.clearTimeout(progressSaveTimer);
    progressSaveTimer = undefined;
    save();
    return;
  }
  if (unmounted || progressSaveTimer !== undefined) return;
  progressSaveTimer = window.setTimeout(() => {
    progressSaveTimer = undefined;
    save();
  }, 2000);
}

function syncCompactViewport() {
  compactViewport.value = compactViewportQuery?.matches ?? false;
  if (compactViewport.value) {
    desktopSettingsOpen.value = false;
  } else {
    mobileSettingsOpen.value = false;
  }
}

function positionDesktopSettings() {
  if (!desktopSettingsOpen.value || compactViewport.value) return;
  const button = desktopSettingsButton.value;
  const panel = desktopSettingsPanel.value;
  if (!button || !panel) return;

  const buttonRect = button.getBoundingClientRect();
  const panelWidth = panel.offsetWidth;
  const panelHeight = panel.offsetHeight;
  const viewportPadding = 16;
  const buttonGap = 12;
  const maxLeft = Math.max(
    viewportPadding,
    window.innerWidth - panelWidth - viewportPadding,
  );
  const left = Math.min(
    Math.max(buttonRect.right - panelWidth, viewportPadding),
    maxLeft,
  );
  const spaceBelow =
    window.innerHeight - buttonRect.bottom - buttonGap - viewportPadding;
  const spaceAbove = buttonRect.top - buttonGap - viewportPadding;
  const placeAbove = panelHeight > spaceBelow && spaceAbove > spaceBelow;
  const preferredTop = placeAbove
    ? buttonRect.top - panelHeight - buttonGap
    : buttonRect.bottom + buttonGap;
  const maxTop = Math.max(
    viewportPadding,
    window.innerHeight - panelHeight - viewportPadding,
  );
  const top = Math.min(Math.max(preferredTop, viewportPadding), maxTop);

  desktopSettingsStyle.value = {
    top: `${Math.round(top)}px`,
    left: `${Math.round(left)}px`,
    visibility: "visible",
  };
}

function handleDesktopSettingsViewportChange() {
  if (!desktopSettingsOpen.value) return;
  void nextTick(positionDesktopSettings);
}

/** 订阅视口变化：窄屏切换布局，桌面设置面板需要跟随滚动重定位。 */
function setupViewportListeners() {
  compactViewportQuery = window.matchMedia("(max-width: 800px)");
  syncCompactViewport();
  compactViewportQuery.addEventListener("change", syncCompactViewport);
  window.addEventListener("resize", handleDesktopSettingsViewportChange);
  window.addEventListener("scroll", handleDesktopSettingsViewportChange, true);
}

function teardownViewportListeners() {
  compactViewportQuery?.removeEventListener("change", syncCompactViewport);
  window.removeEventListener("resize", handleDesktopSettingsViewportChange);
  window.removeEventListener(
    "scroll",
    handleDesktopSettingsViewportChange,
    true,
  );
}

/** 将当前曲目元数据同步给系统 MediaSession。 */
function syncMediaSessionMetadata() {
  if (
    typeof navigator === "undefined" ||
    !("mediaSession" in navigator) ||
    typeof MediaMetadata === "undefined"
  ) {
    return;
  }
  try {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: currentTrack.value?.title || bookName.value,
      artist: author.value || "",
      album: bookName.value,
      artwork: cover.value ? [{ src: cover.value }] : [],
    });
  } catch {
    // 忽略部分 WebView 对 MediaMetadata 的兼容性异常。
  }
}

/** 将当前播放状态同步给系统 MediaSession。 */
function syncMediaSessionPlaybackState() {
  if (typeof navigator === "undefined" || !("mediaSession" in navigator))
    return;
  try {
    navigator.mediaSession.playbackState = playing.value ? "playing" : "paused";
  } catch {
    // 忽略不支持 playbackState 的环境。
  }
}

/** 安全注册或清理单个 MediaSession 动作处理器。 */
function setMediaSessionAction(
  action: MediaSessionAction,
  handler: MediaSessionActionHandler | null,
) {
  if (typeof navigator === "undefined" || !("mediaSession" in navigator))
    return;
  try {
    navigator.mediaSession.setActionHandler(action, handler);
  } catch {
    // 部分平台未实现全部媒体动作（如 seekto），静默忽略。
  }
}

/** 注册系统媒体通知栏与硬件按键控制。 */
function setupMediaSession() {
  syncMediaSessionMetadata();
  syncMediaSessionPlaybackState();
  setMediaSessionAction("play", () => {
    if (!playing.value) togglePlayback();
  });
  setMediaSessionAction("pause", () => {
    if (playing.value) pause();
  });
  setMediaSessionAction("previoustrack", () => {
    if (tracks.value.length) previous();
  });
  setMediaSessionAction("nexttrack", () => {
    if (tracks.value.length) next();
  });
  setMediaSessionAction("seekto", (details) => {
    if (
      typeof details.seekTime === "number" &&
      Number.isFinite(details.seekTime) &&
      !currentTrackLocked.value
    ) {
      commitSeek(details.seekTime);
    }
  });
}

/** 卸载时清理 MediaSession 回调与元数据，避免持有已卸载组件闭包。 */
function teardownMediaSession() {
  setMediaSessionAction("play", null);
  setMediaSessionAction("pause", null);
  setMediaSessionAction("previoustrack", null);
  setMediaSessionAction("nexttrack", null);
  setMediaSessionAction("seekto", null);
  if (typeof navigator !== "undefined" && "mediaSession" in navigator) {
    try {
      navigator.mediaSession.metadata = null;
      navigator.mediaSession.playbackState = "none";
    } catch {
      // 忽略清理异常。
    }
  }
}

/**
 * 在线模式进入页面：先加载目录，再定位到待播放或上次收听的音轨。
 *
 * 进入页面默认不自动出声（`selectTrack(index, false)`），由用户手动点击播放。
 */
async function initializeOnlinePlayback() {
  applyAudioPreferences();
  if (!reading.onlineBook.value) {
    void router.replace("/remote-book");
    return;
  }
  try {
    await reading.loadDirectory();
    if (unmounted) return;
    const saved = readReadingProgress(bookProgressKey.value);
    const savedId =
      saved && tracks.value.some((track) => track.id === saved.chapterId)
        ? saved.chapterId
        : undefined;
    const targetId =
      reading.pendingChapterId.value || savedId || tracks.value[0]?.id;
    const index = tracks.value.findIndex((track) => track.id === targetId);
    if (index >= 0) {
      const restoreSeconds =
        saved && saved.chapterId === targetId && saved.pageIndex > 0
          ? saved.pageIndex
          : 0;
      await selectTrack(index, false, restoreSeconds);
    }
  } catch {
    // 目录错误由页面状态和通知承接。
  } finally {
    if (!unmounted) onlineDirectoryReady.value = true;
  }
}

/** 本地模式进入页面：没有音轨说明不是有声作品，退回书库。 */
function initializeLocalPlayback() {
  if (!library.localBook.value?.audioTracks.length) {
    void router.replace("/library");
    return;
  }
  applyAudioPreferences();
  workspace.navigate("audioPlayer");
  const targetIndex = initialTrackIndex.value || 0;
  const saved = readReadingProgress(bookProgressKey.value);
  const restoreSeconds =
    saved && saved.chapterId === targetIndex && saved.pageIndex > 0
      ? saved.pageIndex
      : 0;
  void selectTrack(targetIndex, false, restoreSeconds);
}

/** 页面重新回到前台时立即用墙上时钟校准定时播放。 */
function handleVisibilityChange() {
  syncSleepTimer();
}

onMounted(async () => {
  setupViewportListeners();
  setupMediaSession();
  document.addEventListener("visibilitychange", handleVisibilityChange);
  if (online.value) {
    await initializeOnlinePlayback();
    return;
  }
  initializeLocalPlayback();
});

onBeforeUnmount(() => {
  persistAudioProgress(true);
  unmounted = true;
  playToken += 1;
  selectTrackToken += 1;
  pendingPlay = false;
  window.clearTimeout(progressSaveTimer);
  progressSaveTimer = undefined;
  detachSeekWindowListeners();
  document.removeEventListener("visibilitychange", handleVisibilityChange);
  teardownViewportListeners();
  teardownMediaSession();
  clearSleepTimer();
  if (audio.value) {
    audio.value.pause();
    audio.value.removeAttribute("src");
    audio.value.load();
  }
});

function toggleMobileSettings() {
  timerMenuOpen.value = false;
  playlistOpen.value = false;
  purchaseSheetOpen.value = false;
  mobileSettingsOpen.value = !mobileSettingsOpen.value;
}

function toggleDesktopSettings() {
  if (compactViewport.value) return;
  timerMenuOpen.value = false;
  playlistOpen.value = false;
  purchaseSheetOpen.value = false;
  desktopSettingsOpen.value = !desktopSettingsOpen.value;
  if (desktopSettingsOpen.value) {
    desktopSettingsStyle.value = { visibility: "hidden" };
    void nextTick(positionDesktopSettings);
  }
}

function togglePlaylistDrawer() {
  timerMenuOpen.value = false;
  desktopSettingsOpen.value = false;
  mobileSettingsOpen.value = false;
  purchaseSheetOpen.value = false;
  playlistOpen.value = !playlistOpen.value;
}

/** 桌面设置气泡与定时弹窗非 `ModalShell`/`DrawerShell`，需单独注册返回层。 */
useBackLayer(
  () => desktopSettingsOpen.value,
  () => {
    desktopSettingsOpen.value = false;
  },
);
useBackLayer(
  () => timerMenuOpen.value,
  () => {
    timerMenuOpen.value = false;
  },
);

function setTrackListBody(
  element: Element | ComponentPublicInstance | null,
) {
  trackList.value = element instanceof HTMLElement ? element : undefined;
}

async function revealCurrentTrack() {
  if (!playlistOpen.value) return;
  await nextTick();
  const list = trackList.value;
  if (!list) return;
  const centered =
    trackIndex.value * TRACK_ROW_HEIGHT -
    (list.clientHeight - TRACK_ROW_HEIGHT) / 2;
  list.scrollTop = Math.max(0, centered);
  handleTrackListScroll();
}

function toggleAutoPlay() {
  autoPlayNext.value = !autoPlayNext.value;
}

function formatTimerRemaining(seconds: number) {
  if (seconds >= 3600) {
    const hours = Math.floor(seconds / 3600);
    const minutes = Math.floor((seconds % 3600) / 60);
    return minutes ? `${hours} 小时 ${minutes} 分钟` : `${hours} 小时`;
  }
  return `${Math.max(1, Math.ceil(seconds / 60))} 分钟`;
}

function clearSleepTimer() {
  if (sleepTimerInterval !== undefined) {
    window.clearInterval(sleepTimerInterval);
    sleepTimerInterval = undefined;
  }
  sleepTimer.value = undefined;
}

function stopForSleepTimer() {
  clearSleepTimer();
  pause();
}

/** 基于真实墙上时间刷新倒计时，避免后台节流引起睡眠定时漂移。 */
function syncSleepTimer() {
  const timer = sleepTimer.value;
  if (!timer || timer.kind !== "minutes") return;
  const remainingMs = timer.endsAt - Date.now();
  if (remainingMs <= 0) {
    stopForSleepTimer();
    return;
  }
  timer.remaining = Math.ceil(remainingMs / 1000);
}

function setSleepTimer(option: SleepTimerOption) {
  clearSleepTimer();
  sleepTimerSelection.value = option;
  if (option.kind === "chapters") {
    sleepTimer.value = {
      kind: "chapters",
      total: option.amount,
      remaining: option.amount,
    };
    return;
  }
  const endsAt = Date.now() + option.amount * 60_000;
  sleepTimer.value = {
    kind: "minutes",
    total: option.amount,
    remaining: option.amount * 60,
    endsAt,
  };
  sleepTimerInterval = window.setInterval(syncSleepTimer, 1000);
}

function toggleSleepTimerMenu() {
  desktopSettingsOpen.value = false;
  mobileSettingsOpen.value = false;
  playlistOpen.value = false;
  purchaseSheetOpen.value = false;
  timerMenuOpen.value = !timerMenuOpen.value;
}

function isSleepTimerOptionSelected(option: SleepTimerOption) {
  return (
    sleepTimerSelection.value.kind === option.kind &&
    sleepTimerSelection.value.amount === option.amount
  );
}

function selectSleepTimerOption(option: SleepTimerOption) {
  sleepTimerSelection.value = option;
  if (sleepTimer.value) setSleepTimer(option);
}

function toggleSleepTimer() {
  if (sleepTimer.value) clearSleepTimer();
  else setSleepTimer(sleepTimerSelection.value);
}

function formatTime(seconds: number) {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
}

/** 判断错误是否为切轨或暂停引发的中断异常（无需向用户弹窗报错）。 */
function isAbortError(error: unknown): boolean {
  if (error instanceof DOMException && error.name === "AbortError") return true;
  return (
    typeof error === "object" &&
    error !== null &&
    "name" in error &&
    (error as { name?: unknown }).name === "AbortError"
  );
}

/** 启动 `<audio>` 播放，通过单调 `playToken` 过滤过期请求与 `AbortError`。 */
async function play() {
  const element = audio.value;
  if (!element || !currentTrackHref.value || onlineLoading.value) return;
  const token = ++playToken;
  applyAudioPreferences();
  startingPlayback.value = true;
  try {
    await element.play();
    if (unmounted || token !== playToken) return;
    playing.value = true;
  } catch (error) {
    if (unmounted || token !== playToken || isAbortError(error)) return;
    playing.value = false;
    reportError(error, "音频播放失败，请检查音频文件或设备音量");
  } finally {
    if (token === playToken) startingPlayback.value = false;
  }
}

function pause() {
  playToken += 1;
  pendingPlay = false;
  startingPlayback.value = false;
  audio.value?.pause();
  playing.value = false;
  persistAudioProgress(true);
}

/** 处理 `<audio>` 解码或流媒体加载错误，清理挂起播放状态并提示用户。 */
function handleAudioError() {
  if (unmounted || !currentTrackHref.value) return;
  playToken += 1;
  pendingPlay = false;
  playing.value = false;
  startingPlayback.value = false;
  showToast("音频加载或播放失败，请稍后重试", "error");
}

function togglePlayback() {
  if (onlineLoading.value) return;
  if (currentTrackLocked.value) {
    openAudioPurchaseSheet();
    return;
  }
  if (online.value && (!tracks.value.length || !currentTrackHref.value)) {
    void retryOnlineAudio(true);
    return;
  }
  if (!currentTrackHref.value) return;
  if (playing.value) pause();
  else void play();
}

/**
 * 切换到指定索引的音轨；使用单调请求令牌避免快速切歌造成竞态暂停或误报错误。
 *
 * @param index 目标音轨下标。
 * @param shouldPlay 切轨后是否自动续播，默认继承当前播放或待播意图。
 * @param restoreSeconds 若需从历史进度恢复播放，传入目标秒数。
 */
async function selectTrack(
  index: number,
  shouldPlay = playing.value || pendingPlay || startingPlayback.value,
  restoreSeconds = 0,
) {
  if (!tracks.value.length) return;
  const target = Math.min(Math.max(0, index), tracks.value.length - 1);
  const track = tracks.value[target];
  if (!track) return;
  const requestToken = ++selectTrackToken;
  playToken += 1;
  startingPlayback.value = false;

  if (restoreSeconds > 0) {
    pendingRestoreTarget = { trackKey: track.key, seconds: restoreSeconds };
  } else if (pendingRestoreTarget?.trackKey !== track.key) {
    pendingRestoreTarget = null;
  }

  if (online.value) {
    if (!track.id) return;
    audio.value?.pause();
    playing.value = false;
    if (isTrackLocked(track)) {
      trackIndex.value = target;
      currentTime.value = 0;
      timelinePosition.value = 0;
      seeking.value = false;
      duration.value = 0;
      pendingPlay = false;
      playlistOpen.value = false;
      if (shouldPlay) openAudioPurchaseSheet();
      else purchaseSheetOpen.value = false;
      return;
    }
    if (shouldPlay) {
      const payload = await reading.loadOnlineAudioTrack(track.id, true);
      if (unmounted || requestToken !== selectTrackToken) return;
      if (!payload) {
        pendingPlay = false;
        return;
      }
    }
  } else {
    audio.value?.pause();
    playing.value = false;
  }

  trackIndex.value = target;
  currentTime.value = 0;
  timelinePosition.value = 0;
  seeking.value = false;
  duration.value = 0;
  pendingPlay = shouldPlay;
  await nextTick();
  if (unmounted || requestToken !== selectTrackToken) return;
  applyAudioPreferences();
  audio.value?.load();
  persistAudioProgress(true);
}

function previous() {
  void selectTrack(
    trackIndex.value > 0 ? trackIndex.value - 1 : tracks.value.length - 1,
  );
}

function next() {
  void selectTrack(
    trackIndex.value < tracks.value.length - 1 ? trackIndex.value + 1 : 0,
  );
}

function handleEnded() {
  playing.value = false;
  persistAudioProgress(true);
  const timer = sleepTimer.value;
  if (timer?.kind === "chapters") {
    if (timer.remaining <= 1 || trackIndex.value >= tracks.value.length - 1) {
      clearSleepTimer();
      return;
    }
    timer.remaining -= 1;
    void selectTrack(trackIndex.value + 1, true);
    return;
  }
  if (!autoPlayNext.value || trackIndex.value >= tracks.value.length - 1) {
    return;
  }
  void selectTrack(trackIndex.value + 1, true);
}

/** 拖拽进度条期间仅更新预览时间，不频繁改写 `audio.currentTime` 触发流式 Range 风暴。 */
function updateTimeline(event: Event) {
  const value = Number((event.target as HTMLInputElement).value);
  if (!Number.isFinite(value)) return;
  timelinePosition.value = value;
  currentTime.value = value;
}

function detachSeekWindowListeners() {
  window.removeEventListener("pointerup", finishSeeking);
  window.removeEventListener("pointercancel", finishSeeking);
}

function startSeeking() {
  seeking.value = true;
  timelinePosition.value = currentTime.value;
  detachSeekWindowListeners();
  window.addEventListener("pointerup", finishSeeking, { once: true });
  window.addEventListener("pointercancel", finishSeeking, { once: true });
}

/** 将目标播放秒数真正提交到 `<audio>` 并持久化进度。 */
function commitSeek(target: number) {
  pendingRestoreTarget = null;
  const max = duration.value > 0 ? duration.value : target;
  const clamped = Math.min(max, Math.max(0, target));
  timelinePosition.value = clamped;
  currentTime.value = clamped;
  if (audio.value && Number.isFinite(clamped)) {
    audio.value.currentTime = clamped;
  }
  persistAudioProgress(true);
}

function finishSeeking() {
  detachSeekWindowListeners();
  if (!seeking.value) return;
  seeking.value = false;
  commitSeek(timelinePosition.value);
}

function handleTimelineChange(event: Event) {
  const value = Number((event.target as HTMLInputElement).value);
  if (!Number.isFinite(value)) return;
  detachSeekWindowListeners();
  seeking.value = false;
  commitSeek(value);
}

function syncPlaybackTime() {
  if (!audio.value || seeking.value) return;
  currentTime.value = audio.value.currentTime;
  timelinePosition.value = audio.value.currentTime;
  persistAudioProgress();
}

function handleLoadedMetadata() {
  applyAudioPreferences();
  duration.value = audio.value?.duration || 0;
  if (
    pendingRestoreTarget &&
    pendingRestoreTarget.trackKey === currentTrack.value?.key &&
    audio.value
  ) {
    const maxSeek = duration.value > 1 ? duration.value - 1 : 0;
    if (maxSeek > 0) {
      audio.value.currentTime = Math.min(pendingRestoreTarget.seconds, maxSeek);
    }
    pendingRestoreTarget = null;
  }
  syncPlaybackTime();
  if (pendingPlay) {
    pendingPlay = false;
    void play();
  }
}

function changeVolume(event: Event) {
  volume.value = Number((event.target as HTMLInputElement).value);
  if (audio.value) audio.value.volume = volume.value;
}

function setPlaybackRate(rate: number) {
  playbackRate.value = rate;
}

watch([volume, playbackRate, autoPlayNext], () => {
  applyAudioPreferences();
  saveAudioPreferences();
});

watch(
  () => initialTrackIndex.value,
  (index) => {
    if (online.value || !tracks.value.length) return;
    void selectTrack(index || 0, false);
  },
);

watch(
  [playlistOpen, () => tracks.value.length, trackIndex],
  () => void revealCurrentTrack(),
);

watch([currentTrack, bookName, author, cover], syncMediaSessionMetadata);
watch(playing, syncMediaSessionPlaybackState);

watch(
  () => auth.auth.value.appAuthenticated,
  async (authenticated) => {
    if (!authenticated || !online.value || !currentTrackLocked.value) return;
    void auth.loadAccountProfile(true);
    try {
      await reading.loadDirectory(true);
    } catch {
      // 目录刷新失败时保留购买卡片。
    }
  },
);

function goBack() {
  workspace.back();
}

async function retryOnlineAudio(shouldPlay = true) {
  if (!online.value || onlineLoading.value) return;
  try {
    if (!tracks.value.length || reading.directoryError.value) {
      await reading.loadDirectory(true);
    }
    if (unmounted || !tracks.value.length) return;
    if (!auth.requireAudioPlaybackAccess()) return;
    const targetId =
      currentTrack.value?.id ||
      reading.pendingChapterId.value ||
      tracks.value[0]?.id;
    const index = tracks.value.findIndex((track) => track.id === targetId);
    const targetTrack = tracks.value[index >= 0 ? index : 0];
    const restoreSeconds =
      pendingRestoreTarget && pendingRestoreTarget.trackKey === targetTrack?.key
        ? pendingRestoreTarget.seconds
        : 0;
    await selectTrack(index >= 0 ? index : 0, shouldPlay, restoreSeconds);
  } catch {
    // 目录错误由 Toast 提示承接。
  } finally {
    if (!unmounted) onlineDirectoryReady.value = true;
  }
}
</script>

<template>
  <section class="audio-player-page">
    <div class="audio-backdrop" aria-hidden="true">
      <img v-if="cover" :src="cover" alt="" />
    </div>
    <BackButton
      class="player-back"
      variant="overlay"
      icon-only
      title="返回"
      @click="goBack"
    />
    <Transition name="drawer-backdrop">
      <div
        v-if="desktopSettingsOpen && !compactViewport"
        class="desktop-settings-backdrop"
        aria-hidden="true"
        @click="desktopSettingsOpen = false"
      />
    </Transition>
    <section class="music-player">
      <div class="player-main">
        <div class="cover-frame" :class="{ playing }">
          <img v-if="cover" :src="cover" :alt="`${bookName} 封面`" />
          <Headphones v-else :size="66" />
        </div>
        <div class="book-meta">
          <h2>{{ bookName }}</h2>
          <span v-if="author">{{ author }}</span>
        </div>
        <div class="now-playing">
          <p>{{ currentTrackLocked ? "VIP 章节" : "正在播放" }}</p>
          <h3>{{ currentTrack?.title || "没有可播放的章节" }}</h3>
          <span v-if="tracks.length"
            >第 {{ trackIndex + 1 }} 章，共 {{ tracks.length }} 章</span
          >
        </div>
        <audio
          ref="audio"
          :src="currentTrackHref"
          preload="metadata"
          @loadedmetadata="handleLoadedMetadata"
          @timeupdate="syncPlaybackTime"
          @play="playing = true"
          @pause="playing = false"
          @ended="handleEnded"
          @error="handleAudioError"
        />
        <div class="timeline">
          <input
            type="range"
            min="0"
            :max="duration || 0"
            step="0.1"
            :value="timelinePosition"
            :disabled="currentTrackLocked"
            aria-label="播放进度"
            @pointerdown="startSeeking"
            @pointerup="finishSeeking"
            @pointercancel="finishSeeking"
            @input="updateTimeline"
            @change="handleTimelineChange"
          />
          <div>
            <span>{{ formatTime(currentTime) }}</span
            ><span>{{ formatTime(duration) }}</span>
          </div>
        </div>
        <div class="control-row">
          <div class="control-cluster control-cluster-start">
            <div class="desktop-timer-action">
              <button
                type="button"
                class="icon-button timer-button"
                :class="{ active: sleepTimer }"
                :aria-expanded="timerMenuOpen"
                aria-haspopup="dialog"
                :aria-label="
                  sleepTimer ? '播放定时：' + sleepTimerLabel : '播放定时'
                "
                :title="
                  sleepTimer ? '播放定时：' + sleepTimerLabel : '播放定时'
                "
                @click="toggleSleepTimerMenu"
              >
                <TimerOff v-if="sleepTimer" :size="18" />
                <Timer v-else :size="18" />
                <small v-if="sleepTimer" class="timer-badge">{{
                  sleepTimerLabel
                }}</small>
              </button>
            </div>
            <div class="mobile-settings-action">
              <button
                type="button"
                class="icon-button"
                :class="{ active: mobileSettingsOpen }"
                :aria-expanded="mobileSettingsOpen"
                title="播放设置"
                aria-label="播放设置"
                @click="toggleMobileSettings"
              >
                <SlidersHorizontal :size="19" />
              </button>
            </div>
          </div>
          <div class="playback-controls">
            <button
              type="button"
              title="上一章"
              aria-label="上一章"
              :disabled="!tracks.length || (online && reading.directoryLoading.value)"
              @click="previous"
            >
              <SkipBack :size="21" /></button
            ><button
              type="button"
              class="play-button"
              :title="
                playbackLoading
                  ? '正在加载音频'
                  : currentTrackLocked
                    ? '购买并播放'
                    : online && !currentTrackHref
                      ? '播放'
                      : !currentTrackHref
                        ? '音频尚未就绪'
                        : playing
                          ? '暂停'
                          : '播放'
              "
              :aria-label="playing ? '暂停' : '播放'"
              :disabled="
                playbackLoading ||
                (!online && (!tracks.length || !currentTrackHref))
              "
              @click="togglePlayback"
            >
              <LoaderCircle
                v-if="playbackLoading"
                class="spin"
                :size="25"
              /><Pause v-else-if="playing" :size="27" /><Play
                v-else
                :size="27"
                fill="currentColor"
              /></button
            ><button
              type="button"
              title="下一章"
              aria-label="下一章"
              :disabled="!tracks.length || (online && reading.directoryLoading.value)"
              @click="next"
            >
              <SkipForward :size="21" />
            </button>
          </div>
          <div class="control-cluster control-cluster-end">
            <div class="desktop-settings-action">
              <button
                ref="desktopSettingsButton"
                type="button"
                class="icon-button"
                :class="{ active: desktopSettingsOpen }"
                :aria-expanded="desktopSettingsOpen"
                aria-haspopup="dialog"
                title="播放设置"
                aria-label="播放设置"
                @click="toggleDesktopSettings"
              >
                <SlidersHorizontal :size="19" />
              </button>
            </div>
            <div class="playlist-action">
              <button
                type="button"
                class="icon-button"
                :class="{ active: playlistOpen }"
                :aria-expanded="playlistOpen"
                :aria-label="playlistOpen ? '隐藏章节目录' : '章节目录'"
                :title="playlistOpen ? '隐藏章节目录' : '章节目录'"
                @click="togglePlaylistDrawer"
              >
                <ListMusic :size="20" />
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>

    <Transition name="drawer-backdrop">
      <div
        v-if="timerMenuOpen"
        class="timer-menu-backdrop"
        aria-hidden="true"
        @click="timerMenuOpen = false"
      />
    </Transition>
    <Transition name="timer-popover">
      <section
        v-if="timerMenuOpen"
        class="timer-menu"
        role="dialog"
        aria-modal="true"
        aria-labelledby="timer-menu-title"
        @click.stop
      >
        <header>
          <div>
            <small>PLAYBACK TIMER</small>
            <h3 id="timer-menu-title">播放定时</h3>
          </div>
          <button
            type="button"
            title="关闭播放定时"
            aria-label="关闭播放定时"
            @click="timerMenuOpen = false"
          >
            <X :size="18" />
          </button>
        </header>
        <div class="timer-toggle-row">
          <div>
            <strong>定时播放</strong>
            <small>{{
              sleepTimer ? `已开启 · ${sleepTimerLabel}后停止` : "开启后自动停止"
            }}</small>
          </div>
          <button
            type="button"
            class="timer-switch"
            :class="{ active: sleepTimer }"
            role="switch"
            :aria-checked="Boolean(sleepTimer)"
            :aria-label="sleepTimer ? '关闭定时播放' : '开启定时播放'"
            @click="toggleSleepTimer"
          >
            <span />
          </button>
        </div>
        <div class="timer-groups">
          <section class="timer-group">
            <h4>按集数</h4>
            <div class="timer-options">
              <button
                v-for="option in chapterTimerOptions"
                :key="option.kind + '-' + option.amount"
                type="button"
                :class="{ active: isSleepTimerOptionSelected(option) }"
                :aria-pressed="isSleepTimerOptionSelected(option)"
                @click="selectSleepTimerOption(option)"
              >
                <span>{{ option.label }}</span>
                <Check v-if="isSleepTimerOptionSelected(option)" :size="17" />
              </button>
            </div>
          </section>
          <section class="timer-group">
            <h4>按时间</h4>
            <div class="timer-options">
              <button
                v-for="option in durationTimerOptions"
                :key="option.kind + '-' + option.amount"
                type="button"
                :class="{ active: isSleepTimerOptionSelected(option) }"
                :aria-pressed="isSleepTimerOptionSelected(option)"
                @click="selectSleepTimerOption(option)"
              >
                <span>{{ option.label }}</span>
                <Check v-if="isSleepTimerOptionSelected(option)" :size="17" />
              </button>
            </div>
          </section>
        </div>
        <p v-if="sleepTimer" class="timer-status">
          将在<span v-if="sleepTimer.kind === 'chapters'"
            >播放完 {{ sleepTimer.remaining }} 章后</span
          ><span v-else>{{ formatTimerRemaining(sleepTimer.remaining) }}</span
          >停止
        </p>
        <p v-else class="timer-status">
          当前选择：{{ sleepTimerSelection.label }}
        </p>
      </section>
    </Transition>

    <Transition name="settings-popover">
      <section
        v-if="desktopSettingsOpen && !compactViewport"
        ref="desktopSettingsPanel"
        class="desktop-player-settings"
        :style="desktopSettingsStyle"
        role="dialog"
        aria-modal="true"
        aria-labelledby="desktop-player-settings-title"
        @click.stop
      >
        <header>
          <div>
            <small>PLAYER SETTINGS</small>
            <h3 id="desktop-player-settings-title">播放设置</h3>
          </div>
          <button
            type="button"
            title="关闭播放设置"
            aria-label="关闭播放设置"
            @click="desktopSettingsOpen = false"
          >
            <X :size="18" />
          </button>
        </header>
        <label class="volume-setting">
          <Volume2 :size="18" />
          <input
            type="range"
            min="0"
            max="1"
            step="0.05"
            :value="volume"
            aria-label="音量"
            @input="changeVolume"
          />
          <span>{{ Math.round(volume * 100) }}%</span>
        </label>
        <div class="playback-setting-row">
          <div>
            <strong>自动连播</strong>
            <small>播放完当前章节后继续下一章</small>
          </div>
          <button
            type="button"
            class="settings-switch"
            :class="{ active: autoPlayNext }"
            role="switch"
            :aria-checked="autoPlayNext"
            :aria-label="autoPlayNext ? '关闭自动连播' : '开启自动连播'"
            @click="toggleAutoPlay"
          >
            <span />
          </button>
        </div>
        <div class="desktop-rate-setting">
          <span>播放速度</span>
          <div class="rate-options" aria-label="播放速度">
            <button
              v-for="rate in playbackRates"
              :key="rate"
              type="button"
              :class="{ active: playbackRate === rate }"
              @click="setPlaybackRate(rate)"
            >
              {{ rate }}x
            </button>
          </div>
        </div>
      </section>
    </Transition>

    <DrawerShell
      :open="mobileSettingsOpen"
      align="bottom"
      title="播放设置"
      @close="mobileSettingsOpen = false"
    >
      <div class="mobile-player-settings">
        <label class="volume-setting">
          <Volume2 :size="18" />
          <input
            type="range"
            min="0"
            max="1"
            step="0.05"
            :value="volume"
            aria-label="音量"
            @input="changeVolume"
          />
          <span>{{ Math.round(volume * 100) }}%</span>
        </label>
        <div class="mobile-rate-options" aria-label="播放速度">
          <button
            v-for="rate in playbackRates"
            :key="rate"
            type="button"
            :class="{ active: playbackRate === rate }"
            @click="setPlaybackRate(rate)"
          >
            {{ rate }}x
          </button>
        </div>
        <div class="playback-setting-row">
          <div>
            <strong>自动连播</strong>
            <small>播放完当前章节后继续下一章</small>
          </div>
          <button
            type="button"
            class="settings-switch"
            :class="{ active: autoPlayNext }"
            role="switch"
            :aria-checked="autoPlayNext"
            :aria-label="autoPlayNext ? '关闭自动连播' : '开启自动连播'"
            @click="toggleAutoPlay"
          >
            <span />
          </button>
        </div>
        <button
          type="button"
          class="mobile-timer-entry"
          @click="toggleSleepTimerMenu"
        >
          <span>
            <strong>播放定时</strong>
            <small>{{
              sleepTimer ? `已开启 · ${sleepTimerLabel}` : "未开启"
            }}</small>
          </span>
          <TimerOff v-if="sleepTimer" :size="18" /><Timer v-else :size="18" />
          <ChevronRight :size="17" />
        </button>
      </div>
    </DrawerShell>

    <DrawerShell
      :open="playlistOpen"
      align="end"
      title="章节目录"
      :subtitle="bookName"
      :body-ref="setTrackListBody"
      @close="playlistOpen = false"
      @scroll="handleTrackListScroll"
    >
      <template #actions>
        <span v-if="tracks.length" class="track-count"
          >{{ tracks.length }} 章</span
        >
      </template>
      <div
        :style="{ height: `${trackWindow.top}px` }"
        aria-hidden="true"
      ></div>
      <button
        v-for="row in trackWindow.rows"
        :key="row.key"
        type="button"
        class="track-row"
        :class="{ active: row.index === trackIndex }"
        :disabled="online && reading.directoryLoading.value"
        @click="selectTrack(row.index, true)"
      >
        <span class="track-index">{{
          String(row.index + 1).padStart(3, "0")
        }}</span>
        <strong>{{ row.track.title }}</strong>
        <span
          class="track-access"
          :class="{ unlocked: row.track.isUnlocked === true }"
          :title="
            row.track.isVip
              ? row.track.isUnlocked === true
                ? '已解锁'
                : 'VIP 章节'
              : undefined
          "
          ><LockKeyholeOpen
            v-if="row.track.isVip && row.track.isUnlocked === true"
            :size="14"
            aria-label="已解锁"
          /><LockKeyhole
            v-else-if="row.track.isVip"
            :size="14"
            aria-label="VIP 章节"
          /><small v-if="row.track.isVip">{{
            row.track.isUnlocked === true
              ? "VIP"
              : row.track.needFireMoney
                ? `${row.track.needFireMoney} 火券`
                : "VIP"
          }}</small></span
        >
        <Play v-if="row.index === trackIndex && !playing" :size="16" />
        <Pause v-else-if="row.index === trackIndex" :size="16" />
      </button>
      <div
        :style="{ height: `${trackWindow.bottom}px` }"
        aria-hidden="true"
      ></div>
    </DrawerShell>

    <ModalShell
      :open="
        purchaseSheetOpen && currentTrackLocked && Boolean(currentTrack)
      "
      :align="compactViewport ? 'bottom' : 'center'"
      @close="purchaseSheetOpen = false"
    >
      <section
        class="audio-purchase-sheet"
        :class="{ glass: !compactViewport }"
        role="dialog"
        aria-modal="true"
        aria-labelledby="audio-purchase-sheet-title"
      >
        <div
          v-if="compactViewport"
          class="audio-purchase-handle"
          aria-hidden="true"
        />
        <header class="audio-purchase-header">
          <h3 id="audio-purchase-sheet-title">购买 VIP 章节</h3>
          <IconButton
            label="关闭"
            size="sm"
            @click="purchaseSheetOpen = false"
          >
            <X :size="16" />
          </IconButton>
        </header>
        <ChapterPurchaseCard
          v-if="currentTrack"
          frameless
          :cover="cover"
          :chapter-title="currentTrack.title"
          :price="currentTrack.needFireMoney ?? 0"
          :all-locked-count="allLockedCount"
          :all-locked-price="allLockedPrice"
          :app-authenticated="auth.auth.value.appAuthenticated"
          :profile="auth.accountProfile.value"
          :profile-loading="auth.accountProfileLoading.value"
          :purchasing="purchasingTrack"
          @purchase="requestAudioPurchase"
          @login="auth.openAppCredentials()"
          @refresh-balance="auth.loadAccountProfile(true)"
        />
      </section>
    </ModalShell>

    <ChapterPurchaseModal
      :open="Boolean(purchaseRequest)"
      :title="
        purchaseRequest?.scope === 'all'
          ? '确认购买全部有声章节'
          : '确认购买有声章节'
      "
      :book-title="bookName"
      :chapter-count="purchaseRequest?.chapterCount ?? 1"
      :chapter-title="purchaseRequest?.chapterTitle"
      :total-price="purchaseRequest?.totalPrice ?? 0"
      :origin-total-price="purchaseRequest?.originTotalPrice ?? 0"
      :profile="auth.accountProfile.value"
      :profile-loading="auth.accountProfileLoading.value"
      :purchasing="purchasingTrack"
      @close="clearPurchaseRequest"
      @confirm="confirmAudioPurchase"
    />
  </section>
</template>

<style scoped>
/* Shared layout and playback controls */
.audio-player-page {
  box-sizing: border-box;
  position: relative;
  display: flex;
  height: 100dvh;
  min-height: 0;
  flex-direction: column;
  padding: 5px 8px 10px;
  overflow: hidden;
  isolation: isolate;
  background: var(--gray-3);
}
.audio-backdrop {
  position: absolute;
  z-index: 0;
  inset: -32px;
  overflow: hidden;
  background: linear-gradient(145deg, var(--gray-5), var(--gray-3));
}
.audio-backdrop::after {
  position: absolute;
  inset: 0;
  background: rgba(var(--glass-tint), 0.44);
  content: "";
}
.audio-backdrop img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  filter: blur(24px);
  opacity: 0.85;
  transform: scale(1.08);
}
.player-back {
  position: relative;
  z-index: 1;
}
.music-player {
  position: relative;
  z-index: 1;
  display: flex;
  height: auto;
  flex: 1 1 auto;
  min-height: 0;
  align-items: center;
  justify-content: center;
  overflow: visible;
}
.player-main {
  display: flex;
  min-width: 0;
  min-height: 0;
  flex-direction: column;
  align-items: center;
  padding: clamp(18px, 3vh, 34px) clamp(24px, 6vw, 78px) 18px;
}
.cover-frame {
  display: grid;
  width: min(275px, 28vh);
  aspect-ratio: 1;
  overflow: hidden;
  flex: 0 0 auto;
  border: 9px solid rgba(255, 255, 255, 0.84);
  border-radius: 8px;
  color: #a6535c;
  background: #fdf1f0;
  box-shadow: 0 18px 34px rgba(129, 74, 57, 0.24);
  place-items: center;
}
.cover-frame.playing {
  animation: soft-pulse 2.8s ease-in-out infinite;
}
.cover-frame img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.book-meta {
  width: 100%;
  margin: 14px 0 0;
  text-align: center;
}
.book-meta p,
.now-playing p {
  margin: 0 0 4px;
  color: #b08072;
  font-size: 11px;
}
.book-meta h2 {
  overflow: hidden;
  margin: 0;
  color: #69453d;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 25px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.book-meta span,
.now-playing span {
  color: #a47b6d;
  font-size: 12px;
}
.now-playing {
  width: 100%;
  min-width: 0;
  margin-top: 20px;
}
.now-playing h3 {
  overflow: hidden;
  margin: 0 0 3px;
  color: #754e44;
  font-size: 16px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.timeline {
  width: 100%;
  margin-top: 14px;
}

.audio-purchase-sheet {
  position: relative;
  display: flex;
  width: min(440px, 100%);
  max-height: calc(100dvh - 36px);
  flex-direction: column;
  gap: 14px;
  padding: 20px;
  overflow-y: auto;
  border-radius: 24px;
  color: var(--gray-12);
}
.audio-purchase-handle {
  width: 38px;
  height: 4px;
  flex: none;
  margin: 0 auto;
  border-radius: 999px;
  background: var(--gray-6);
}
.audio-purchase-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.audio-purchase-header h3 {
  margin: 0;
  color: var(--gray-12);
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 18px;
  line-height: 1.3;
}
.timeline input {
  width: 100%;
  height: 5px;
  margin: 0;
  accent-color: var(--theme-color);
  cursor: pointer;
}
.timeline input:disabled {
  cursor: default;
  opacity: 0.6;
}
.timeline div {
  display: flex;
  justify-content: space-between;
  margin-top: 4px;
  color: #a47b6d;
  font: 11px monospace;
}
.control-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
  column-gap: 12px;
  align-items: center;
  width: 100%;
  margin-top: 9px;
}
.control-cluster {
  display: flex;
  min-width: 0;
  width: 100%;
  align-items: center;
  gap: 8px;
}
.control-cluster-start {
  justify-self: start;
}
.control-cluster-end {
  justify-content: flex-end;
  justify-self: end;
  gap: 12px;
}
.icon-button {
  position: relative;
  display: grid;
  width: 38px;
  height: 38px;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  border: 1px solid rgba(187, 132, 111, 0.2);
  border-radius: 50%;
  color: #895c51;
  background: rgba(255, 242, 234, 0.72);
  place-items: center;
}
.icon-button:hover,
.icon-button.active {
  border-color: var(--theme-color);
  color: var(--theme-color-dark);
  background: rgba(255, 244, 237, 0.96);
}
.icon-button.active {
  box-shadow: 0 0 0 3px rgba(226, 148, 100, 0.13);
}
.timer-badge {
  position: absolute;
  right: -5px;
  bottom: -5px;
  max-width: 42px;
  overflow: hidden;
  padding: 2px 4px;
  border: 1px solid rgba(255, 255, 255, 0.82);
  border-radius: 5px;
  color: #fff;
  background: var(--theme-color);
  font-size: 8px;
  line-height: 1.1;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.playback-controls {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 15px;
}
.playback-controls button {
  display: grid;
  width: 40px;
  height: 40px;
  border: 0;
  border-radius: 50%;
  color: #895c51;
  background: rgba(255, 242, 234, 0.9);
  place-items: center;
}
.playback-controls .play-button {
  width: 55px;
  height: 55px;
  color: #fff;
  background: var(--theme-color);
  box-shadow: 0 8px 17px #d97b5450;
}
.playback-controls button:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.rate-options {
  display: flex;
  gap: 3px;
}
.rate-options button {
  min-width: 35px;
  padding: 4px 3px;
  border: 0;
  border-radius: 4px;
  color: #895c51;
  background: transparent;
  font-size: 10px;
}
.rate-options button.active {
  color: #fff;
  background: var(--theme-color);
}
/* 章节目录：面板、标题栏与滚动区由 DrawerShell 提供，这里只管行内排版。 */
.track-count {
  padding: 5px 9px;
  border-radius: 999px;
  color: #b8664e;
  background: #fff0e7;
  font-size: 11px;
  font-weight: 600;
  white-space: nowrap;
}
.track-row {
  display: grid;
  width: 100%;
  height: 54px;
  min-height: 54px;
  grid-template-columns: 37px minmax(0, 1fr) auto 20px;
  align-items: center;
  gap: 8px;
  padding: 0 20px;
  border: 0;
  border-bottom: 1px solid rgba(187, 132, 111, 0.12);
  color: #65433c;
  background: none;
  text-align: left;
}
.track-row:hover,
.track-row.active {
  background: #fff1e9;
}
.track-row.active {
  color: var(--theme-color-dark);
}
.track-row:disabled {
  opacity: 0.45;
}
.track-index {
  color: #a47b6d;
  font: 11px monospace;
}
.track-row strong {
  overflow: hidden;
  font-size: 13px;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.track-row .track-access {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: #a3654c;
  font: 12px/1 "Microsoft YaHei", sans-serif;
}
.track-row .track-access.unlocked {
  color: #5f9079;
}
.track-row .track-access small {
  font-size: 12px;
  font-weight: 500;
}
.desktop-timer-action,
.desktop-settings-action,
.mobile-settings-action {
  display: none;
}
.playlist-action {
  display: grid;
  align-items: center;
}
.timer-menu-backdrop {
  position: fixed;
  z-index: 17;
  inset: 0;
  background: transparent;
}
.timer-menu {
  position: fixed;
  z-index: 18;
  top: 50%;
  left: 50%;
  width: min(390px, calc(100vw - 32px));
  padding: 17px 17px 14px;
  border: 1px solid rgba(224, 191, 174, 0.8);
  border-radius: 18px;
  background: rgba(255, 251, 248, 0.96);
  box-shadow: 0 18px 46px rgba(75, 44, 37, 0.2);
  transform: translate(-50%, -50%);
  backdrop-filter: blur(18px);
}
.timer-popover-enter-active,
.timer-popover-leave-active,
.settings-popover-enter-active,
.settings-popover-leave-active {
  transition:
    transform 0.24s cubic-bezier(0.22, 1, 0.36, 1),
    opacity 0.2s ease;
  will-change: transform, opacity;
}
.timer-popover-enter-from,
.timer-popover-leave-to {
  opacity: 0;
  transform: translate(-50%, -50%) scale(0.96);
}
.timer-popover-enter-to,
.timer-popover-leave-from {
  opacity: 1;
  transform: translate(-50%, -50%) scale(1);
}
.settings-popover-enter-from,
.settings-popover-leave-to {
  opacity: 0;
  transform: translateY(14px) scale(0.96);
}
.settings-popover-enter-to,
.settings-popover-leave-from {
  opacity: 1;
  transform: translateY(0) scale(1);
}
.timer-menu header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-bottom: 12px;
  border-bottom: 1px solid rgba(187, 132, 111, 0.15);
}
.timer-menu header small {
  color: #b59885;
  font: 9px monospace;
  letter-spacing: 0.08em;
}
.timer-menu h3 {
  margin: 4px 0 0;
  color: #57423b;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 18px;
}
.timer-menu header button {
  display: grid;
  width: 31px;
  height: 31px;
  border: 0;
  border-radius: 50%;
  color: #895c51;
  background: #f7ebe4;
  place-items: center;
}
.timer-toggle-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 14px 0 11px;
  border-bottom: 1px solid rgba(187, 132, 111, 0.15);
}
.timer-toggle-row > div {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 3px;
}
.timer-toggle-row strong {
  color: #684a41;
  font-size: 13px;
}
.timer-toggle-row small {
  overflow: hidden;
  color: #ad877a;
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.timer-switch {
  position: relative;
  display: inline-flex;
  width: 45px;
  height: 26px;
  flex: 0 0 auto;
  align-items: center;
  padding: 3px;
  border: 0;
  border-radius: 999px;
  background: #d8c2b8;
  transition: background 0.18s ease;
}
.timer-switch span {
  display: block;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: #fffaf7;
  box-shadow: 0 2px 5px rgba(75, 44, 37, 0.2);
  transition: transform 0.18s ease;
}
.timer-switch.active {
  background: var(--theme-color);
}
.timer-switch.active span {
  transform: translateX(19px);
}
.timer-groups {
  display: grid;
  gap: 14px;
  padding-top: 13px;
}
.timer-group h4 {
  margin: 0;
  color: #a26658;
  font-size: 11px;
  font-weight: 700;
}
.timer-group .timer-options {
  padding-top: 7px;
}
.timer-options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 7px;
  padding-top: 13px;
}
.timer-options button {
  display: flex;
  min-height: 38px;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 0 9px;
  border: 1px solid #ead8cc;
  border-radius: 7px;
  color: #795e53;
  background: rgba(255, 253, 250, 0.8);
  font-size: 11px;
  text-align: left;
}
.timer-options button:hover,
.timer-options button.active {
  border-color: var(--theme-color);
  color: var(--theme-color-dark);
  background: #fff1e8;
}
.timer-options button svg {
  flex: 0 0 auto;
}
.timer-status {
  margin: 8px 0 0;
  color: #ad877a;
  font-size: 10px;
  text-align: right;
}
.desktop-settings-backdrop {
  position: fixed;
  z-index: 17;
  inset: 0;
  background: transparent;
}
.desktop-player-settings {
  box-sizing: border-box;
  position: fixed;
  z-index: 18;
  width: min(300px, calc(100vw - 32px));
  padding: 17px;
  border: 1px solid rgba(224, 191, 174, 0.8);
  border-radius: 16px;
  background: rgba(255, 251, 248, 0.97);
  box-shadow: 0 18px 46px rgba(75, 44, 37, 0.2);
  backdrop-filter: blur(18px);
}
.desktop-player-settings header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-bottom: 12px;
  border-bottom: 1px solid rgba(187, 132, 111, 0.15);
}
.desktop-player-settings header small {
  color: #b59885;
  font: 9px monospace;
  letter-spacing: 0.08em;
}
.desktop-player-settings h3 {
  margin: 4px 0 0;
  color: #57423b;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 18px;
}
.desktop-player-settings header button {
  display: grid;
  width: 31px;
  height: 31px;
  border: 0;
  border-radius: 50%;
  color: #895c51;
  background: #f7ebe4;
  place-items: center;
}
.desktop-player-settings .volume-setting {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 16px;
  color: #a17367;
}
.desktop-player-settings .volume-setting input[type="range"] {
  width: 100%;
  min-width: 0;
  accent-color: var(--theme-color);
}
.desktop-player-settings .volume-setting span {
  min-width: 34px;
  color: #895c51;
  font: 11px monospace;
  text-align: right;
}
.desktop-rate-setting {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 16px;
  color: #795e53;
  font-size: 11px;
}
.playback-setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px solid rgba(187, 132, 111, 0.15);
}
.playback-setting-row > div {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 3px;
}
.playback-setting-row strong {
  color: #684a41;
  font-size: 12px;
}
.playback-setting-row small {
  overflow: hidden;
  color: #ad877a;
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.settings-switch {
  position: relative;
  display: inline-flex;
  width: 45px;
  height: 26px;
  flex: 0 0 auto;
  align-items: center;
  padding: 3px;
  border: 0;
  border-radius: 999px;
  background: #d8c2b8;
  transition: background 0.18s ease;
}
.settings-switch span {
  display: block;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: #fffaf7;
  box-shadow: 0 2px 5px rgba(75, 44, 37, 0.2);
  transition: transform 0.18s ease;
}
.settings-switch.active {
  background: var(--theme-color);
}
.settings-switch.active span {
  transform: translateX(19px);
}
.mobile-timer-entry {
  display: none;
}
@keyframes soft-pulse {
  50% {
    box-shadow: 0 20px 39px rgba(210, 115, 78, 0.38);
    transform: translateY(-2px);
  }
}

.spin {
  animation: audio-spin 0.9s linear infinite;
}
@keyframes audio-spin {
  to {
    transform: rotate(360deg);
  }
}

/* Desktop layout: centered player with an optional queue panel. */
@media (min-width: 801px) {
  .control-row {
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  }
  .control-cluster-start {
    grid-column: 1;
    grid-row: 1;
  }
  .playback-controls {
    grid-column: 1 / -1;
    grid-row: 1;
    justify-self: center;
  }
  .control-cluster-end {
    grid-column: 2;
    grid-row: 1;
  }
  .player-back {
    margin: 0 0 12px 4px;
  }
  .player-main {
    width: min(680px, calc(100% - 40px));
    padding-right: clamp(18px, 3vw, 48px);
    padding-left: clamp(18px, 3vw, 48px);
    border: 1px solid rgba(255, 255, 255, 0.42);
    border-radius: 24px;
    background: rgba(255, 249, 246, 0.7);
    box-shadow: 0 20px 50px rgba(34, 24, 31, 0.24);
    backdrop-filter: blur(24px) saturate(1.08);
  }
  .mobile-player-settings,
  .mobile-settings-action,
  .drawer-close {
    display: none;
  }
  .desktop-timer-action,
  .desktop-settings-action {
    display: grid;
    align-items: center;
  }
}

/* Mobile layout: touch controls and bottom-sheet drawers. */
@media (max-width: 800px) {
  .audio-player-page {
    height: 100dvh;
    min-height: 0;
    max-height: 100dvh;
    padding: calc(8px + max(env(safe-area-inset-top), 24px)) 10px
      calc(10px + max(env(safe-area-inset-bottom), 24px));
  }
  .audio-backdrop {
    position: fixed;
    inset: 0;
  }
  .player-back {
    margin: 0 0 10px;
  }
  .music-player {
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    align-items: center;
    height: auto;
    min-height: 0;
    overflow: hidden;
    border: 0;
    background: none;
  }
  .player-main {
    box-sizing: border-box;
    width: min(640px, 100%);
    max-height: 100%;
    flex: 0 1 auto;
    margin: auto 0;
    overflow: hidden;
    padding: clamp(8px, 2dvh, 24px) 10px clamp(8px, 2dvh, 18px);
    /* overflow-y: auto;
    border: 1px solid rgba(255, 255, 255, 0.55);
    border-radius: 24px;
    background: rgba(255, 248, 242, 0.66);
    box-shadow: 0 18px 35px rgba(86, 47, 38, 0.2);
    backdrop-filter: blur(18px);
    -webkit-backdrop-filter: blur(18px); */
  }
  .drawer-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 2px;
    color: #69453d;
    font-size: 16px;
  }
  .drawer-heading button {
    display: grid;
    width: 34px;
    height: 34px;
    border: 0;
    border-radius: 50%;
    color: #895c51;
    background: rgba(255, 242, 234, 0.9);
    place-items: center;
  }
  .cover-frame {
    width: min(232px, 54vw, 27dvh);
    border-width: 10px;
    border-radius: 16px;
    box-shadow: 0 20px 38px rgba(93, 49, 38, 0.3);
  }
  .audio-purchase-sheet {
    width: 100%;
    max-height: min(86dvh, 640px);
    gap: 12px;
    padding: 10px 14px calc(18px + env(safe-area-inset-bottom));
    border: 1px solid var(--gray-5);
    border-right: 0;
    border-bottom: 0;
    border-left: 0;
    border-radius: 24px 24px 0 0;
    background: var(--gray-1);
    box-shadow: 0 -14px 36px rgba(var(--glass-ink), 0.2);
  }
  .book-meta {
    margin-top: clamp(12px, 2.2dvh, 18px);
  }
  .book-meta p {
    color: #9a5545;
    font-weight: 600;
  }
  .book-meta h2 {
    color: #593b35;
    font-size: clamp(22px, 6vw, 28px);
  }
  .now-playing {
    margin-top: clamp(14px, 2.6dvh, 22px);
    padding: 14px 16px;
    border: 1px solid rgba(255, 255, 255, 0.58);
    border-radius: 17px;
    background: rgba(255, 255, 255, 0.34);
    box-shadow: inset 0 1px rgba(255, 255, 255, 0.45);
    backdrop-filter: blur(10px);
  }
  .now-playing p {
    color: #a65a49;
    font-weight: 600;
  }
  .now-playing h3 {
    color: #5f4038;
  }
  .now-playing span {
    color: #946c60;
  }
  .control-row {
    grid-template-columns: 1fr auto 1fr;
    column-gap: 0;
    min-height: 64px;
    margin-top: 14px;
  }
  .control-cluster-start,
  .control-cluster-end {
    gap: 5px;
  }
  .control-cluster-end {
    margin-left: auto;
  }
  .rate-options {
    display: none;
  }
  .playback-controls {
    grid-column: 2;
    grid-row: 1;
    gap: 12px;
  }
  .playback-controls button {
    width: 42px;
    height: 42px;
  }
  .playback-controls .play-button {
    width: 60px;
    height: 60px;
  }
  .icon-button {
    width: 36px;
    height: 36px;
  }
  .mobile-settings-action {
    display: grid;
    align-items: center;
  }
  .mobile-settings-action {
    grid-column: 1;
    grid-row: 1;
    justify-self: start;
  }
  .playlist-action {
    grid-column: 3;
    grid-row: 1;
    justify-self: end;
  }
  .mobile-settings-action button.active {
    color: #fff;
    background: var(--theme-color);
  }
  .mobile-player-settings {
    display: flex;
    align-items: stretch;
    flex-direction: column;
    gap: 14px;
    padding: 20px 18px calc(18px + env(safe-area-inset-bottom));
  }
  .mobile-player-settings .volume-setting {
    display: flex;
    min-width: 0;
    flex: 1;
    align-items: center;
    gap: 8px;
    color: #a17367;
  }
  .mobile-player-settings .volume-setting input[type="range"] {
    width: 100%;
    min-width: 48px;
    accent-color: var(--theme-color);
  }
  .mobile-player-settings .volume-setting span {
    min-width: 30px;
    color: #895c51;
    font: 11px monospace;
    text-align: right;
  }
  .mobile-rate-options {
    display: flex;
    align-self: center;
    gap: 3px;
  }
  .mobile-rate-options button {
    min-width: 34px;
    padding: 5px 3px;
    border: 0;
    border-radius: 4px;
    color: #895c51;
    background: transparent;
    font-size: 10px;
  }
  .mobile-rate-options button.active {
    color: #fff;
    background: var(--theme-color);
  }
  .mobile-timer-entry {
    display: flex;
    min-width: 0;
    align-items: center;
    gap: 10px;
    width: 100%;
    margin-top: 0;
    padding: 14px 0 0;
    border: 0;
    border-top: 1px solid rgba(187, 132, 111, 0.15);
    color: #795e53;
    background: transparent;
    text-align: left;
  }
  .mobile-timer-entry > span {
    display: flex;
    min-width: 0;
    flex: 1;
    flex-direction: column;
    gap: 3px;
  }
  .mobile-timer-entry strong {
    color: #684a41;
    font-size: 12px;
  }
  .mobile-timer-entry small {
    overflow: hidden;
    color: #ad877a;
    font-size: 10px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .timer-menu {
    top: auto;
    right: 0;
    bottom: 0;
    left: 0;
    width: min(100%, 520px);
    max-height: min(78dvh, 620px);
    overflow-y: auto;
    margin: 0 auto;
    padding: 20px 18px calc(18px + env(safe-area-inset-bottom));
    border-right: 0;
    border-bottom: 0;
    border-left: 0;
    border-radius: 22px 22px 0 0;
    transform: none;
  }
  .timer-popover-enter-from,
  .timer-popover-leave-to {
    transform: translateY(18px);
  }
  .timer-popover-enter-to,
  .timer-popover-leave-from {
    transform: translateY(0);
  }
  .timer-menu .timer-options button {
    min-height: 42px;
  }
  .desktop-player-settings,
  .desktop-settings-backdrop {
    display: none;
  }
}
</style>
