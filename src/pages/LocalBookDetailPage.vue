<script setup lang="ts">
/**
 * 本地作品详情页：加载路由指定书目的本地清单与在线增强信息，并协调离线/在线阅读与导出。
 */
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { readReadingProgress, readingProgressKey } from "../utils/cache";
import BookDetailView from "../components/BookDetailView.vue";
import ExportModal from "../components/ExportModal.vue";
import { showToast } from "../composables/useToast";
import { useLibrary, usePicker, useRemote, useWorkspace } from "../desk";
import { novelFromLocalWork } from "../desk/domains/library";
import type {
  BookDetailChapter,
  BookDetailVolume,
  ExportFormat,
  MediaType,
  Novel,
} from "../types";

const library = useLibrary();
const picker = usePicker();
const remote = useRemote();
const workspace = useWorkspace();
const route = useRoute();
const router = useRouter();

const routeBookName = computed(() =>
  typeof route.params.name === "string" ? route.params.name : "",
);
/** 当前已完成加载且与路由匹配的书名，防止切书瞬间闪现上一本书的远端详情。 */
const readyBookName = ref("");
let loadToken = 0;
let unmounted = false;

const book = computed(() =>
  library.localBook.value?.name === routeBookName.value
    ? library.localBook.value
    : undefined,
);
const detailWork = computed(() => {
  if (
    !routeBookName.value ||
    readyBookName.value !== routeBookName.value ||
    !book.value ||
    !remote.isSessionActive() ||
    remote.sessionView.value !== "libraryDetail"
  ) {
    return undefined;
  }
  return remote.remoteBook.value;
});
const exporting = library.exportingFormat;
const exportModalOpen = ref(false);
const mediaTypes: MediaType[] = ["novel", "audio", "comic"];

const selectedMedia = computed<MediaType>(
  () => detailWork.value?.bookshelfType || "novel",
);
const textChapterIds = computed(
  () =>
    new Set(
      (book.value?.chapterVolumes ?? []).flatMap((volume) =>
        volume.chapters.map((chapter) => chapter.id),
      ),
    ),
);
const comicChapterIds = computed(
  () => new Set((book.value?.comicChapters ?? []).map((chapter) => chapter.id)),
);
/** 预计算本地音轨标题到下标的映射，避免目录渲染时线性扫描。 */
const localAudioIndexMap = computed(() => {
  const exact = new Map<string, number>();
  const suffix = new Map<string, number>();
  const tracks = book.value?.audioTracks ?? [];
  tracks.forEach((track, index) => {
    if (!exact.has(track.title)) exact.set(track.title, index);
    const separator = track.title.lastIndexOf(" - ");
    const shortTitle =
      separator >= 0 ? track.title.slice(separator + 3) : track.title;
    if (!suffix.has(shortTitle)) suffix.set(shortTitle, index);
  });
  return { exact, suffix };
});
const mediaCounts = computed<Record<MediaType, number>>(() => ({
  novel: textChapterIds.value.size,
  audio: book.value?.audioTracks.length ?? 0,
  comic: comicChapterIds.value.size,
}));
const currentLocalCount = computed(() => mediaCounts.value[selectedMedia.value]);
const canExportCurrentMedia = computed(() => currentLocalCount.value > 0);

/** 在线目录与缓存都不可用时展示本地已下载章节，保证离线也能进入本地阅读。 */
const fallbackVolumes = computed<BookDetailVolume[]>(() => {
  const local = book.value;
  if (!local) return [];
  if (selectedMedia.value === "novel") {
    return local.chapterVolumes.map((volume) => ({
      title: volume.volume,
      chapters: volume.chapters.map((chapter) => ({
        id: chapter.id,
        title: chapter.title,
        downloaded: true,
      })),
    }));
  }
  if (selectedMedia.value === "comic") {
    if (!local.comicChapters.length) return [];
    return [
      {
        title: "",
        chapters: local.comicChapters.map((chapter) => ({
          id: chapter.id,
          title: chapter.title,
          cover: chapter.cover,
          downloaded: true,
        })),
      },
    ];
  }
  if (!local.audioTracks.length) return [];
  return [
    {
      title: "",
      chapters: local.audioTracks.map((track, index) => ({
        id: index,
        title: track.title,
        downloaded: true,
      })),
    },
  ];
});

const EXPORT_ACTIONS: Record<MediaType, string> = {
  novel: "导出小说",
  audio: "导出有声",
  comic: "导出漫画",
};
const exportActionLabel = computed(
  () => EXPORT_ACTIONS[selectedMedia.value],
);
const primaryLabel = computed(() => {
  if (currentLocalCount.value > 0) {
    return selectedMedia.value === "comic"
      ? "阅读漫画"
      : selectedMedia.value === "audio"
        ? "播放有声"
        : "开始阅读";
  }
  return selectedMedia.value === "comic"
    ? "下载漫画"
    : selectedMedia.value === "audio"
      ? "下载有声"
      : "下载小说";
});
const primaryDisabled = computed(
  () =>
    currentLocalCount.value === 0 &&
    !remote.remoteMedia.value[selectedMedia.value]?.novelId,
);

function preferredMediaType(local: NonNullable<typeof book.value>): MediaType {
  if (local.novel) return "novel";
  if (local.audio) return "audio";
  if (local.comic) return "comic";
  return "novel";
}

/** 为本地清单中的每种已下载媒体建立可探测的远端作品对象。 */
function localSeedMedia(local: NonNullable<typeof book.value>) {
  const seed: Partial<Record<MediaType, Novel>> = {};
  for (const media of mediaTypes) {
    const work = local[media];
    if (work?.id) seed[media] = novelFromLocalWork(work, media);
  }
  return seed;
}

/** 建立与当前本地书籍对应的详情会话，复用在线元数据、目录与评论能力。 */
async function openLocalSession(local: NonNullable<typeof book.value>) {
  const preferred = preferredMediaType(local);
  const seed = localSeedMedia(local);
  const base =
    seed[preferred] ??
    seed.novel ??
    seed.audio ??
    seed.comic ?? {
      novelId: 0,
      novelName: local.name,
      authorName: "未知作者",
      novelCover: "",
      lastUpdateTime: "",
      bookshelfType: preferred,
    };
  await remote.openLocalBookDetail(local.name, base, seed);
}

/** 通过预计算索引表 O(1) 查找目录章节对应的本地音轨下标。 */
function localAudioIndex(chapter: BookDetailChapter) {
  const fullTitle = chapter.volume
    ? `${chapter.volume} - ${chapter.title}`
    : chapter.title;
  return (
    localAudioIndexMap.value.exact.get(fullTitle) ??
    localAudioIndexMap.value.exact.get(chapter.title) ??
    localAudioIndexMap.value.suffix.get(chapter.title)
  );
}

function isLocalChapterDownloaded(
  media: MediaType,
  chapter: BookDetailChapter,
) {
  if (media === "novel") return textChapterIds.value.has(chapter.id);
  if (media === "comic") return comicChapterIds.value.has(chapter.id);
  return localAudioIndex(chapter) !== undefined;
}

/** 读取本地文字章节并在加载成功后进入阅读页。 */
async function readChapter(chapterId: number) {
  const chapter = await library.openLocalChapter(chapterId);
  if (chapter && !unmounted) await workspace.navigate("reader");
}

/** 定位本地音轨并在有可播放曲目时进入音频播放页。 */
async function playAudio(trackIndex: number) {
  library.openLocalAudioPlayer(trackIndex);
  if (book.value?.audioTracks.length && !unmounted) {
    await workspace.navigate("audioPlayer");
  }
}

/** 读取本地漫画章节并在加载成功后进入漫画阅读页。 */
async function readComicChapter(chapterId: number) {
  const chapter = await library.openLocalComicChapter(chapterId);
  if (chapter && !unmounted) await workspace.navigate("comicReader");
}

function openDownload() {
  const work = detailWork.value;
  if (work?.novelId) void picker.openChapterPicker(work, selectedMedia.value);
}

/** 触发主按钮：优先续读本地已下载章节，若无本地章节则打开章节下载器。 */
function startReading() {
  const media = selectedMedia.value;
  if (media === "comic") {
    const savedComic = book.value
      ? readReadingProgress(
          readingProgressKey("local", `comic:${book.value.name}`),
        )
      : undefined;
    if (savedComic && comicChapterIds.value.has(savedComic.chapterId)) {
      void readComicChapter(savedComic.chapterId);
      return;
    }
    const firstChapter = book.value?.comicChapters[0];
    if (firstChapter) void readComicChapter(firstChapter.id);
    else openDownload();
    return;
  }
  if (media === "audio") {
    const trackCount = book.value?.audioTracks.length ?? 0;
    if (trackCount > 0) {
      const savedAudio = book.value
        ? readReadingProgress(
            readingProgressKey("local", `audio:${book.value.name}`),
          )
        : undefined;
      const targetIndex =
        savedAudio &&
        savedAudio.chapterId >= 0 &&
        savedAudio.chapterId < trackCount
          ? savedAudio.chapterId
          : 0;
      void playAudio(targetIndex);
    } else {
      openDownload();
    }
    return;
  }
  const saved = book.value
    ? readReadingProgress(readingProgressKey("local", book.value.name))
    : undefined;
  if (saved && textChapterIds.value.has(saved.chapterId)) {
    void readChapter(saved.chapterId);
    return;
  }
  const firstChapter = book.value?.chapterVolumes.find(
    (volume) => volume.chapters.length > 0,
  )?.chapters[0];
  if (firstChapter) void readChapter(firstChapter.id);
  else openDownload();
}

function startOnlineReading(chapter: BookDetailChapter) {
  const work = detailWork.value;
  if (!work?.novelId) {
    showToast("缺少在线书籍信息，无法在线阅读", "error");
    return;
  }
  workspace.startOnlineReading(work, selectedMedia.value, chapter.id);
}

function selectChapter(chapter: BookDetailChapter) {
  const media = selectedMedia.value;
  if (!isLocalChapterDownloaded(media, chapter)) {
    startOnlineReading(chapter);
    return;
  }
  if (media === "novel") {
    void readChapter(chapter.id);
    return;
  }
  if (media === "audio") {
    const index = localAudioIndex(chapter);
    if (index !== undefined) void playAudio(index);
    return;
  }
  void readComicChapter(chapter.id);
}

function exportCurrentMedia() {
  if (canExportCurrentMedia.value) exportModalOpen.value = true;
}

function exportFormat(format: ExportFormat) {
  exportModalOpen.value = false;
  void library.exportBook(format);
}

/** 按单调请求令牌加载路由对应的本地书籍与详情会话，淘汰过期切书响应。 */
async function loadRouteBook() {
  const token = ++loadToken;
  const name = routeBookName.value;
  exportModalOpen.value = false;
  if (!name) {
    readyBookName.value = "";
    await router.replace("/library");
    return;
  }
  if (readyBookName.value !== name) {
    readyBookName.value = "";
  }
  let local =
    library.localBook.value?.name === name ? library.localBook.value : undefined;
  if (!local) {
    local = await library.loadLocalBook(name);
    if (unmounted || token !== loadToken) return;
    if (!local) {
      await router.replace("/library");
      return;
    }
  }
  await openLocalSession(local);
  if (unmounted || token !== loadToken) return;
  readyBookName.value = name;
}

watch(routeBookName, () => void loadRouteBook(), { immediate: true });
onBeforeUnmount(() => {
  unmounted = true;
  loadToken += 1;
});
</script>

<template>
  <BookDetailView
    :work="detailWork"
    :media="remote.remoteMedia.value"
    :media-detecting="remote.remoteMediaDetecting.value"
    :badge-label="'本地作品'"
    :primary-label="primaryLabel"
    :primary-disabled="primaryDisabled"
    :download-label="currentLocalCount > 0 ? '补充下载' : '下载'"
    :show-export="true"
    :export-label="exportActionLabel"
    :export-disabled="!canExportCurrentMedia"
    :exporting="Boolean(exporting)"
    :show-downloaded="true"
    :is-downloaded="isLocalChapterDownloaded"
    :fallback-volumes="fallbackVolumes"
    loading-text="正在读取本地书籍"
    @primary="startReading"
    @export="exportCurrentMedia"
    @select-chapter="selectChapter"
  />
  <ExportModal
    :open="exportModalOpen"
    :media="selectedMedia"
    :text-chapter-count="mediaCounts.novel"
    :audio-chapter-count="mediaCounts.audio"
    :comic-chapter-count="mediaCounts.comic"
    :exporting="exporting"
    @close="exportModalOpen = false"
    @export="exportFormat"
  />
</template>
