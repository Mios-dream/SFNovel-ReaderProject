<script setup lang="ts">
import { computed } from "vue";
import BookDetailView from "../components/BookDetailView.vue";
import type { BookDetailChapter, MediaType } from "../types";
import { useRemote, useWorkspace } from "../desk";

const remote = useRemote();
const workspace = useWorkspace();

const novel = computed(() => remote.remoteBook.value);
const media = computed(() => remote.remoteMedia.value);
const mediaDetecting = computed(() => remote.remoteMediaDetecting.value);
const mode = computed<MediaType>(() => novel.value?.bookshelfType || "novel");
const onlineActionLabel = computed(() =>
  mode.value === "audio" ? "在线收听" : "在线阅读",
);
const loadingText = computed(() =>
  remote.remoteBookLoading.value ? "正在读取作品详情" : "未找到远程作品",
);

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
    :loading-text="loadingText"
    @primary="startOnline()"
    @select-chapter="selectChapter"
  />
</template>
