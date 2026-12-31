/**
 * 作品信息的共用格式化。
 *
 * 这里只放「同一事实只有一种展示规则」的函数。语义不同的同名函数不要合并：
 * 首页的 `formatMetric` 在无数据时返回空串、评论页的取整规则也不同，它们各自
 * 保留在所在页面。
 */

const SOURCE_DATE_FORMATTER = new Intl.DateTimeFormat("zh-CN");
const MONTH_DAY_FORMATTER = new Intl.DateTimeFormat("zh-CN", {
  month: "short",
  day: "numeric",
});
const PURE_DIGITS = /^\d+$/;
const DATE_ONLY_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/;

/**
 * 解析日期字符串或 Unix 时间戳。
 *
 * 纯数字支持 10 位秒级与 13 位毫秒级时间戳，`"0"` 视为缺失；`YYYY-MM-DD` 按本地
 * 自然日构造，避免按 UTC 解析在负时区产生前移一天的问题。
 *
 * @param value 待解析的时间字符串。
 * @returns 合法的 `Date` 实例；无法解析或无效时返回 `undefined`。
 */
function parseDateValue(value: string): Date | undefined {
  const trimmed = value.trim();
  if (!trimmed) return undefined;
  if (PURE_DIGITS.test(trimmed)) {
    const numeric = Number(trimmed);
    if (!Number.isFinite(numeric) || numeric <= 0) return undefined;
    if (trimmed.length === 10) return new Date(numeric * 1000);
    if (trimmed.length === 13) return new Date(numeric);
    return undefined;
  }
  const dateOnly = DATE_ONLY_PATTERN.exec(trimmed);
  if (dateOnly) {
    const year = Number(dateOnly[1]);
    const month = Number(dateOnly[2]);
    const day = Number(dateOnly[3]);
    const local = new Date(year, month - 1, day);
    if (
      local.getFullYear() === year &&
      local.getMonth() === month - 1 &&
      local.getDate() === day
    ) {
      return local;
    }
    return undefined;
  }
  const date = new Date(trimmed);
  return Number.isNaN(date.getTime()) ? undefined : date;
}

/**
 * 裁剪指标小数位：绝对值达到 100 后不再保留小数，否则保留一位并去掉末尾 `.0`。
 *
 * @param value 已按单位缩放后的数值。
 * @returns 适合直接拼接单位的文本。
 */
export function trimMetric(value: number): string {
  return Math.abs(value) >= 100
    ? value.toFixed(0)
    : value.toFixed(1).replace(/\.0$/, "");
}

/**
 * 把阅读量等大数字缩写为「亿 / 万」，非法或缺失值返回 `--`。
 *
 * @param value 原始计数值。
 * @returns 面向界面展示的简写文本。
 */
export function formatMetric(value?: number): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return "--";
  const absolute = Math.abs(value);
  if (absolute >= 100_000_000) {
    return `${trimMetric(value / 100_000_000)}亿`;
  }
  if (absolute >= 10_000) {
    return `${trimMetric(value / 10_000)}万`;
  }
  return Math.round(value).toLocaleString("zh-CN");
}

/**
 * 返回评分对应的色调类名，用于详情页分数徽标。
 *
 * @param value 作品评分；非有限数值返回 `"score-unknown"`。
 * @returns 评分等级 CSS 类名。
 */
export function scoreToneClass(value?: number): string {
  if (typeof value !== "number" || !Number.isFinite(value))
    return "score-unknown";
  if (value >= 9) return "score-excellent";
  if (value >= 8) return "score-good";
  if (value >= 6) return "score-average";
  return "score-low";
}

/**
 * 把上游日期或时间戳转成本地化日期；无法解析时原样返回，缺失时返回 `--`。
 *
 * @param value 原始日期字符串。
 * @returns 本地化日期文本或回退文本。
 */
export function formatSourceDate(value?: string): string {
  if (!value) return "--";
  const date = parseDateValue(value);
  return date ? SOURCE_DATE_FORMATTER.format(date) : value;
}

/**
 * 格式化列表里的「几月几日」，支持 ISO 字符串及 10/13 位 Unix 时间戳。
 *
 * 缺失、`"0"` 或无法解析时统一返回「未知时间」。
 *
 * @param value 原始日期或时间戳字符串。
 * @returns 简短的月日文本。
 */
export function formatMonthDay(value?: string): string {
  if (!value) return "未知时间";
  const date = parseDateValue(value);
  return date ? MONTH_DAY_FORMATTER.format(date) : "未知时间";
}
