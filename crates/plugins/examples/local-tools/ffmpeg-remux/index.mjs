import { spawnSync } from "node:child_process";
import { lstatSync, mkdtempSync, readFileSync, renameSync, rmdirSync } from "node:fs";
import { basename, join } from "node:path";

function remux({ files, paths }) {
    const binary = process.platform === "win32" ? "ffmpeg.exe" : "ffmpeg";
    const tool = join(paths.tools, binary);
    if (!lstatSync(tool, { throwIfNoEntry: false })?.isFile()) {
        return "请先将可信的 " + binary + " 放入此插件的 .rtools/tools 文件夹。";
    }
    if (!files[0]?.path) return "请选择 MP4 或 MOV 文件，核对后允许传入原文件路径。";

    // 先写到独立的缓存目录。超时或格式不兼容时，半成品不会出现在数据目录。
    const cache = mkdtempSync(join(paths.cache, "video-"));
    const output = join(cache, "video.mkv");
    const result = spawnSync(tool, [
        "-hide_banner", "-loglevel", "error", "-nostdin", "-n", "-xerror",
        "-protocol_whitelist", "file", "-f", "mov", "-i", files[0].path,
        "-map", "0:V:0", "-map", "0:a:0?", "-c", "copy", output
    ], { shell: false, windowsHide: true, timeout: 12000, maxBuffer: 256 * 1024 });
    if (result.error || result.status !== 0 || !lstatSync(output).size) {
        return "转封装未完成，请检查格式、可用空间或改用较短的视频。可在缓存目录清理本次临时文件。";
    }

    // 每次成功都创建新目录，避免与先前的成品重名。
    const folder = mkdtempSync(join(paths.data, "video-"));
    renameSync(output, join(folder, "video.mkv"));
    try {
        rmdirSync(cache);
    } catch {
        // 缓存被其他进程占用时保留空目录，不影响成品。
    }
    return "已保存到 .rtools/data/" + basename(folder) + "/video.mkv";
}

try {
    process.stdout.write(remux(JSON.parse(readFileSync(0, "utf8"))));
} catch {
    process.stdout.write("无法处理视频，请检查文件和插件目录的读写权限。");
}
