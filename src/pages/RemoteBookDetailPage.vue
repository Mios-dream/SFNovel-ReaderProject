<script setup lang="ts">
/**
 * 远程作品详情页：仅在当前活动会话归属远程详情时展示作品，避免串用本地书籍会话。
 */
import { computed } from "vue";
import BookDetailView from "../components/BookDetailView.vue";
import type { BookDetailChapter, MediaType } from "../types";
import { useRemote, useWorkspace } from "../desk";

const remote = useRemote();
const workspace = useWorkspace();

const novel = computed(() =>
  remote.isSessionActive() && remote.sessionView.value === "remoteDetail"
    ? remote.remoteBook.value
    : undefined,
);
const media = computed(() => (novel.value ? remote.remoteMedia.value : {}));
const mediaDetecting = computed(
  () => Boolean(novel.value) && remote.remoteMediaDetecting.value,
);
const mode = computed<MediaType>(() => novel.value?.bookshelfType || "novel");
const onlineActionLabel = computed(() =>
  mode.value === "audio" ? "在线收听" : "在线阅读",
);

/** 进入当前远程作品的在线阅读/收听视图。 */
function startOnline(chapterId?: number) {
  const work = novel.value;
  if (!work) return;
  workspace.startOnlineReading(work, mode.value, chapterId);
}

function selectChapter(chapter: BookDetailChapter) {
  startOnline(chapter.id);
}
</script>

<template>
  <BookDetailView
    :work="novel"
    :media="media"
    :media-detecting="mediaDetecting"
    :badge-label="'远程作品'"
    :primary-label="onlineActionLabel"
    loading-text="未找到远程作品"
    @primary="startOnline()"
    @select-chapter="selectChapter"
  />
</template>
