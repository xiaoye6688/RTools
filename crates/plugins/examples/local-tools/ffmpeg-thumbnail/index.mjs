import { spawnSync } from "node:child_process";
import { lstatSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const png = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
const jpeg = Buffer.from([255, 216, 255]);

function createThumbnail({ files, paths }) {
    const binary = process.platform === "win32" ? "ffmpeg.exe" : "ffmpeg";
    const tool = join(paths.tools, binary);
    if (!lstatSync(tool, { throwIfNoEntry: false })?.isFile()) {
        return "请先将可信的 " + binary + " 放入此插件的 .rtools/tools 文件夹。";
    }
    if (!files.length) return "请选择一张 PNG 或 JPEG 图片。";

    // 仅处理第一张图片。按内容选择解码器，文件名和搜索文本都不进入命令。
    const input = Buffer.from(files[0].base64, "base64");
    const isPng = input.subarray(0, png.length).equals(png);
    if (!isPng && !input.subarray(0, jpeg.length).equals(jpeg)) {
        return "无法识别图片内容，请选择 PNG 或 JPEG 文件。";
    }
    const result = spawnSync(tool, [
        "-hide_banner", "-loglevel", "error", "-nostdin",
        "-protocol_whitelist", "pipe", "-f", "image2pipe",
        "-c:v", isPng ? "png" : "mjpeg", "-i", "pipe:0",
        "-frames:v", "1", "-vf", "scale=320:320:force_original_aspect_ratio=decrease",
        "-c:v", "png", "-f", "image2pipe", "pipe:1"
    ], { input, shell: false, windowsHide: true, timeout: 10000, maxBuffer: 1024 * 1024 });
    if (result.error || result.status !== 0 || !result.stdout?.subarray(0, png.length).equals(png)) {
        return "生成缩略图失败，请检查 FFmpeg 是否可执行、图片是否完整或尝试较小的图片。";
    }

    // 独占创建，防止覆盖上次输出。用相对文件名提示用户，不记录绝对路径。
    const name = "thumbnail-" + Date.now() + ".png";
    try {
        writeFileSync(join(paths.data, name), result.stdout, { flag: "wx" });
    } catch {
        return "无法新建缩略图，请检查数据目录的可写权限和剩余空间。";
    }
    return "已将第一张图片的缩略图保存到 .rtools/data/" + name;
}

process.stdout.write(createThumbnail(JSON.parse(readFileSync(0, "utf8"))));
