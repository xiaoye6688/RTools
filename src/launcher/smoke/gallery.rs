//! 每张 PNG 写完后更新本轮的离线索引。移动整份目录后相对链接仍然有效。
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const MARKER: &[u8] = b"<!doctype html>\n<!-- RTools smoke gallery -->\n";

impl super::Run {
    pub(super) fn save_frame(&self, frame: &iced::window::Screenshot) -> image::ImageResult<()> {
        use image::{
            ImageEncoder,
            codecs::png::{CompressionType, FilterType, PngEncoder},
        };

        let path = self.dir.join(format!("{}.png", self.pages[self.frame]));
        let mut file = NamedTempFile::new_in(&self.dir)?;
        let mut writer = BufWriter::new(&mut file);
        // 界面有大块纯色，不需要逐行试算所有滤波器。保留原始分辨率和透明度。
        PngEncoder::new_with_quality(&mut writer, CompressionType::Fast, FilterType::Sub)
            .write_image(
                &frame.rgba,
                frame.size.width,
                frame.size.height,
                image::ExtendedColorType::Rgba8,
            )?;
        writer.flush()?;
        drop(writer);
        file.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub(super) fn write_gallery(&self) -> io::Result<()> {
        write_index(&self.dir, &self.pages, self.frame)
    }
}

fn write_index(dir: &Path, pages: &[&str], frame: usize) -> io::Result<()> {
    let completed = pages.get(..frame).ok_or(io::ErrorKind::InvalidInput)?;
    let index = dir.join("index.html");
    let mut file = NamedTempFile::new_in(dir)?;
    let mut output = BufWriter::new(&mut file);
    output.write_all(MARKER)?;
    output.write_all(HEAD.as_bytes())?;
    let total = pages.len();
    writeln!(
        output,
        r#"<span class="count">已生成 {frame} / {total} 张</span></header>
        <main><div class="intro"><h1>界面截图</h1>
        <label hidden><span>搜索</span><input type="search" placeholder="搜索页面或文件名" autocomplete="off"></label></div>
        <nav aria-label="筛选截图" hidden></nav><p id="empty" role="status" hidden>没有匹配的截图，请更换关键词或类别。</p>
        <div id="cards">"#
    )?;
    for (i, &page) in completed.iter().enumerate() {
        write_card(&mut output, i + 1, page)?;
    }
    output.write_all(FOOT.as_bytes())?;
    output.flush()?;
    drop(output);
    // 第一帧不覆盖现有文件。以后也只替换有生成标记的普通文件，不跟随链接写入。
    if frame > 1 && index.try_exists()? {
        let mut marker = [0; MARKER.len()];
        if !fs::symlink_metadata(&index)?.is_file()
            || File::open(&index)?.read_exact(&mut marker).is_err()
            || marker != MARKER
        {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        file.persist(index)?;
    } else {
        file.persist_noclobber(index)?;
    }
    Ok(())
}

fn write_card(out: &mut impl Write, number: usize, page: &str) -> io::Result<()> {
    // 语言页含 zh-CN 等代码。文件名仅允许 ASCII 字母、数字和连字符，
    // 其余文字来自下方固定文案，不将外部字符串插入 HTML、URL 或脚本。
    if page.is_empty() || !page.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (group, title) = caption(page);
    writeln!(
        out,
        r#"<a class="card" href="./{page}.png" data-group="{group}">
        <span class="photo"><img loading="lazy" decoding="async" alt="" src="./{page}.png"></span>
        <span class="info"><span class="number">{number:02}</span>
        <span><strong>{title}</strong><small>{page}.png</small></span></span></a>"#
    )
}

fn caption(page: &str) -> (&str, &str) {
    match page {
        name if name.starts_with("theme-") => ("主题", super::themes::caption(name)),
        name if name.starts_with("background-") => (
            "窗口背景",
            crate::launcher::background::sample::PAGES
                .iter()
                .find(|c| c.0 == name)
                .map_or("自定义背景", |c| c.1),
        ),
        "capture-select" => ("截图与识别", "截图选区"),
        "capture-toolbar" => ("截图与识别", "选区工具栏"),
        "capture-qr" => ("截图与识别", "选区二维码识别结果"),
        "capture-back" => ("截图与识别", "返回保留的选区"),
        "capture-convert" => ("截图与识别", "转换选区图片"),
        "capture-convert-back" => ("截图与识别", "从图片转换返回截图"),
        "capture-direct" => ("截图与识别", "直接截图识别二维码"),
        "screenshot" => ("截图与识别", "截图工具"),
        "qr-read" => ("截图与识别", "二维码识别"),
        "qr-back" => ("截图与识别", "从二维码识别返回"),
        "qr-code" => ("截图与识别", "生成二维码"),
        "qr-wifi" => ("截图与识别", "无线网络二维码"),
        "ocr" => ("截图与识别", "图片文字识别"),
        "ocr-result" => ("截图与识别", "文字识别结果"),
        "image" | "image-reuse" => ("截图与识别", "图片处理"),
        "file-sources" => ("设置", "文件搜索来源与范围"),
        "settings" => ("设置", "应用设置"),
        "storage" => ("设置", "存储空间与文件位置"),
        "about" => ("设置", "关于 RTools"),
        "webdav" => ("设置", "WebDAV 设置同步"),
        "webdav-preview" => ("设置", "下载设置前预览"),
        "settings-import" => ("设置", "导入本地设置前预览"),
        "hotkey-editor" => ("快捷键", "编辑快捷键"),
        "hotkey-conflict" => ("快捷键", "组合键冲突提示"),
        "hotkey-custom" => ("快捷键", "自定义快捷键"),
        "hotkey-reset" => ("快捷键", "恢复默认快捷键"),
        "startup-on" => ("开机启动", "已启用开机启动"),
        "startup-blocked" => ("开机启动", "系统限制开机启动"),
        "startup-error" => ("开机启动", "启动设置失败"),
        "startup-off" => ("开机启动", "已关闭开机启动"),
        "update-limited-auto" => ("应用更新", "后台检查受限"),
        "update-limited-manual" => ("应用更新", "手动检查与重试时间"),
        "update-available" => ("应用更新", "发现新版本"),
        "update-dark" => ("应用更新", "新版本 · 深色"),
        "update-progress" => ("应用更新", "下载进度"),
        "update-ready" => ("应用更新", "安装包校验完成"),
        "update-failed" => ("应用更新", "更新失败提示"),
        "update-snoozed" => ("应用更新", "稍后提醒"),
        "update-skipped" => ("应用更新", "跳过该版本"),
        "update-manual" => ("应用更新", "手动查看新版本"),
        _ => content_caption(page),
    }
}

fn content_caption(page: &str) -> (&str, &str) {
    match page {
        "home" | "language-home" => ("启动器", "快捷窗首页"),
        "home-menu" => ("启动器", "首页菜单"),
        "query" | "app-search" => ("启动器", "搜索结果"),
        "search-menu" => ("启动器", "搜索结果菜单"),
        "pinned" => ("启动器", "固定项目"),
        "pinned-menu" => ("启动器", "固定项菜单"),
        "edit-pins" => ("启动器", "编辑固定项"),
        "edit-pins-dark" => ("启动器", "编辑固定项 · 深色"),
        "home-ten" => ("启动器", "十个固定项"),
        "home-full" => ("启动器", "固定项已满"),
        "edit-pins-full" => ("启动器", "编辑已满的固定项"),
        "edit-menu" => ("启动器", "编辑菜单"),
        "home-short" => ("启动器", "精简首页"),
        "home-empty" => ("启动器", "空白首页"),
        "dark" => ("启动器", "快捷窗首页 · 深色"),
        "dark-menu" => ("启动器", "首页菜单 · 深色"),
        "tools" | "language-tools" => ("工具", "全部工具"),
        "tools-dark" => ("工具", "全部工具 · 深色"),
        "calculator" => ("工具", "计算器"),
        "memo" => ("工具", "备忘录"),
        "todo" => ("工具", "待办事项"),
        "json-format" => ("工具", "JSON 格式化"),
        "json-escape" => ("工具", "JSON 转义"),
        "json-unescape" => ("工具", "JSON 反转义"),
        "json-model" => ("工具", "JSON 转模型"),
        "timestamp" => ("工具", "时间戳转换"),
        "time-ms" => ("工具", "毫秒时间戳"),
        "time-reverse" => ("工具", "日期转时间戳"),
        "color-picker" => ("工具", "取色器"),
        "color-contrast" => ("工具", "颜色对比度"),
        "file-compare" => ("工具", "文件对比"),
        "number-money" => ("工具", "金额转换"),
        "clipboard" => ("工具", "剪贴板"),
        "clipboard-dark" => ("工具", "剪贴板 · 深色"),
        "clipboard-starred" => ("工具", "剪贴板 · 收藏"),
        "clipboard-image" => ("工具", "剪贴板 · 图片预览"),
        "codec-encode" => ("工具", "编码"),
        "codec-decode" => ("工具", "解码"),
        "snippets" => ("工具", "常用片段"),
        "emoji" => ("工具", "表情符号"),
        "archive" => ("工具", "压缩文件"),
        "archive-unpack" => ("工具", "解压文件"),
        "calendar" => ("工具", "日历"),
        "focus" => ("工具", "专注计时"),
        "system-info" => ("系统监控", "系统信息 · 样例"),
        "monitor" => ("系统监控", "进程监控"),
        "monitor-dark" => ("系统监控", "进程监控 · 深色"),
        "monitor-context" => ("系统监控", "进程菜单"),
        "monitor-confirm" => ("系统监控", "结束进程确认"),
        "monitor-middle" => ("系统监控", "进程列表中段"),
        "monitor-filtered" => ("系统监控", "筛选进程"),
        "workspace" => ("工作区", "工作区"),
        "workspace-menu" => ("工作区", "工作区菜单"),
        "workspace-dark" => ("工作区", "工作区 · 深色"),
        _ => suite_caption(page),
    }
}

fn suite_caption(page: &str) -> (&str, &str) {
    match page {
        "search-grid" => ("搜索", "搜索网格"),
        "search-grid-dark" => ("搜索", "搜索网格 · 深色"),
        "search-grid-next" => ("搜索", "下一个搜索结果"),
        "search-grid-menu" => ("搜索", "搜索结果菜单"),
        "search-grid-files" => ("搜索", "文件结果"),
        "search-grid-page" => ("搜索", "搜索结果翻页"),
        "search-recent-menu" => ("搜索", "最近使用菜单"),
        "search-recent-dark" => ("搜索", "最近使用 · 深色"),
        "super-text" => ("超级面板", "选中文字"),
        "super-auto" => ("超级面板", "底部自动翻译"),
        "super-result" => ("超级面板", "处理结果"),
        "super-reuse" => ("超级面板", "继续使用结果"),
        "super-consent" => ("超级面板", "开启短选文自动翻译"),
        "super-activity" => ("超级面板", "单词自动翻译"),
        "super-retry" => ("超级面板", "翻译失败与重试"),
        "super-files" => ("超级面板", "选择文件"),
        "super-document" => ("超级面板", "文件操作"),
        "super-hashes" => ("超级面板", "文件校验值"),
        "super-video" => ("超级面板", "视频操作"),
        "super-audio" => ("超级面板", "音频格式"),
        "super-url" => ("超级面板", "视频链接"),
        "super-formats" => ("超级面板", "可选格式"),
        "super-convert" => ("超级面板", "文件转换"),
        "super-images" => ("超级面板", "选择图片"),
        "super-batch" => ("超级面板", "批量处理"),
        "super-pair" => ("超级面板", "选择两个文件"),
        "super-compare" => ("超级面板", "文件对比"),
        "super-json" => ("超级面板", "选中 JSON"),
        "super-format" => ("超级面板", "格式化结果"),
        "super-empty" => ("超级面板", "未选中内容"),
        "super-empty-up" => ("超级面板", "靠近屏幕底部时向上展开"),
        "super-compact" => ("超级面板", "默认常用工具"),
        "super-compact-dark" => ("超级面板", "深色常用工具"),
        "super-grid-key" => ("超级面板", "键盘选择工具"),
        "super-unconfigured" => ("超级面板", "未配置常用工具"),
        "super-settings" => ("超级面板", "面板设置"),
        "super-update" => ("超级面板", "原文件与独立版更新"),
        "super-confirm" => ("超级面板", "更新前核对安装位置"),
        "super-models" => ("超级面板", "选择模型"),
        "super-ai" => ("超级面板", "AI 工具"),
        "super-plugin" => ("超级面板", "插件操作"),
        "super-permission" => ("超级面板", "插件权限"),
        "zh-CN" => ("语言", "简体中文"),
        "zh-TW" => ("语言", "繁体中文"),
        "en" => ("语言", "英语"),
        "ja" => ("语言", "日语"),
        "ko" => ("语言", "韩语"),
        "fr" => ("语言", "法语"),
        "de" => ("语言", "德语"),
        "es" => ("语言", "西班牙语"),
        "system" => ("语言", "跟随系统语言"),
        "plugins" => ("插件", "插件管理"),
        "rtools-market" | "rtools-market-dark" => ("插件", "插件市场"),
        "rtools-detail" | "rtools-detail-dark" => ("插件", "插件详情"),
        "rtools-installed" | "rtools-installed-dark" => ("插件", "已安装插件"),
        "rtools-remove" | "rtools-remove-dark" => ("插件", "移除插件"),
        "utools-guide" => ("插件", "uTools 导入指南"),
        "utools-preview" | "utools-preview-dark" => ("插件", "本地插件预览"),
        "utools-installed" => ("插件", "本地插件已安装"),
        "utools-run" | "utools-run-dark" => ("插件", "运行本地插件"),
        _ => ("其他", page),
    }
}

const HEAD: &str = r#"<html lang="zh-CN"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src 'self' file:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>界面截图 · RTools</title>
<style>
:root {
  color-scheme:light dark;
  --bg:#f5f7fa; --card:#fff; --ink:#19263c; --sub:#56687e; --line:#dbe2eb;
  --accent:#285ac6; --active:#e8f0ff; --mat:#e9edf4;
}
@media(prefers-color-scheme:dark) {
  :root {
    --bg:#11161f; --card:#19212e; --ink:#ecf1fb; --sub:#a3b4ca; --line:#324054;
    --accent:#97bcff; --active:#243d63; --mat:#242f40;
  }
}
* { box-sizing:border-box }
[hidden] { display:none!important }
body { margin:auto; max-width:1512px; background:var(--bg); color:var(--ink);
  font:15px/1.5 system-ui,"Microsoft YaHei",sans-serif; padding:0 clamp(16px,4vw,54px) 44px }
header,.intro,.info,nav,.bar,label { display:flex; align-items:center; gap:12px }
header { height:74px; border-bottom:1px solid var(--line); font-size:19px; letter-spacing:.2px }
.logo { background:#295ac5; color:white; font-weight:750; border-radius:10px; width:34px;
  text-align:center; line-height:34px }
.count,small,#empty,label { color:var(--sub); font-size:14px }
.count { margin-left:auto; font-variant-numeric:tabular-nums }
.intro { justify-content:space-between; flex-wrap:wrap; margin:28px 0 20px }
h1 { margin:0; font-size:clamp(24px,3vw,32px); letter-spacing:.03em }
label,input,button,.bar a { font:inherit; color:inherit; border:0; background:none }
label { background:var(--card); border:1px solid var(--line); border-radius:11px; padding:8px 14px; font-size:14px }
label:focus-within,:focus-visible { outline:2px solid var(--accent); outline-offset:3px }
input { min-width:0; flex:1; padding:0; outline:0!important }
input::placeholder,.number,nav { color:var(--sub) }
nav { gap:6px; flex-wrap:wrap; font-size:14px; margin-bottom:22px }
button,.bar a { border-radius:9px; padding:7px 12px; cursor:pointer }
button:hover,.bar a:hover { background:var(--mat) }
button[aria-pressed=true] { color:var(--accent); background:var(--active); font-weight:650 }
#empty { text-align:center; padding:3em 0 }
#cards { display:grid; gap:20px; grid-template-columns:repeat(auto-fill,minmax(min(100%,335px),1fr)) }
a { color:inherit; text-decoration:none }
.card { display:block; min-width:0; border:1px solid var(--line); border-radius:16px;
  background:var(--card); overflow:hidden; box-shadow:0 2px 5px #13264308 }
.card:hover { border-color:var(--accent); box-shadow:0 6px 18px #13264318 }
.photo { display:block; aspect-ratio:16/10; background:var(--mat); padding:14px }
.photo img { display:block; width:100%; height:100%; object-fit:contain; filter:drop-shadow(0 2px 5px #13264314) }
.info { padding:14px 16px; overflow-wrap:anywhere }
.number { font:13px/2 ui-monospace,monospace; padding-right:12px; border-right:1px solid var(--line) }
small { display:block; font:12px/1.7 ui-monospace,monospace; margin-top:2px }
dialog { width:min(96vw,1600px); max-width:none; max-height:96vh; padding:0; border:none;
  border-radius:16px; background:var(--card); color:var(--ink) }
dialog::backdrop { background:#08101fbd }
.bar { padding:12px 16px; flex-wrap:wrap; gap:4px; font-size:14px }
.bar div { flex:1; min-width:170px }
.bar a { color:var(--accent); font-weight:600 }
#full { display:block; width:100%; height:74vh; object-fit:contain; background:var(--mat) }
@media(max-width:640px) {
  label,.bar div { width:100%; flex:none }
  .bar { justify-content:space-between; padding:12px }
  .bar button,.bar a { padding:8px 4px }
  #full { height:60vh }
}
</style></head>
<body><header><span class="logo" aria-hidden="true">R</span><b>RTools</b>
"#;

const FOOT: &str = r#"</div></main>
<dialog aria-labelledby="name">
  <img id="full" alt="">
  <div class="bar">
    <div aria-live="polite"><strong id="name"></strong><small id="file"></small></div>
    <a id="source" target="_blank" rel="noopener noreferrer">打开原图</a>
    <button id="prev" title="键盘左方向键">← 上一张</button>
    <button id="next" title="键盘右方向键">下一张 →</button>
    <button id="close" title="Esc">关闭</button>
  </div>
</dialog>
<script>
const get = selector => document.querySelector(selector);
const cards = Array.from(document.querySelectorAll('.card'));
const nav = get('nav'), search = get('input'), viewer = get('dialog');
let selected = '全部', visible = cards, index = 0;
function filter() {
  const query = search.value.trim().toLowerCase();
  for (const card of cards) {
    const category = card.dataset.group;
    const label = (category + ' ' + card.textContent).toLowerCase();
    card.hidden = (selected !== '全部' && category !== selected) || !label.includes(query);
  }
  visible = cards.filter(card => !card.hidden);
  get('#empty').hidden = visible.length > 0;
  for (const button of nav.children) button.setAttribute('aria-pressed', button.textContent === selected);
}
const groups = new Set(cards.map(card => card.dataset.group));
for (const group of ['全部', ...groups]) {
  const button = document.createElement('button');
  button.textContent = group;
  button.onclick = () => { selected = group; filter() };
  nav.append(button);
}
nav.hidden = groups.size < 2;
get('label').hidden = false;
search.oninput = filter;
filter();

function display(position) {
  index = (position + visible.length) % visible.length;
  const card = visible[index];
  get('#name').textContent = card.querySelector('strong').textContent;
  get('#file').textContent = (index + 1) + ' / ' + visible.length + ' · ' + card.querySelector('small').textContent;
  get('#full').src = get('#source').href = card.href;
  get('#prev').hidden = get('#next').hidden = visible.length < 2;
}
if (viewer.showModal) {
  for (const card of cards) card.onclick = event => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    display(visible.indexOf(card));
    viewer.showModal();
  };
  get('#prev').onclick = () => display(index - 1);
  get('#next').onclick = () => display(index + 1);
  get('#close').onclick = () => viewer.close();
  viewer.onclick = event => { if (event.target === viewer) viewer.close() };
  viewer.onkeydown = event => {
    if (event.key === 'ArrowLeft') display(index - 1);
    if (event.key === 'ArrowRight') display(index + 1);
  };
}
</script></body></html>
"#;

#[cfg(test)]
mod tests;
