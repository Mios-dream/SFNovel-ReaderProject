/**
 * 月票记录解析、作品聚合与纪念票文案。
 *
 * 上游记录只有 `novelName`、`num`、`logDate`，作品类型藏在标题前缀里；
 * 这里统一解析并把同一作品的多次投递合并成纪念册条目。
 */
import type {
  MediaType,
  Novel,
  TicketLog,
  TicketWork,
  TicketWorkResolution,
} from "../types";

const MEDIA_PREFIXES: Array<[string, MediaType]> = [
  ["轻小说-", "novel"],
  ["有声-", "audio"],
  ["漫画-", "comic"],
];

const DATE_PATTERN = /^\d{4}-\d{2}-\d{2}$/;

/** 去掉媒体前缀，返回作品标题与媒体类型；未知前缀按小说处理。 */
export function parseTicketLogName(novelName: string) {
  const value = novelName.trim();
  for (const [prefix, mediaType] of MEDIA_PREFIXES) {
    if (value.startsWith(prefix) && value.length > prefix.length) {
      return { title: value.slice(prefix.length).trim(), mediaType };
    }
  }
  return { title: value, mediaType: "novel" as MediaType };
}

/**
 * 聚合全部投递记录。
 *
 * 纪念编号按完整投递时间戳升序分配，展示顺序则按最近投递时间戳倒序，
 * 避免同一天内的多笔投递丢失先后顺序；对外保留 `YYYY-MM-DD` 日期字段。
 *
 * @param logs 原始月票投递记录列表。
 * @returns 按最近投递时间倒序排列的作品列表。
 */
export function groupTicketLogs(logs: TicketLog[]): TicketWork[] {
  const grouped = new Map<
    string,
    {
      title: string;
      mediaType: MediaType;
      totalTickets: number;
      firstDate: string;
      lastDate: string;
      firstTimestamp: string;
      lastTimestamp: string;
    }
  >();
  for (const log of logs) {
    const num = Number(log.num);
    const timestamp = log.logDate.trim();
    const date = timestamp.slice(0, 10);
    if (!Number.isFinite(num) || num <= 0 || !DATE_PATTERN.test(date)) continue;
    const { title, mediaType } = parseTicketLogName(log.novelName);
    if (!title) continue;
    const key = `${mediaType}:${title}`;
    let entry = grouped.get(key);
    if (!entry) {
      entry = {
        title,
        mediaType,
        totalTickets: 0,
        firstDate: date,
        lastDate: date,
        firstTimestamp: timestamp,
        lastTimestamp: timestamp,
      };
      grouped.set(key, entry);
    }
    entry.totalTickets += num;
    if (timestamp < entry.firstTimestamp) {
      entry.firstTimestamp = timestamp;
      entry.firstDate = date;
    }
    if (timestamp > entry.lastTimestamp) {
      entry.lastTimestamp = timestamp;
      entry.lastDate = date;
    }
  }

  const chronological = Array.from(grouped.entries()).sort(
    ([keyA, left], [keyB, right]) =>
      left.firstTimestamp.localeCompare(right.firstTimestamp) ||
      left.title.localeCompare(right.title, "zh-CN") ||
      keyA.localeCompare(keyB),
  );
  const works = chronological.map(([key, entry], index) => ({
    work: {
      key,
      title: entry.title,
      mediaType: entry.mediaType,
      totalTickets: entry.totalTickets,
      firstDate: entry.firstDate,
      lastDate: entry.lastDate,
      number: index + 1,
    } satisfies TicketWork,
    lastTimestamp: entry.lastTimestamp,
  }));
  return works
    .sort(
      (left, right) =>
        right.lastTimestamp.localeCompare(left.lastTimestamp) ||
        right.work.totalTickets - left.work.totalTickets ||
        left.work.title.localeCompare(right.work.title, "zh-CN"),
    )
    .map((item) => item.work);
}

/** 将 `YYYY-MM-DD` 格式化为纪念票日期。 */
export function formatTicketDate(date: string) {
  const [year, month, day] = date.split("-");
  if (!year || !month || !day) return date;
  return `${year}年${month}月${day}日`;
}

/** 将 `YYYY-MM` 格式化为月份标签。 */
export function formatTicketMonth(month: string) {
  const [year, value] = month.split("-");
  if (!year || !value) return month;
  return `${year}年${value}月`;
}

/** 将搜索结果中同名、同类型的作品匹配为封面与作者信息。 */
export function matchTicketWork(
  work: TicketWork,
  candidates: Novel[],
): TicketWorkResolution | undefined {
  const matches = candidates.filter(
    (candidate) => (candidate.bookshelfType || "novel") === work.mediaType,
  );
  const title = work.title.trim();
  const compact = (value: string) => value.replace(/\s+/g, "");
  const candidate =
    matches.find((item) => item.novelName.trim() === title) ??
    matches.find((item) => compact(item.novelName) === compact(title));
  if (!candidate) return undefined;
  const author = candidate.authorName?.trim();
  const covers = (candidate.covers ?? []).filter((item) => item.url);
  const preferred =
    covers.find((item) => item.kind === "portrait") ?? covers[0];
  return {
    cover: preferred?.url || candidate.novelCover || undefined,
    author: author && author !== "未知作者" ? author : undefined,
    covers: covers.length ? covers : undefined,
  };
}

/**
 * 生成纪念票导出文件名：按 Unicode 码点安全截断标题并清理系统保留字符。
 *
 * @param work 纪念票对应的作品信息。
 * @param back 是否导出背面图。
 * @returns 带 `.png` 后缀的安全文件名。
 */
export function ticketFileName(work: TicketWork, back = false) {
  const cleaned = work.title.replace(/[\\/:*?"<>|\u0000-\u001f]/g, "_").trim();
  const safe = Array.from(cleaned)
    .slice(0, 32)
    .join("")
    .replace(/[. ]+$/g, "");
  const serial = String(work.number).padStart(6, "0");
  return `月票纪念票-${safe || "作品"}-No.${serial}${back ? "-背面" : ""}.png`;
}
