/**
 * 文本折行工具。
 *
 * 使用 Canvas 的 `measureText` 做纯计算，不接触真实 DOM 布局，
 * 因此不会触发强制回流。算法采用逐 token 累积的贪心策略：
 * - 中文/标点：任意字符间可断行；
 * - 拉丁字母与数字：保持单词完整，超长单词再按字符硬拆；
 * - 空格、全角空格归入前一个 token，使其可以悬在行尾；
 * - 简化版禁则处理：避免收尾标点出现在行首、开引号出现在行尾。
 */

/** 可视为空白的单个字符（含全角空格）。 */
const SPACE_PATTERN = /[ \t\u3000]/;

/** 锚定的纯空白 token 匹配，避免把含尾随空格的单词误判为空白。 */
const ONLY_SPACE_PATTERN = /^[ \t\u3000]+$/;

/** 拉丁单词字符：字母与数字。 */
const WORD_PATTERN = /[A-Za-z0-9]/;

/** 不应出现在行首的收尾类与延续类标点。 */
const NO_LINE_START = new Set(
  Array.from(
    "!%),.:;?]}\u3001\u3002\uff0c\uff0e\uff1a\uff1b\uff1f\uff01\uff09\u300d\u300f\u3011\u300b\u3009\uff3d\u2019\u201d\uff5d\u3015\u203a\u2026\u2014\uff5e",
  ),
);

/** 不应出现在行尾的开引类标点。 */
const NO_LINE_END = new Set(
  Array.from("([{\u3008\u300a\u300c\u300e\uff08\u3010\u2018\u201c\uff3b\uff5b\u3014\u2039"),
);

type GraphemeSegmenter = {
  segment(input: string): Iterable<{ segment: string }>;
};

type IntlWithSegmenter = typeof Intl & {
  Segmenter?: new (
    locales?: string,
    options?: { granularity: "grapheme" },
  ) => GraphemeSegmenter;
};

let sharedContext: CanvasRenderingContext2D | undefined;
let graphemeSegmenter: GraphemeSegmenter | null | undefined;

/**
 * 按字素簇拆分文本，避免将组合 Emoji 或带变音符的字符从中间拆断。
 * 运行环境不支持 `Intl.Segmenter` 时回退到 `Array.from`。
 *
 * @param text 待拆分的文本。
 * @returns 字素簇数组。
 */
function splitGraphemes(text: string): string[] {
  if (graphemeSegmenter === undefined) {
    const Segmenter = (Intl as IntlWithSegmenter).Segmenter;
    graphemeSegmenter = Segmenter
      ? new Segmenter("zh", { granularity: "grapheme" })
      : null;
  }
  if (!graphemeSegmenter) return Array.from(text);
  const graphemes: string[] = [];
  for (const part of graphemeSegmenter.segment(text)) {
    graphemes.push(part.segment);
  }
  return graphemes;
}

/**
 * 获取一个可复用的 2D 上下文，专门用于文本测量。
 *
 * @returns 单例离屏 Canvas 的 2D 上下文。
 */
export function measureContext(): CanvasRenderingContext2D {
  if (!sharedContext) {
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("无法创建用于文本测量的 Canvas 上下文");
    sharedContext = ctx;
  }
  return sharedContext;
}

/**
 * 判断相邻两字素之间是否允许断行。
 *
 * 保持成对省略号（`……`）、成对破折号（`——`）、拉丁词内字符与禁则标点不断开。
 *
 * @param previous 前一个字素。
 * @param current 当前字素。
 * @returns 允许在两者之间断行时返回 `true`。
 */
function canBreakBetween(previous: string, current: string): boolean {
  if (SPACE_PATTERN.test(previous) || SPACE_PATTERN.test(current)) return true;
  if (
    (previous === "\u2026" && current === "\u2026") ||
    (previous === "\u2014" && current === "\u2014")
  ) {
    return false;
  }
  if (NO_LINE_START.has(current)) return false;
  if (NO_LINE_END.has(previous)) return false;
  if (WORD_PATTERN.test(previous) && WORD_PATTERN.test(current)) return false;
  return true;
}

/**
 * 将一行文本切分为不可再分的断行 token。
 *
 * @param text 不含换行符的单行文本。
 * @returns 断行 token 列表。
 */
function tokenize(text: string): string[] {
  const chars = splitGraphemes(text);
  const tokens: string[] = [];
  let current = "";
  for (let index = 0; index < chars.length; index += 1) {
    const char = chars[index];
    if (current.length > 0) {
      const previous = chars[index - 1];
      // 空格归入前一个 token；其余情况按断行规则切分。
      const boundary = SPACE_PATTERN.test(char)
        ? false
        : SPACE_PATTERN.test(previous)
          ? true
          : canBreakBetween(previous, char);
      if (boundary) {
        tokens.push(current);
        current = "";
      }
    }
    current += char;
  }
  if (current.length > 0) tokens.push(current);
  return tokens;
}

/**
 * 将单行文本（不含换行符）按最大宽度折成多行。
 *
 * 首行保留段首空白（如中文 `\u3000\u3000` 缩进）；仅在折行后的续行行首跳过纯空白 token，
 * 避免含尾随空格的单词被误删。
 *
 * @param ctx 用于 `measureText` 的 2D 上下文。
 * @param text 不含换行符的单行文本。
 * @param maxWidth 行最大逻辑宽度（CSS 像素）。
 * @param font 完整 Canvas 字体字符串。
 * @returns 至少包含一个元素的折行结果；空文本返回 `[""]`。
 */
export function wrapLine(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  font: string,
): string[] {
  ctx.font = font;
  const lines: string[] = [];
  let line = "";
  let lineWidth = 0;

  const flush = () => {
    lines.push(line.replace(/[ \t\u3000]+$/, ""));
    line = "";
    lineWidth = 0;
  };

  for (const token of tokenize(text)) {
    // 仅在折行后的续行行首跳过纯空白 token，保留段首全角缩进与带尾随空格的词。
    if (line === "" && lines.length > 0 && ONLY_SPACE_PATTERN.test(token))
      continue;
    const tokenWidth = ctx.measureText(token).width;
    if (lineWidth + tokenWidth <= maxWidth) {
      line += token;
      lineWidth += tokenWidth;
      continue;
    }
    if (line !== "") flush();
    if (tokenWidth <= maxWidth) {
      line = token;
      lineWidth = tokenWidth;
      continue;
    }
    // 单个 token 超过整行宽度（如超长网址）：按字素簇硬拆。
    for (const char of splitGraphemes(token)) {
      const charWidth = ctx.measureText(char).width;
      if (lineWidth + charWidth > maxWidth && line !== "") flush();
      line += char;
      lineWidth += charWidth;
    }
  }

  if (line !== "") flush();
  else if (lines.length === 0) lines.push("");
  return lines;
}

/**
 * 折行一段可能包含换行的文本，保留原始换行结构
 * （等价于 CSS 的 `white-space: pre-wrap`）。
 *
 * @param ctx 用于 `measureText` 的 2D 上下文。
 * @param text 可能包含 `\n`/`\r\n` 的段落文本。
 * @param maxWidth 行最大逻辑宽度（CSS 像素）。
 * @param font 完整 Canvas 字体字符串。
 * @returns 折行后的逻辑行数组。
 */
export function wrapParagraph(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  font: string,
): string[] {
  const result: string[] = [];
  for (const logicalLine of text.split(/\r?\n/)) {
    if (logicalLine === "") {
      result.push("");
      continue;
    }
    result.push(...wrapLine(ctx, logicalLine, maxWidth, font));
  }
  return result;
}
