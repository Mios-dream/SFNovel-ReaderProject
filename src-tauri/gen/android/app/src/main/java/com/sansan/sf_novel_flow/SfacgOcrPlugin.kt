package com.sansan.sf_novel_flow

import android.app.Activity
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.util.Log
import ai.onnxruntime.OnnxTensor
import ai.onnxruntime.OrtEnvironment
import ai.onnxruntime.OrtSession
import ai.onnxruntime.TensorInfo
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import pl.droidsonroids.gif.GifDrawable
import java.io.BufferedInputStream
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.io.OutputStreamWriter
import java.io.PrintWriter
import java.nio.FloatBuffer
import java.nio.charset.StandardCharsets
import java.util.Arrays
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import kotlin.math.ceil
import kotlin.math.round

/**
 * Android 端章节图片 OCR 命令的调用参数。
 *
 * @property sourcePath 待识别的本地图片绝对路径。
 * @property segmentsDir 可选的诊断输出目录；非空时保存去水印图、行切片及失败报告。
 */
@InvokeArg
class RecognizeChapterArgs {
    lateinit var sourcePath: String
    var segmentsDir: String? = null
}

/**
 * Android 端本地图片 OCR 插件。
 *
 * 负责静态图与多帧 GIF 解码、水印清理、固定行切分以及基于 ONNX Runtime 的离线识别；
 * 识别会话通过应用级 `Context` 惰性缓存并在空闲后自动卸载，避免识别器持有 `Activity` 引用。
 */
@TauriPlugin
class SfacgOcrPlugin(activity: Activity) : Plugin(activity) {
    private val appContext: Context = activity.applicationContext
    private val recognizerLock = Any()

    /** 有界单线程执行器，避免每次 OCR 请求无上限派生裸线程。 */
    private val ocrExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "sfacg-ocr-worker").apply { isDaemon = true }
    }

    /** 空闲定时卸载执行器，在连续空闲达到阈值后释放原生 ONNX 会话。 */
    private val unloadExecutor = Executors.newSingleThreadScheduledExecutor { runnable ->
        Thread(runnable, "sfacg-ocr-idle").apply { isDaemon = true }
    }

    private var cachedRecognizer: OnnxChapterRecognizer? = null
    private var unloadTask: ScheduledFuture<*>? = null
    private var unloadGeneration = 0L

    /**
     * 异步识别指定图片中的章节正文并返回合并后的文本。
     *
     * @param invoke Tauri 调用上下文，成功时返回 `{ text }`，失败时返回带阶段与诊断路径的错误说明。
     */
    @Command
    fun recognizeChapter(invoke: Invoke) {
        val args = try {
            invoke.parseArgs(RecognizeChapterArgs::class.java)
        } catch (error: Exception) {
            invoke.reject("OCR 参数无效：${error.message ?: "未知错误"}")
            return
        }
        ocrExecutor.execute {
            val progress = OcrProgress()
            var segments: File? = null
            try {
                progress.stage = "检查输入文件"
                val source = File(args.sourcePath)
                require(source.isFile) { "OCR 输入图片不存在：${source.absolutePath}" }
                val segmentDirectory = args.segmentsDir
                    ?.takeIf { it.isNotBlank() }
                    ?.let(::prepareSegmentsDirectory)
                segments = segmentDirectory
                progress.stage = "加载 OCR 模型"
                val text = recognizeWithCachedRecognizer { recognizer ->
                    recognizeFrames(source, segmentDirectory, recognizer, progress)
                }
                if (text.isBlank()) throw IllegalStateException("未识别到可用文字")
                invoke.resolve(JSObject().put("text", text))
            } catch (error: Throwable) {
                val report = writeFailureReport(segments, progress.stage, error)
                Log.e(LOG_TAG, "OCR failed at ${progress.stage}", error)
                invoke.reject(formatFailure(progress.stage, error, report))
            }
        }
    }

    /**
     * 在串行锁保护下复用或初始化识别器执行识别，并在完成后重置空闲卸载计时。
     *
     * @param block 持有已就绪识别器执行具体识别逻辑的回调。
     * @return 识别得到的正文文本。
     */
    private fun recognizeWithCachedRecognizer(
        block: (OnnxChapterRecognizer) -> String,
    ): String = synchronized(recognizerLock) {
        cancelScheduledUnloadLocked()
        val recognizer = cachedRecognizer ?: OnnxChapterRecognizer(appContext).also {
            cachedRecognizer = it
        }
        try {
            block(recognizer)
        } finally {
            scheduleRecognizerUnloadLocked()
        }
    }

    /** 取消待执行的空闲卸载任务并递增代数，防止旧任务误关新会话。 */
    private fun cancelScheduledUnloadLocked() {
        unloadGeneration++
        unloadTask?.cancel(false)
        unloadTask = null
    }

    /** 安排在连续空闲 [OCR_IDLE_SECONDS] 秒后卸载缓存的 ONNX 识别器。 */
    private fun scheduleRecognizerUnloadLocked() {
        val generation = ++unloadGeneration
        unloadTask?.cancel(false)
        unloadTask = unloadExecutor.schedule({
            synchronized(recognizerLock) {
                if (generation != unloadGeneration) return@synchronized
                val recognizer = cachedRecognizer
                cachedRecognizer = null
                unloadTask = null
                runCatching { recognizer?.close() }
                    .onFailure { error -> Log.w(LOG_TAG, "Failed to unload idle OCR model", error) }
            }
        }, OCR_IDLE_SECONDS, TimeUnit.SECONDS)
    }

    /**
     * 确保诊断输出目录存在且为有效文件夹。
     *
     * @param path 诊断目录路径。
     * @return 已就绪的目录对象。
     */
    private fun prepareSegmentsDirectory(path: String): File = File(path).also { directory ->
        require(directory.isDirectory || directory.mkdirs()) {
            "无法创建 OCR 诊断目录：${directory.absolutePath}"
        }
        require(directory.isDirectory) { "OCR 诊断目录不是文件夹：${directory.absolutePath}" }
    }

    /**
     * 通过文件头魔数（`GIF87a` / `GIF89a`）判断是否为 GIF 文件，不依赖扩展名。
     *
     * @param source 待检查的本地图片文件。
     * @return 文件头匹配 GIF 魔数时返回 `true`。
     */
    private fun isGifFile(source: File): Boolean {
        val header = ByteArray(6)
        val read = source.inputStream().use { input ->
            var offset = 0
            while (offset < header.size) {
                val count = input.read(header, offset, header.size - offset)
                if (count <= 0) break
                offset += count
            }
            offset
        }
        if (read < header.size) return false
        return header[0] == 'G'.code.toByte() &&
            header[1] == 'I'.code.toByte() &&
            header[2] == 'F'.code.toByte() &&
            header[3] == '8'.code.toByte() &&
            (header[4] == '7'.code.toByte() || header[4] == '9'.code.toByte()) &&
            header[5] == 'a'.code.toByte()
    }

    /**
     * 按静态图或 GIF 逐帧解码并执行识别，合并各非空帧的文本。
     *
     * 所有 GIF（含单帧与 0 延迟多帧动图）均统一由 `GifDrawable` 同步逐帧解码，
     * 避免已废弃 `Movie.decodeFile` 丢失第 2..N 帧以及异步 `seekToFrame` 造成的帧竞态。
     *
     * @param source 待识别图片文件。
     * @param segments 可选诊断目录。
     * @param recognizer 已初始化的 ONNX 识别器。
     * @param progress 当前执行阶段记录，用于失败诊断。
     * @return 合并后的识别正文。
     */
    private fun recognizeFrames(
        source: File,
        segments: File?,
        recognizer: OnnxChapterRecognizer,
        progress: OcrProgress,
    ): String {
        val frameTexts = ArrayList<String>()
        if (!isGifFile(source)) {
            progress.stage = "解码输入图片"
            decodeMutableBitmap(source).useBitmap { bitmap ->
                frameTexts += recognizeBitmap(bitmap, segments, 1, recognizer, progress)
            }
        } else {
            val gif = GifDrawable(source)
            try {
                // 立即停止自动播放，避免后台渲染线程与同步逐帧定位产生竞态。
                gif.stop()
                require(gif.numberOfFrames > 0) { "GIF 中不包含可识别帧" }
                for (index in 0 until gif.numberOfFrames) {
                    progress.stage = "解码 GIF 第 ${index + 1}/${gif.numberOfFrames} 帧"
                    val frame = gif.seekToFrameAndGet(index).let { decoded ->
                        require(decoded.width > 0 && decoded.height > 0) {
                            decoded.recycle()
                            "GIF 第 ${index + 1} 帧尺寸无效"
                        }
                        // cleanWatermarkInPlace 会分块就地将透明像素合成到白底，直接复用可写 ARGB_8888 避免额外整页位图拷贝。
                        if (decoded.isMutable && decoded.config == Bitmap.Config.ARGB_8888) {
                            decoded
                        } else {
                            try {
                                decoded.copy(Bitmap.Config.ARGB_8888, true)
                                    ?: throw IllegalStateException("无法创建可写 GIF 帧位图")
                            } finally {
                                decoded.recycle()
                            }
                        }
                    }
                    frame.useBitmap { bitmap ->
                        frameTexts += recognizeBitmap(bitmap, segments, index + 1, recognizer, progress)
                    }
                }
            } finally {
                gif.recycle()
            }
        }
        return frameTexts.filter { it.isNotBlank() }.joinToString("\n\n").also {
            if (segments != null) {
                progress.stage = "保存 OCR 结果"
                saveText(it, File(segments, "ocr-result.txt"))
            }
        }
    }

    /**
     * 解码静态图片为可写 `ARGB_8888` 位图；若解码结果不可写或格式不符则复制后释放原图。
     *
     * @param source 输入图片文件。
     * @return 调用方负责回收的可写 `ARGB_8888` 位图。
     */
    private fun decodeMutableBitmap(source: File): Bitmap {
        val options = BitmapFactory.Options().apply {
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inMutable = true
        }
        val decoded = BitmapFactory.decodeFile(source.absolutePath, options)
            ?: throw IllegalArgumentException("无法解码 OCR 输入图片：${source.absolutePath}")
        if (decoded.isMutable && decoded.config == Bitmap.Config.ARGB_8888) return decoded
        return try {
            decoded.copy(Bitmap.Config.ARGB_8888, true)
                ?: throw IllegalStateException("无法创建可写 OCR 图片：${source.absolutePath}")
        } finally {
            decoded.recycle()
        }
    }

    /**
     * 对单帧可写位图执行原地去水印和逐行识别。
     *
     * @param bitmap 可写单帧位图，函数会原地改写其像素。
     * @param segments 可选诊断目录。
     * @param frame 从 1 开始的帧序号。
     * @param recognizer ONNX 识别器。
     * @param progress 当前执行阶段记录。
     * @return 本帧识别文本。
     */
    private fun recognizeBitmap(
        bitmap: Bitmap,
        segments: File?,
        frame: Int,
        recognizer: OnnxChapterRecognizer,
        progress: OcrProgress,
    ): String {
        progress.stage = "第 $frame 帧去水印"
        cleanWatermarkInPlace(bitmap)
        if (segments != null) {
            progress.stage = "保存第 $frame 帧去水印图"
            saveBitmapCopy(bitmap, File(segments, frameFileName(frame, "watermark-removed.png")))
        }
        return recognizeCleanedBitmap(bitmap, segments, frame, recognizer, progress)
    }

    /**
     * 灰度行图像缓冲。
     *
     * @property width 图像宽度（像素）。
     * @property height 图像高度（像素）。
     * @property pixels 行优先的 0..255 灰度值数组。
     */
    private data class GrayImage(val width: Int, val height: Int, val pixels: IntArray) {
        /** 将灰度像素转为新的 `ARGB_8888` 位图，调用方负责回收。 */
        fun toBitmap(): Bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { output ->
            val colors = IntArray(pixels.size) { index ->
                Color.rgb(pixels[index], pixels[index], pixels[index])
            }
            output.setPixels(colors, 0, width, 0, 0, width, height)
        }
    }

    /**
     * 分块原地去除玫瑰红背景水印，限制峰值内存占用。
     *
     * 每块上下各保留 `WATERMARK_CHUNK_HALO`（模糊半径 1px + 掩码扩张 1px = 2px）的原始未清理像素光晕，
     * 使分块边界与整图处理得到完全一致的去水印结果。
     *
     * @param bitmap 待清理的可写位图。
     */
    private fun cleanWatermarkInPlace(bitmap: Bitmap) {
        val width = bitmap.width
        var previousRawRows: IntArray? = null
        for (top in 0 until bitmap.height step WATERMARK_PROCESS_ROWS) {
            val bottom = minOf(top + WATERMARK_PROCESS_ROWS, bitmap.height)
            val sampleTop = maxOf(0, top - WATERMARK_CHUNK_HALO)
            val sampleBottom = minOf(bitmap.height, bottom + WATERMARK_CHUNK_HALO)
            val sampleHeight = sampleBottom - sampleTop
            val colors = IntArray(width * sampleHeight)
            bitmap.getPixels(colors, 0, width, 0, sampleTop, width, sampleHeight)
            flattenOnWhiteInPlace(colors)
            // 上光晕必须使用上一块处理前的原始像素行，避免读取已被上一块改写的像素。
            val topHaloRows = top - sampleTop
            if (topHaloRows > 0 && previousRawRows != null) {
                val availableRows = previousRawRows.size / width
                val copyRows = minOf(topHaloRows, availableRows)
                val srcOffset = (availableRows - copyRows) * width
                val dstOffset = (topHaloRows - copyRows) * width
                previousRawRows.copyInto(colors, dstOffset, srcOffset, availableRows * width)
            }
            val saveRowCount = minOf(bottom - sampleTop, WATERMARK_CHUNK_HALO)
            val saveStartRow = (bottom - sampleTop) - saveRowCount
            previousRawRows = colors.copyOfRange(saveStartRow * width, (bottom - sampleTop) * width)
            val denoised = lightlyBlur(colors, width, sampleHeight)
            val mask = expandMask(watermarkMask(denoised), width, sampleHeight)
            removeWatermarkInPlace(colors, mask, width, topHaloRows, bottom - sampleTop)
            val coreOffset = topHaloRows * width
            bitmap.setPixels(colors, coreOffset, width, 0, top, width, bottom - top)
        }
    }

    /** 将带透明通道的像素就地合成到纯白底色上。 */
    private fun flattenOnWhiteInPlace(colors: IntArray) {
        for (index in colors.indices) {
            val color = colors[index]
            val alpha = Color.alpha(color)
            if (alpha == 255) continue
            val inverseAlpha = 255 - alpha
            val red = (Color.red(color) * alpha + 255 * inverseAlpha + 127) / 255
            val green = (Color.green(color) * alpha + 255 * inverseAlpha + 127) / 255
            val blue = (Color.blue(color) * alpha + 255 * inverseAlpha + 127) / 255
            colors[index] = Color.rgb(red, green, blue)
        }
    }

    /** 使用 3×3 高斯近似核（半径 1px）生成仅用于水印检测的平滑副本。 */
    private fun lightlyBlur(colors: IntArray, width: Int, height: Int): IntArray {
        val output = IntArray(colors.size)
        val weights = intArrayOf(1, 2, 1)
        for (y in 0 until height) for (x in 0 until width) {
            var red = 0
            var green = 0
            var blue = 0
            for (oy in -BLUR_RADIUS..BLUR_RADIUS) for (ox in -BLUR_RADIUS..BLUR_RADIUS) {
                val color = colors[
                    (y + oy).coerceIn(0, height - 1) * width + (x + ox).coerceIn(0, width - 1)
                ]
                val weight = weights[oy + BLUR_RADIUS] * weights[ox + BLUR_RADIUS]
                red += Color.red(color) * weight
                green += Color.green(color) * weight
                blue += Color.blue(color) * weight
            }
            output[y * width + x] = Color.rgb(red / 16, green / 16, blue / 16)
        }
        return output
    }

    /** 按目标水印色容差与亮度条件生成初始水印像素掩码。 */
    private fun watermarkMask(colors: IntArray): BooleanArray = BooleanArray(colors.size) { index ->
        val color = colors[index]
        val red = Color.red(color)
        val green = Color.green(color)
        val blue = Color.blue(color)
        val distance = (red - WATERMARK_RED) * (red - WATERMARK_RED) +
            (green - WATERMARK_GREEN) * (green - WATERMARK_GREEN) +
            (blue - WATERMARK_BLUE) * (blue - WATERMARK_BLUE)
        distance <= WATERMARK_COLOR_TOLERANCE * WATERMARK_COLOR_TOLERANCE &&
            red + green + blue >= WATERMARK_MIN_BRIGHTNESS * 3 &&
            red >= green + 8 &&
            green >= blue + 2
    }

    /** 将水印掩码按 1px 半径做形态学膨胀，覆盖抗锯齿浅粉边缘。 */
    private fun expandMask(mask: BooleanArray, width: Int, height: Int): BooleanArray =
        BooleanArray(mask.size) { index ->
            val y = index / width
            val x = index % width
            (-WATERMARK_MASK_EXPANSION..WATERMARK_MASK_EXPANSION).any { oy ->
                (-WATERMARK_MASK_EXPANSION..WATERMARK_MASK_EXPANSION).any { ox ->
                    mask[
                        (y + oy).coerceIn(0, height - 1) * width + (x + ox).coerceIn(0, width - 1)
                    ]
                }
            }
        }

    /** 根据掩码就地清理核心行区间内的水印：浅色填白，与深色笔画重叠处转为等值灰度。 */
    private fun removeWatermarkInPlace(
        colors: IntArray,
        mask: BooleanArray,
        width: Int,
        startRow: Int,
        endRow: Int,
    ) {
        for (y in startRow until endRow) for (x in 0 until width) {
            val index = y * width + x
            if (!mask[index]) continue
            val color = colors[index]
            val red = Color.red(color)
            val green = Color.green(color)
            val blue = Color.blue(color)
            colors[index] = if ((red + green + blue) / 3 >= WATERMARK_LIGHT_BRIGHTNESS) {
                Color.WHITE
            } else {
                val gray = (red * 299 + green * 587 + blue * 114 + 500) / 1000
                Color.rgb(gray, gray, gray)
            }
        }
    }

    /**
     * 按固定行高提取文本行并交由识别器识别。
     *
     * 默认整行宽度直接送入识别器，与桌面端 RapidOCR 一致；仅当单行宽度超过
     * [MAX_RECOGNITION_LINE_WIDTH]（2048px）时才优先沿垂直纯白列间隙切分，避免腰斩文字。
     *
     * @param bitmap 已去水印的单帧位图。
     * @param segments 可选诊断目录。
     * @param frame 从 1 开始的帧序号。
     * @param recognizer ONNX 识别器。
     * @param progress 当前执行阶段记录。
     * @return 按原始阅读顺序换行拼接的文本。
     */
    private fun recognizeCleanedBitmap(
        bitmap: Bitmap,
        segments: File?,
        frame: Int,
        recognizer: OnnxChapterRecognizer,
        progress: OcrProgress,
    ): String {
        val texts = ArrayList<String>()
        var contentLine = 0
        for ((start, end) in fixedHeightBounds(bitmap.height)) {
            val rowHeight = end - start
            val fullPixels = IntArray(bitmap.width * rowHeight)
            bitmap.getPixels(fullPixels, 0, bitmap.width, 0, start, bitmap.width, rowHeight)
            toGrayInPlace(fullPixels)
            coverPinyinInPlace(fullPixels, bitmap.width, rowHeight)
            if (!hasRecognizableContent(fullPixels)) continue

            contentLine++
            val lineNumber = contentLine
            val ranges = splitWideLineRanges(fullPixels, bitmap.width, rowHeight)
            val lineParts = ArrayList<String>(ranges.size)
            var partNumber = 0
            for ((left, right) in ranges) {
                val line = extractHorizontalSlice(fullPixels, bitmap.width, rowHeight, left, right)
                if (!hasRecognizableContent(line.pixels)) continue
                partNumber++
                val prefix = "frame-${frame.toString().padStart(4, '0')}" +
                    "-line-${lineNumber.toString().padStart(4, '0')}" +
                    "-part-${partNumber.toString().padStart(4, '0')}"
                if (segments != null) {
                    progress.stage = "保存第 $frame 帧第 $lineNumber 行第 $partNumber 段"
                    saveGray(line, File(segments, "$prefix.png"))
                }
                progress.stage = "识别第 $frame 帧第 $lineNumber 行第 $partNumber 段"
                val value = recognizer.recognize(line)
                if (segments != null) {
                    progress.stage = "保存第 $frame 帧第 $lineNumber 行第 $partNumber 段识别结果"
                    saveText(value, File(segments, "$prefix-ocr.txt"))
                }
                if (value.isNotEmpty()) lineParts += value
            }
            val combined = lineParts.joinToString("").trim()
            if (combined.isNotEmpty()) texts += combined
        }
        return texts.joinToString("\n")
    }

    /**
     * 计算超宽文本行的水平切分区间 `[left, right)`。
     *
     * 宽度不超过 [MAX_RECOGNITION_LINE_WIDTH] 时不切分；超宽时在窗口右端向左寻找
     * 垂直纯白列作为切分点，仅在整段无白列时退化为按上限宽度截断以保证终止。
     */
    private fun splitWideLineRanges(
        pixels: IntArray,
        width: Int,
        height: Int,
    ): List<Pair<Int, Int>> {
        if (width <= MAX_RECOGNITION_LINE_WIDTH) return listOf(0 to width)
        val ranges = ArrayList<Pair<Int, Int>>()
        var left = 0
        while (left < width) {
            if (width - left <= MAX_RECOGNITION_LINE_WIDTH) {
                ranges += left to width
                break
            }
            val maxRight = left + MAX_RECOGNITION_LINE_WIDTH
            var split = -1
            for (x in (maxRight - 1) downTo (left + 1)) {
                if (isWhiteColumn(pixels, width, height, x)) {
                    split = x
                    break
                }
            }
            val right = if (split > left) split else maxRight
            ranges += left to right
            left = right
        }
        return ranges
    }

    /** 判断指定列 `x` 上所有像素是否均为可忽略的白色背景。 */
    private fun isWhiteColumn(pixels: IntArray, width: Int, height: Int, x: Int): Boolean {
        for (y in 0 until height) {
            if (pixels[y * width + x] < WHITE_CONTENT_THRESHOLD) return false
        }
        return true
    }

    /** 从整行灰度像素数组中提取水平子区间 `[left, right)`；覆盖整行时直接复用数组。 */
    private fun extractHorizontalSlice(
        pixels: IntArray,
        width: Int,
        height: Int,
        left: Int,
        right: Int,
    ): GrayImage {
        if (left == 0 && right == width) return GrayImage(width, height, pixels)
        val sliceWidth = right - left
        val slice = IntArray(sliceWidth * height)
        for (y in 0 until height) {
            pixels.copyInto(slice, y * sliceWidth, y * width + left, y * width + right)
        }
        return GrayImage(sliceWidth, height, slice)
    }

    /** 将 `ARGB` 颜色数组原地转为 0..255 灰度值。 */
    private fun toGrayInPlace(colors: IntArray) {
        for (index in colors.indices) {
            val color = colors[index]
            colors[index] = (
                Color.red(color) * 299 +
                    Color.green(color) * 587 +
                    Color.blue(color) * 114
                ) / 1000
        }
    }

    /** 判断灰度数组是否包含低于白底阈值的可识别前景像素。 */
    private fun hasRecognizableContent(pixels: IntArray): Boolean =
        pixels.any { it < WHITE_CONTENT_THRESHOLD }

    /** 按固定顶部留白与固定行高生成纵向切分区间 `[start, end)`。 */
    private fun fixedHeightBounds(height: Int): List<Pair<Int, Int>> {
        require(FIXED_TOP_PAD < height) { "固定高度分行的顶部留白覆盖整张图片" }
        val bounds = ArrayList<Pair<Int, Int>>()
        var start = FIXED_TOP_PAD
        while (start < height) {
            val end = minOf(start + FIXED_BLOCK_HEIGHT, height)
            bounds += start to end
            start = end
        }
        return bounds
    }

    /** 用纯白覆盖每行顶部拼音区域，防止残留注音干扰汉字识别。 */
    private fun coverPinyinInPlace(pixels: IntArray, width: Int, height: Int) {
        val coverEnd = round(height * PINYIN_TOP_COVER_RATIO).toInt()
        for (y in 0 until coverEnd) Arrays.fill(pixels, y * width, (y + 1) * width, 255)
    }

    /** 将灰度行图像保存为 PNG 诊断文件。 */
    private fun saveGray(image: GrayImage, file: File) {
        file.parentFile?.let { parent ->
            require(parent.isDirectory || parent.mkdirs()) {
                "无法创建诊断目录：${parent.absolutePath}"
            }
        }
        image.toBitmap().useBitmap { bitmap ->
            FileOutputStream(file).use { output ->
                require(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output)) {
                    "无法保存诊断图片：${file.absolutePath}"
                }
            }
        }
    }

    /** 将位图保存为 PNG 诊断文件。 */
    private fun saveBitmapCopy(bitmap: Bitmap, file: File) {
        file.parentFile?.let { parent ->
            require(parent.isDirectory || parent.mkdirs()) {
                "无法创建诊断目录：${parent.absolutePath}"
            }
        }
        FileOutputStream(file).use { output ->
            require(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output)) {
                "无法保存诊断图片：${file.absolutePath}"
            }
        }
    }

    /** 将 UTF-8 诊断文本写入目标文件。 */
    private fun saveText(text: String, file: File) {
        file.parentFile?.let { parent ->
            require(parent.isDirectory || parent.mkdirs()) {
                "无法创建诊断目录：${parent.absolutePath}"
            }
        }
        file.writeText(text, Charsets.UTF_8)
    }

    /** 生成带四位零填充帧序号的诊断文件名。 */
    private fun frameFileName(frame: Int, suffix: String): String =
        "frame-${frame.toString().padStart(4, '0')}-$suffix"

    /** 将失败阶段与完整异常堆栈写入诊断目录，返回报告路径（失败时返回 `null`）。 */
    private fun writeFailureReport(segments: File?, stage: String, error: Throwable): String? {
        val directory = segments ?: return null
        return runCatching {
            val report = File(directory, "ocr-failure.txt")
            FileOutputStream(report).use { output ->
                PrintWriter(OutputStreamWriter(output, StandardCharsets.UTF_8)).use { writer ->
                    writer.println("stage: $stage")
                    writer.println("error: ${error.javaClass.name}")
                    writer.println("message: ${error.message ?: "(no message)"}")
                    writer.println()
                    error.printStackTrace(writer)
                }
            }
            report.absolutePath
        }.getOrNull()
    }

    /** 格式化面向调用方的 OCR 失败消息，附带阶段名、原因链与诊断报告位置。 */
    private fun formatFailure(stage: String, error: Throwable, report: String?): String {
        if (error is OutOfMemoryError) {
            return "Android OCR 内存不足（阶段：$stage）。${report?.let { "诊断报告：$it" } ?: "未能写入诊断报告"}"
        }
        val causes = generateSequence(error) { it.cause }
            .take(4)
            .joinToString(" <- ") { cause ->
                "${cause.javaClass.name}: ${cause.message ?: "(无消息)"}"
            }
        return "Android OCR 失败（阶段：$stage；异常：$causes）。${report?.let { "诊断报告：$it" } ?: "未能写入诊断报告"}"
    }

    /** 记录当前 OCR 阶段，用于定位异常发生位置。 */
    private class OcrProgress(var stage: String = "初始化")

    /**
     * 基于 ONNX Runtime 的 PP-OCRv6 单行文本识别器。
     *
     * 仅持有应用级 `Context` 以访问 APK assets 与私有目录；初始化期间若任一步骤抛错，
     * 保证释放已分配的原生 `OrtSession` 与 `SessionOptions` 句柄。
     *
     * @param appContext 应用级上下文，避免长生命周期缓存间接持有 `Activity`。
     */
    private class OnnxChapterRecognizer(private val appContext: Context) : AutoCloseable {
        private val environment: OrtEnvironment = OrtEnvironment.getEnvironment()
        private val sessionOptions: OrtSession.SessionOptions
        private val characters: List<String>
        private val session: OrtSession
        private val inputName: String

        init {
            var options: OrtSession.SessionOptions? = null
            var createdSession: OrtSession? = null
            try {
                val modelFile = materializeModel()
                characters = loadCharacterTable(modelFile)
                options = OrtSession.SessionOptions().apply {
                    setIntraOpNumThreads(1)
                    setInterOpNumThreads(1)
                }
                createdSession = environment.createSession(modelFile.absolutePath, options)
                inputName = createdSession.inputNames.single()
                sessionOptions = options
                session = createdSession
            } catch (error: Throwable) {
                runCatching { createdSession?.close() }
                runCatching { options?.close() }
                throw error
            }
        }

        /**
         * 直接解析 ONNX ModelProto 的 `metadata_props`（field 14）提取内嵌字符表。
         *
         * 规避 Android ONNX Runtime 在 JNI 构造 `session.metadata` 时的兼容性问题。
         */
        private fun loadCharacterTable(file: File): List<String> {
            val characterText = BufferedInputStream(file.inputStream()).use { input ->
                while (true) {
                    val tag = readProtoTag(input) ?: break
                    val field = (tag ushr 3).toInt()
                    val wireType = (tag and 0x07).toInt()
                    if (field == ONNX_METADATA_PROPERTIES_FIELD && wireType == PROTO_LENGTH_DELIMITED) {
                        parseMetadataEntry(readProtoBytes(input))?.let { return@use it }
                    } else {
                        skipProtoField(input, wireType)
                    }
                }
                null
            }
            return characterText
                ?.lineSequence()
                ?.filter { it.isNotEmpty() }
                ?.toList()
                ?.takeIf { it.isNotEmpty() }
                ?: throw IllegalStateException("OCR 识别模型未包含字符表")
        }

        /** 解析单个 `StringStringEntryProto`，仅在键为 `"character"` 时返回对应字符表文本。 */
        private fun parseMetadataEntry(entry: ByteArray): String? {
            var key: String? = null
            var value: String? = null
            entry.inputStream().use { input ->
                while (true) {
                    val tag = readProtoTag(input) ?: break
                    val field = (tag ushr 3).toInt()
                    val wireType = (tag and 0x07).toInt()
                    if (wireType != PROTO_LENGTH_DELIMITED) {
                        skipProtoField(input, wireType)
                    } else when (field) {
                        1 -> key = String(readProtoBytes(input), StandardCharsets.UTF_8)
                        2 -> value = String(readProtoBytes(input), StandardCharsets.UTF_8)
                        else -> skipProtoField(input, wireType)
                    }
                }
            }
            return value?.takeIf { key == "character" }
        }

        /** 读取下一个 protobuf 字段 tag；到达流末尾时返回 `null`。 */
        private fun readProtoTag(input: InputStream): Long? {
            val firstByte = input.read()
            return if (firstByte == -1) null else readProtoVarint(input, firstByte)
        }

        /** 读取 protobuf 变长无符号整数。 */
        private fun readProtoVarint(input: InputStream, firstByte: Int? = null): Long {
            var value = 0L
            var shift = 0
            var nextByte = firstByte ?: input.read().also {
                require(it != -1) { "OCR 模型文件意外结束" }
            }
            while (true) {
                value = value or ((nextByte and 0x7f).toLong() shl shift)
                if (nextByte and 0x80 == 0) return value
                shift += 7
                require(shift < 64) { "OCR 模型包含无效的 protobuf 变长整数" }
                nextByte = input.read()
                require(nextByte != -1) { "OCR 模型文件意外结束" }
            }
        }

        /** 读取长度受限的 protobuf 字节字段，防止损坏文件触发超大内存分配。 */
        private fun readProtoBytes(input: InputStream): ByteArray {
            val length = readProtoVarint(input)
            require(length in 0..MAX_PROTO_FIELD_BYTES.toLong()) {
                "OCR 模型 protobuf 字段过大：$length"
            }
            return ByteArray(length.toInt()).also { bytes ->
                var offset = 0
                while (offset < bytes.size) {
                    val count = input.read(bytes, offset, bytes.size - offset)
                    require(count > 0) { "OCR 模型文件意外结束" }
                    offset += count
                }
            }
        }

        /** 按 wire type 跳过不需要解析的 protobuf 字段。 */
        private fun skipProtoField(input: InputStream, wireType: Int) {
            when (wireType) {
                0 -> readProtoVarint(input)
                1 -> skipProtoBytes(input, 8)
                2 -> skipProtoBytes(input, readProtoVarint(input))
                5 -> skipProtoBytes(input, 4)
                else -> throw IllegalArgumentException("OCR 模型包含不支持的 protobuf 字段类型：$wireType")
            }
        }

        /** 精确跳过流中指定字节数，流提前结束时抛出异常。 */
        private fun skipProtoBytes(input: InputStream, byteCount: Long) {
            require(byteCount >= 0) { "OCR 模型 protobuf 字段长度无效：$byteCount" }
            var remaining = byteCount
            while (remaining > 0) {
                val skipped = input.skip(remaining)
                if (skipped > 0) {
                    remaining -= skipped
                } else {
                    require(input.read() != -1) { "OCR 模型文件意外结束" }
                    remaining--
                }
            }
        }

        /**
         * 对单行灰度图执行与桌面端 RapidOCR `resize_norm_img` 对齐的预处理与 CTC 推理。
         *
         * 图像先按目标高度 [RECOGNITION_HEIGHT] 等比缩放至 `resizedW`，再归一化并拷贝到
         * 零填充张量 `(1, 3, 48, max(320, resizedW))` 的前 `resizedW` 列，避免窄行被水平拉扁。
         *
         * @param line 待识别的灰度行图像。
         * @return 解码后的文本字符串。
         */
        fun recognize(line: GrayImage): String {
            val resizedW = ceil(RECOGNITION_HEIGHT * line.width.toFloat() / line.height)
                .toInt()
                .coerceAtLeast(1)
            val tensorWidth = maxOf(RECOGNITION_DEFAULT_WIDTH, resizedW)
            val source = line.toBitmap()
            val resized = try {
                Bitmap.createScaledBitmap(source, resizedW, RECOGNITION_HEIGHT, true)
            } catch (error: Throwable) {
                source.recycle()
                throw error
            }
            // createScaledBitmap 尺寸未变时会直接返回 source，不可提前回收。
            if (resized !== source) {
                source.recycle()
            }
            try {
                val colors = IntArray(resizedW * RECOGNITION_HEIGHT)
                resized.getPixels(colors, 0, resizedW, 0, 0, resizedW, RECOGNITION_HEIGHT)
                val input = FloatArray(3 * RECOGNITION_HEIGHT * tensorWidth)
                val planeSize = RECOGNITION_HEIGHT * tensorWidth
                for (y in 0 until RECOGNITION_HEIGHT) {
                    val srcRowOffset = y * resizedW
                    val dstRowOffset = y * tensorWidth
                    for (x in 0 until resizedW) {
                        val normalized = Color.red(colors[srcRowOffset + x]) / 127.5f - 1f
                        val offset = dstRowOffset + x
                        input[offset] = normalized
                        input[planeSize + offset] = normalized
                        input[2 * planeSize + offset] = normalized
                    }
                }
                OnnxTensor.createTensor(
                    environment,
                    FloatBuffer.wrap(input),
                    longArrayOf(1, 3, RECOGNITION_HEIGHT.toLong(), tensorWidth.toLong()),
                ).use { tensor ->
                    session.run(mapOf(inputName to tensor)).use { result ->
                        return decodeCtc(result[0] as OnnxTensor)
                    }
                }
            } finally {
                resized.recycle()
            }
        }

        /** 对形状为 `(1, T, C)` 的 CTC 概率张量执行贪心去重解码。 */
        private fun decodeCtc(output: OnnxTensor): String {
            val shape = (output.info as TensorInfo).shape
            require(shape.size == 3 && shape[0] == 1L) {
                "OCR 模型输出形状无效：${shape.contentToString()}"
            }
            val timeSteps = shape[1].toInt()
            val classCount = shape[2].toInt()
            val scores = output.floatBuffer
            val text = StringBuilder()
            var previous = -1
            for (step in 0 until timeSteps) {
                var token = 0
                var best = Float.NEGATIVE_INFINITY
                for (index in 0 until classCount) {
                    val score = scores.get()
                    if (score > best) {
                        best = score
                        token = index
                    }
                }
                if (token != 0 && token != previous) when {
                    token <= characters.size -> text.append(characters[token - 1])
                    token == characters.size + 1 -> text.append(' ')
                    else -> throw IllegalStateException("OCR 模型输出了未知字符索引：$token")
                }
                previous = token
            }
            return text.toString()
        }

        /**
         * 获取 APK assets 中模型文件的精确字节长度。
         *
         * 资产未压缩时直接读取 `AssetFileDescriptor.declaredLength`，已压缩时退回流式计数，
         * 避免在代码中硬编码模型文件大小。
         */
        private fun assetByteLength(assetPath: String): Long {
            try {
                appContext.assets.openFd(assetPath).use { descriptor ->
                    if (descriptor.declaredLength >= 0L) return descriptor.declaredLength
                }
            } catch (_: Exception) {
                // 资产被 APK 压缩时 openFd 会抛异常，改为流式计数。
            }
            appContext.assets.open(assetPath).use { input ->
                val buffer = ByteArray(8192)
                var total = 0L
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    total += read
                }
                return total
            }
        }

        /**
         * 将 APK assets 中的 ONNX 模型原子释放到应用私有目录，若已存在且长度匹配则直接复用。
         *
         * @return 可供 ONNX Runtime 直接打开的本地模型文件。
         */
        private fun materializeModel(): File {
            val assetPath = "ocr-models/$RECOGNITION_MODEL_FILE"
            val destination = File(appContext.filesDir, assetPath)
            val expectedBytes = assetByteLength(assetPath)
            require(expectedBytes > 0L) { "OCR 识别模型资产为空" }
            if (destination.isFile && destination.length() == expectedBytes) return destination
            val parent = destination.parentFile
                ?: throw IllegalStateException("OCR 模型目录无效：${destination.absolutePath}")
            require(parent.isDirectory || parent.mkdirs()) {
                "无法创建 OCR 模型目录：${parent.absolutePath}"
            }
            val tempFile = File.createTempFile("$RECOGNITION_MODEL_FILE.", ".tmp", parent)
            try {
                appContext.assets.open(assetPath).use { input ->
                    FileOutputStream(tempFile).use { output ->
                        input.copyTo(output)
                        output.fd.sync()
                    }
                }
                require(tempFile.length() == expectedBytes) { "OCR 识别模型复制不完整" }
                if (!tempFile.renameTo(destination)) {
                    if (destination.exists()) destination.delete()
                    require(tempFile.renameTo(destination)) {
                        "无法替换 OCR 识别模型：${destination.absolutePath}"
                    }
                }
                return destination
            } catch (error: Throwable) {
                tempFile.delete()
                throw error
            }
        }

        /** 释放 ONNX Runtime 原生会话与配置句柄。 */
        override fun close() {
            try {
                session.close()
            } finally {
                sessionOptions.close()
            }
        }
    }

    private companion object {
        const val LOG_TAG = "SfacgOcr"
        const val FIXED_BLOCK_HEIGHT = 38
        const val FIXED_TOP_PAD = 5
        const val PINYIN_TOP_COVER_RATIO = 0.39f
        const val WHITE_CONTENT_THRESHOLD = 250
        const val WATERMARK_RED = 255
        const val WATERMARK_GREEN = 213
        const val WATERMARK_BLUE = 204
        const val WATERMARK_COLOR_TOLERANCE = 25
        const val WATERMARK_MIN_BRIGHTNESS = 150
        const val WATERMARK_LIGHT_BRIGHTNESS = 185
        const val WATERMARK_PROCESS_ROWS = 128
        const val BLUR_RADIUS = 1
        const val WATERMARK_MASK_EXPANSION = 1
        const val WATERMARK_CHUNK_HALO = BLUR_RADIUS + WATERMARK_MASK_EXPANSION
        const val MAX_RECOGNITION_LINE_WIDTH = 2048
        const val RECOGNITION_HEIGHT = 48
        const val RECOGNITION_DEFAULT_WIDTH = 320
        const val OCR_IDLE_SECONDS = 3 * 60L
        const val RECOGNITION_MODEL_FILE = "PP-OCRv6_rec_small.onnx"
        const val ONNX_METADATA_PROPERTIES_FIELD = 14
        const val PROTO_LENGTH_DELIMITED = 2
        const val MAX_PROTO_FIELD_BYTES = 1 * 1024 * 1024
    }
}

/** 在作用域内使用位图，退出时无论正常返回或异常均自动回收。 */
private inline fun <T> Bitmap.useBitmap(block: (Bitmap) -> T): T {
    try {
        return block(this)
    } finally {
        recycle()
    }
}
