<#
.SYNOPSIS
  构建桌面端离线 Python OCR worker 可执行文件并校验未误打包 ONNX 模型。

.PARAMETER Python
  可选 Python 版本或解释器路径；指定时透传给 `UV_PYTHON`。
#>
param(
  [string]$Python = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$worker = Join-Path $root "src-tauri\ocr-worker\ocr_worker.py"
$output = Join-Path $root "src-tauri\ocr-worker"
$workerProject = Join-Path $root "src-tauri\ocr-worker\pyproject.toml"
if (-not (Test-Path -LiteralPath $workerProject)) {
  throw "OCR worker uv project is missing: $workerProject"
}
if ($Python) {
  $env:UV_PYTHON = $Python
}
$projectDir = Split-Path -Parent $workerProject
uv sync --project $projectDir --group build
if ($LASTEXITCODE -ne 0) {
  throw "Unable to prepare the OCR worker Python environment"
}
# 过滤潜在前缀输出与空白，只取最后一条非空路径作为 RapidOCR 安装目录。
$rapidOcrRoot = @(
  uv run --project $projectDir python -c "from pathlib import Path; import rapidocr; print(Path(rapidocr.__file__).parent)"
) | ForEach-Object { "$_".Trim() } | Where-Object { $_ } | Select-Object -Last 1
if ($LASTEXITCODE -ne 0) {
  throw "Unable to locate RapidOCR in the OCR worker Python environment"
}
if ([string]::IsNullOrWhiteSpace($rapidOcrRoot)) {
  throw "RapidOCR did not report its installation directory"
}
if (-not (Test-Path -LiteralPath (Join-Path $rapidOcrRoot "config.yaml"))) {
  throw "RapidOCR configuration is missing from the worker environment"
}

$workPath = Join-Path $env:TEMP ("sf-novel-flow-ocr-build-" + [guid]::NewGuid().ToString("N"))
$specPath = Join-Path $env:TEMP ("sf-novel-flow-ocr-spec-" + [guid]::NewGuid().ToString("N"))
try {
  $pythonArgs = @(
    "run", "--project", $projectDir, "pyinstaller",
    "--noconfirm", "--clean", "--onefile", "--name", "ocr_worker",
    "--distpath", $output, "--workpath", $workPath,
    "--specpath", $specPath,
    "--collect-binaries", "onnxruntime",
    "--hidden-import", "rapidocr.inference_engine.onnxruntime",
    "--add-data", "$(Join-Path $rapidOcrRoot 'config.yaml');rapidocr",
    "--add-data", "$(Join-Path $rapidOcrRoot 'default_models.yaml');rapidocr",
    $worker
  )
  uv @pythonArgs
  if ($LASTEXITCODE -ne 0) {
    throw "PyInstaller failed to build the OCR worker"
  }
  $exePath = Join-Path $output "ocr_worker.exe"
  if (-not (Test-Path -LiteralPath $exePath)) {
    throw "PyInstaller did not create src-tauri/ocr-worker/ocr_worker.exe"
  }
  $archiveContents = uv run --project $projectDir pyi-archive_viewer -l $exePath
  if ($LASTEXITCODE -ne 0) {
    throw "Unable to inspect the packaged OCR worker"
  }
  # pyi-archive_viewer -l 的条目常包裹在单引号中，正则需同时匹配引号、空白或行尾。
  $embeddedModels = $archiveContents | Select-String -Pattern '\.onnx[''"\s]|\.onnx$'
  if ($embeddedModels) {
    throw "The worker must not embed OCR models: $embeddedModels"
  }
} finally {
  Remove-Item -LiteralPath $workPath, $specPath -Recurse -Force -ErrorAction SilentlyContinue
}
