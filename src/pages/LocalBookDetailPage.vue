<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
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

const book = computed(() => library.localBook.value);
const detailWork = computed(() => remote.remoteBook.value);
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
    !remote.remoteMedia.value[selectedMedia.value],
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

async function openLocalSession() {
  const local = book.value;
  if (!local) return;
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

/** 在完整目录里找到与本地音轨对应的下标。 */
function localAudioIndex(chapter: BookDetailChapter) {
  const tracks = book.value?.audioTracks ?? [];
  if (!tracks.length) return undefined;
  const fullTitle = chapter.volume
    ? `${chapter.volume} - ${chapter.title}`
    : chapter.title;
  let index = tracks.findIndex((track) => track.title === fullTitle);
  if (index < 0)
    index = tracks.findIndex(
      (track) =>
        track.title === chapter.title ||
        track.title.endsWith(` - ${chapter.title}`),
    );
  return index >= 0 ? index : undefined;
}

function isLocalChapterDownloaded(
  media: MediaType,
  chapter: BookDetailChapter,
) {
  if (media === "novel") return textChapterIds.value.has(chapter.id);
  if (media === "comic") return comicChapterIds.value.has(chapter.id);
  return localAudioIndex(chapter) !== undefined;
}

async function readChapter(chapterId: number) {
  await library.openLocalChapter(chapterId);
  if (library.localChapter.value) await workspace.navigate("reader");
}

async function playAudio(trackIndex: number) {
  library.openLocalAudioPlayer(trackIndex);
  if (book.value?.audioTracks.length) await workspace.navigate("audioPlayer");
}

async function readComicChapter(chapterId: number) {
  await library.openLocalComicChapter(chapterId);
  if (library.localComicChapter.value) await workspace.navigate("comicReader");
}

function openDownload() {
  const work = detailWork.value;
  if (work) void picker.openChapterPicker(work, selectedMedia.value);
}

function startReading() {
  const media = selectedMedia.value;
  if (media === "comic") {
    const firstChapter = book.value?.comicChapters[0];
    if (firstChapter) void readComicChapter(firstChapter.id);
    else openDownload();
    return;
  }
  if (media === "audio") {
    if (mediaCounts.value.audio > 0) void playAudio(0);
    else openDownload();
    return;
  }
  const saved = book.value
    ? readReadingProgress(readingProgressKey("local", book.value.name))
    : undefined;
  if (saved && textChapterIds.value.has(saved.chapterId)) {
    void readChapter(saved.chapterId);
    return;
  }
  const firstChapter = book.value?.chapterVolumes[0]?.chapters[0];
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
  library.exportBook(format);
}

async function loadRouteBook() {
  const name = route.params.name;
  if (typeof name !== "string" || !name) {
    await router.replace("/library");
    return;
  }
  if (library.localBook.value?.name !== name) {
    const loadedBook = await library.loadLocalBook(name);
    if (!loadedBook) {
      await router.replace("/library");
      return;
    }
  }
  exportModalOpen.value = false;
  await openLocalSession();
}

onMounted(() => void loadRouteBook());
watch(
  () => route.params.name,
  () => void loadRouteBook(),
);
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
