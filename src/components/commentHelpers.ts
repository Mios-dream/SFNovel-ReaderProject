/**
 * 评论文本清洗与时间格式化辅助函数，供评论卡片、评论详情与互动弹幕共用。
 */

const SHORT_DATE_FORMATTER = new Intl.DateTimeFormat("zh-CN", {
  month: "numeric",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

const FULL_DATE_FORMATTER = new Intl.DateTimeFormat("zh-CN", {
  year: "numeric",
  month: "numeric",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

/**
 * 清洗上游评论/打赏富文本，将换行标签转为纯文本换行并剥离 HTML 与表情占位标记。
 *
 * @param value 上游返回的原始评论文本。
 * @returns 适合直接插值渲染的纯文本。
 */
export function cleanCommentText(value: string): string {
  return value
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<\/p>/gi, "\n")
    .replace(/<[^>]+>/g, "")
    .replace(/\[em:[^\]]+\]/g, "")
    .replace(/[ \t]+/g, " ")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/**
 * 将评论时间字符串格式化为中文日期时间；无法解析时原样返回。
 *
 * @param value 上游时间字符串。
 * @param withYear 是否包含年份，默认省略年份以节省卡片宽度。
 * @returns 格式化后的时间文案，空输入返回空串。
 */
export function formatCommentDate(value: string, withYear = false): string {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return (withYear ? FULL_DATE_FORMATTER : SHORT_DATE_FORMATTER).format(date);
}
