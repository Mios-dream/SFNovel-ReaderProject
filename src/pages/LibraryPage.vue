<script setup lang="ts">
/**
 * 本地书库页：展示活动中的下载进度与本地已保存作品列表，并支持管理删除与目录打开。
 */
import { onBeforeUnmount, watch } from "vue";
import {
  BookOpen,
  ChevronRight,
  FileText,
  FolderOpen,
  Headphones,
  LibraryBig,
  Pause,
  Play,
  Settings2,
  Trash2,
} from "@lucide/vue";
import PageFrame from "../components/PageFrame.vue";
import type { Book } from "../types";

import { useJobs, useLibrary, useWorkspace } from "../desk";
import { formatMonthDay } from "../utils/format";

const jobs = useJobs();
const library = useLibrary();
const workspace = useWorkspace();

let openBookToken = 0;
let unmounted = false;

/** 打开指定本地作品详情，并发点击只认最后一次请求且卸载后取消跳转。 */
async function openBook(book: Book) {
  const token = ++openBookToken;
  if (!(await library.loadLocalBook(book.name))) return;
  if (unmounted || token !== openBookToken) return;
  await workspace.navigate("libraryDetail", book.name);
}

async function openDiscover() {
  await workspace.navigate("discover");
}

watch(
  () => library.books.value.length,
  (count) => {
    if (count === 0) library.libraryManaging.value = false;
  },
);

onBeforeUnmount(() => {
  unmounted = true;
  openBookToken += 1;
  library.libraryManaging.value = false;
});
</script>

<template>
  <PageFrame>
    <main class="library-page">
      <section class="section-head library-head">
        <div>
          <p class="eyebrow">LOCAL LIBRARY</p>
          <h2>
            {{
              library.books.value.length
                ? `共 ${library.books.value.length} 本本地作品`
                : "本地书库"
            }}
          </h2>
        </div>
        <div class="library-actions">
          <button
            type="button"
            class="open-download-button"
            :disabled="library.openingDownloadDirectory.value"
            aria-label="打开下载目录"
            title="打开下载目录"
            @click="library.openDownloadDirectory"
          >
            <FolderOpen :size="17" /><span>{{
              library.openingDownloadDirectory.value ? "正在打开" : "打开下载目录"
            }}</span>
          </button>
          <button
            type="button"
            class="manage-button"
            :class="{ active: library.libraryManaging.value }"
            :disabled="!library.books.value.length"
            :aria-label="library.libraryManaging.value ? '完成管理' : '管理本地作品'"
            :title="library.libraryManaging.value ? '完成管理' : '管理本地作品'"
            @click="library.libraryManaging.value = !library.libraryManaging.value"
          >
            <Settings2 :size="17" /><span>{{
              library.libraryManaging.value ? "完成管理" : "管理"
            }}</span>
          </button>
        </div>
      </section>
      <section
        v-if="jobs.runningJobs.value.length"
        class="library-downloads glass"
      >
        <div class="library-downloads-head">
          <strong>下载进度</strong
          ><span>{{ jobs.runningJobs.value.length }} 个任务</span>
        </div>
        <article
          v-for="job in jobs.runningJobs.value"
          :key="job.id"
          class="library-download-row"
        >
          <div class="library-download-title">
            <span>{{ job.title }}</span
            ><small>{{ job.message }}</small>
          </div>
          <div class="progress">
            <i :style="{ width: `${job.progress}%` }"></i>
          </div>
          <button
            v-if="job.status === 'paused'"
            type="button"
            class="text-button"
            title="继续下载"
            :disabled="jobs.busyJobIds.value.has(job.id)"
            @click="jobs.resumeJob(job)"
          >
            <Play :size="14" />继续下载</button
          ><button
            v-else-if="job.status === 'downloading' || job.status === 'queued'"
            type="button"
            class="text-button"
            title="暂停下载"
            :disabled="jobs.busyJobIds.value.has(job.id)"
            @click="jobs.pauseJob(job)"
          >
            <Pause :size="14" />暂停
          </button>
        </article>
      </section>
      <section
        v-if="library.books.value.length"
        class="library-grid"
        :class="{ managing: library.libraryManaging.value }"
      >
        <article
          v-for="book in library.books.value"
          :key="book.name"
          class="library-card glass glass-flat clickable-card"
          role="button"
          tabindex="0"
          @click="openBook(book)"
          @keydown.enter.self="openBook(book)"
          @keydown.space.self.prevent="openBook(book)"
        >
          <span class="library-cover"
            ><img
              v-if="book.cover"
              :src="book.cover"
              :alt="`${book.name} 封面`" /><BookOpen v-else :size="34"
          /></span>
          <button
            v-if="library.libraryManaging.value"
            type="button"
            class="delete-badge"
            :aria-label="`删除 ${book.name}`"
            title="删除本地内容"
            @click.stop="library.deleteBook(book)"
          >
            <Trash2 :size="15" /><span>删除</span>
          </button>
          <div class="library-info">
            <div>
              <strong>{{ book.name }}</strong
              ><small v-if="book.author" class="library-author">{{
                book.author
              }}</small
              ><small class="library-updated"
                >最近写入 {{ formatMonthDay(book.updatedAt) }}</small
              >
            </div>
            <div class="format-icons" aria-label="已下载格式">
              <span
                v-if="book.formats.text"
                class="format-text"
                title="已下载文字小说"
                ><FileText :size="15"
              /></span>
              <span
                v-if="book.formats.audio"
                class="format-audio"
                title="已下载有声内容"
                ><Headphones :size="15"
              /></span>
              <span
                v-if="book.formats.comic"
                class="format-comic"
                title="已下载漫画"
                ><BookOpen :size="15"
              /></span>
            </div>
          </div>
        </article>
      </section>
      <div v-else class="empty-state tall">
        <LibraryBig :size="32" />
        <p>书库还是空的</p>
        <button type="button" class="text-button" @click="openDiscover">
          去搜索小说 <ChevronRight :size="16" />
        </button>
      </div>
    </main>
  </PageFrame>
</template>

<style scoped>
.library-page {
  min-width: 0;
  height: 100%;
  padding: 0 18px 28px;
  overflow-y: auto;
  background-color: var(--background-color);
  scrollbar-gutter: stable;
}
.section-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 12px;
  margin: 33px 0 15px;
}
.library-head {
  margin-top: 7px;
}
.eyebrow {
  margin: 0 0 6px;
  color: #b08072;
  font: 10px monospace;
  letter-spacing: 0.1em;
}
.section-head h2 {
  margin: 0;
  color: #69453d;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 20px;
}
.library-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.manage-button,
.open-download-button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 34px;
  padding: 0 12px;
  border: 1px solid color-mix(in srgb, var(--brand-6) 50%, var(--gray-4));
  border-radius: 10px;
  color: color-mix(in srgb, var(--brand-11) 45%, var(--gray-11));
  background: rgba(var(--glass-tint), 0.78);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  transition:
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    border-color var(--duration-fast) var(--ease-out);
}
.open-download-button:hover:not(:disabled) {
  border-color: var(--brand-9);
  color: var(--on-brand);
  background: var(--brand-9);
}
.manage-button:hover:not(:disabled),
.manage-button.active {
  border-color: var(--danger-9);
  color: #fff;
  background: var(--danger-9);
}
.manage-button:disabled,
.open-download-button:disabled,
.text-button:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.manage-button:focus-visible,
.open-download-button:focus-visible,
.text-button:focus-visible,
.delete-badge:focus-visible {
  outline: 2px solid var(--theme-color);
  outline-offset: 2px;
}
.library-downloads {
  margin: 0 0 15px;
  padding: 13px 15px;
  border-radius: 14px;
}
.library-downloads-head,
.library-download-row {
  display: flex;
  align-items: center;
  gap: 10px;
}
.library-downloads-head {
  justify-content: space-between;
  margin-bottom: 9px;
  color: #80594f;
  font-size: 13px;
}
.library-downloads-head span,
.library-download-title small {
  color: #ae877a;
  font-size: 11px;
}
.library-download-row {
  padding: 8px 0;
  border-top: 1px solid rgba(166, 100, 76, 0.12);
}
.library-download-title {
  display: grid;
  min-width: 150px;
  gap: 2px;
}
.library-download-title span {
  overflow: hidden;
  color: #65433c;
  font-size: 12px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.library-download-row .progress {
  flex: 1;
}
.progress {
  height: 5px;
  overflow: hidden;
  border-radius: 99px;
  background: #f1ded5;
}
.progress i {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--theme-color);
  transition: width 0.35s;
}
.text-button {
  display: flex;
  align-items: center;
  border: 0;
  color: var(--theme-color-dark);
  background: none;
  font-weight: 600;
}
.library-download-row .text-button {
  flex: 0 0 auto;
  gap: 4px;
  font-size: 11px;
}
.library-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 14px;
}
.library-card {
  position: relative;
  display: grid;
  grid-template-columns: 74px 1fr;
  align-items: center;
  gap: 12px;
  min-width: 0;
  padding: 10px;
  border-radius: 15px;
}
.library-grid.managing .library-card {
  border-color: color-mix(in srgb, var(--danger-9) 42%, transparent);
}
.clickable-card {
  cursor: pointer;
}
.clickable-card:focus-visible {
  outline: 2px solid var(--theme-color);
  outline-offset: 2px;
}
.library-cover {
  display: grid;
  width: 74px;
  height: 104px;
  overflow: hidden;
  border-radius: 9px;
  color: var(--theme-color-dark);
  background: #ffe7d8;
  box-shadow: 0 7px 12px rgba(137, 76, 55, 0.1);
  place-items: center;
}
.library-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.library-info {
  height: 90%;
  display: flex;
  flex-direction: column;
  justify-content: space-around;
  min-width: 0;
  gap: 5px;
}
.library-info strong {
  display: -webkit-box;
  overflow: hidden;
  color: #65433c;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 16px;
  line-height: 1.35;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.library-info small {
  color: #b18b7e;
  font-size: 11px;
}
.library-author {
  display: none;
}
.format-icons {
  display: flex;
  align-items: center;
  gap: 5px;
  margin-top: 3px;
}
.format-icons span {
  display: grid;
  width: 23px;
  height: 23px;
  border: 1px solid #ecd2c5;
  border-radius: 6px;
  place-items: center;
}
.format-icons .format-text {
  border-color: #ecd2c5;
  color: #a66d59;
  background: #fff8f4;
}
.format-icons .format-audio {
  border-color: #e5bec0;
  color: #a6535c;
  background: #fdf1f0;
}
.format-icons .format-comic {
  border-color: #d9c5df;
  color: #735383;
  background: #f4eef8;
}
.delete-badge {
  position: absolute;
  top: 10px;
  right: 10px;
  z-index: 3;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 26px;
  padding: 0 8px;
  border: 0;
  border-radius: 8px;
  color: #fff;
  background: var(--danger-9);
  box-shadow: 0 4px 9px rgba(var(--glass-ink), 0.18);
  font-size: 12px;
  font-weight: 600;
  line-height: 1;
}
.delete-badge:hover {
  background: var(--danger-10);
}
.empty-state {
  display: grid;
  min-height: 195px;
  gap: 9px;
  border: 1px dashed #e6bca7;
  border-radius: 15px;
  color: #b28c81;
  background: rgba(255, 250, 247, 0.25);
  font-size: 13px;
  justify-items: center;
  place-content: center;
}
.empty-state p {
  margin: 0;
}
.empty-state.tall {
  min-height: 380px;
}

@media (max-width: 1150px) {
  .library-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@media (max-width: 760px) {
  .library-page {
    height: auto;
    padding: 10px 0 0;
    overflow: visible;
  }

  .library-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 18px 12px;
  }
  .library-card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 7px;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
    backdrop-filter: none;
  }
  .library-cover {
    width: 100%;
    height: auto;
    aspect-ratio: 3 / 4;
    border-radius: 10px;
    box-shadow: none;
  }
  .library-cover svg {
    width: 22px;
    height: 22px;
  }
  .library-info {
    display: block;
    height: auto;
  }
  .library-info strong {
    min-height: 2.7em;
    font-size: 13px;
    line-height: 1.35;
  }
  .library-author {
    display: block;
    overflow: hidden;
    margin-top: 2px;
    font-size: 12px;
    line-height: 1.35;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .library-updated {
    display: none;
  }
  .format-icons {
    position: absolute;
    top: 7px;
    left: 7px;
    z-index: 2;
    gap: 3px;
    margin: 0;
  }
  .format-icons span {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    box-shadow: 0 3px 10px rgba(94, 61, 49, 0.16);
  }
  .format-icons svg {
    width: 16px;
    height: 16px;
  }
  .format-icons .format-text {
    display: none;
  }
  .format-icons .format-audio {
    color: #a6535c;
    background: #fdf1f0;
  }
  .format-icons .format-comic {
    color: #735383;
    background: #f4eef8;
  }
  .delete-badge {
    top: 7px;
    right: 7px;
    height: 28px;
    padding: 0 7px;
    border-radius: 8px;
  }
  .library-head {
    align-items: center;
    flex-wrap: wrap;
  }
  .library-actions {
    margin-left: auto;
  }
  .manage-button,
  .open-download-button {
    justify-content: center;
    width: 40px;
    min-height: 40px;
    padding: 0;
    border-radius: 12px;
  }
  .manage-button span,
  .open-download-button span {
    display: none;
  }
  .library-download-row {
    flex-wrap: wrap;
  }
  .library-download-title,
  .library-download-row .progress {
    flex-basis: 100%;
  }
  .library-download-row .text-button {
    min-height: 32px;
    margin-left: auto;
    padding: 0 8px;
    border-radius: 7px;
    background: #fff0e7;
  }
}
@media (prefers-reduced-motion: reduce) {
  .manage-button,
  .open-download-button,
  .progress i,
  .delete-badge {
    transition: none;
  }
}
</style>
