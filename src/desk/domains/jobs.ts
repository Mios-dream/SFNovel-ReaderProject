/**
 * 下载队列状态域。
 *
 * 维护进行中与历史下载任务列表、实时进度事件订阅以及单任务操作防重入；
 * 暂停与恢复直接采纳后端返回的最新 `Job` 对象，避免原地修改脱离数组的旧引用。
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import type { Job, MediaType, Novel } from "../../types";
import type { Notify } from "../../composables/useToast";
import { nativeErrorMessage } from "../../utils/native";

type UseDeskJobsOptions = {
  notify: Notify;
  refreshLibrary: () => Promise<void>;
  refreshLocalBook: () => Promise<void>;
};

const libraryRefreshStatuses = new Set<Job["status"]>([
  "done",
  "error",
  "paused",
]);

/** 创建下载队列域上下文。 */
export function createJobsDesk({
  notify,
  refreshLibrary,
  refreshLocalBook,
}: UseDeskJobsOptions) {
  const jobs = ref<Job[]>([]);
  const queueOpen = ref(false);
  /** 正在执行暂停、继续或删除命令的任务编号集合，供界面禁用重复点击。 */
  const busyJobIds = ref<Set<string>>(new Set());
  let stopJobListener: (() => void) | undefined;
  let stopLibraryListener: (() => void) | undefined;
  let disposed = false;

  /** 正在下载、排队中或已暂停的未结束任务列表。 */
  const runningJobs = computed(() =>
    jobs.value.filter((job) =>
      ["downloading", "queued", "paused"].includes(job.status),
    ),
  );

  function setJobBusy(jobId: string, busy: boolean) {
    const next = new Set(busyJobIds.value);
    if (busy) next.add(jobId);
    else next.delete(jobId);
    busyJobIds.value = next;
  }

  function upsertJob(job: Job) {
    const index = jobs.value.findIndex((item) => item.id === job.id);
    if (index < 0) jobs.value.unshift(job);
    else jobs.value[index] = job;
  }

  function refreshLibraryViews() {
    void refreshLibrary();
    void refreshLocalBook();
  }

  /**
   * 按内容形态创建下载任务并入队。
   *
   * 三种形态的上游命令参数不同，但「创建 → 入队 → 刷新」是同一段流程，调用方
   * （章节选择弹窗）只需要给出作品与章节编号。
   *
   * @param mode 下载内容形态。
   * @param novel 目标作品信息。
   * @param chapterIds 待下载章节编号列表。
   * @returns 后端创建的下载任务快照。
   */
  async function createDownload(
    mode: MediaType,
    novel: Novel,
    chapterIds: number[],
  ) {
    const job =
      mode === "novel"
        ? await invoke<Job>("create_text_download", {
            novelId: novel.novelId,
            title: novel.novelName,
            chapterIds,
          })
        : mode === "audio"
          ? await invoke<Job>("create_audio_download", {
              novelId: novel.novelId,
              albumId: novel.mediaId,
              title: novel.novelName,
              chapterIds,
            })
          : await invoke<Job>("create_comic_download", {
              comicId: novel.novelId,
              sourcePath: novel.sourcePath,
              title: novel.novelName,
              chapterIds,
            });
    upsertJob(job);
    notify(`已将《${novel.novelName}》加入下载队列`);
    void refreshJobs();
    return job;
  }

  /** 从后端同步全部下载任务快照；不因历史终态任务重复扫描本地书库。 */
  async function refreshJobs() {
    try {
      jobs.value = await invoke<Job[]>("list_download_jobs");
    } catch {
      /* Native runtime may be restarting during development. */
    }
  }

  /** 暂停指定下载任务并用后端返回的最新快照替换队列项。 */
  async function pauseJob(job: Job) {
    if (busyJobIds.value.has(job.id)) return;
    setJobBusy(job.id, true);
    try {
      const updated = await invoke<Job>("pause_download_job", {
        jobId: job.id,
      });
      upsertJob(updated);
    } catch (error) {
      notify(nativeErrorMessage(error, "暂停下载失败"), "error");
    } finally {
      setJobBusy(job.id, false);
    }
  }

  /** 恢复指定下载任务并用后端返回的最新快照替换队列项。 */
  async function resumeJob(job: Job) {
    if (busyJobIds.value.has(job.id)) return;
    setJobBusy(job.id, true);
    try {
      const updated = await invoke<Job>("resume_download_job", {
        jobId: job.id,
      });
      upsertJob(updated);
    } catch (error) {
      notify(nativeErrorMessage(error, "继续下载失败"), "error");
    } finally {
      setJobBusy(job.id, false);
    }
  }

  /** 删除指定下载任务并从当前队列列表移除。 */
  async function deleteJob(job: Job) {
    if (busyJobIds.value.has(job.id)) return;
    setJobBusy(job.id, true);
    try {
      await invoke<void>("delete_download_job", { jobId: job.id });
      jobs.value = jobs.value.filter((item) => item.id !== job.id);
    } catch (error) {
      notify(nativeErrorMessage(error, "删除任务失败"), "error");
    } finally {
      setJobBusy(job.id, false);
    }
  }

  onMounted(() => {
    void listen<Job>("download-progress", (event) => {
      upsertJob(event.payload);
      if (libraryRefreshStatuses.has(event.payload.status))
        refreshLibraryViews();
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stopJobListener = unlisten;
      })
      .catch(() => {
        // The native event bridge is unavailable in browser-only previews.
      });
    void listen<Job>("download-library-update", (event) => {
      upsertJob(event.payload);
      refreshLibraryViews();
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else stopLibraryListener = unlisten;
      })
      .catch(() => {
        // The native event bridge is unavailable in browser-only previews.
      });
    void refreshJobs();
  });

  onBeforeUnmount(() => {
    disposed = true;
    stopJobListener?.();
    stopLibraryListener?.();
  });

  return {
    jobs,
    queueOpen,
    busyJobIds,
    runningJobs,
    createDownload,
    pauseJob,
    resumeJob,
    deleteJob,
  };
}

/** 该域对外暴露的完整上下文；页面只应通过 `useJobs` 取用。 */
export type JobsDesk = ReturnType<typeof createJobsDesk>;
