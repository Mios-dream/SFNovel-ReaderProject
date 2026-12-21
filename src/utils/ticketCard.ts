/**
 * 月票纪念票的 Canvas 绘制。
 *
 * 每种版式使用固定的逻辑坐标，预览按设备像素比缩放，导出按 2 倍缩放后输出 PNG。
 * 背景色只存一个基准色，渐变、文字、点缀色与图案都由亮度自动推导，保证对比度；
 * 封面按原比例完整绘制，不裁剪，空余区域由模糊背景填充。
 */
import type { MediaType } from "../types";

export type TicketOrientation = "portrait" | "landscape";
export type TicketStyle =
  | "classic"
  | "archive"
  | "aurora"
  | "starry"
  | "ripple"
  | "brocade";
export type TicketColor =
  | "indigo"
  | "crimson"
  | "leaf"
  | "orange"
  | "tangerine"
  | "azure"
  | "cyan"
  | "jade"
  | "blossom"
  | "violet"
  | "sky"
  | "paper";
export type TicketOptions = {
  style: TicketStyle;
  color: TicketColor;
  showCoverTitle: boolean;
};

export type TicketCardData = {
  title: string;
  author?: string;
  mediaType: MediaType;
  voterName: string;
  totalTickets: number;
  firstDateLabel: string;
  numberLabel: string;
  /** 票背语录，留空时背面显示作品印章与标题。 */
  quote?: string;
};

export const DEFAULT_TICKET_OPTIONS: TicketOptions = {
  style: "classic",
  color: "indigo",
  showCoverTitle: true,
};

export const TICKET_STYLES: ReadonlyArray<{ id: TicketStyle; label: string }> = [
  { id: "classic", label: "经典" },
  { id: "archive", label: "典藏" },
  { id: "aurora", label: "极光" },
  { id: "starry", label: "星轨" },
  { id: "ripple", label: "涟漪" },
  { id: "brocade", label: "织锦" },
];

const COLOR_BASES: ReadonlyArray<{
  id: TicketColor;
  label: string;
  base: string;
}> = [
  { id: "indigo", label: "靛蓝", base: "#3F51B5" },
  { id: "crimson", label: "绯红", base: "#D32F2F" },
  { id: "leaf", label: "青草", base: "#8BC34A" },
  { id: "orange", label: "金色", base: "#F3C552" },
  { id: "tangerine", label: "亮橘", base: "#FF9A4D" },
  { id: "azure", label: "湛蓝", base: "#1976D2" },
  { id: "cyan", label: "碧青", base: "#00BCD4" },
  { id: "jade", label: "松玉", base: "#4DB6AC" },
  { id: "blossom", label: "樱粉", base: "#F48FB1" },
  { id: "violet", label: "紫藤", base: "#9575CD" },
  { id: "sky", label: "晴空", base: "#81D4FA" },
  { id: "paper", label: "留白", base: "#FFFFFF" },
];

export type TicketColorPreset = {
  id: TicketColor;
  label: string;
  swatch: string;
};

type TicketPalette = {
  id: TicketColor;
  base: string;
  light: boolean;
  top: string;
  mid: string;
  deep: string;
  ink: string;
  accent: string;
  accentInk: string;
  glow: string;
  accentGlow: string;
  swatch: string;
  metallic: boolean;
  /** 亮底配浅色字（如亮橘）：面板与次要文字需要反向处理。 */
  lightInk: boolean;
};

const COVER_INK = "#fffaf3";

function hexToRgb(hex: string): [number, number, number] {
  const value = hex.replace("#", "");
  return [
    parseInt(value.slice(0, 2), 16),
    parseInt(value.slice(2, 4), 16),
    parseInt(value.slice(4, 6), 16),
  ];
}

function toHex(red: number, green: number, blue: number) {
  return `#${[red, green, blue]
    .map((channel) =>
      Math.round(Math.min(255, Math.max(0, channel))).toString(16).padStart(2, "0"),
    )
    .join("")}`;
}

function mixColor(from: string, to: string, ratio: number) {
  const a = hexToRgb(from);
  const b = hexToRgb(to);
  return toHex(
    a[0] + (b[0] - a[0]) * ratio,
    a[1] + (b[1] - a[1]) * ratio,
    a[2] + (b[2] - a[2]) * ratio,
  );
}

function relativeLuminance(hex: string) {
  const [red, green, blue] = hexToRgb(hex).map((channel) => {
    const value = channel / 255;
    return value <= 0.04045
      ? value / 12.92
      : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function withAlpha(hex: string, alpha: number) {
  const [red, green, blue] = hexToRgb(hex);
  return `rgba(${red}, ${green}, ${blue}, ${alpha})`;
}

/** 浅底浅字时，次要文字提高不透明度维持清晰度。 */
function softInk(palette: TicketPalette, alpha: number) {
  return withAlpha(palette.ink, palette.lightInk ? Math.min(1, alpha + 0.24) : alpha);
}

/** 字段卡片底色：浅底用透白玻璃，亮橘这类浅底浅字改用同色系薄层压住底纹。 */
function fieldPanel(palette: TicketPalette, lightAlpha: number, dark: string) {
  if (!palette.light) return dark;
  return palette.lightInk
    ? withAlpha(palette.accent, 0.18)
    : `rgba(255, 255, 255, ${lightAlpha})`;
}

function hexToHsl(hex: string): [number, number, number] {
  const [r, g, b] = hexToRgb(hex).map((channel) => channel / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const lightness = (max + min) / 2;
  const delta = max - min;
  if (!delta) return [0, 0, lightness * 100];
  const saturation =
    lightness > 0.5 ? delta / (2 - max - min) : delta / (max + min);
  let hue = 0;
  if (max === r) hue = (g - b) / delta + (g < b ? 6 : 0);
  else if (max === g) hue = (b - r) / delta + 2;
  else hue = (r - g) / delta + 4;
  return [hue * 60, saturation * 100, lightness * 100];
}

/** 派生柔和光斑颜色：保留原色相，偏移明度与色相以制造层次。 */
function shiftedColor(
  hex: string,
  hueShift: number,
  alpha: number,
  lightnessDelta: number,
) {
  const [hue, saturation, lightness] = hexToHsl(hex);
  const nextHue = ((hue + hueShift) % 360 + 360) % 360;
  const nextSaturation = Math.min(100, Math.max(42, saturation));
  const nextLightness = Math.min(88, Math.max(26, lightness + lightnessDelta));
  return `hsla(${nextHue.toFixed(0)}, ${nextSaturation.toFixed(0)}%, ${nextLightness.toFixed(0)}%, ${alpha})`;
}

function hslToHex(hue: number, saturation: number, lightness: number) {
  const s = saturation / 100;
  const l = lightness / 100;
  const chroma = (1 - Math.abs(2 * l - 1)) * s;
  const position = ((((hue % 360) + 360) % 360) / 60) % 6;
  const second = chroma * (1 - Math.abs((position % 2) - 1));
  const match = l - chroma / 2;
  const [red, green, blue] =
    position < 1
      ? [chroma, second, 0]
      : position < 2
        ? [second, chroma, 0]
        : position < 3
          ? [0, chroma, second]
          : position < 4
            ? [0, second, chroma]
            : position < 5
              ? [second, 0, chroma]
              : [chroma, 0, second];
  return toHex((red + match) * 255, (green + match) * 255, (blue + match) * 255);
}

/** 个别配色的手工调校：金色使用亮金箔渐变与深棕墨色，并叠金属高光。 */
const PALETTE_TUNING: Partial<Record<TicketColor, Partial<TicketPalette>>> = {
  orange: {
    top: "#FFF2AC",
    mid: "#F6C954",
    deep: "#DDA535",
    ink: "#2B1A05",
    accent: "#8A5514",
    accentInk: "#FFF8E0",
    glow: "rgba(255, 250, 226, 0.64)",
    accentGlow: "rgba(138, 85, 20, 0.14)",
    metallic: true,
  },
  tangerine: {
    top: "#FF9E4A",
    mid: "#EE7520",
    deep: "#D25810",
    ink: "#FFF8EA",
    accent: "#9E3F08",
    accentInk: "#FFF4E6",
    glow: "rgba(255, 240, 214, 0.28)",
    accentGlow: "rgba(158, 63, 8, 0.2)",
    lightInk: true,
  },
};

function createPalette(base: string, id: TicketColor): TicketPalette {
  const darkSurface = relativeLuminance(base) < 0.22;
  const [hue, saturation, lightness] = hexToHsl(base);
  const tuned = PALETTE_TUNING[id];
  const top =
    tuned?.top ??
    (darkSurface ? mixColor(base, "#ffffff", 0.2) : mixColor(base, "#ffffff", 0.5));
  const mid = tuned?.mid ?? base;
  const deep =
    tuned?.deep ??
    (darkSurface ? mixColor(base, "#090814", 0.52) : mixColor(base, "#33262e", 0.13));
  // 浅色底用同色相的深色墨，避免所有彩色底都配同一种黑。
  const ink =
    tuned?.ink ??
    (darkSurface
      ? mixColor(base, "#fffaf3", 0.93)
      : saturation < 8
        ? "#2f2722"
        : hslToHex(
            hue,
            Math.min(72, Math.max(36, saturation * 0.82)),
            15,
          ));
  // 深色底用暖金点缀；浅色底沿原色相压暗，避免冷色配出浑浊的棕灰。
  const accent =
    tuned?.accent ??
    (darkSurface
      ? "#f6c96b"
      : saturation > 12
        ? hslToHex(
            hue,
            Math.min(78, Math.max(42, saturation)),
            Math.min(42, Math.max(26, lightness - 30)),
          )
        : "#8a6234");
  const accentInk =
    tuned?.accentInk ??
    (relativeLuminance(accent) > 0.5 ? "#2a1c0b" : "#fffaf3");
  const glow =
    tuned?.glow ??
    (darkSurface
      ? withAlpha(mixColor(base, "#ffffff", 0.7), 0.28)
      : "rgba(255, 255, 255, 0.46)");
  const accentGlow =
    tuned?.accentGlow ?? withAlpha(accent, darkSurface ? 0.22 : 0.16);
  return {
    id,
    base,
    light: !darkSurface,
    top,
    mid,
    deep,
    ink,
    accent,
    accentInk,
    glow,
    accentGlow,
    metallic: tuned?.metallic ?? false,
    lightInk: tuned?.lightInk ?? false,
    swatch: `linear-gradient(140deg, ${top}, ${mid} 55%, ${deep})`,
  };
}

const PALETTES = new Map<TicketColor, TicketPalette>(
  COLOR_BASES.map((item) => [item.id, createPalette(item.base, item.id)]),
);

function paletteFor(color: TicketColor) {
  return PALETTES.get(color) ?? PALETTES.get("indigo")!;
}

export const TICKET_COLORS: ReadonlyArray<TicketColorPreset> = COLOR_BASES.map(
  (item) => ({
    id: item.id,
    label: item.label,
    swatch: paletteFor(item.id).swatch,
  }),
);

/** 版式方向跟随封面：横向封面用横版，竖向封面用竖版。 */
export function ticketOrientation(
  cover: HTMLImageElement | null,
): TicketOrientation {
  if (!cover || !cover.naturalWidth || !cover.naturalHeight) return "portrait";
  return cover.naturalWidth >= cover.naturalHeight ? "landscape" : "portrait";
}

/** 返回票面画布尺寸；竖版高度随封面比例变化，横版固定。 */
export function ticketSize(
  options: TicketOptions,
  cover: HTMLImageElement | null = null,
  orientation: TicketOrientation = ticketOrientation(cover),
) {
  const layout = resolveLayout(
    options.style,
    orientation,
    cover,
    options.showCoverTitle,
  );
  return { width: layout.width, height: layout.height };
}

const SERIF =
  '"Noto Serif CJK SC", "Noto Serif SC", "Source Han Serif SC", "Songti SC", "STSong", "SimSun", serif';
const SANS =
  '"Noto Sans CJK SC", "Noto Sans SC", "Microsoft YaHei", "PingFang SC", sans-serif';
const MEDIA_LABELS: Record<MediaType, string> = {
  novel: "轻小说",
  audio: "有声",
  comic: "漫画",
};
const FIELD_LABELS = ["投票人", "累计月票", "首次投票", "纪念编号"];

type Rect = { x: number; y: number; w: number; h: number };
type FieldSlot = { x: number; y: number; width: number };

type TextBlock = {
  bottom: number;
  bottomNoAuthor: number;
  authorBaseline: number;
  authorSize: number;
  maxWidth: number;
  maxLines: number;
  maxSize: number;
  minSize: number;
};

type CoverTitle = TextBlock & {
  x: number;
  align: "left" | "center";
};

type StubTitle = {
  x: number;
  firstBaseline: number;
  maxWidth: number;
  maxLines: number;
  maxSize: number;
  minSize: number;
  authorSize: number;
  authorGap: number;
  align: "left" | "center";
};

type TypeScale = {
  header: number;
  pill: number;
  badge: number;
  footer: number;
  label: number;
  value: number;
};

/** 横竖版都以 640px 短边为基准，共用同一套字号比例。 */
const TYPE: TypeScale = {
  header: 22,
  pill: 15,
  badge: 18,
  footer: 14,
  label: 16,
  value: 26,
};

/** 各版式大书名共用同一折行宽度，保证同一标题的断行位置一致。 */
const TITLE_WRAP_WIDTH = 420;

type BadgeStyle = "pill" | "ribbon" | "glass" | "capsule" | "plaque";
type FieldStyle = "plain" | "boxed" | "glass" | "soft" | "centered" | "rule";
type DividerStyle =
  | "dashed"
  | "double"
  | "glow"
  | "star"
  | "wave"
  | "ornate";

type CardLayout = {
  width: number;
  height: number;
  ticket: Rect;
  radius: number;
  type: TypeScale;
  notches: Array<{ x: number; y: number; r: number }>;
  header: {
    brandX: number;
    brandY: number;
    pillRight: number;
    pillY: number;
  };
  cover: Rect;
  coverRadius: number;
  coverShape: "rect" | "arch";
  coverMat: number;
  /** 实际绘制封面的区域；封面容器按图片比例自适应后与 cover 不同。 */
  coverArt?: Rect;
  /** 横向封面放在容器上方、标题落在下方色带时标记为 band。 */
  coverTitleMode?: "band";
  coverTitle: CoverTitle | null;
  badge: {
    x: number;
    y: number;
    align: "left" | "right" | "center";
    h: number;
    style: BadgeStyle;
  };
  divider: {
    vertical: boolean;
    pos: number;
    start: number;
    end: number;
    style: DividerStyle;
  };
  stubTitle: StubTitle | null;
  fields: {
    slots: FieldSlot[];
    style: FieldStyle;
  };
  watermark: { x: number; y: number; r: number };
  footer: { leftX: number; rightX: number; y: number };
  sparkles: Array<{ x: number; y: number; r: number; alpha: number }>;
};

function header(brandX: number, brandY: number, pillRight: number) {
  return { brandX, brandY, pillRight, pillY: brandY - 24 };
}

/** 详情字段区统一节奏：卡片内边距、标签与值、卡片之间都保持同一间距。 */
const FIELD_PAD = 10;
const FIELD_GAP = 12;
const FIELD_BOX_TOP = FIELD_PAD + Math.round(TYPE.label * 0.74);
const FIELD_VALUE_OFFSET =
  Math.round(TYPE.label * 0.22) +
  FIELD_GAP +
  Math.round(TYPE.value * 0.74);
const FIELD_BOX_HEIGHT =
  FIELD_BOX_TOP +
  FIELD_VALUE_OFFSET +
  FIELD_PAD +
  Math.round(TYPE.value * 0.22);
const FIELD_ROW_STEP = FIELD_BOX_HEIGHT + FIELD_GAP;

/** 按内容区左右边界生成 2×2 网格，列间距与行间距同为 FIELD_GAP。 */
function fields2x2(left: number, right: number, top: number): FieldSlot[] {
  const cardWidth = (right - left + FIELD_PAD * 2 - FIELD_GAP) / 2;
  const width = cardWidth - FIELD_PAD * 2;
  const secondX = left + cardWidth + FIELD_GAP;
  return [
    { x: left, y: top, width },
    { x: secondX, y: top, width },
    { x: left, y: top + FIELD_ROW_STEP, width },
    { x: secondX, y: top + FIELD_ROW_STEP, width },
  ];
}

function portraitClassic(): CardLayout {
  const notches: CardLayout["notches"] = [];
  for (let x = 104; x <= 536; x += 54) {
    notches.push({ x, y: 24, r: 10 }, { x, y: 976, r: 10 });
  }
  notches.push({ x: 44, y: 628, r: 15 }, { x: 596, y: 628, r: 15 });
  return {
    width: 640,
    height: 1000,
    ticket: { x: 44, y: 24, w: 552, h: 952 },
    radius: 22,
    notches,
    type: TYPE,
    header: header(88, 66, 552),
    cover: { x: 70, y: 92, w: 500, h: 508 },
    coverRadius: 16,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 98,
      bottom: 542,
      bottomNoAuthor: 570,
      authorBaseline: 574,
      authorSize: 24,
      maxWidth: 448,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 554, y: 108, align: "right", h: 34, style: "pill" },
    divider: { vertical: false, pos: 628, start: 88, end: 552, style: "dashed" },
    stubTitle: {
      x: 88,
      firstBaseline: 678,
      maxWidth: 464,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(88, 552, 788),
      style: "plain",
    },
    watermark: { x: 512, y: 862, r: 66 },
    footer: { leftX: 88, rightX: 552, y: 948 },
    sparkles: [
      { x: 92, y: 666, r: 6, alpha: 0.4 },
      { x: 552, y: 688, r: 4, alpha: 0.32 },
      { x: 496, y: 720, r: 3, alpha: 0.24 },
    ],
  };
}

function landscapeClassic(): CardLayout {
  const notches: CardLayout["notches"] = [];
  for (let x = 84; x <= 1056; x += 54) {
    if (Math.abs(x - 596) < 44) continue;
    notches.push({ x, y: 40, r: 10 }, { x, y: 600, r: 10 });
  }
  notches.push({ x: 596, y: 40, r: 15 }, { x: 596, y: 600, r: 15 });
  return {
    width: 1140,
    height: 640,
    ticket: { x: 24, y: 40, w: 1092, h: 560 },
    radius: 24,
    notches,
    type: TYPE,
    header: header(72, 78, 1076),
    cover: { x: 72, y: 96, w: 470, h: 456 },
    coverRadius: 18,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 100,
      bottom: 494,
      bottomNoAuthor: 522,
      authorBaseline: 526,
      authorSize: 24,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 522, y: 114, align: "right", h: 34, style: "pill" },
    divider: { vertical: true, pos: 590, start: 80, end: 568, style: "dashed" },
    stubTitle: {
      x: 624,
      firstBaseline: 134,
      maxWidth: 452,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(624, 1076, 329),
      style: "plain",
    },
    watermark: { x: 950, y: 392, r: 80 },
    footer: { leftX: 624, rightX: 1076, y: 570 },
    sparkles: [
      { x: 570, y: 134, r: 5, alpha: 0.34 },
      { x: 568, y: 524, r: 4, alpha: 0.28 },
    ],
  };
}

function portraitArchive(): CardLayout {
  return {
    width: 640,
    height: 846,
    ticket: { x: 44, y: 24, w: 552, h: 798 },
    radius: 14,
    notches: [],
    type: TYPE,
    header: header(88, 76, 552),
    cover: { x: 88, y: 102, w: 464, h: 424 },
    coverRadius: 8,
    coverShape: "rect",
    coverMat: 16,
    coverTitle: {
      x: 124,
      bottom: 468,
      bottomNoAuthor: 496,
      authorBaseline: 500,
      authorSize: 22,
      maxWidth: 400,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 538, y: 112, align: "right", h: 34, style: "ribbon" },
    divider: { vertical: false, pos: 566, start: 88, end: 552, style: "double" },
    stubTitle: null,
    fields: {
      slots: fields2x2(88, 552, 632),
      style: "boxed",
    },
    watermark: { x: 518, y: 566, r: 34 },
    footer: { leftX: 88, rightX: 552, y: 792 },
    sparkles: [],
  };
}

function landscapeArchive(): CardLayout {
  return {
    width: 1140,
    height: 640,
    ticket: { x: 24, y: 32, w: 1092, h: 576 },
    radius: 14,
    notches: [],
    type: TYPE,
    header: header(72, 78, 1076),
    cover: { x: 72, y: 96, w: 470, h: 456 },
    coverRadius: 8,
    coverShape: "rect",
    coverMat: 14,
    coverTitle: {
      x: 106,
      bottom: 494,
      bottomNoAuthor: 522,
      authorBaseline: 526,
      authorSize: 22,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 522, y: 114, align: "right", h: 34, style: "ribbon" },
    divider: { vertical: true, pos: 590, start: 80, end: 568, style: "double" },
    stubTitle: {
      x: 624,
      firstBaseline: 134,
      maxWidth: 452,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(624, 1076, 329),
      style: "boxed",
    },
    watermark: { x: 1016, y: 496, r: 44 },
    footer: { leftX: 624, rightX: 1076, y: 570 },
    sparkles: [],
  };
}

function portraitAurora(): CardLayout {
  return {
    width: 640,
    height: 1000,
    ticket: { x: 32, y: 28, w: 576, h: 944 },
    radius: 30,
    notches: [
      { x: 32, y: 628, r: 14 },
      { x: 608, y: 628, r: 14 },
    ],
    type: TYPE,
    header: header(84, 70, 556),
    cover: { x: 68, y: 98, w: 504, h: 500 },
    coverRadius: 26,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 96,
      bottom: 540,
      bottomNoAuthor: 568,
      authorBaseline: 572,
      authorSize: 24,
      maxWidth: 448,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 548, y: 116, align: "right", h: 34, style: "glass" },
    divider: { vertical: false, pos: 628, start: 84, end: 556, style: "glow" },
    stubTitle: {
      x: 84,
      firstBaseline: 674,
      maxWidth: 472,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(84, 556, 786),
      style: "glass",
    },
    watermark: { x: 512, y: 884, r: 56 },
    footer: { leftX: 84, rightX: 556, y: 946 },
    sparkles: [],
  };
}

function landscapeAurora(): CardLayout {
  return {
    width: 1140,
    height: 640,
    ticket: { x: 28, y: 28, w: 1084, h: 584 },
    radius: 28,
    notches: [
      { x: 590, y: 28, r: 14 },
      { x: 590, y: 612, r: 14 },
    ],
    type: TYPE,
    header: header(72, 78, 1076),
    cover: { x: 72, y: 96, w: 470, h: 456 },
    coverRadius: 24,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 100,
      bottom: 494,
      bottomNoAuthor: 522,
      authorBaseline: 526,
      authorSize: 24,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 522, y: 114, align: "right", h: 34, style: "glass" },
    divider: { vertical: true, pos: 590, start: 80, end: 568, style: "glow" },
    stubTitle: {
      x: 624,
      firstBaseline: 134,
      maxWidth: 452,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(624, 1076, 329),
      style: "glass",
    },
    watermark: { x: 1008, y: 476, r: 54 },
    footer: { leftX: 624, rightX: 1076, y: 570 },
    sparkles: [],
  };
}

function portraitStarry(): CardLayout {
  return {
    width: 640,
    height: 900,
    ticket: { x: 44, y: 36, w: 552, h: 828 },
    radius: 26,
    notches: [],
    type: TYPE,
    header: header(92, 86, 548),
    cover: { x: 84, y: 96, w: 472, h: 440 },
    coverRadius: 24,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 320,
      bottom: 478,
      bottomNoAuthor: 506,
      authorBaseline: 510,
      authorSize: 22,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "center",
    },
    badge: { x: 530, y: 114, align: "right", h: 34, style: "capsule" },
    divider: { vertical: false, pos: 566, start: 92, end: 548, style: "star" },
    stubTitle: null,
    fields: {
      slots: fields2x2(92, 548, 639),
      style: "centered",
    },
    watermark: { x: 536, y: 782, r: 40 },
    footer: { leftX: 92, rightX: 548, y: 836 },
    sparkles: [
      { x: 66, y: 150, r: 4, alpha: 0.42 },
      { x: 574, y: 260, r: 4, alpha: 0.36 },
      { x: 74, y: 470, r: 4, alpha: 0.32 },
      { x: 570, y: 520, r: 3, alpha: 0.3 },
    ],
  };
}

function landscapeStarry(): CardLayout {
  return {
    width: 1140,
    height: 640,
    ticket: { x: 28, y: 32, w: 1084, h: 576 },
    radius: 26,
    notches: [],
    type: TYPE,
    header: header(72, 78, 1076),
    cover: { x: 72, y: 96, w: 470, h: 456 },
    coverRadius: 24,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 100,
      bottom: 494,
      bottomNoAuthor: 522,
      authorBaseline: 526,
      authorSize: 22,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 522, y: 114, align: "right", h: 34, style: "capsule" },
    divider: { vertical: true, pos: 590, start: 80, end: 568, style: "star" },
    stubTitle: {
      x: 624,
      firstBaseline: 134,
      maxWidth: 452,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(624, 1076, 329),
      style: "centered",
    },
    watermark: { x: 1010, y: 506, r: 48 },
    footer: { leftX: 624, rightX: 1076, y: 570 },
    sparkles: [
      { x: 60, y: 150, r: 4, alpha: 0.45 },
      { x: 58, y: 470, r: 3, alpha: 0.3 },
    ],
  };
}

function portraitRipple(): CardLayout {
  return {
    width: 640,
    height: 1000,
    ticket: { x: 40, y: 24, w: 560, h: 952 },
    radius: 38,
    notches: [
      { x: 40, y: 622, r: 15 },
      { x: 600, y: 622, r: 15 },
    ],
    type: TYPE,
    header: header(84, 68, 556),
    cover: { x: 70, y: 98, w: 500, h: 492 },
    coverRadius: 30,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 98,
      bottom: 532,
      bottomNoAuthor: 560,
      authorBaseline: 564,
      authorSize: 24,
      maxWidth: 448,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 544, y: 116, align: "right", h: 34, style: "capsule" },
    divider: { vertical: false, pos: 622, start: 84, end: 556, style: "wave" },
    stubTitle: {
      x: 84,
      firstBaseline: 670,
      maxWidth: 472,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(84, 556, 786),
      style: "soft",
    },
    watermark: { x: 512, y: 884, r: 56 },
    footer: { leftX: 84, rightX: 556, y: 946 },
    sparkles: [],
  };
}

function landscapeRipple(): CardLayout {
  return {
    width: 1140,
    height: 640,
    ticket: { x: 24, y: 28, w: 1092, h: 584 },
    radius: 38,
    notches: [
      { x: 590, y: 28, r: 15 },
      { x: 590, y: 612, r: 15 },
    ],
    type: TYPE,
    header: header(72, 78, 1076),
    cover: { x: 72, y: 96, w: 470, h: 456 },
    coverRadius: 30,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 100,
      bottom: 494,
      bottomNoAuthor: 522,
      authorBaseline: 526,
      authorSize: 24,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "left",
    },
    badge: { x: 522, y: 114, align: "right", h: 34, style: "capsule" },
    divider: { vertical: true, pos: 590, start: 80, end: 568, style: "wave" },
    stubTitle: {
      x: 624,
      firstBaseline: 134,
      maxWidth: 452,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(624, 1076, 329),
      style: "soft",
    },
    watermark: { x: 1016, y: 484, r: 54 },
    footer: { leftX: 624, rightX: 1076, y: 570 },
    sparkles: [],
  };
}

function portraitBrocade(): CardLayout {
  return {
    width: 640,
    height: 1000,
    ticket: { x: 40, y: 24, w: 560, h: 952 },
    radius: 12,
    notches: [
      { x: 40, y: 628, r: 15 },
      { x: 600, y: 628, r: 15 },
    ],
    type: TYPE,
    header: header(90, 70, 550),
    cover: { x: 76, y: 96, w: 488, h: 496 },
    coverRadius: 10,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 320,
      bottom: 534,
      bottomNoAuthor: 562,
      authorBaseline: 566,
      authorSize: 24,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "center",
    },
    badge: { x: 540, y: 114, align: "right", h: 34, style: "plaque" },
    divider: { vertical: false, pos: 628, start: 90, end: 550, style: "ornate" },
    stubTitle: {
      x: 90,
      firstBaseline: 678,
      maxWidth: 460,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(90, 550, 788),
      style: "rule",
    },
    watermark: { x: 530, y: 884, r: 28 },
    footer: { leftX: 90, rightX: 550, y: 948 },
    sparkles: [],
  };
}

function landscapeBrocade(): CardLayout {
  return {
    width: 1140,
    height: 640,
    ticket: { x: 24, y: 32, w: 1092, h: 576 },
    radius: 12,
    notches: [
      { x: 590, y: 32, r: 15 },
      { x: 590, y: 608, r: 15 },
    ],
    type: TYPE,
    header: header(72, 78, 1076),
    cover: { x: 72, y: 96, w: 470, h: 456 },
    coverRadius: 10,
    coverShape: "rect",
    coverMat: 0,
    coverTitle: {
      x: 307,
      bottom: 494,
      bottomNoAuthor: 522,
      authorBaseline: 526,
      authorSize: 24,
      maxWidth: 420,
      maxLines: 2,
      maxSize: 48,
      minSize: 30,
      align: "center",
    },
    badge: { x: 522, y: 114, align: "right", h: 34, style: "plaque" },
    divider: { vertical: true, pos: 590, start: 80, end: 568, style: "ornate" },
    stubTitle: {
      x: 624,
      firstBaseline: 134,
      maxWidth: 452,
      maxLines: 2,
      maxSize: 36,
      minSize: 24,
      authorSize: 22,
      authorGap: 30,
      align: "left",
    },
    fields: {
      slots: fields2x2(624, 1076, 329),
      style: "rule",
    },
    watermark: { x: 1024, y: 504, r: 36 },
    footer: { leftX: 624, rightX: 1076, y: 570 },
    sparkles: [],
  };
}

function cardLayout(style: TicketStyle, orientation: TicketOrientation): CardLayout {
  if (orientation === "portrait") {
    switch (style) {
      case "archive":
        return portraitArchive();
      case "aurora":
        return portraitAurora();
      case "starry":
        return portraitStarry();
      case "ripple":
        return portraitRipple();
      case "brocade":
        return portraitBrocade();
      default:
        return portraitClassic();
    }
  }
  switch (style) {
    case "archive":
      return landscapeArchive();
    case "aurora":
      return landscapeAurora();
    case "starry":
      return landscapeStarry();
    case "ripple":
      return landscapeRipple();
    case "brocade":
      return landscapeBrocade();
    default:
      return landscapeClassic();
  }
}

const PORTRAIT_COVER_MAX_HEIGHT = 760;
const PORTRAIT_MAT_COVER_MAX_HEIGHT = 720;
/** 封面标题叠在图上时，封面高度至少是标题区高度的多少倍。 */
const COVER_TITLE_OVERLAY_RATIO = 1.75;

function coverAspect(cover: HTMLImageElement | null) {
  if (!cover || !cover.naturalWidth || !cover.naturalHeight) return 0;
  return cover.naturalWidth / cover.naturalHeight;
}

/** 封面标题区所需高度：从标题顶部到封面容器底部的垂直空间。 */
function coverTitleZone(layout: CardLayout) {
  const cfg = layout.coverTitle;
  if (!cfg) return 0;
  const baseBottom = layout.cover.y + layout.cover.h;
  return baseBottom - cfg.bottom + cfg.maxLines * cfg.maxSize * 1.2 + 26;
}

function adaptCoverTitle(
  cfg: CoverTitle,
  base: CardLayout,
  container: Rect,
): CoverTitle {
  const baseBottom = base.cover.y + base.cover.h;
  const containerBottom = container.y + container.h;
  let x: number;
  let maxWidth: number;
  if (cfg.align === "center") {
    x = container.x + container.w / 2;
    maxWidth = Math.min(cfg.maxWidth, container.w - 48);
  } else {
    const left = cfg.x - base.cover.x;
    x = container.x + left;
    maxWidth = Math.min(
      cfg.maxWidth,
      container.w - left - Math.max(16, left - 8),
    );
  }
  return {
    ...cfg,
    x,
    maxWidth,
    bottom: containerBottom - (baseBottom - cfg.bottom),
    bottomNoAuthor: containerBottom - (baseBottom - cfg.bottomNoAuthor),
    authorBaseline: containerBottom - (baseBottom - cfg.authorBaseline),
  };
}

function adaptBadge(
  badge: CardLayout["badge"],
  base: CardLayout,
  container: Rect,
): CardLayout["badge"] {
  const baseBottom = base.cover.y + base.cover.h;
  const containerBottom = container.y + container.h;
  let x = badge.x;
  if (badge.align === "right") {
    x = container.x + container.w - (base.cover.x + base.cover.w - badge.x);
  } else if (badge.align === "center") {
    x = container.x + container.w / 2;
  }
  let y = badge.y;
  const topOffset = badge.y - base.cover.y;
  const bottomOffset = baseBottom - badge.y;
  if (topOffset >= 0 && topOffset <= base.cover.h * 0.3) {
    y = container.y + topOffset;
  } else if (bottomOffset >= 0 && bottomOffset <= base.cover.h * 0.3) {
    y = containerBottom - bottomOffset;
  }
  return { ...badge, x, y };
}

/**
 * 按封面实际比例计算封面容器：不裁剪、不铺模糊背景。
 * 竖版票面高度随容器伸缩；横版票面固定，容器在封面区域内按比例缩放并居中。
 */
function resolveLayout(
  style: TicketStyle,
  orientation: TicketOrientation,
  cover: HTMLImageElement | null,
  showCoverTitle: boolean,
): CardLayout {
  const layout = cardLayout(style, orientation);
  const base = showCoverTitle ? layout : { ...layout, coverTitle: null };
  const aspect = coverAspect(cover);
  if (!aspect) return base;

  const mat = base.coverMat;
  const matPad = mat * 2;
  const zone = coverTitleZone(base);
  let band = false;

  if (orientation === "portrait") {
    let container: Rect;
    let art: Rect;
    if (mat > 0) {
      let w = base.cover.w - matPad;
      let h = w / aspect;
      if (h > PORTRAIT_MAT_COVER_MAX_HEIGHT) {
        h = PORTRAIT_MAT_COVER_MAX_HEIGHT;
        w = h * aspect;
      }
      const containerW = w + matPad;
      const x = base.cover.x + (base.cover.w - containerW) / 2;
      container = { x, y: base.cover.y, w: containerW, h: h + matPad };
      art = { x: x + mat, y: base.cover.y + mat, w, h };
    } else {
      let w = base.cover.w;
      let h = w / aspect;
      if (h > PORTRAIT_COVER_MAX_HEIGHT) {
        h = PORTRAIT_COVER_MAX_HEIGHT;
        w = h * aspect;
      }
      if (base.coverShape === "arch" && h < w * 0.5) h = w * 0.5;
      container = {
        x: base.cover.x + (base.cover.w - w) / 2,
        y: base.cover.y,
        w,
        h,
      };
      if (base.coverTitle && h < zone * COVER_TITLE_OVERLAY_RATIO) {
        band = true;
        container.h = h + zone + 14;
      }
      art = { x: container.x, y: base.cover.y, w, h };
    }

    const dy = container.h - base.cover.h;
    const baseBottom = base.cover.y + base.cover.h;
    return {
      ...base,
      height: base.height + dy,
      ticket: { ...base.ticket, h: base.ticket.h + dy },
      notches: base.notches.map((notch) =>
        notch.y >= baseBottom ? { ...notch, y: notch.y + dy } : notch,
      ),
      cover: container,
      coverArt: art,
      coverTitleMode: band ? "band" : undefined,
      coverTitle: base.coverTitle
        ? adaptCoverTitle(base.coverTitle, base, container)
        : null,
      badge: adaptBadge(base.badge, base, container),
      divider: { ...base.divider, pos: base.divider.pos + dy },
      stubTitle: base.stubTitle
        ? { ...base.stubTitle, firstBaseline: base.stubTitle.firstBaseline + dy }
        : null,
      fields: {
        ...base.fields,
        slots: base.fields.slots.map((slot) => ({ ...slot, y: slot.y + dy })),
      },
      watermark: { ...base.watermark, y: base.watermark.y + dy },
      footer: { ...base.footer, y: base.footer.y + dy },
      sparkles: base.sparkles.map((sparkle) => ({
        ...sparkle,
        y: sparkle.y + dy,
      })),
    };
  }

  const region =
    mat > 0
      ? {
          x: base.cover.x + mat,
          y: base.cover.y + mat,
          w: base.cover.w - matPad,
          h: base.cover.h - matPad,
        }
      : base.cover;
  // 横版票面的封面始终撑满内容高度，较宽的封面按比例向右展开，
  // 票面同步加宽，避免封面上下留出大块空白。
  const h = region.h;
  let w = h * aspect;
  if (base.coverShape === "arch" && w > h * 2) w = h * 2;
  if (base.coverTitle && h < zone * COVER_TITLE_OVERLAY_RATIO) band = true;
  const containerW = w + matPad;
  const extra = Math.max(0, containerW - base.cover.w);
  const containerH = h + matPad + (band ? zone + 14 : 0);
  const container: Rect = {
    x: extra > 0 ? base.cover.x : base.cover.x + (base.cover.w - containerW) / 2,
    y: base.cover.y,
    w: containerW,
    h: containerH,
  };
  const art: Rect = {
    x: container.x + mat,
    y: container.y + mat,
    w,
    h,
  };
  const dividerPos = base.divider.pos + extra;
  const notches =
    style === "classic"
      ? (() => {
          const border = base.notches.filter((item) => item.r === 10);
          const ys = Array.from(new Set(border.map((item) => item.y)));
          const result: CardLayout["notches"] = [];
          for (let x = 84; x <= base.width + extra - 84; x += 54) {
            if (Math.abs(x - dividerPos) >= 44) {
              for (const y of ys) result.push({ x, y, r: 10 });
            }
          }
          for (const y of ys) result.push({ x: dividerPos, y, r: 15 });
          return result;
        })()
      : base.notches.map((notch) => ({ ...notch, x: notch.x + extra }));
  const shiftX = (x: number) => (x > base.divider.pos ? x + extra : x);
  const coverRight = base.cover.x + base.cover.w;
  return {
    ...base,
    width: base.width + extra,
    ticket: { ...base.ticket, w: base.ticket.w + extra },
    notches,
    header: { ...base.header, pillRight: base.header.pillRight + extra },
    cover: container,
    coverArt: art,
    coverTitleMode: band ? "band" : undefined,
    coverTitle: base.coverTitle
      ? adaptCoverTitle(base.coverTitle, base, container)
      : null,
    badge: adaptBadge(base.badge, base, container),
    divider: { ...base.divider, pos: dividerPos },
    stubTitle: base.stubTitle
      ? { ...base.stubTitle, x: base.stubTitle.x + extra }
      : null,
    fields: {
      ...base.fields,
      slots: base.fields.slots.map((slot) => ({ ...slot, x: shiftX(slot.x) })),
    },
    watermark: { ...base.watermark, x: shiftX(base.watermark.x) },
    footer: {
      ...base.footer,
      leftX: shiftX(base.footer.leftX),
      rightX: shiftX(base.footer.rightX),
    },
    sparkles: base.sparkles.map((sparkle) => ({
      ...sparkle,
      x:
        sparkle.x > coverRight - 12
          ? sparkle.x + extra
          : sparkle.x,
    })),
  };
}
function roundedRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
) {
  const r = Math.max(0, Math.min(radius, width / 2, height / 2));
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + width - r, y);
  ctx.quadraticCurveTo(x + width, y, x + width, y + r);
  ctx.lineTo(x + width, y + height - r);
  ctx.quadraticCurveTo(x + width, y + height, x + width - r, y + height);
  ctx.lineTo(x + r, y + height);
  ctx.quadraticCurveTo(x, y + height, x, y + height - r);
  ctx.lineTo(x, y + r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

function coverPath(
  ctx: CanvasRenderingContext2D,
  rect: Rect,
  radius: number,
  shape: "rect" | "arch",
) {
  if (shape === "arch") {
    const r = rect.w / 2;
    ctx.beginPath();
    ctx.moveTo(rect.x, rect.y + rect.h);
    ctx.lineTo(rect.x, rect.y + r);
    ctx.arc(rect.x + r, rect.y + r, r, Math.PI, 0);
    ctx.lineTo(rect.x + rect.w, rect.y + rect.h);
    ctx.closePath();
    return;
  }
  roundedRectPath(ctx, rect.x, rect.y, rect.w, rect.h, radius);
}

function fitSingleLine(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
) {
  if (ctx.measureText(text).width <= maxWidth) return text;
  let result = text;
  while (result.length > 1 && ctx.measureText(`${result}…`).width > maxWidth)
    result = result.slice(0, -1);
  return `${result}…`;
}

/** 字段值优先缩小字号完整显示日期与编号，仍放不下时才省略。 */
function fitFieldValue(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  size: number,
  family: string,
) {
  const floor = Math.max(12, Math.round(size * 0.82));
  let next = size;
  ctx.font = `600 ${next}px ${family}`;
  while (next > floor && ctx.measureText(text).width > maxWidth) {
    next -= 1;
    ctx.font = `600 ${next}px ${family}`;
  }
  return fitSingleLine(ctx, text, maxWidth);
}

/** 按字符折行；中文标题不需要英文分词。 */
function breakLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
) {
  const lines: string[] = [];
  let line = "";
  for (const character of Array.from(text)) {
    const next = line + character;
    if (line && ctx.measureText(next).width > maxWidth) {
      lines.push(line);
      line = character;
    } else {
      line = next;
    }
  }
  if (line) lines.push(line);
  return lines;
}

/** 折成多行时均分字数，避免末行只剩一两个字。 */
function balanceWrappedLines(lines: string[]) {
  if (lines.length < 2) return lines;
  const chars = Array.from(lines.join(""));
  const per = Math.ceil(chars.length / lines.length);
  const balanced: string[] = [];
  for (let index = 0; index < lines.length; index += 1) {
    const line = chars.slice(index * per, (index + 1) * per).join("");
    if (line) balanced.push(line);
  }
  return balanced;
}

/** 自动缩小字号，让标题在指定行数内完整显示；仍放不下时末行省略。 */
function fitWrappedText(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  maxLines: number,
  maxSize: number,
  minSize: number,
  weight: number,
  family = SERIF,
  wrapWidth = maxWidth,
) {
  const clean = text.replace(/\s+/g, " ").trim() || "未命名作品";
  for (let size = maxSize; size >= minSize; size -= 2) {
    ctx.font = `${weight} ${size}px ${family}`;
    const raw = breakLines(ctx, clean, wrapWidth);
    const lines =
      raw.length <= maxLines ? balanceWrappedLines(raw) : raw;
    if (
      lines.length <= maxLines &&
      lines.every((line) => ctx.measureText(line).width <= maxWidth)
    ) {
      return { lines, size, lineHeight: size * 1.24 };
    }
  }
  ctx.font = `${weight} ${minSize}px ${family}`;
  const raw = breakLines(ctx, clean, wrapWidth);
  const lines = (
    raw.length <= maxLines ? balanceWrappedLines(raw) : raw
  ).slice(0, maxLines);
  const lastIndex = lines.length - 1;
  lines[lastIndex] = fitSingleLine(ctx, lines[lastIndex], maxWidth);
  return { lines, size: minSize, lineHeight: minSize * 1.24 };
}

/** 绘制 4 角星装饰。 */
function drawSparkle(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  size: number,
  color: string,
) {
  const inner = size * 0.24;
  ctx.beginPath();
  ctx.moveTo(x, y - size);
  ctx.quadraticCurveTo(x + inner, y - inner, x + size, y);
  ctx.quadraticCurveTo(x + inner, y + inner, x, y + size);
  ctx.quadraticCurveTo(x - inner, y + inner, x - size, y);
  ctx.quadraticCurveTo(x - inner, y - inner, x, y - size);
  ctx.closePath();
  ctx.fillStyle = color;
  ctx.fill();
}

function fillDiamond(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  size: number,
  color: string,
) {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(Math.PI / 4);
  ctx.fillStyle = color;
  ctx.fillRect(-size / 2, -size / 2, size, size);
  ctx.restore();
}

/** 计算 contain 方式下封面在容器内的实际绘制区域。 */
function containedRect(image: HTMLImageElement, rect: Rect): Rect {
  const scale = Math.min(rect.w / image.naturalWidth, rect.h / image.naturalHeight);
  const w = image.naturalWidth * scale;
  const h = image.naturalHeight * scale;
  return {
    x: rect.x + (rect.w - w) / 2,
    y: rect.y + (rect.h - h) / 2,
    w,
    h,
  };
}

/** 按 contain 方式绘制封面，完整保留画面，不裁切。 */
function drawContainedImage(
  ctx: CanvasRenderingContext2D,
  image: HTMLImageElement,
  rect: Rect,
) {
  const target = containedRect(image, rect);
  ctx.drawImage(image, target.x, target.y, target.w, target.h);
}

function paintArtwork(
  ctx: CanvasRenderingContext2D,
  image: HTMLImageElement | null,
  clipRect: Rect,
  drawRect: Rect,
  radius: number,
  shape: "rect" | "arch",
  palette: TicketPalette,
  data: TicketCardData,
) {
  ctx.save();
  coverPath(ctx, clipRect, radius, shape);
  ctx.clip();
  const fallback = ctx.createLinearGradient(
    clipRect.x,
    clipRect.y,
    clipRect.x + clipRect.w * 0.6,
    clipRect.y + clipRect.h,
  );
  fallback.addColorStop(0, palette.top);
  fallback.addColorStop(1, palette.deep);
  ctx.fillStyle = fallback;
  ctx.fillRect(clipRect.x, clipRect.y, clipRect.w, clipRect.h);
  if (image && image.naturalWidth > 0) {
    drawContainedImage(ctx, image, drawRect);
  } else {
    radialBlob(
      ctx,
      clipRect.x + clipRect.w * 0.25,
      clipRect.y + clipRect.h * 0.3,
      Math.max(clipRect.w, clipRect.h) * 0.7,
      palette.accentGlow,
    );
    const first = Array.from(data.title)[0] || "书";
    const fontSize = Math.round(Math.min(clipRect.w, clipRect.h) * 0.36);
    ctx.font = `700 ${fontSize}px ${SERIF}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = withAlpha(palette.ink, 0.22);
    ctx.fillText(
      first,
      clipRect.x + clipRect.w / 2,
      clipRect.y + clipRect.h * (shape === "arch" ? 0.58 : 0.5) - fontSize * 0.08,
    );
    ctx.textAlign = "left";
    ctx.textBaseline = "alphabetic";
  }
  ctx.restore();
}

function seededRandom(seed: number) {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let value = state;
    value = Math.imul(value ^ (value >>> 15), value | 1);
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
    return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
  };
}

function radialBlob(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  radius: number,
  color: string,
) {
  const gradient = ctx.createRadialGradient(x, y, 0, x, y, radius);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = gradient;
  ctx.fillRect(x - radius, y - radius, radius * 2, radius * 2);
}

function paintAurora(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
) {
  const { ticket } = layout;
  const span = Math.max(ticket.w, ticket.h);
  const lift = palette.light ? 3 : 20;
  radialBlob(
    ctx,
    ticket.x + ticket.w * 0.16,
    ticket.y + ticket.h * 0.1,
    span * 0.58,
    shiftedColor(palette.base, 0, palette.light ? 0.5 : 0.34, lift),
  );
  radialBlob(
    ctx,
    ticket.x + ticket.w * 0.92,
    ticket.y + ticket.h * 0.38,
    span * 0.52,
    shiftedColor(palette.base, 128, 0.28, lift - 4),
  );
  radialBlob(
    ctx,
    ticket.x + ticket.w * 0.5,
    ticket.y + ticket.h * 1.02,
    span * 0.56,
    shiftedColor(palette.base, -92, 0.26, lift - 8),
  );

  const ribbon = (offset: number, width: number, alpha: number, hueShift: number) => {
    const gradient = ctx.createLinearGradient(
      ticket.x,
      ticket.y,
      ticket.x + ticket.w,
      ticket.y + ticket.h,
    );
    gradient.addColorStop(0, "rgba(255, 255, 255, 0)");
    gradient.addColorStop(
      0.34,
      shiftedColor(palette.base, hueShift, alpha, palette.light ? 8 : 26),
    );
    gradient.addColorStop(
      0.66,
      shiftedColor(palette.base, hueShift + 70, alpha, palette.light ? -6 : 20),
    );
    gradient.addColorStop(1, "rgba(255, 255, 255, 0)");
    ctx.strokeStyle = gradient;
    ctx.lineWidth = width;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(ticket.x - 60, ticket.y + ticket.h * (0.78 + offset));
    ctx.bezierCurveTo(
      ticket.x + ticket.w * 0.3,
      ticket.y + ticket.h * (0.26 + offset),
      ticket.x + ticket.w * 0.64,
      ticket.y + ticket.h * (0.94 + offset),
      ticket.x + ticket.w + 60,
      ticket.y + ticket.h * (0.4 + offset),
    );
    ctx.stroke();
  };
  ribbon(0, ticket.h * 0.2, 0.16, 36);
  ribbon(-0.12, ticket.h * 0.07, 0.2, 36);

  ctx.save();
  ctx.strokeStyle = withAlpha(palette.ink, palette.light ? 0.04 : 0.06);
  ctx.lineWidth = 1;
  const step = 48;
  for (let x = ticket.x + step / 2; x < ticket.x + ticket.w; x += step) {
    ctx.beginPath();
    ctx.moveTo(x, ticket.y);
    ctx.lineTo(x, ticket.y + ticket.h);
    ctx.stroke();
  }
  for (let y = ticket.y + step / 2; y < ticket.y + ticket.h; y += step) {
    ctx.beginPath();
    ctx.moveTo(ticket.x, y);
    ctx.lineTo(ticket.x + ticket.w, y);
    ctx.stroke();
  }
  ctx.restore();
}

function paintStarry(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
) {
  const { ticket } = layout;
  const span = Math.max(ticket.w, ticket.h);
  radialBlob(
    ctx,
    ticket.x + ticket.w * 0.76,
    ticket.y + ticket.h * 0.16,
    span * 0.56,
    palette.accentGlow,
  );
  radialBlob(
    ctx,
    ticket.x + ticket.w * 0.18,
    ticket.y + ticket.h * 0.86,
    span * 0.5,
    palette.glow,
  );

  const band = ctx.createLinearGradient(
    ticket.x,
    ticket.y + ticket.h,
    ticket.x + ticket.w,
    ticket.y,
  );
  band.addColorStop(0, "rgba(255, 255, 255, 0)");
  band.addColorStop(0.42, palette.glow);
  band.addColorStop(0.58, palette.accentGlow);
  band.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = band;
  ctx.fillRect(ticket.x, ticket.y, ticket.w, ticket.h);

  const random = seededRandom(layout.width * 31 + layout.height * 17);
  const count = Math.round((ticket.w * ticket.h) / 3600);
  for (let index = 0; index < count; index += 1) {
    const x = ticket.x + random() * ticket.w;
    const y = ticket.y + random() * ticket.h;
    const bright = random() < 0.12;
    const radius = bright ? 1.4 + random() * 1.2 : 0.6 + random() * 1;
    const alpha = 0.22 + random() * 0.5;
    if (bright) {
      drawSparkle(
        ctx,
        x,
        y,
        radius * 3.4,
        withAlpha(palette.ink, Math.min(0.75, alpha + 0.1)),
      );
      continue;
    }
    ctx.fillStyle = withAlpha(palette.ink, alpha);
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();
  }

  // 用几根细线把亮星连成星座。
  ctx.save();
  ctx.strokeStyle = withAlpha(palette.ink, 0.12);
  ctx.lineWidth = 0.9;
  const constellations = [
    [
      [0.14, 0.18],
      [0.22, 0.14],
      [0.3, 0.19],
      [0.27, 0.27],
    ],
    [
      [0.74, 0.72],
      [0.82, 0.66],
      [0.88, 0.74],
      [0.81, 0.82],
    ],
  ] as const;
  for (const points of constellations) {
    ctx.beginPath();
    points.forEach(([px, py], index) => {
      const x = ticket.x + ticket.w * px;
      const y = ticket.y + ticket.h * py;
      if (index === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
    points.forEach(([px, py]) => {
      drawSparkle(
        ctx,
        ticket.x + ticket.w * px,
        ticket.y + ticket.h * py,
        3.2,
        withAlpha(palette.ink, 0.6),
      );
    });
  }
  ctx.restore();
}

function paintRipple(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
) {
  const { ticket } = layout;
  const { x, y, r } = layout.watermark;
  radialBlob(ctx, x, y, r * 3.1, palette.glow);
  const maxRadius =
    Math.hypot(
      Math.max(x - ticket.x, ticket.x + ticket.w - x),
      Math.max(y - ticket.y, ticket.y + ticket.h - y),
    ) + 16;
  ctx.save();
  for (let radius = r + 34, index = 0; radius < maxRadius; radius += 38, index += 1) {
    ctx.strokeStyle = withAlpha(palette.ink, Math.max(0.03, 0.17 - index * 0.01));
    ctx.lineWidth = index % 2 ? 1 : 1.8;
    ctx.setLineDash(index % 3 === 2 ? [3, 10] : []);
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.stroke();
  }
  ctx.restore();

  // 柔和的流动色带，增加层次。
  const short = Math.min(ticket.w, ticket.h);
  const band = (
    baseRatio: number,
    ampRatio: number,
    wavelengthRatio: number,
    color: string,
    alpha: number,
    phase: number,
  ) => {
    const baseY = ticket.y + ticket.h * baseRatio;
    const amp = short * ampRatio;
    ctx.beginPath();
    ctx.moveTo(ticket.x, ticket.y + ticket.h);
    for (let px = ticket.x; px <= ticket.x + ticket.w + 8; px += 8) {
      const py =
        baseY +
        Math.sin(
          ((px - ticket.x) / (short * wavelengthRatio)) * Math.PI * 2 + phase,
        ) *
          amp;
      ctx.lineTo(px, py);
    }
    ctx.lineTo(ticket.x + ticket.w, ticket.y + ticket.h);
    ctx.closePath();
    ctx.fillStyle = withAlpha(color, alpha);
    ctx.fill();
  };
  band(0.76, 0.035, 0.55, palette.ink, palette.light ? 0.05 : 0.04, 0.2);
  band(0.85, 0.028, 0.42, palette.ink, palette.light ? 0.04 : 0.035, 1.1);
  band(0.93, 0.02, 0.36, palette.accent, palette.light ? 0.07 : 0.08, 2);
}

function paintBrocade(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
) {
  const { ticket } = layout;
  const sheen = ctx.createLinearGradient(
    ticket.x,
    ticket.y + ticket.h,
    ticket.x + ticket.w * 0.86,
    ticket.y,
  );
  sheen.addColorStop(0, "rgba(255, 255, 255, 0)");
  sheen.addColorStop(0.45, withAlpha("#ffffff", palette.light ? 0.3 : 0.07));
  sheen.addColorStop(0.62, withAlpha("#ffffff", palette.light ? 0.08 : 0.02));
  sheen.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = sheen;
  ctx.fillRect(ticket.x, ticket.y, ticket.w, ticket.h);

  const short = Math.min(ticket.w, ticket.h);
  const amplitude = short * 0.062;
  const step = 8;

  ctx.lineWidth = 1.3;
  ctx.strokeStyle = withAlpha(palette.ink, palette.light ? 0.13 : 0.1);
  for (let row = 0; row < 7; row += 1) {
    const baseY = ticket.y + ticket.h * (0.08 + row * 0.145);
    ctx.beginPath();
    for (let x = ticket.x; x <= ticket.x + ticket.w; x += step) {
      const y =
        baseY +
        Math.sin((x / (short * 0.36)) * Math.PI * 2 + row * 0.9) * amplitude;
      if (x === ticket.x) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }

  ctx.strokeStyle = withAlpha(palette.accent, palette.light ? 0.28 : 0.2);
  for (let row = 0; row < 5; row += 1) {
    const baseY = ticket.y + ticket.h * (0.16 + row * 0.18);
    ctx.beginPath();
    for (let x = ticket.x; x <= ticket.x + ticket.w; x += step) {
      const y =
        baseY +
        Math.sin(
          (x / (short * 0.26)) * Math.PI * 2 + row * 1.3 + Math.PI * 0.5,
        ) *
          amplitude *
          0.8;
      if (x === ticket.x) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }

  const corners: Array<[number, number, number, number]> = [
    [ticket.x, ticket.y, 0, Math.PI / 2],
    [ticket.x + ticket.w, ticket.y, Math.PI / 2, Math.PI],
    [ticket.x + ticket.w, ticket.y + ticket.h, Math.PI, Math.PI * 1.5],
    [ticket.x, ticket.y + ticket.h, Math.PI * 1.5, Math.PI * 2],
  ];
  ctx.lineWidth = 1;
  ctx.strokeStyle = withAlpha(palette.ink, palette.light ? 0.13 : 0.11);
  for (const [cx, cy, start, end] of corners) {
    for (const radius of [34, 50, 66]) {
      ctx.beginPath();
      ctx.arc(cx, cy, radius, start, end);
      ctx.stroke();
    }
  }
}

function paintArchivePaper(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
) {
  const { ticket } = layout;
  const paper = palette.metallic
    ? palette.top
    : palette.lightInk
      ? palette.mid
      : palette.light
        ? mixColor(palette.base, "#fffaf0", 0.8)
        : mixColor(palette.base, "#17131d", 0.42);
  const shade = palette.metallic
    ? palette.deep
    : palette.lightInk
      ? palette.deep
      : palette.light
        ? mixColor(palette.base, "#e6d6c2", 0.5)
        : mixColor(palette.base, "#0a0710", 0.62);
  const gradient = ctx.createLinearGradient(
    ticket.x,
    ticket.y,
    ticket.x + ticket.w,
    ticket.y + ticket.h,
  );
  gradient.addColorStop(0, paper);
  gradient.addColorStop(0.55, mixColor(paper, shade, palette.metallic ? 0.16 : 0.25));
  gradient.addColorStop(1, shade);
  ctx.fillStyle = gradient;
  ctx.fillRect(ticket.x, ticket.y, ticket.w, ticket.h);
  radialBlob(
    ctx,
    ticket.x + ticket.w * 0.2,
    ticket.y + ticket.h * 0.12,
    Math.max(ticket.w, ticket.h) * 0.55,
    palette.lightInk
      ? withAlpha(palette.top, 0.4)
      : palette.light
        ? "rgba(255, 255, 255, 0.4)"
        : palette.glow,
  );
  if (palette.metallic) paintGoldFoil(ctx, ticket);

  ctx.save();
  ctx.strokeStyle = withAlpha(palette.ink, palette.light ? 0.035 : 0.05);
  ctx.lineWidth = 1;
  for (let y = ticket.y + 18; y < ticket.y + ticket.h; y += 14) {
    ctx.beginPath();
    ctx.moveTo(ticket.x, y);
    ctx.lineTo(ticket.x + ticket.w, y);
    ctx.stroke();
  }
  const random = seededRandom(ticket.w * 13 + ticket.h * 7 + 41);
  ctx.fillStyle = withAlpha(palette.ink, palette.light ? 0.05 : 0.06);
  const count = Math.round((ticket.w * ticket.h) / 9000);
  for (let index = 0; index < count; index += 1) {
    ctx.fillRect(
      ticket.x + random() * ticket.w,
      ticket.y + random() * ticket.h,
      1.4,
      1.4,
    );
  }
  ctx.restore();
}

/** 金属箔质感：斜向扫光、窄高光带与细密拉丝纹理。 */
function paintGoldFoil(ctx: CanvasRenderingContext2D, rect: Rect) {
  ctx.save();
  const shine = ctx.createLinearGradient(
    rect.x,
    rect.y + rect.h,
    rect.x + rect.w,
    rect.y,
  );
  shine.addColorStop(0, "rgba(255, 250, 230, 0)");
  shine.addColorStop(0.16, "rgba(255, 250, 230, 0)");
  shine.addColorStop(0.34, withAlpha("#fff6cc", 0.28));
  shine.addColorStop(0.46, withAlpha("#fffdf2", 0.55));
  shine.addColorStop(0.56, withAlpha("#ffe9a3", 0.26));
  shine.addColorStop(0.72, "rgba(255, 250, 230, 0)");
  shine.addColorStop(1, "rgba(255, 250, 230, 0)");
  ctx.fillStyle = shine;
  ctx.fillRect(rect.x, rect.y, rect.w, rect.h);

  const sheen = ctx.createLinearGradient(
    rect.x + rect.w,
    rect.y + rect.h,
    rect.x,
    rect.y,
  );
  sheen.addColorStop(0, "rgba(255, 255, 255, 0)");
  sheen.addColorStop(0.22, "rgba(255, 252, 235, 0)");
  sheen.addColorStop(0.3, withAlpha("#fffbe8", 0.16));
  sheen.addColorStop(0.38, "rgba(255, 252, 235, 0)");
  sheen.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = sheen;
  ctx.fillRect(rect.x, rect.y, rect.w, rect.h);

  ctx.strokeStyle = withAlpha("#fff6d8", 0.05);
  ctx.lineWidth = 1;
  for (let offset = -rect.h; offset < rect.w; offset += 7) {
    ctx.beginPath();
    ctx.moveTo(rect.x + offset, rect.y + rect.h);
    ctx.lineTo(rect.x + offset + rect.h, rect.y);
    ctx.stroke();
  }
  ctx.restore();
}

function paintSurface(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  style: TicketStyle,
) {
  const { ticket } = layout;
  ctx.save();
  roundedRectPath(ctx, ticket.x, ticket.y, ticket.w, ticket.h, layout.radius);
  ctx.clip();

  if (style === "archive") {
    paintArchivePaper(ctx, layout, palette);
    ctx.restore();
    return;
  }

  const gradient = ctx.createLinearGradient(
    ticket.x,
    ticket.y,
    ticket.x + ticket.w,
    ticket.y + ticket.h,
  );
  // 金色把亮面铺得更大，深色只压进右下角，避免整张票发暗。
  if (palette.metallic) {
    gradient.addColorStop(0, palette.top);
    gradient.addColorStop(0.5, mixColor(palette.top, palette.mid, 0.35));
    gradient.addColorStop(0.8, palette.mid);
    gradient.addColorStop(1, palette.deep);
  } else {
    gradient.addColorStop(0, palette.top);
    gradient.addColorStop(0.52, palette.mid);
    gradient.addColorStop(1, palette.deep);
  }
  ctx.fillStyle = gradient;
  ctx.fillRect(ticket.x, ticket.y, ticket.w, ticket.h);

  const span = Math.max(ticket.w, ticket.h);
  if (style === "classic" || style === "ripple" || style === "brocade") {
    radialBlob(
      ctx,
      ticket.x + ticket.w * 0.16,
      ticket.y + ticket.h * 0.06,
      span * 0.52,
      palette.glow,
    );
  }
  if (style === "classic" || style === "ripple" || style === "brocade") {
    radialBlob(
      ctx,
      ticket.x + ticket.w * 0.92,
      ticket.y + ticket.h * 0.94,
      span * 0.46,
      palette.accentGlow,
    );
  }

  if (style === "classic") {
    const center = layout.watermark;
    ctx.strokeStyle = withAlpha(palette.ink, 0.06);
    ctx.lineWidth = 2;
    for (const radius of [center.r + 30, center.r + 92, center.r + 158]) {
      ctx.beginPath();
      ctx.arc(center.x, center.y, radius, 0, Math.PI * 2);
      ctx.stroke();
    }
  } else if (style === "aurora") {
    paintAurora(ctx, layout, palette);
  } else if (style === "starry") {
    paintStarry(ctx, layout, palette);
  } else if (style === "ripple") {
    paintRipple(ctx, layout, palette);
  } else {
    paintBrocade(ctx, layout, palette);
  }
  if (palette.metallic) paintGoldFoil(ctx, ticket);
  ctx.restore();
}

function drawMediaPill(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  style: TicketStyle,
  text: string,
) {
  const height = 32;
  const padX = style === "archive" ? 14 : 16;
  ctx.save();
  ctx.font = `500 ${layout.type.pill}px ${SANS}`;
  const width = Math.ceil(ctx.measureText(text).width) + padX * 2;
  const x = layout.header.pillRight - width;
  const y = layout.header.pillY;

  if (style === "archive" || style === "brocade") {
    roundedRectPath(ctx, x, y, width, height, style === "archive" ? 4 : 2);
    ctx.fillStyle = withAlpha(
      style === "brocade" ? palette.accent : palette.ink,
      style === "brocade" ? 0.16 : 0.06,
    );
    ctx.fill();
    ctx.strokeStyle = withAlpha(
      style === "brocade" ? palette.accent : palette.ink,
      style === "brocade" ? 0.7 : 0.4,
    );
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.fillStyle =
      style === "brocade" ? withAlpha(palette.ink, 0.92) : withAlpha(palette.ink, 0.82);
  } else if (style === "starry") {
    roundedRectPath(ctx, x, y, width, height, height / 2);
    ctx.fillStyle = withAlpha(palette.ink, 0.05);
    ctx.fill();
    ctx.strokeStyle = withAlpha(palette.accent, 0.7);
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.fillStyle = withAlpha(palette.ink, 0.9);
  } else if (style === "aurora") {
    roundedRectPath(ctx, x, y, width, height, height / 2);
    ctx.fillStyle = palette.light
      ? palette.lightInk
        ? withAlpha(palette.accent, 0.18)
        : "rgba(255, 255, 255, 0.34)"
      : withAlpha(palette.deep, 0.45);
    ctx.fill();
    ctx.strokeStyle = withAlpha(palette.accent, 0.75);
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.fillStyle = withAlpha(palette.ink, 0.92);
  } else if (style === "ripple") {
    roundedRectPath(ctx, x, y, width, height, height / 2);
    ctx.fillStyle = withAlpha(palette.ink, 0.08);
    ctx.fill();
    ctx.strokeStyle = withAlpha(palette.ink, 0.28);
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = withAlpha(palette.ink, 0.88);
  } else {
    roundedRectPath(ctx, x, y, width, height, 16);
    ctx.fillStyle = withAlpha(palette.ink, 0.12);
    ctx.fill();
    ctx.strokeStyle = withAlpha(palette.ink, 0.34);
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = withAlpha(palette.ink, 0.88);
  }
  ctx.textBaseline = "middle";
  ctx.fillText(text, x + padX, y + height / 2 + 0.5);
  ctx.restore();
}

function paintHeader(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  data: TicketCardData,
  style: TicketStyle,
  pillText?: string,
) {
  const { brandX, brandY } = layout.header;
  const size = layout.type.header;
  ctx.save();
  if (style === "aurora") {
    roundedRectPath(ctx, brandX - 20, brandY - 16, 12, 12, 3);
    ctx.fillStyle = palette.accent;
    ctx.fill();
    ctx.font = `700 ${size}px ${SANS}`;
    ctx.fillStyle = withAlpha(palette.ink, 0.95);
    ctx.fillText("月票纪念票", brandX, brandY);
  } else if (style === "starry") {
    drawSparkle(ctx, brandX - 16, brandY - 7, 6.5, withAlpha(palette.accent, 0.9));
    ctx.font = `600 ${size}px ${SERIF}`;
    ctx.fillStyle = withAlpha(palette.ink, 0.92);
    ctx.fillText("月票纪念票", brandX, brandY);
  } else if (style === "ripple") {
    ctx.font = `600 ${size}px ${SANS}`;
    const text = "月票纪念票";
    const width = ctx.measureText(text).width;
    roundedRectPath(ctx, brandX - 16, brandY - 26, width + 32, 36, 18);
    ctx.fillStyle = withAlpha(palette.ink, 0.1);
    ctx.fill();
    ctx.strokeStyle = withAlpha(palette.ink, 0.18);
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = withAlpha(palette.ink, 0.92);
    ctx.fillText(text, brandX, brandY);
  } else if (style === "brocade") {
    const sealX = brandX;
    const sealY = brandY - 22;
    roundedRectPath(ctx, sealX, sealY, 28, 28, 3);
    ctx.fillStyle = palette.accent;
    ctx.fill();
    roundedRectPath(ctx, sealX + 4, sealY + 4, 20, 20, 1.5);
    ctx.strokeStyle = withAlpha(palette.accentInk, 0.5);
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.save();
    ctx.font = `700 16px ${SERIF}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = palette.accentInk;
    ctx.fillText("月", sealX + 14, sealY + 15);
    ctx.restore();
    ctx.font = `600 ${size}px ${SERIF}`;
    ctx.fillStyle = withAlpha(palette.ink, 0.92);
    ctx.fillText("月票纪念票", brandX + 40, brandY);
  } else {
    ctx.font = `600 ${size}px ${SERIF}`;
    ctx.fillStyle = withAlpha(palette.ink, style === "archive" ? 0.92 : 0.9);
    ctx.fillText("月票纪念票", brandX, brandY);
    if (style === "archive") {
      const textWidth = ctx.measureText("月票纪念票").width;
      ctx.strokeStyle = withAlpha(palette.ink, 0.24);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(brandX + textWidth + 16, brandY - 7);
      ctx.lineTo(brandX + textWidth + 42, brandY - 7);
      ctx.stroke();
      fillDiamond(ctx, brandX + textWidth + 52, brandY - 7, 6, withAlpha(palette.accent, 0.75));
    }
  }
  ctx.restore();
  drawMediaPill(
    ctx,
    layout,
    palette,
    style,
    pillText ?? (MEDIA_LABELS[data.mediaType] || "轻小说"),
  );
}

function paintCoverTitle(
  ctx: CanvasRenderingContext2D,
  cfg: CoverTitle,
  data: TicketCardData,
  palette: TicketPalette,
  style: TicketStyle,
  band: boolean,
) {
  const family = style === "aurora" || style === "ripple" ? SANS : SERIF;
  const weight = style === "aurora" ? 800 : 700;
  const fitted = fitWrappedText(
    ctx,
    data.title,
    cfg.maxWidth,
    cfg.maxLines,
    cfg.maxSize,
    cfg.minSize,
    weight,
    family,
    TITLE_WRAP_WIDTH,
  );
  const bottom = data.author ? cfg.bottom : cfg.bottomNoAuthor;
  ctx.save();
  ctx.font = `${weight} ${fitted.size}px ${family}`;
  ctx.fillStyle = band ? palette.ink : COVER_INK;
  ctx.textAlign = cfg.align === "center" ? "center" : "left";
  if (!band) {
    ctx.shadowColor = "rgba(0, 0, 0, 0.45)";
    ctx.shadowBlur = 12;
  }
  fitted.lines.forEach((line, index) => {
    const baseline = bottom - (fitted.lines.length - 1 - index) * fitted.lineHeight;
    ctx.fillText(line, cfg.x, baseline);
  });
  ctx.shadowBlur = 0;
  if (data.author) {
    ctx.font = `500 ${cfg.authorSize}px ${SANS}`;
    ctx.fillStyle = band
      ? softInk(palette, 0.72)
      : withAlpha(COVER_INK, 0.84);
    ctx.fillText(
      fitSingleLine(ctx, data.author, cfg.maxWidth),
      cfg.x,
      cfg.authorBaseline,
    );
  }
  ctx.restore();
}

function paintCover(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  data: TicketCardData,
  cover: HTMLImageElement | null,
  style: TicketStyle,
) {
  const container = layout.cover;
  const mat = layout.coverMat;
  const art =
    layout.coverArt ??
    (mat > 0
      ? {
          x: container.x + mat,
          y: container.y + mat,
          w: container.w - mat * 2,
          h: container.h - mat * 2,
        }
      : container);
  const band = layout.coverTitleMode === "band";

  ctx.save();
  ctx.shadowColor =
    style === "aurora" || band ? "rgba(0, 0, 0, 0.45)" : "rgba(0, 0, 0, 0.36)";
  ctx.shadowBlur = style === "aurora" ? 28 : mat > 0 ? 22 : 24;
  ctx.shadowOffsetY = mat > 0 ? 9 : 12;
  coverPath(ctx, container, layout.coverRadius, layout.coverShape);
  ctx.fillStyle =
    mat > 0 ? mixColor("#fbf4e7", palette.base, 0.06) : palette.deep;
  ctx.fill();
  ctx.restore();

  if (mat > 0) {
    ctx.save();
    coverPath(ctx, container, layout.coverRadius, layout.coverShape);
    ctx.clip();
    const frame = ctx.createLinearGradient(
      container.x,
      container.y,
      container.x,
      container.y + container.h,
    );
    frame.addColorStop(0, mixColor("#fbf4e7", palette.base, 0.05));
    frame.addColorStop(1, mixColor("#eee2cd", palette.base, 0.08));
    ctx.fillStyle = frame;
    ctx.fillRect(container.x, container.y, container.w, container.h);
    ctx.restore();
  }

  paintArtwork(
    ctx,
    cover,
    mat > 0 ? art : container,
    art,
    mat > 0 ? Math.max(2, layout.coverRadius - 3) : layout.coverRadius,
    layout.coverShape,
    palette,
    data,
  );

  if (layout.coverTitle) {
    const titleBox = mat > 0 ? art : container;
    ctx.save();
    coverPath(
      ctx,
      mat > 0 ? art : container,
      mat > 0 ? Math.max(2, layout.coverRadius - 3) : layout.coverRadius,
      layout.coverShape,
    );
    ctx.clip();
    if (band) {
      ctx.fillStyle = withAlpha(palette.ink, 0.16);
      ctx.fillRect(container.x, art.y + art.h, container.w, 1.2);
    } else {
      const shadeY = titleBox.y + titleBox.h * (style === "brocade" ? 0.42 : 0.36);
      const shade = ctx.createLinearGradient(
        0,
        shadeY,
        0,
        titleBox.y + titleBox.h,
      );
      shade.addColorStop(0, "rgba(8, 7, 22, 0)");
      shade.addColorStop(0.55, "rgba(8, 7, 22, 0.48)");
      shade.addColorStop(1, "rgba(8, 9, 24, 0.93)");
      ctx.fillStyle = shade;
      ctx.fillRect(
        titleBox.x,
        shadeY,
        titleBox.w,
        titleBox.y + titleBox.h - shadeY,
      );
    }
    paintCoverTitle(ctx, layout.coverTitle, data, palette, style, band);
    ctx.restore();
  }

  if (mat > 0) {
    coverPath(ctx, container, layout.coverRadius, layout.coverShape);
    ctx.strokeStyle = withAlpha(palette.accent, 0.65);
    ctx.lineWidth = 1.4;
    ctx.stroke();
    coverPath(ctx, art, Math.max(2, layout.coverRadius - 3), "rect");
    ctx.strokeStyle = withAlpha(palette.accent, 0.35);
    ctx.lineWidth = 1;
    ctx.stroke();
    return;
  }

  if (style === "aurora") {
    const grad = ctx.createLinearGradient(
      container.x,
      container.y,
      container.x + container.w,
      container.y + container.h,
    );
    grad.addColorStop(0, withAlpha(palette.accent, 0.85));
    grad.addColorStop(
      1,
      palette.light
        ? withAlpha(mixColor(palette.base, "#000000", 0.3), 0.6)
        : shiftedColor(palette.base, 90, 0.8, 25),
    );
    coverPath(ctx, container, layout.coverRadius, layout.coverShape);
    ctx.strokeStyle = grad;
    ctx.lineWidth = 1.8;
    ctx.stroke();
  } else if (style === "starry") {
    coverPath(ctx, container, layout.coverRadius, layout.coverShape);
    ctx.strokeStyle = withAlpha(palette.accent, 0.7);
    ctx.lineWidth = 1.8;
    ctx.stroke();
    const inset = layout.coverShape === "arch" ? 8 : 7;
    const inner = {
      x: container.x + inset,
      y: container.y + inset,
      w: container.w - inset * 2,
      h: container.h - inset * 2,
    };
    coverPath(
      ctx,
      inner,
      layout.coverShape === "arch" ? inner.w / 2 : layout.coverRadius - inset,
      layout.coverShape,
    );
    ctx.strokeStyle = withAlpha(palette.ink, 0.2);
    ctx.lineWidth = 1;
    ctx.stroke();
  } else if (style === "ripple") {
    coverPath(ctx, container, layout.coverRadius, layout.coverShape);
    ctx.strokeStyle = withAlpha(palette.ink, 0.22);
    ctx.lineWidth = 2;
    ctx.stroke();
  } else if (style === "brocade") {
    roundedRectPath(
      ctx,
      container.x,
      container.y,
      container.w,
      container.h,
      layout.coverRadius,
    );
    ctx.strokeStyle = withAlpha("#ffffff", 0.24);
    ctx.lineWidth = 1.4;
    ctx.stroke();
    ctx.save();
    ctx.strokeStyle = withAlpha(palette.accent, 0.75);
    ctx.lineWidth = 1.6;
    const len = 22;
    const inset = 8;
    const corners: Array<[number, number, number]> = [
      [container.x + inset, container.y + inset, 1],
      [container.x + container.w - inset, container.y + inset, -1],
      [container.x + inset, container.y + container.h - inset, 1],
      [container.x + container.w - inset, container.y + container.h - inset, -1],
    ];
    corners.forEach(([cx, cy, sx], index) => {
      const sy = index < 2 ? 1 : -1;
      ctx.beginPath();
      ctx.moveTo(cx, cy + sy * len);
      ctx.lineTo(cx, cy);
      ctx.lineTo(cx + sx * len, cy);
      ctx.stroke();
    });
    ctx.restore();
  } else {
    roundedRectPath(
      ctx,
      container.x + 1,
      container.y + 1,
      container.w - 2,
      container.h - 2,
      layout.coverRadius - 1,
    );
    ctx.strokeStyle = withAlpha(COVER_INK, 0.24);
    ctx.lineWidth = 1.5;
    ctx.stroke();
  }
}

function paintBadge(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  data: TicketCardData,
  style: TicketStyle,
) {
  const text = `累计 ${data.totalTickets} 张`;
  const badgeStyle = layout.badge.style;
  const serif = badgeStyle === "plaque" || badgeStyle === "ribbon";
  ctx.save();
  ctx.font = `${serif ? 600 : 500} ${layout.type.badge}px ${serif ? SERIF : SANS}`;
  const width = Math.ceil(ctx.measureText(text).width) + (badgeStyle === "plaque" ? 34 : 30);
  const x =
    layout.badge.align === "right"
      ? layout.badge.x - width
      : layout.badge.align === "center"
        ? layout.badge.x - width / 2
        : layout.badge.x;
  const y = layout.badge.y;
  const h = layout.badge.h;

  if (badgeStyle === "pill") {
    ctx.save();
    ctx.shadowColor = "rgba(0, 0, 0, 0.26)";
    ctx.shadowBlur = 12;
    ctx.shadowOffsetY = 4;
    roundedRectPath(ctx, x, y, width, h, h / 2);
    ctx.fillStyle = palette.accent;
    ctx.fill();
    ctx.restore();
    ctx.fillStyle = palette.accentInk;
  } else if (badgeStyle === "ribbon") {
    ctx.save();
    ctx.shadowColor = "rgba(0, 0, 0, 0.25)";
    ctx.shadowBlur = 10;
    ctx.shadowOffsetY = 4;
    ctx.beginPath();
    ctx.moveTo(x, y);
    ctx.lineTo(x + width, y);
    ctx.lineTo(x + width, y + h);
    ctx.lineTo(x + width / 2, y + h - 7);
    ctx.lineTo(x, y + h);
    ctx.closePath();
    ctx.fillStyle = palette.accent;
    ctx.fill();
    ctx.restore();
    ctx.strokeStyle = withAlpha(palette.accentInk, 0.25);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(x + 5, y + 5);
    ctx.lineTo(x + 5, y + h - 9);
    ctx.moveTo(x + width - 5, y + 5);
    ctx.lineTo(x + width - 5, y + h - 9);
    ctx.stroke();
    ctx.fillStyle = palette.accentInk;
  } else if (badgeStyle === "plaque") {
    ctx.save();
    ctx.shadowColor = "rgba(0, 0, 0, 0.24)";
    ctx.shadowBlur = 10;
    ctx.shadowOffsetY = 4;
    roundedRectPath(ctx, x, y, width, h, 3);
    ctx.fillStyle = palette.accent;
    ctx.fill();
    ctx.restore();
    roundedRectPath(ctx, x + 3.5, y + 3.5, width - 7, h - 7, 1.5);
    ctx.strokeStyle = withAlpha(palette.accentInk, 0.45);
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = palette.accentInk;
  } else if (badgeStyle === "glass") {
    roundedRectPath(ctx, x, y, width, h, h / 2);
    ctx.fillStyle = palette.light
      ? palette.lightInk
        ? withAlpha(palette.accent, 0.2)
        : "rgba(255, 255, 255, 0.58)"
      : "rgba(12, 10, 22, 0.45)";
    ctx.fill();
    ctx.strokeStyle = withAlpha(palette.accent, 0.85);
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.fillStyle = palette.ink;
  } else {
    roundedRectPath(ctx, x, y, width, h, h / 2);
    ctx.fillStyle = palette.light
      ? palette.lightInk
        ? withAlpha(palette.accent, 0.16)
        : "rgba(255, 255, 255, 0.52)"
      : withAlpha(palette.deep, 0.62);
    ctx.fill();
    ctx.strokeStyle = withAlpha(
      style === "starry" ? palette.accent : palette.ink,
      style === "starry" ? 0.75 : 0.24,
    );
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.fillStyle = palette.ink;
  }
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(text, x + width / 2, y + h / 2 + 1);
  ctx.restore();
}

function paintWatermark(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  style: TicketStyle,
) {
  const { x, y, r } = layout.watermark;
  ctx.save();
  if (style === "archive") {
    ctx.save();
    ctx.shadowColor = "rgba(0, 0, 0, 0.22)";
    ctx.shadowBlur = 10;
    ctx.shadowOffsetY = 3;
    ctx.beginPath();
    ctx.arc(x, y, r, 0, Math.PI * 2);
    ctx.fillStyle = palette.accent;
    ctx.fill();
    ctx.restore();
    ctx.beginPath();
    ctx.arc(x, y, r * 0.8, 0, Math.PI * 2);
    ctx.strokeStyle = withAlpha(palette.accentInk, 0.55);
    ctx.lineWidth = 1.4;
    ctx.stroke();
    ctx.font = `700 ${Math.round(r * 0.92)}px ${SERIF}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = palette.accentInk;
    ctx.fillText("月", x, y + 2);
    ctx.restore();
    return;
  }
  if (style === "aurora") {
    for (const [radius, alpha] of [
      [r * 0.92, 0.06],
      [r * 1.4, 0.045],
      [r * 1.88, 0.03],
    ] as const) {
      ctx.beginPath();
      ctx.arc(x, y, radius, 0, Math.PI * 2);
      ctx.strokeStyle = withAlpha(palette.ink, alpha);
      ctx.lineWidth = 1.5;
      ctx.stroke();
    }
    ctx.strokeStyle = withAlpha(palette.accent, 0.28);
    ctx.lineWidth = 3;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.arc(x, y, r * 1.4, -2.4, -1.1);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(x, y, r * 1.4, 0.6, 1.5);
    ctx.stroke();
    ctx.restore();
    return;
  }
  if (style === "starry") {
    ctx.strokeStyle = withAlpha(palette.accent, 0.35);
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.arc(x, y, r, 0, Math.PI * 2);
    ctx.stroke();
    ctx.setLineDash([2, 9]);
    ctx.strokeStyle = withAlpha(palette.ink, 0.22);
    ctx.beginPath();
    ctx.arc(x, y, r * 0.86, 0, Math.PI * 2);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.font = `700 ${Math.round(r * 0.86)}px ${SERIF}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = withAlpha(palette.accent, 0.45);
    ctx.fillText("月", x, y + 2);
    for (const [dx, dy] of [
      [0, -r],
      [r, 0],
      [0, r],
      [-r, 0],
    ] as const) {
      drawSparkle(ctx, x + dx, y + dy, 4.5, withAlpha(palette.accent, 0.7));
    }
    ctx.restore();
    return;
  }
  if (style === "ripple") {
    ctx.beginPath();
    ctx.arc(x, y, r, 0, Math.PI * 2);
    ctx.fillStyle = withAlpha(palette.ink, 0.07);
    ctx.fill();
    ctx.strokeStyle = withAlpha(palette.ink, 0.18);
    ctx.lineWidth = 1.5;
    ctx.stroke();
    ctx.setLineDash([3, 8]);
    ctx.strokeStyle = withAlpha(palette.accent, 0.3);
    ctx.beginPath();
    ctx.arc(x, y, r * 1.22, 0, Math.PI * 2);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.font = `700 ${Math.round(r * 0.82)}px ${SERIF}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = withAlpha(palette.ink, 0.3);
    ctx.fillText("月", x, y + 2);
    ctx.restore();
    return;
  }
  if (style === "brocade") {
    ctx.translate(x, y);
    ctx.rotate(-0.14);
    roundedRectPath(ctx, -r, -r, r * 2, r * 2, 4);
    ctx.strokeStyle = withAlpha(palette.accent, 0.5);
    ctx.lineWidth = 2.4;
    ctx.stroke();
    roundedRectPath(ctx, -r + 5, -r + 5, r * 2 - 10, r * 2 - 10, 2);
    ctx.strokeStyle = withAlpha(palette.accent, 0.34);
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.font = `700 ${Math.round(r * 1.12)}px ${SERIF}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = withAlpha(palette.accent, 0.5);
    ctx.fillText("月", 0, 2);
    ctx.restore();
    return;
  }
  // classic
  ctx.globalAlpha = 0.13;
  ctx.strokeStyle = palette.ink;
  ctx.fillStyle = palette.ink;
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.arc(x, y, r, 0, Math.PI * 2);
  ctx.stroke();
  ctx.beginPath();
  ctx.arc(x, y, r * 0.82, 0, Math.PI * 2);
  ctx.stroke();
  ctx.font = `700 ${Math.round(r * 0.7)}px ${SERIF}`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("月", x, y + 2);
  ctx.restore();
}

function dividerLine(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  offset = 0,
) {
  const divider = layout.divider;
  ctx.beginPath();
  if (divider.vertical) {
    ctx.moveTo(divider.pos + offset, divider.start);
    ctx.lineTo(divider.pos + offset, divider.end);
  } else {
    ctx.moveTo(divider.start, divider.pos + offset);
    ctx.lineTo(divider.end, divider.pos + offset);
  }
  ctx.stroke();
}

function paintDivider(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  style: TicketStyle,
) {
  const divider = layout.divider;
  const center = (divider.start + divider.end) / 2;
  const cx = divider.vertical ? divider.pos : center;
  const cy = divider.vertical ? center : divider.pos;
  ctx.save();
  ctx.lineCap = "round";

  if (style === "classic" || divider.style === "dashed") {
    ctx.setLineDash([2, 9]);
    ctx.lineWidth = 2;
    ctx.strokeStyle = withAlpha(palette.ink, 0.48);
    dividerLine(ctx, layout);
    ctx.setLineDash([]);
    for (const [dx, dy] of [
      [divider.start - 12, divider.pos],
      [divider.end + 12, divider.pos],
    ] as const) {
      if (divider.vertical) {
        fillDiamond(ctx, dx, dy - 12, 6, withAlpha(palette.ink, 0.55));
      } else {
        fillDiamond(ctx, dx, dy, 6, withAlpha(palette.ink, 0.55));
      }
    }
  } else if (divider.style === "double") {
    ctx.lineWidth = 1.2;
    ctx.strokeStyle = withAlpha(palette.ink, 0.34);
    dividerLine(ctx, layout, -2.5);
    ctx.strokeStyle = withAlpha(palette.ink, 0.16);
    dividerLine(ctx, layout, 2.5);
    fillDiamond(ctx, cx, cy, 9, palette.accent);
  } else if (divider.style === "glow") {
    const gradient = divider.vertical
      ? ctx.createLinearGradient(
          divider.pos,
          divider.start,
          divider.pos,
          divider.end,
        )
      : ctx.createLinearGradient(
          divider.start,
          divider.pos,
          divider.end,
          divider.pos,
        );
    gradient.addColorStop(0, "rgba(255, 255, 255, 0)");
    gradient.addColorStop(0.5, withAlpha(palette.ink, 0.48));
    gradient.addColorStop(1, "rgba(255, 255, 255, 0)");
    ctx.strokeStyle = gradient;
    ctx.lineWidth = 1.6;
    dividerLine(ctx, layout);
    fillDiamond(ctx, cx, cy, 8, withAlpha(palette.accent, 0.95));
  } else if (divider.style === "star") {
    ctx.strokeStyle = withAlpha(palette.accent, 0.55);
    ctx.lineWidth = 1.3;
    dividerLine(ctx, layout);
    drawSparkle(ctx, cx, cy, 7.5, withAlpha(palette.accent, 0.9));
    for (const [ex, ey] of [
      [divider.start, divider.pos],
      [divider.end, divider.pos],
    ] as const) {
      const px = divider.vertical ? divider.pos : ex;
      const py = divider.vertical ? ey : divider.pos;
      ctx.beginPath();
      ctx.arc(px, py, 2.6, 0, Math.PI * 2);
      ctx.fillStyle = withAlpha(palette.accent, 0.7);
      ctx.fill();
    }
  } else if (divider.style === "wave") {
    const amplitude = 3.2;
    ctx.strokeStyle = withAlpha(palette.ink, 0.42);
    ctx.lineWidth = 2;
    ctx.beginPath();
    let first = true;
    for (let value = divider.start; value <= divider.end; value += 4) {
      const offset = Math.sin(((value - divider.start) / 22) * Math.PI * 2) * amplitude;
      const px = divider.vertical ? divider.pos + offset : value;
      const py = divider.vertical ? value : divider.pos + offset;
      if (first) {
        ctx.moveTo(px, py);
        first = false;
      } else {
        ctx.lineTo(px, py);
      }
    }
    ctx.stroke();
    for (const value of [divider.start, divider.end]) {
      const px = divider.vertical ? divider.pos : value;
      const py = divider.vertical ? value : divider.pos;
      ctx.beginPath();
      ctx.arc(px, py, 3, 0, Math.PI * 2);
      ctx.fillStyle = withAlpha(palette.accent, 0.7);
      ctx.fill();
    }
  } else {
    ctx.strokeStyle = withAlpha(palette.accent, 0.55);
    ctx.lineWidth = 1.2;
    dividerLine(ctx, layout, -3);
    ctx.strokeStyle = withAlpha(palette.ink, 0.2);
    ctx.lineWidth = 1;
    dividerLine(ctx, layout, 3);
    fillDiamond(ctx, cx, cy, 8, palette.accent);
    for (const value of [divider.start, divider.end]) {
      const px = divider.vertical ? divider.pos : value;
      const py = divider.vertical ? value : divider.pos;
      ctx.save();
      ctx.translate(px, py);
      ctx.rotate(Math.PI / 4);
      ctx.fillStyle = withAlpha(palette.accent, 0.7);
      ctx.fillRect(-3, -3, 6, 6);
      ctx.restore();
    }
  }
  ctx.restore();
}

function paintStubTitle(
  ctx: CanvasRenderingContext2D,
  cfg: StubTitle,
  data: TicketCardData,
  palette: TicketPalette,
  style: TicketStyle,
) {
  const fitted = fitWrappedText(
    ctx,
    data.title,
    cfg.maxWidth,
    cfg.maxLines,
    cfg.maxSize,
    cfg.minSize,
    700,
    SERIF,
  );
  ctx.save();
  ctx.font = `700 ${fitted.size}px ${SERIF}`;
  ctx.fillStyle = palette.ink;
  ctx.textAlign = cfg.align === "center" ? "center" : "left";
  let lastBaseline = cfg.firstBaseline;
  fitted.lines.forEach((line, index) => {
    lastBaseline = cfg.firstBaseline + index * fitted.lineHeight;
    ctx.fillText(line, cfg.x, lastBaseline);
  });
  if (data.author) {
    ctx.font = `500 ${cfg.authorSize}px ${SANS}`;
    ctx.fillStyle =
      style === "starry"
        ? withAlpha(palette.accent, 0.82)
        : softInk(palette, 0.62);
    ctx.fillText(
      fitSingleLine(ctx, data.author, cfg.maxWidth),
      cfg.x,
      lastBaseline + cfg.authorGap,
    );
  }
  ctx.restore();
}

function paintFields(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  data: TicketCardData,
) {
  const values = [
    data.voterName,
    `${data.totalTickets} 张`,
    data.firstDateLabel,
    data.numberLabel,
  ];
  const { slots, style } = layout.fields;
  const { label: labelSize, value: valueSize } = layout.type;
  const valueOffset = FIELD_VALUE_OFFSET;
  const boxTop = FIELD_BOX_TOP;
  const boxHeight = FIELD_BOX_HEIGHT;
  ctx.save();
  slots.forEach((slot, index) => {
    const raw = values[index] ?? "";
    ctx.textAlign = "left";
    ctx.textBaseline = "alphabetic";
    if (style === "glass") {
      const bx = slot.x - FIELD_PAD;
      const by = slot.y - boxTop;
      const bw = slot.width + FIELD_PAD * 2;
      roundedRectPath(ctx, bx, by, bw, boxHeight, 16);
      ctx.fillStyle = fieldPanel(palette, 0.42, "rgba(255, 255, 255, 0.07)");
      ctx.fill();
      ctx.strokeStyle = withAlpha(palette.ink, 0.16);
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.font = `500 ${labelSize}px ${SANS}`;
      ctx.fillStyle = softInk(palette, 0.62);
      const label = FIELD_LABELS[index];
      ctx.fillText(label, slot.x, slot.y);
      ctx.beginPath();
      ctx.arc(
        slot.x + ctx.measureText(label).width + 9,
        slot.y - Math.round(labelSize * 0.32),
        3,
        0,
        Math.PI * 2,
      );
      ctx.fillStyle = palette.accent;
      ctx.fill();
      ctx.fillStyle = palette.ink;
      ctx.fillText(
        fitFieldValue(ctx, raw, slot.width, valueSize, SANS),
        slot.x,
        slot.y + valueOffset,
      );
    } else if (style === "soft") {
      const bx = slot.x - FIELD_PAD;
      const by = slot.y - boxTop;
      const bw = slot.width + FIELD_PAD * 2;
      roundedRectPath(ctx, bx, by, bw, boxHeight, 20);
      ctx.fillStyle = fieldPanel(palette, 0.46, withAlpha(palette.ink, 0.09));
      ctx.fill();
      ctx.font = `500 ${labelSize}px ${SANS}`;
      ctx.fillStyle = softInk(palette, 0.6);
      ctx.fillText(FIELD_LABELS[index], slot.x, slot.y);
      ctx.fillStyle = palette.ink;
      ctx.fillText(
        fitFieldValue(ctx, raw, slot.width, valueSize, SANS),
        slot.x,
        slot.y + valueOffset,
      );
    } else if (style === "boxed") {
      const lineY = slot.y - boxTop;
      ctx.strokeStyle = withAlpha(palette.ink, 0.26);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(slot.x, lineY);
      ctx.lineTo(slot.x + slot.width, lineY);
      ctx.stroke();
      ctx.strokeStyle = withAlpha(palette.accent, 0.85);
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(slot.x, lineY);
      ctx.lineTo(slot.x + 26, lineY);
      ctx.stroke();
      ctx.font = `500 ${labelSize}px ${SANS}`;
      ctx.fillStyle = softInk(palette, 0.56);
      ctx.fillText(FIELD_LABELS[index], slot.x, slot.y);
      ctx.fillStyle = palette.ink;
      ctx.fillText(
        fitFieldValue(ctx, raw, slot.width, valueSize, SERIF),
        slot.x,
        slot.y + valueOffset,
      );
    } else if (style === "centered") {
      const cx = slot.x + slot.width / 2;
      ctx.textAlign = "center";
      ctx.font = `500 ${labelSize}px ${SANS}`;
      // 浅色底的标签与其它版式一样用正文色，点缀色只留给装饰线。
      ctx.fillStyle = palette.light
        ? softInk(palette, 0.62)
        : withAlpha(palette.accent, 0.9);
      ctx.fillText(FIELD_LABELS[index], cx, slot.y);
      ctx.strokeStyle = withAlpha(palette.accent, 0.55);
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(cx - 12, slot.y + Math.round(labelSize * 0.63));
      ctx.lineTo(cx + 12, slot.y + Math.round(labelSize * 0.63));
      ctx.stroke();
      ctx.fillStyle = palette.ink;
      ctx.fillText(
        fitFieldValue(ctx, raw, slot.width, valueSize, SERIF),
        cx,
        slot.y + valueOffset,
      );
      ctx.textAlign = "left";
    } else if (style === "rule") {
      const x = slot.x + 14;
      fillDiamond(
        ctx,
        slot.x + 4,
        slot.y - Math.round(labelSize * 0.32),
        6,
        withAlpha(palette.accent, 0.9),
      );
      ctx.font = `500 ${labelSize}px ${SANS}`;
      ctx.fillStyle = softInk(palette, 0.58);
      ctx.fillText(FIELD_LABELS[index], x, slot.y);
      ctx.fillStyle = palette.ink;
      ctx.fillText(
        fitFieldValue(ctx, raw, slot.width - 14, valueSize, SERIF),
        x,
        slot.y + valueOffset,
      );
      const ruleY = slot.y + valueOffset + Math.round(valueSize * 0.46);
      ctx.strokeStyle = withAlpha(palette.ink, 0.2);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x, ruleY);
      ctx.lineTo(slot.x + slot.width, ruleY);
      ctx.stroke();
      ctx.strokeStyle = withAlpha(palette.accent, 0.8);
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(x, ruleY);
      ctx.lineTo(x + 22, ruleY);
      ctx.stroke();
    } else {
      ctx.font = `500 ${labelSize}px ${SANS}`;
      ctx.fillStyle = softInk(palette, 0.62);
      ctx.fillText(FIELD_LABELS[index], slot.x, slot.y);
      ctx.fillStyle = palette.ink;
      ctx.fillText(
        fitFieldValue(ctx, raw, slot.width, valueSize, SANS),
        slot.x,
        slot.y + valueOffset,
      );
    }
  });
  ctx.restore();
}

function paintFooter(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  style: TicketStyle,
) {
  ctx.save();
  ctx.font = `500 ${layout.type.footer}px ${SANS}`;
  ctx.fillStyle =
    style === "starry"
      ? withAlpha(palette.accent, 0.55)
      : softInk(palette, 0.45);
  ctx.fillText("SF NOVEL FLOW", layout.footer.leftX, layout.footer.y);
  const mark = "MONTHLY TICKET";
  ctx.fillText(
    mark,
    layout.footer.rightX - ctx.measureText(mark).width,
    layout.footer.y,
  );
  if (style === "brocade") {
    fillDiamond(
      ctx,
      (layout.footer.leftX + layout.footer.rightX) / 2,
      layout.footer.y - 4,
      5,
      withAlpha(palette.accent, 0.7),
    );
  }
  ctx.restore();
}

function drawFretCorner(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  sx: number,
  sy: number,
  color: string,
) {
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(sx, sy);
  ctx.strokeStyle = color;
  ctx.lineWidth = 1.6;
  ctx.lineCap = "square";
  ctx.beginPath();
  ctx.moveTo(0, 26);
  ctx.lineTo(0, 0);
  ctx.lineTo(26, 0);
  ctx.moveTo(8, 26);
  ctx.lineTo(8, 8);
  ctx.lineTo(26, 8);
  ctx.moveTo(8, 17);
  ctx.lineTo(17, 17);
  ctx.lineTo(17, 8);
  ctx.stroke();
  ctx.restore();
}

function paintFrame(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  style: TicketStyle,
) {
  const { ticket } = layout;
  ctx.save();
  if (style === "archive") {
    roundedRectPath(ctx, ticket.x + 11, ticket.y + 11, ticket.w - 22, ticket.h - 22, 8);
    ctx.strokeStyle = withAlpha(palette.ink, 0.34);
    ctx.lineWidth = 1.4;
    ctx.stroke();
    roundedRectPath(ctx, ticket.x + 17, ticket.y + 17, ticket.w - 34, ticket.h - 34, 6);
    ctx.strokeStyle = withAlpha(palette.ink, 0.16);
    ctx.lineWidth = 1;
    ctx.stroke();
    const inset = 17;
    const len = 24;
    const corners: Array<[number, number, number, number]> = [
      [ticket.x + inset, ticket.y + inset, 1, 1],
      [ticket.x + ticket.w - inset, ticket.y + inset, -1, 1],
      [ticket.x + inset, ticket.y + ticket.h - inset, 1, -1],
      [ticket.x + ticket.w - inset, ticket.y + ticket.h - inset, -1, -1],
    ];
    ctx.strokeStyle = withAlpha(palette.accent, 0.6);
    ctx.lineWidth = 2.2;
    for (const [cx, cy, sx, sy] of corners) {
      ctx.beginPath();
      ctx.moveTo(cx, cy + sy * len);
      ctx.lineTo(cx, cy);
      ctx.lineTo(cx + sx * len, cy);
      ctx.stroke();
    }
  } else if (style === "aurora") {
    const grad = ctx.createLinearGradient(
      ticket.x,
      ticket.y,
      ticket.x + ticket.w,
      ticket.y + ticket.h,
    );
    grad.addColorStop(0, withAlpha(palette.accent, 0.85));
    grad.addColorStop(
      0.5,
      palette.light
        ? withAlpha(mixColor(palette.base, "#000000", 0.2), 0.65)
        : shiftedColor(palette.base, 120, 0.85, 22),
    );
    grad.addColorStop(1, palette.accent);
    ctx.save();
    ctx.shadowColor = withAlpha(palette.accent, 0.5);
    ctx.shadowBlur = 18;
    roundedRectPath(ctx, ticket.x + 2, ticket.y + 2, ticket.w - 4, ticket.h - 4, layout.radius - 1);
    ctx.strokeStyle = grad;
    ctx.lineWidth = 2.2;
    ctx.stroke();
    ctx.restore();
    roundedRectPath(ctx, ticket.x + 11, ticket.y + 11, ticket.w - 22, ticket.h - 22, layout.radius - 8);
    ctx.strokeStyle = withAlpha(palette.ink, 0.12);
    ctx.lineWidth = 1;
    ctx.stroke();
  } else if (style === "starry") {
    roundedRectPath(ctx, ticket.x + 11, ticket.y + 11, ticket.w - 22, ticket.h - 22, layout.radius - 5);
    ctx.strokeStyle = withAlpha(palette.accent, 0.55);
    ctx.lineWidth = 1.3;
    ctx.stroke();
    roundedRectPath(ctx, ticket.x + 17, ticket.y + 17, ticket.w - 34, ticket.h - 34, layout.radius - 8);
    ctx.strokeStyle = withAlpha(palette.ink, 0.16);
    ctx.lineWidth = 1;
    ctx.stroke();
    const inset = 24;
    for (const [cx, cy] of [
      [ticket.x + inset, ticket.y + inset],
      [ticket.x + ticket.w - inset, ticket.y + inset],
      [ticket.x + inset, ticket.y + ticket.h - inset],
      [ticket.x + ticket.w - inset, ticket.y + ticket.h - inset],
    ] as const) {
      drawSparkle(ctx, cx, cy, 5, withAlpha(palette.accent, 0.75));
    }
  } else if (style === "ripple") {
    roundedRectPath(ctx, ticket.x + 9, ticket.y + 9, ticket.w - 18, ticket.h - 18, layout.radius - 9);
    ctx.strokeStyle = withAlpha(palette.ink, 0.16);
    ctx.lineWidth = 1.5;
    ctx.stroke();
  } else if (style === "brocade") {
    roundedRectPath(ctx, ticket.x + 11, ticket.y + 11, ticket.w - 22, ticket.h - 22, 8);
    ctx.strokeStyle = withAlpha(palette.accent, 0.7);
    ctx.lineWidth = 2;
    ctx.stroke();
    roundedRectPath(ctx, ticket.x + 18, ticket.y + 18, ticket.w - 36, ticket.h - 36, 6);
    ctx.strokeStyle = withAlpha(palette.ink, 0.2);
    ctx.lineWidth = 1;
    ctx.stroke();
    const inset = 18;
    const corners: Array<[number, number, number, number]> = [
      [ticket.x + inset, ticket.y + inset, 1, 1],
      [ticket.x + ticket.w - inset, ticket.y + inset, -1, 1],
      [ticket.x + inset, ticket.y + ticket.h - inset, 1, -1],
      [ticket.x + ticket.w - inset, ticket.y + ticket.h - inset, -1, -1],
    ];
    for (const [cx, cy, sx, sy] of corners) {
      drawFretCorner(ctx, cx, cy, sx, sy, withAlpha(palette.accent, 0.5));
    }
  } else {
    roundedRectPath(ctx, ticket.x + 10, ticket.y + 10, ticket.w - 20, ticket.h - 20, 14);
    ctx.strokeStyle = withAlpha(palette.ink, 0.16);
    ctx.lineWidth = 1;
    ctx.stroke();
  }
  ctx.restore();
}

type QuoteBlock = {
  lines: string[];
  size: number;
  lineHeight: number;
};

function quoteParagraphs(text: string) {
  return text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

const QUOTE_CLOSING = "，。！？、；：）》」』】”’…";
const QUOTE_OPENING = "（《「『【“‘";

/** 贪心折行并处理中文行首禁则：收尾标点不落在行首。 */
function wrapCjk(ctx: CanvasRenderingContext2D, text: string, maxWidth: number) {
  const chars = Array.from(text);
  const lines: string[] = [];
  let start = 0;
  while (start < chars.length) {
    let end = start + 1;
    while (
      end < chars.length &&
      ctx.measureText(chars.slice(start, end + 1).join("")).width <= maxWidth
    ) {
      end += 1;
    }
    if (end < chars.length) {
      while (end - start > 1 && QUOTE_CLOSING.includes(chars[end])) end -= 1;
    }
    while (end - start > 1 && QUOTE_OPENING.includes(chars[end - 1])) end -= 1;
    lines.push(chars.slice(start, end).join(""));
    start = end;
  }
  return lines;
}

/** 折成多行时按字数均分；均分后过宽或被标点打乱时回退到贪心折行。 */
function balanceQuoteLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  lineCount: number,
) {
  const chars = Array.from(text);
  const per = Math.ceil(chars.length / lineCount);
  const lines: string[] = [];
  for (let index = 0; index < chars.length; index += per) {
    lines.push(chars.slice(index, index + per).join(""));
  }
  for (let index = 1; index < lines.length; index += 1) {
    while (lines[index].length > 1 && QUOTE_CLOSING.includes(lines[index][0])) {
      const previous = lines[index - 1];
      if (ctx.measureText(previous + lines[index][0]).width <= maxWidth) {
        lines[index - 1] = previous + lines[index][0];
        lines[index] = lines[index].slice(1);
      } else {
        const previousChars = Array.from(previous);
        const tail = previousChars.pop();
        if (!tail || QUOTE_CLOSING.includes(tail)) break;
        lines[index - 1] = previousChars.join("");
        lines[index] = tail + lines[index];
      }
    }
  }
  return lines.every((line) => ctx.measureText(line).width <= maxWidth)
    ? lines
    : null;
}

function wrapQuoteParagraph(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
) {
  const greedy = wrapCjk(ctx, text, maxWidth);
  if (greedy.length < 2) return greedy;
  return balanceQuoteLines(ctx, text, maxWidth, greedy.length) ?? greedy;
}

/** 语录保留用户换行并自动缩小字号；超出最大行数时末行省略。 */
function fitQuoteLines(
  ctx: CanvasRenderingContext2D,
  paragraphs: string[],
  maxWidth: number,
  maxLines: number,
  maxSize: number,
  minSize: number,
): QuoteBlock {
  for (let size = maxSize; size >= minSize; size -= 1) {
    ctx.font = `600 ${size}px ${SERIF}`;
    const lines: string[] = [];
    let overflow = false;
    for (const paragraph of paragraphs) {
      for (const line of wrapQuoteParagraph(ctx, paragraph, maxWidth)) {
        if (lines.length >= maxLines) {
          overflow = true;
          break;
        }
        lines.push(line);
      }
      if (overflow) break;
    }
    if (!overflow) return { lines, size, lineHeight: Math.round(size * 1.62) };
  }
  ctx.font = `600 ${minSize}px ${SERIF}`;
  const collected: string[] = [];
  for (const paragraph of paragraphs) {
    for (const line of wrapQuoteParagraph(ctx, paragraph, maxWidth)) {
      collected.push(line);
    }
  }
  const lines = collected.slice(0, maxLines);
  if (collected.length > maxLines && lines.length) {
    let last = `${lines[lines.length - 1]}…`;
    while (last.length > 1 && ctx.measureText(last).width > maxWidth) {
      last = `${last.slice(0, -2)}…`;
    }
    lines[lines.length - 1] = last;
  }
  return { lines, size: minSize, lineHeight: Math.round(minSize * 1.62) };
}

function paintBackBody(
  ctx: CanvasRenderingContext2D,
  layout: CardLayout,
  palette: TicketPalette,
  data: TicketCardData,
  style: TicketStyle,
  orientation: TicketOrientation,
) {
  const landscape = orientation === "landscape";
  const left = layout.header.brandX;
  const right = layout.header.pillRight;
  const contentWidth = right - left;
  const cx = (left + right) / 2;
  const top = layout.header.brandY + (landscape ? 52 : 56);
  const bottom = layout.footer.y - 38;
  const centerY = (top + bottom) / 2;
  const paragraphs = data.quote ? quoteParagraphs(data.quote) : [];
  const seal = (r: number, y: number) =>
    paintWatermark(
      ctx,
      { ...layout, watermark: { x: cx, y, r } },
      palette,
      style,
    );
  const rule = (y: number) => {
    const half = landscape ? 108 : 92;
    paintDivider(
      ctx,
      {
        ...layout,
        divider: {
          vertical: false,
          pos: y,
          start: cx - half,
          end: cx + half,
          style: layout.divider.style,
        },
      },
      palette,
      style,
    );
  };

  ctx.save();
  if (paragraphs.length) {
    const maxWidth = landscape
      ? Math.min(640, contentWidth * 0.72)
      : contentWidth - 8;
    const fitted = fitQuoteLines(
      ctx,
      paragraphs,
      maxWidth,
      landscape ? 3 : 5,
      landscape ? 30 : 34,
      landscape ? 20 : 22,
    );
    const sealR = landscape ? 26 : 30;
    const gapSeal = landscape ? 18 : 22;
    const gapAttr = landscape ? 16 : 22;
    const gapRule = landscape ? 22 : 28;
    const attrSize = landscape ? 16 : 17;
    const attrHeight = Math.round(attrSize * 1.2);
    const linesHeight = fitted.lineHeight * fitted.lines.length;
    const blockHeight =
      sealR * 2 + gapSeal + linesHeight + gapAttr + attrHeight + gapRule + 10;
    const blockTop = Math.round(centerY - blockHeight / 2);
    const quoteTop = blockTop + sealR * 2 + gapSeal;

    seal(sealR, blockTop + sealR);

    ctx.font = `600 ${fitted.size}px ${SERIF}`;
    ctx.fillStyle = withAlpha(palette.ink, 0.94);
    ctx.textAlign = "center";
    ctx.textBaseline = "alphabetic";
    fitted.lines.forEach((line, index) => {
      const lineCenter = quoteTop + fitted.lineHeight * (index + 0.5);
      ctx.fillText(line, cx, lineCenter + fitted.size * 0.36);
    });

    const attribTop = quoteTop + linesHeight + gapAttr;
    ctx.font = `500 ${attrSize}px ${SANS}`;
    ctx.fillStyle = softInk(palette, 0.62);
    const attribution = `—— 《${data.title}》${data.author ? ` ${data.author}` : ""}`;
    ctx.fillText(
      fitSingleLine(ctx, attribution, contentWidth - 16),
      cx,
      attribTop + attrSize * 0.96,
    );
    rule(attribTop + attrHeight + gapRule);
  } else {
    const sealR = landscape ? 40 : 46;
    const gapSeal = landscape ? 20 : 26;
    const gapAuthor = landscape ? 10 : 14;
    const gapRule = landscape ? 22 : 28;
    const maxWidth = landscape
      ? Math.min(620, contentWidth * 0.7)
      : contentWidth - 32;
    const title = fitWrappedText(
      ctx,
      data.title,
      maxWidth,
      2,
      landscape ? 34 : 38,
      landscape ? 24 : 26,
      700,
      SERIF,
      maxWidth,
    );
    const authorSize = landscape ? 16 : 17;
    const authorHeight = Math.round(authorSize * 1.2);
    const titleHeight = title.lineHeight * title.lines.length;
    const blockHeight =
      sealR * 2 +
      gapSeal +
      titleHeight +
      (data.author ? gapAuthor + authorHeight : 0) +
      gapRule +
      10;
    const blockTop = Math.round(centerY - blockHeight / 2);
    const titleTop = blockTop + sealR * 2 + gapSeal;

    seal(sealR, blockTop + sealR);

    ctx.font = `700 ${title.size}px ${SERIF}`;
    ctx.fillStyle = withAlpha(palette.ink, 0.94);
    ctx.textAlign = "center";
    ctx.textBaseline = "alphabetic";
    title.lines.forEach((line, index) => {
      const lineCenter = titleTop + title.lineHeight * (index + 0.5);
      ctx.fillText(line, cx, lineCenter + title.size * 0.36);
    });

    let cursor = titleTop + titleHeight;
    if (data.author) {
      const authorTop = cursor + gapAuthor;
      ctx.font = `500 ${authorSize}px ${SANS}`;
      ctx.fillStyle = softInk(palette, 0.62);
      ctx.fillText(
        fitSingleLine(ctx, data.author, contentWidth - 16),
        cx,
        authorTop + authorSize * 0.96,
      );
      cursor = authorTop + authorHeight;
    }
    rule(cursor + gapRule);
  }
  ctx.restore();
}

function paintNotches(ctx: CanvasRenderingContext2D, layout: CardLayout) {
  if (!layout.notches.length) return;
  ctx.save();
  ctx.globalCompositeOperation = "destination-out";
  ctx.fillStyle = "#000";
  for (const notch of layout.notches) {
    ctx.beginPath();
    ctx.arc(notch.x, notch.y, notch.r, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.restore();
}

/** 在已按逻辑尺寸缩放好的上下文上绘制整张纪念票。 */
export function paintTicket(
  ctx: CanvasRenderingContext2D,
  data: TicketCardData,
  cover: HTMLImageElement | null,
  options: TicketOptions = DEFAULT_TICKET_OPTIONS,
  orientation: TicketOrientation = ticketOrientation(cover),
) {
  const style = options.style;
  const layout = resolveLayout(style, orientation, cover, options.showCoverTitle);
  const palette = paletteFor(options.color);

  ctx.save();
  ctx.clearRect(0, 0, layout.width, layout.height);
  ctx.textAlign = "left";
  ctx.textBaseline = "alphabetic";

  paintSurface(ctx, layout, palette, style);
  if (style === "classic" || style === "starry") {
    for (const sparkle of layout.sparkles) {
      drawSparkle(
        ctx,
        sparkle.x,
        sparkle.y,
        sparkle.r,
        withAlpha(style === "starry" ? palette.accent : palette.ink, sparkle.alpha),
      );
    }
  }
  paintHeader(ctx, layout, palette, data, style);
  paintCover(ctx, layout, palette, data, cover, style);
  paintBadge(ctx, layout, palette, data, style);
  paintDivider(ctx, layout, palette, style);
  paintWatermark(ctx, layout, palette, style);
  if (layout.stubTitle) {
    paintStubTitle(ctx, layout.stubTitle, data, palette, style);
  }
  paintFields(ctx, layout, palette, data);
  paintFooter(ctx, layout, palette, style);
  paintFrame(ctx, layout, palette, style);
  paintNotches(ctx, layout);
  ctx.restore();
}

/** 绘制纪念票背面：与正面同尺寸、同配色与样式，展示语录或作品印章。 */
export function paintTicketBack(
  ctx: CanvasRenderingContext2D,
  data: TicketCardData,
  cover: HTMLImageElement | null,
  options: TicketOptions = DEFAULT_TICKET_OPTIONS,
  orientation: TicketOrientation = ticketOrientation(cover),
) {
  const style = options.style;
  const layout = resolveLayout(style, orientation, cover, options.showCoverTitle);
  const palette = paletteFor(options.color);

  ctx.save();
  ctx.clearRect(0, 0, layout.width, layout.height);
  ctx.textAlign = "left";
  ctx.textBaseline = "alphabetic";

  paintSurface(ctx, layout, palette, style);
  if (style === "classic" || style === "starry") {
    for (const sparkle of layout.sparkles) {
      drawSparkle(
        ctx,
        sparkle.x,
        sparkle.y,
        sparkle.r,
        withAlpha(style === "starry" ? palette.accent : palette.ink, sparkle.alpha),
      );
    }
  }
  paintHeader(ctx, layout, palette, data, style, data.numberLabel);
  paintBackBody(ctx, layout, palette, data, style, orientation);
  paintFooter(ctx, layout, palette, style);
  paintFrame(ctx, layout, palette, style);
  paintNotches(ctx, layout);
  ctx.restore();
}
