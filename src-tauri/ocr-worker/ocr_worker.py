"""桌面端离线章节图片 OCR worker。

负责读取本地图片（静态图或 GIF），执行背景水印清理、固定行切分与拼音遮盖，
并通过外置 PP-OCRv6 ONNX 识别模型返回正文文本；支持一次性 CLI 模式与 `--server` 常驻 JSON 行协议模式。
"""

import argparse
import contextlib
import gc
import json
import os
import sys
import threading
from pathlib import Path
from typing import BinaryIO, Callable

import numpy as np
from PIL import Image, ImageFilter, ImageSequence
import rapidocr
from rapidocr.ch_ppocr_rec import TextRecInput, TextRecognizer
from rapidocr.utils.parse_parameters import ParseParams

PINYIN_TOP_CROP_RATIO = 0.39  # 每个固定高度条带默认覆盖顶部 39%，清除残留拼音。
# 固定高度方案的切分参数固定在代码中，避免调用端传入互相矛盾的尺寸配置。
FIXED_BLOCK_HEIGHT = 38
FIXED_GAP = 0
FIXED_TOP_PAD = 5
FIXED_BOTTOM_PAD = 0
# 水印主体颜色 #FFD5CC 的 RGB 值。水印先经轻度模糊后颜色稳定，因此使用较小容差
# 定位，尽量不将正文边缘和其他浅色内容包含进掩码。
WATERMARK_RGB = np.array([255, 213, 204], dtype=np.int16)
# RGB 颜色距离平方阈值，允许的最大颜色偏差。
WATERMARK_COLOR_TOLERANCE = 25
# 水印掩码只处理亮色区域，避免误伤深色正文或其他插图颜色。该值为 RGB 三通道平均值。
WATERMARK_MIN_BRIGHTNESS = 150
# 水印掩码在检测到的水印边缘外扩张一圈像素，补上抗锯齿边缘。
WATERMARK_MASK_EXPANSION = 1
# 常驻 worker 在最后一次识别后保留模型的时间；模型释放后下次请求再延迟加载。
ENGINE_IDLE_SECONDS = 3 * 60


def flatten_frame(frame: Image.Image) -> Image.Image:
    """将输入帧合成到纯白底色上，返回无透明通道的 RGB 图像。

    参数:
        frame: Pillow 图像帧（可能带透明通道或调色板）。

    返回:
        不透明 RGB 图像。
    """
    rgba = frame.convert("RGBA")
    output = Image.new("RGB", rgba.size, "white")
    output.paste(rgba, mask=rgba.getchannel("A"))
    return output


def denoise_frame(image: Image.Image) -> Image.Image:
    """生成仅用于水印定位的轻度模糊副本。"""
    return image.filter(ImageFilter.GaussianBlur(radius=0.6))


def watermark_mask(image: Image.Image) -> np.ndarray:
    """从去噪副本中检测接近 #FFD5CC 的背景水印位置。"""
    rgb = np.asarray(image.convert("RGB"), dtype=np.int32)
    color_distance_squared = ((rgb - WATERMARK_RGB) ** 2).sum(axis=2)
    light = rgb.mean(axis=2) >= WATERMARK_MIN_BRIGHTNESS
    pink = (rgb[:, :, 0] >= rgb[:, :, 1] + 8) & (rgb[:, :, 1] >= rgb[:, :, 2] + 2)
    mask = (color_distance_squared <= WATERMARK_COLOR_TOLERANCE**2) & light & pink
    if WATERMARK_MASK_EXPANSION:
        mask_image = Image.fromarray((mask * 255).astype(np.uint8), mode="L")
        mask = (
            np.asarray(
                mask_image.filter(
                    ImageFilter.MaxFilter(size=WATERMARK_MASK_EXPANSION * 2 + 1)
                )
            )
            > 0
        )
    return mask


def apply_watermark_mask(image: Image.Image, mask: np.ndarray) -> Image.Image:
    """将去噪副本检测到的水印位置覆盖到未去噪原图上，并保护与深色笔画重叠处。"""
    rgb = np.asarray(image.convert("RGB"), dtype=np.uint8).copy()
    if mask.shape != rgb.shape[:2]:
        raise ValueError("水印掩码尺寸与原图不一致")
    brightness = rgb.mean(axis=2)
    light_watermark = mask & (brightness >= 185)
    rgb[light_watermark] = 255
    dark_overlap = mask & ~light_watermark
    if dark_overlap.any():
        gray = (
            np.rint(rgb[:, :, 0] * 0.299 + rgb[:, :, 1] * 0.587 + rgb[:, :, 2] * 0.114)
            .clip(0, 255)
            .astype(np.uint8)
        )
        rgb[dark_overlap] = gray[dark_overlap, None]
    return Image.fromarray(rgb, mode="RGB")


def frames_from_file(path: Path) -> list[Image.Image]:
    """按帧读取图片文件并统一平铺为白底 RGB 图像列表。"""
    with Image.open(path) as source:
        return [flatten_frame(frame.copy()) for frame in ImageSequence.Iterator(source)]


def has_recognizable_content(image: Image.Image) -> bool:
    """判断图像是否包含灰度值低于 250 的可识别前景像素。"""
    gray = np.asarray(image.convert("L"))
    return bool((gray < 250).any())


class RecognitionEngine:
    """仅使用外置 PP-OCRv6 识别模型的离线 RapidOCR 执行器。"""

    def __init__(self, model_path: Path):
        if not model_path.is_file():
            raise RuntimeError(
                "OCR 识别模型不存在；请按 README.md 中的说明下载 PP-OCRv6_rec_small.onnx"
            )
        config_path = Path(rapidocr.__file__).with_name("config.yaml")
        config = ParseParams.load(config_path)
        # 正文图片已按固定高度分成正向单行，不加载检测或方向分类模型。
        config.Rec.model_path = str(model_path)
        config.Rec.engine_cfg = config.EngineConfig[config.Rec.engine_type.value]
        config.Rec.font_path = config.Global.font_path
        config.Rec.model_root_dir = config.Global.model_root_dir
        self.engine = TextRecognizer(config.Rec)

    def close(self) -> None:
        """释放底层 ONNX session；无显式 close 接口时断开引用交由垃圾回收释放。"""
        engine = self.engine
        self.engine = None
        close = getattr(engine, "close", None)
        if callable(close):
            close()

    def recognize(self, image: np.ndarray) -> str:
        """对单行 RGB 图像数组执行文字识别并返回原始结果文本。"""
        if self.engine is None:
            raise RuntimeError("OCR 识别引擎已释放")
        result = self.engine(TextRecInput(img=image, return_word_box=False))
        return result.txts[0] if result.txts else ""


def create_engine(model_path: Path) -> RecognitionEngine:
    """创建单模型离线识别引擎，不初始化检测或方向分类器。"""
    return RecognitionEngine(model_path)


class EngineCache:
    """常驻 worker 内的单例识别引擎，按需惰性加载并在连续空闲后自动释放。"""

    def __init__(self, model_path: Path):
        self.model_path = model_path
        self._engine: RecognitionEngine | None = None
        self._lock = threading.Lock()
        self._unload_timer: threading.Timer | None = None
        self._generation = 0

    def _unload_if_current(self, generation: int) -> None:
        with self._lock:
            if generation != self._generation:
                return
            self._unload_timer = None
            self._unload_engine_locked()

    def _unload_engine_locked(self) -> None:
        engine = self._engine
        self._engine = None
        if engine is None:
            return
        try:
            engine.close()
        except Exception as error:
            print(f"OCR 引擎释放失败：{error}", file=sys.stderr)
        finally:
            del engine
            gc.collect()

    def _schedule_unload_locked(self) -> None:
        self._generation += 1
        generation = self._generation
        if self._unload_timer is not None:
            self._unload_timer.cancel()
        timer = threading.Timer(
            ENGINE_IDLE_SECONDS,
            self._unload_if_current,
            args=(generation,),
        )
        timer.daemon = True
        self._unload_timer = timer
        timer.start()

    def recognize(self, path: Path, segments_dir: Path | None) -> str:
        """在互斥锁保护下串行复用单例引擎识别单张章节图片。"""
        with self._lock:
            self._generation += 1
            if self._unload_timer is not None:
                self._unload_timer.cancel()
                self._unload_timer = None
            try:
                return recognize(
                    path,
                    self.model_path,
                    segments_dir,
                    engine_factory=self._get_engine_locked,
                )
            finally:
                if self._engine is not None:
                    self._schedule_unload_locked()

    def _get_engine_locked(self) -> RecognitionEngine:
        if self._engine is None:
            self._engine = create_engine(self.model_path)
        return self._engine

    def close(self) -> None:
        """取消空闲定时器并立即释放已缓存的识别引擎。"""
        with self._lock:
            self._generation += 1
            if self._unload_timer is not None:
                self._unload_timer.cancel()
                self._unload_timer = None
            self._unload_engine_locked()


def recognition_only(engine: RecognitionEngine, line: Image.Image) -> str:
    """对单行图像执行 OCR 识别，返回去除首尾空白后的识别文本。

    与 Android 端保持一致，保留数字、英文、标点等有效非汉字行，不再按汉字范围丢弃。
    """
    return engine.recognize(np.asarray(line.convert("RGB"))).strip()


def save_segment_preview(
    image: Image.Image,
    segments_dir: Path | None,
    frame_index: int,
    suffix: str,
) -> None:
    """按需将中间处理图像写入诊断目录；未指定目录时直接跳过。"""
    if segments_dir is None:
        return
    segments_dir.mkdir(parents=True, exist_ok=True)
    image.save(segments_dir / f"frame-{frame_index:04d}-{suffix}.png")


def prepare_frame(
    frame: Image.Image,
    segments_dir: Path | None,
    frame_index: int,
) -> Image.Image | None:
    """完成单帧去噪、水印清理和纯白检查；清理后全白时返回 `None`。"""
    denoised = denoise_frame(frame)
    save_segment_preview(denoised, segments_dir, frame_index, "denoised")
    mask = watermark_mask(denoised)
    save_segment_preview(
        Image.fromarray(np.where(mask, 255, 0).astype(np.uint8)),
        segments_dir,
        frame_index,
        "watermark-mask",
    )
    cleaned = apply_watermark_mask(frame, mask)
    save_segment_preview(cleaned, segments_dir, frame_index, "watermark-removed")
    return cleaned if has_recognizable_content(cleaned) else None


def grayscale_frame(image: Image.Image) -> np.ndarray:
    """将已清除水印的原图转换为灰度数组。"""
    return np.asarray(image.convert("L"))


def split_fixed_height(gray: np.ndarray) -> list[tuple[int, int]]:
    """按固定顶部留白与固定行高生成条带纵向边界列表。"""
    if FIXED_BLOCK_HEIGHT < 1 or FIXED_GAP < 0 or FIXED_TOP_PAD < 0:
        raise ValueError("固定高度分行参数无效")
    if FIXED_TOP_PAD + FIXED_BOTTOM_PAD >= gray.shape[0]:
        raise ValueError("固定高度分行的边缘忽略高度不能覆盖整张图片")
    bounds: list[tuple[int, int]] = []
    start = FIXED_TOP_PAD
    content_end = gray.shape[0] - FIXED_BOTTOM_PAD
    while start < content_end:
        end = min(start + FIXED_BLOCK_HEIGHT, content_end)
        bounds.append((start, end))
        start = end + FIXED_GAP
    return bounds


def cover_pinyin(
    gray: np.ndarray, bounds: list[tuple[int, int]], ratio: float
) -> np.ndarray:
    """用白色矩形覆盖每个固定条带顶部的拼音区域。"""
    result = gray.copy()
    for start, end in bounds:
        cover_end = start + round((end - start) * ratio)
        result[start:cover_end, :] = 255
    return result


def extract_fixed_height_lines(
    gray: np.ndarray,
    bounds: list[tuple[int, int]],
) -> list[Image.Image]:
    """按边界提取完整宽度的固定高度条带图像列表。"""
    return [Image.fromarray(gray[start:end, :]) for start, end in bounds]


def process_frame(
    frame: Image.Image,
    segments_dir: Path | None,
    frame_index: int,
    pinyin_top_crop_ratio: float,
) -> list[Image.Image]:
    """执行单帧完整预处理并返回非纯白 OCR 条带列表。"""
    prepared = prepare_frame(frame, segments_dir, frame_index)
    if prepared is None:
        return []
    gray = grayscale_frame(prepared)
    bounds = split_fixed_height(gray)
    covered = cover_pinyin(gray, bounds, pinyin_top_crop_ratio)
    save_segment_preview(
        Image.fromarray(covered), segments_dir, frame_index, "pinyin-covered"
    )
    lines = extract_fixed_height_lines(covered, bounds)
    content_lines = [line for line in lines if has_recognizable_content(line)]
    for line_index, line in enumerate(content_lines, start=1):
        save_segment_preview(line, segments_dir, frame_index, f"line-{line_index:04d}")
    return content_lines


def recognize(
    path: Path,
    model_path: Path,
    segments_dir: Path | None,
    engine: RecognitionEngine | None = None,
    engine_factory: Callable[[], RecognitionEngine] | None = None,
) -> str:
    """对本地图片执行完整预处理与离线 OCR 识别。"""
    line_images: list[Image.Image] = []
    for frame_index, frame in enumerate(frames_from_file(path), start=1):
        line_images.extend(
            process_frame(frame, segments_dir, frame_index, PINYIN_TOP_CROP_RATIO)
        )
    if not line_images:
        return ""

    owned_engine: RecognitionEngine | None = None
    if engine is not None:
        active_engine = engine
    elif engine_factory is not None:
        active_engine = engine_factory()
    else:
        owned_engine = create_engine(model_path)
        active_engine = owned_engine
    try:
        return "\n".join(
            filter(None, (recognition_only(active_engine, line) for line in line_images))
        )
    finally:
        if owned_engine is not None:
            owned_engine.close()


def serve(model_path: Path, protocol_stdout: BinaryIO) -> None:
    """运行常驻 JSON 行协议循环，逐行读取 stdin 请求并向独立协议通道写入响应。

    参数:
        model_path: ONNX 识别模型路径。
        protocol_stdout: 与 OS fd 1 隔离的独立二进制协议输出流。
    """
    cache = EngineCache(model_path)
    try:
        for raw_line in sys.stdin.buffer:
            if not raw_line.strip():
                continue
            try:
                request = json.loads(raw_line)
                input_path = Path(request["input"])
                segments_value = request.get("segments_dir")
                segments_dir = Path(segments_value) if segments_value else None
                if not input_path.is_file():
                    raise RuntimeError("OCR 输入图片不存在")
                text = cache.recognize(input_path, segments_dir)
                response = {"ok": True, "text": text}
            except Exception as error:
                detail = str(error).strip() or "未提供详细信息"
                print(f"{type(error).__name__}: {detail}", file=sys.stderr)
                response = {"ok": False, "error": f"{type(error).__name__}: {detail}"}
            protocol_stdout.write(
                (json.dumps(response, ensure_ascii=False) + "\n").encode("utf-8")
            )
            protocol_stdout.flush()
    finally:
        cache.close()


def main() -> int:
    """解析命令行参数、隔离 OS 级 stdout 文件描述符并执行识别或常驻协议服务。"""
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", type=Path)
    parser.add_argument("--model-path", required=True, type=Path)
    parser.add_argument("--segments-dir", type=Path)
    parser.add_argument(
        "--server",
        action="store_true",
        help="以常驻 JSON 协议进程运行，复用 OCR 引擎",
    )
    args = parser.parse_args()
    if not args.model_path.is_file():
        raise RuntimeError(
            "OCR 识别模型不存在；请按 README.md 中的说明下载 PP-OCRv6_rec_small.onnx"
        )
    if not args.server:
        if args.input is None or not args.input.is_file():
            raise RuntimeError("OCR 输入图片不存在")

    # 在操作系统文件描述符层隔离协议输出通道：先复制 fd 1 供协议写入，
    # 再将 fd 1 重定向到 fd 2（stderr），防止 ONNX Runtime / OpenCV 等原生 C/C++ 输出污染协议流。
    sys.stdout.flush()
    sys.stderr.flush()
    protocol_fd = os.dup(1)
    try:
        os.dup2(2, 1)
        protocol_stdout = os.fdopen(protocol_fd, "wb")
    except Exception:
        os.close(protocol_fd)
        raise

    try:
        with contextlib.redirect_stdout(sys.stderr):
            if args.server:
                serve(args.model_path, protocol_stdout)
                return 0
            text = recognize(
                args.input,
                args.model_path,
                args.segments_dir,
            )
        protocol_stdout.write(text.encode("utf-8"))
        protocol_stdout.flush()
        return 0
    finally:
        protocol_stdout.close()


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        detail = str(error).strip() or "未提供详细信息"
        print(f"{type(error).__name__}: {detail}", file=sys.stderr)
        raise SystemExit(1)
