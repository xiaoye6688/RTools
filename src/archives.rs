//! Local ZIP jobs. The UI collects explicit inputs only. No filesystem writes
//! occur until confirmation, and blocking work stays off the window thread.
use crate::style::{self, BOLD, action, card, glyph, pill, secondary, selectable};
use iced::{
    Center, Element, Fill, Task,
    widget::{button, column, container, operation, row, scrollable, space, text, text_input},
};
use std::{
    collections::HashSet,
    fs::{self, File, Metadata},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const SOURCE: &str = "archive-source";
const MAX_COUNT: usize = 4096;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 24;
const MAX_INPUTS: usize = 128;

#[derive(Default)]
pub struct Panel {
    unpack: bool,
    sources: Vec<PathBuf>,
    source: String,
    output: String,
    manual_output: bool,
    confirming: bool,
    running: Option<Job>,
    result: Option<Result<String, String>>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Mode(bool),
    Source(String),
    Add,
    Remove(usize),
    Clear,
    Output(String),
    Review,
    Cancel,
    Confirm,
    Finished(Result<String, String>),
    Reveal,
}

impl Panel {
    pub fn open(&mut self) -> Task<Msg> {
        self.confirming = false;
        operation::focus(SOURCE)
    }

    pub fn dropped(&mut self, path: PathBuf) -> Task<Msg> {
        if self.running.is_some() {
            return Task::none();
        }
        self.confirming = false;
        self.result = self.add(path).err().map(Err);
        operation::focus(SOURCE)
    }

    fn suggest(&mut self) {
        if self.manual_output {
            return;
        }
        self.output = self.sources.first().map_or_else(String::new, |first| {
            let stem = first.file_stem().unwrap_or_default().to_string_lossy();
            let name = if self.unpack {
                format!("{stem}_解压")
            } else if self.sources.len() > 1 {
                format!("{stem} 等 {} 项.zip", self.sources.len())
            } else if is_zip(first) {
                format!("{stem}_压缩.zip")
            } else {
                format!("{stem}.zip")
            };
            first.with_file_name(name).to_string_lossy().into_owned()
        });
    }

    fn add(&mut self, path: PathBuf) -> Result<(), String> {
        if !path.is_absolute() || path.file_name().is_none() || path.to_str().is_none() {
            return Err("请提供文件或文件夹的完整路径，不能直接选择磁盘根目录".into());
        }
        if self.sources.contains(&path) {
            return Err("已添加过这个路径".into());
        }
        if self.unpack && (!is_zip(&path) || !self.sources.is_empty()) {
            return Err("每次只解压一个 .zip 文件，可先清空当前选择".into());
        }
        if self.sources.len() >= MAX_INPUTS {
            return Err("一次最多选择 128 项，可改为拖入所在文件夹".into());
        }
        self.sources.push(path);
        self.suggest();
        Ok(())
    }

    fn add_typed(&mut self) -> bool {
        match self.add(PathBuf::from(self.source.trim().trim_matches('"'))) {
            Ok(()) => {
                self.source.clear();
                true
            }
            Err(message) => {
                self.result = Some(Err(message));
                false
            }
        }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        if let Some(job) = &self.running {
            match msg {
                Msg::Finished(result) => {
                    self.running = None;
                    self.result = Some(result);
                }
                Msg::Cancel => job.cancel(),
                _ => {}
            }
            return Task::none();
        }
        let confirmed = std::mem::take(&mut self.confirming);
        let previous = self.result.take();
        match msg {
            Msg::Mode(unpack) if unpack != self.unpack => {
                *self = Self {
                    unpack,
                    ..Self::default()
                };
                return self.open();
            }
            Msg::Source(value) => self.source = value,
            Msg::Output(value) => {
                self.manual_output = !value.is_empty();
                self.output = value;
            }
            Msg::Add => {
                self.add_typed();
                return operation::focus(SOURCE);
            }
            Msg::Remove(i) if i < self.sources.len() => {
                self.sources.remove(i);
                self.suggest();
            }
            Msg::Clear => {
                *self = Self {
                    unpack: self.unpack,
                    ..Self::default()
                }
            }
            Msg::Review => {
                if !self.source.trim().is_empty() && !self.add_typed() {
                    return Task::none();
                }
                self.output = self.output.trim().trim_matches('"').to_owned();
                if self.output.is_empty() {
                    self.suggest();
                }
                let target = Path::new(&self.output);
                if self.sources.is_empty() {
                    self.result = Some(Err("请先添加来源文件或文件夹".into()));
                } else if !target.is_absolute() || target.file_name().is_none() {
                    self.result = Some(Err("请填写新文件或新目录的完整路径".into()));
                } else if !self.unpack && !is_zip(target) {
                    self.result = Some(Err("新压缩包的文件名应以 .zip 结尾".into()));
                } else {
                    self.confirming = true;
                }
            }
            Msg::Confirm if confirmed => {
                let job = Job::default();
                self.running = Some(job.clone());
                let inputs = self.sources.clone();
                let target = PathBuf::from(&self.output);
                let unpack = self.unpack;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || run_job(unpack, &inputs, &target, &job))
                            .await
                            .map_err(|_| "后台任务异常结束".to_owned())?
                            .map_err(|e| format!("未完成，{e}"))
                    },
                    Msg::Finished,
                );
            }
            Msg::Reveal if matches!(previous, Some(Ok(_))) => {
                self.result = match ztools_catalog::reveal(&self.output) {
                    Ok(()) => previous,
                    Err(e) => Some(Err(e)),
                };
            }
            Msg::Cancel
            | Msg::Confirm
            | Msg::Finished(_)
            | Msg::Reveal
            | Msg::Remove(_)
            | Msg::Mode(_) => {}
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let verb = if self.unpack { "解压" } else { "压缩" };
        if self.running.is_some() || self.confirming {
            let title = if self.running.is_some() {
                format!("正在{verb}，请勿退出程序…")
            } else {
                format!("确认{verb}所选的 {} 项？", self.sources.len())
            };
            let mut details = column![
                text(title).size(19).font(BOLD),
                text(if self.unpack {
                    "将创建新目录"
                } else {
                    "将创建新压缩包"
                })
                .size(13)
                .style(secondary),
                scrollable(text(&self.output).size(14)).height(80),
                text("原文件保持不变。如果目标已经存在，操作会停止。")
                    .size(13)
                    .style(secondary)
            ]
            .spacing(12)
            .max_width(510);
            if let Some(job) = &self.running {
                if job.cancelled() {
                    details = details.push(
                        text("正在停止任务并清理未完成的输出…")
                            .size(13)
                            .style(secondary),
                    );
                } else {
                    details = details.push(pill("取消任务", Msg::Cancel));
                }
            } else {
                details = details.push(
                    row![
                        pill("返回修改", Msg::Cancel),
                        action(
                            if self.unpack {
                                "确认解压"
                            } else {
                                "确认压缩"
                            },
                            Msg::Confirm
                        )
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
            return container(details).center(Fill).into();
        }
        let tabs = row![
            button(text("压缩为 ZIP").size(14))
                .padding([6, 14])
                .style(selectable(!self.unpack))
                .on_press(Msg::Mode(false)),
            button(text("解压 ZIP").size(14))
                .padding([6, 14])
                .style(selectable(self.unpack))
                .on_press(Msg::Mode(true)),
            space::horizontal(),
            text("最多 4096 项  ·  总大小 256 MiB")
                .size(12)
                .style(secondary)
        ]
        .spacing(5)
        .align_y(Center);
        let placeholder = if self.unpack {
            "拖入一个 ZIP 文件，或粘贴完整路径"
        } else {
            "拖入文件和文件夹，或粘贴路径后按 Enter 添加"
        };
        let source = row![
            container(
                text_input(placeholder, &self.source)
                    .size(14)
                    .padding(8)
                    .style(style::search)
                    .id(SOURCE)
                    .on_input(Msg::Source)
                    .on_submit(Msg::Add)
            )
            .width(Fill)
            .style(card),
            pill("添加", Msg::Add)
        ]
        .align_y(Center)
        .spacing(6);
        let list: Element<Msg> = if self.sources.is_empty() {
            container(
                column![
                    glyph("folder", 30),
                    text(if self.unpack {
                        "支持未加密的标准 ZIP，解压到新目录"
                    } else {
                        "可以同时选择多项，保留文件夹层级"
                    })
                    .size(13)
                    .style(secondary)
                ]
                .align_x(Center)
                .spacing(8),
            )
            .center(Fill)
            .into()
        } else {
            let mut entries = column![].spacing(5);
            for (i, path) in self.sources.iter().enumerate() {
                entries = entries.push(
                    row![
                        glyph("file", 16),
                        text(path.to_string_lossy().into_owned())
                            .size(13)
                            .width(Fill),
                        pill("移除", Msg::Remove(i))
                    ]
                    .align_y(Center)
                    .spacing(8),
                );
            }
            scrollable(entries).height(Fill).into()
        };
        let output = container(
            text_input(
                if self.unpack {
                    "新目录的完整路径"
                } else {
                    "新 ZIP 文件的完整路径"
                },
                &self.output,
            )
            .on_input(Msg::Output)
            .size(14)
            .padding(8)
            .style(style::search),
        )
        .width(Fill)
        .style(card);
        let note: Element<Msg> = match &self.result {
            Some(Ok(s)) => row![text(s).size(13).font(BOLD), pill("显示结果", Msg::Reveal)]
                .spacing(4)
                .align_y(Center)
                .into(),
            Some(Err(s)) => text(s).size(13).color(style::ACCENT).into(),
            None => text("不会覆盖同名目标，也不会处理符号链接。")
                .size(12)
                .style(secondary)
                .into(),
        };
        column![
            tabs,
            source,
            container(list)
                .width(Fill)
                .height(Fill)
                .padding(9)
                .style(card),
            row![
                text(if self.unpack {
                    "解压到新目录"
                } else {
                    "保存到"
                })
                .font(BOLD)
                .size(13),
                space::horizontal(),
                text(format!("已选 {} 项", self.sources.len()))
                    .size(12)
                    .style(secondary),
                pill("清空", Msg::Clear)
            ]
            .spacing(6)
            .align_y(Center),
            output,
            row![
                container(note).width(Fill),
                action("检查并继续", Msg::Review)
            ]
            .align_y(Center)
            .spacing(8)
        ]
        .spacing(10)
        .height(Fill)
        .width(Fill)
        .into()
    }
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// Treat names the same on both platforms. A Windows path parser must never
// interpret part of an archive entry as a drive, stream or device name.
fn portable_component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '"', '<', '>', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|s| {
            s.chars().count() == 1
                && s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
        })
}

fn validate_entry(name: &str) -> io::Result<()> {
    if name.len() > 1024
        || name.split('/').count() > MAX_DEPTH
        || !name.split('/').all(portable_component)
    {
        return Err(invalid("不安全或过长的路径，目录最多 24 层"));
    }
    Ok(())
}

fn ordinary(path: &Path) -> io::Result<Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid("不支持符号链接或目录联接"));
        }
    }
    if !meta.is_dir() && !meta.is_file() {
        return Err(invalid("不支持链接或特殊文件"));
    }
    Ok(meta)
}

fn check_path(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || path.as_os_str().len() > 4096 {
        return Err(invalid("请选择完整的本地路径"));
    }
    let mut at = PathBuf::new();
    for part in path.components() {
        at.push(part);
        match part {
            #[cfg(windows)]
            Component::Prefix(prefix)
                if matches!(
                    prefix.kind(),
                    std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
                ) => {}
            Component::RootDir => {}
            Component::Normal(name) if name.to_str().is_some_and(portable_component) => {
                ordinary(&at)?;
            }
            _ => return Err(invalid("路径包含无效字符或相对目录")),
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
struct Job(Arc<AtomicBool>);

impl Job {
    fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    fn check(&self) -> io::Result<()> {
        if self.cancelled() {
            return Err(io::Error::other("操作已取消"));
        }
        Ok(())
    }
}

fn run_job(unpack: bool, inputs: &[PathBuf], target: &Path, job: &Job) -> io::Result<String> {
    job.check()?;
    if inputs.is_empty() || inputs.len() > MAX_INPUTS || (unpack && inputs.len() != 1) {
        return Err(invalid("请选择有效数量的来源文件"));
    }
    let parent = target
        .parent()
        .ok_or_else(|| invalid("请选择有效的输出位置"))?;
    let filename = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("无效的目标名称"))?;
    if !portable_component(filename) || (!unpack && !is_zip(target)) {
        return Err(invalid("无效的输出文件名"));
    }
    check_path(parent)?;
    match fs::symlink_metadata(target) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Ok(_) => return Err(invalid("目标已经存在，请更换输出名称")),
        Err(e) => return Err(e),
    }
    for input in inputs {
        check_path(input)?;
    }
    let count = if unpack {
        extract(&inputs[0], target, job)?
    } else {
        pack(inputs, parent, target, job)?
    };
    Ok(format!(
        "已{} {} 项",
        if unpack { "解压" } else { "压缩" },
        count
    ))
}

#[derive(Default)]
struct Budget {
    names: HashSet<String>,
    total: u64,
}

impl Budget {
    fn reserve(&mut self, name: &str, size: u64) -> io::Result<()> {
        validate_entry(name)?;
        if self.names.len() >= MAX_COUNT || size > MAX_BYTES - self.total {
            return Err(invalid("超过 4096 项或解压后 256 MiB 的安全限制"));
        }
        if !self.names.insert(name.to_lowercase()) {
            return Err(invalid("存在同名项目，请检查文件名和大小写"));
        }
        self.total += size;
        Ok(())
    }
}

// Enforce a byte cap while streaming too, even if a source changes during
// compression or an archive lies about a member's size.
fn copy_exact(
    input: impl Read,
    output: &mut impl Write,
    expected: u64,
    job: &Job,
) -> io::Result<()> {
    struct Checked<'a, R>(&'a Job, R);
    impl<R: Read> Read for Checked<'_, R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.check()?;
            self.1.read(buf)
        }
    }
    if io::copy(&mut Checked(job, input.take(expected + 1)), output)? != expected {
        return Err(invalid("数据长度不符，压缩包已损坏或来源发生变动"));
    }
    Ok(())
}

struct Source {
    path: PathBuf,
    name: String,
    size: Option<u64>,
}

fn collect(
    path: &Path,
    prefix: &str,
    budget: &mut Budget,
    entries: &mut Vec<Source>,
    job: &Job,
) -> io::Result<()> {
    job.check()?;
    let part = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("不支持该文件名"))?;
    let name = format!("{prefix}{part}");
    let meta = ordinary(path)?;
    let size = meta.is_file().then_some(meta.len());
    budget.reserve(&name, size.unwrap_or(0))?;
    entries.push(Source {
        path: path.to_owned(),
        name: name.clone(),
        size,
    });
    if meta.is_dir() {
        let child_prefix = format!("{name}/");
        for child in fs::read_dir(path)? {
            collect(&child?.path(), &child_prefix, budget, entries, job)?;
        }
    }
    Ok(())
}

fn pack(inputs: &[PathBuf], parent: &Path, target: &Path, job: &Job) -> io::Result<usize> {
    let mut entries = Vec::new();
    let mut budget = Budget::default();
    // Enumerate before creating any scratch files, including when the selected
    // output path happens to be inside an input directory.
    for path in inputs {
        collect(path, "", &mut budget, &mut entries, job)?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut writer = ZipWriter::new(BufWriter::new(temp.as_file_mut()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for entry in &entries {
        job.check()?;
        if let Some(size) = entry.size {
            check_path(&entry.path)?;
            let input = File::open(&entry.path)?;
            if !input.metadata()?.is_file() {
                return Err(invalid("来源已发生变动"));
            }
            writer.start_file(&entry.name, options)?;
            copy_exact(input, &mut writer, size, job)?;
        } else {
            writer.add_directory(format!("{}/", entry.name), options)?;
        }
    }
    writer.finish()?.flush()?;
    temp.as_file().sync_all()?;
    job.check()?;
    temp.persist_noclobber(target).map_err(|e| e.error)?;
    Ok(entries.len())
}

// Reject excessive central-directory metadata *before* ZipArchive allocates
// its entry table. This tool only handles ordinary single-volume ZIPs.
fn check_directory(file: &mut File) -> io::Result<usize> {
    let len = file.metadata()?.len();
    if !(22..=MAX_BYTES + 16 * 1024 * 1024).contains(&len) {
        return Err(invalid("压缩包为空、损坏或大于 272 MiB"));
    }
    let mut tail = vec![0; len.min(22 + 65535) as usize];
    file.seek(SeekFrom::End(-(tail.len() as i64)))?;
    file.read_exact(&mut tail)?;
    let pos = tail
        .windows(4)
        .rposition(|p| p == b"PK\x05\x06")
        .filter(|&i| i + 22 <= tail.len())
        .ok_or_else(|| invalid("不是有效的标准 ZIP 文件"))?;
    let end = &tail[pos..];
    let short = |i| u16::from_le_bytes([end[i], end[i + 1]]) as usize;
    let size = u32::from_le_bytes(end[12..16].try_into().unwrap()) as u64;
    let start = u32::from_le_bytes(end[16..20].try_into().unwrap()) as u64;
    let count = short(10);
    if short(20) + 22 != end.len()
        || end[4..8] != [0; 4]
        || short(8) != count
        || !(1..=MAX_COUNT).contains(&count)
        || size > 8 * 1024 * 1024
        || start + size != len - end.len() as u64
        || (pos >= 20 && &tail[pos - 20..pos - 16] == b"PK\x06\x07")
    {
        return Err(invalid(
            "仅支持单卷普通 ZIP，最多 4096 个非重复条目，不支持空包和 ZIP64",
        ));
    }
    file.rewind()?;
    Ok(count)
}

// Reserve the destination atomically. Keep track of the entries we actually
// created so rollback cannot recursively delete unrelated files.
struct OutputTree {
    root: PathBuf,
    paths: Vec<(PathBuf, bool)>,
    dirs: HashSet<PathBuf>,
}

impl OutputTree {
    fn new(target: &Path) -> io::Result<Self> {
        fs::create_dir(target)?;
        Ok(Self {
            root: target.to_owned(),
            paths: vec![(target.to_owned(), true)],
            dirs: HashSet::new(),
        })
    }
    fn add(&mut self, name: &str, directory: bool) -> io::Result<Option<File>> {
        if !ordinary(&self.root)?.is_dir() {
            return Err(invalid("目标目录已发生变动"));
        }
        let mut at = self.root.clone();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            at.push(part);
            if !directory && parts.peek().is_none() {
                let file = File::create_new(&at)?;
                self.paths.push((at, false));
                return Ok(Some(file));
            }
            if !self.dirs.contains(&at) {
                if self.dirs.len() >= MAX_COUNT {
                    return Err(invalid("解压目录数超过安全限制"));
                }
                fs::create_dir(&at)?;
                self.paths.push((at.clone(), true));
                self.dirs.insert(at.clone());
            } else if !ordinary(&at)?.is_dir() {
                return Err(invalid("目标目录已发生变动"));
            }
        }
        Ok(None)
    }
}

impl Drop for OutputTree {
    fn drop(&mut self) {
        for (path, directory) in self.paths.iter().rev() {
            if *directory {
                let _ = fs::remove_dir(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn extract(source: &Path, target: &Path, job: &Job) -> io::Result<usize> {
    if !is_zip(source) || !ordinary(source)?.is_file() {
        return Err(invalid("请选择一个 .zip 文件"));
    }
    let mut file = File::open(source)?;
    let count = check_directory(&mut file)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    if archive.len() != count
        || archive.has_duplicate_names()
        || archive.has_overlapping_entries()?
    {
        return Err(invalid("压缩包内有重复或重叠的条目"));
    }
    let mut budget = Budget::default();
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        job.check()?;
        let entry = archive.by_index_data(i)?;
        let raw = entry.name()?;
        let mode = entry.unix_mode().unwrap_or_default() & 0o170000;
        let directory = entry.is_dir();
        if entry.encrypted()
            || entry.is_symlink()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || !matches!(mode, 0 | 0o040000 | 0o100000)
            || (mode == 0o040000 && !directory)
            || (directory && (entry.size() != 0 || !raw.ends_with('/')))
            || entry.enclosed_name().is_none()
            || raw.as_bytes() != entry.name_raw()
        {
            return Err(invalid(
                "包含链接、特殊文件、加密条目或不支持的编码和压缩方式",
            ));
        }
        let name = raw.strip_suffix('/').unwrap_or(&raw);
        budget.reserve(name, entry.size())?;
        entries.push((name.to_owned(), directory, entry.size()));
    }

    let mut tree = OutputTree::new(target)?;
    for (i, (name, directory, size)) in entries.iter().enumerate() {
        job.check()?;
        if let Some(file) = tree.add(name, *directory)? {
            let mut output = BufWriter::new(file);
            copy_exact(archive.by_index(i)?, &mut output, *size, job)?;
            output.flush()?;
        }
    }
    job.check()?;
    tree.paths.clear();
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn run(unpack: bool, inputs: &[PathBuf], target: &Path) -> io::Result<String> {
        run_job(unpack, inputs, target, &Job::default())
    }

    fn sandbox() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        (temp, root)
    }

    fn fixture(names: &[&str], link: bool) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for name in names {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(b"sample-data").unwrap();
        }
        if link {
            zip.add_symlink("alias", "../other", opts).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn nested_mixed_selection_roundtrips_including_empty_directories() {
        let (_tmp, root) = sandbox();
        let folder = root.join("文件 夹");
        fs::create_dir_all(folder.join("空目录")).unwrap();
        fs::write(folder.join("笔记.txt"), "单元测试").unwrap();
        let top = root.join("top.bin");
        fs::write(&top, [0, 1, 255]).unwrap();
        let zip = root.join("归档.zip");
        let output = root.join("展开");
        run(false, &[folder, top], &zip).unwrap();
        run(true, std::slice::from_ref(&zip), &output).unwrap();
        assert_eq!(
            fs::read_to_string(output.join("文件 夹/笔记.txt")).unwrap(),
            "单元测试"
        );
        assert!(output.join("文件 夹/空目录").is_dir());
        assert_eq!(fs::read(output.join("top.bin")).unwrap(), [0, 1, 255]);
    }

    #[test]
    fn output_inside_selected_folder_never_includes_itself() {
        let (_tmp, root) = sandbox();
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("one.txt"), "one").unwrap();
        let target = source.join("archive.zip");
        run(false, &[source], &target).unwrap();
        let input = ZipArchive::new(File::open(target).unwrap()).unwrap();
        assert_eq!(input.len(), 2);
    }

    #[test]
    fn never_overwrites_files_or_existing_directories() {
        let (_tmp, root) = sandbox();
        let source = root.join("source.txt");
        fs::write(&source, "sample").unwrap();
        let zip = root.join("file.zip");
        let original = fixture(&["existing.txt"], false);
        fs::write(&zip, &original).unwrap();
        assert!(run(false, &[source], &zip).is_err());
        assert_eq!(fs::read(&zip).unwrap(), original);
        let output = root.join("exists");
        fs::create_dir(&output).unwrap();
        fs::write(output.join("existing.txt"), "original").unwrap();
        assert!(run(true, &[zip], &output).is_err());
        assert_eq!(
            fs::read_to_string(output.join("existing.txt")).unwrap(),
            "original"
        );
    }

    #[test]
    fn malformed_member_names_rejected_across_platforms() {
        for path in [
            "../a",
            "/abs",
            "C:/data",
            "a/../x",
            "a/./file",
            "../",
            "a//other",
            r"a\..\x",
            r"\\network\share",
            "a/nul.txt",
            "x/AUX.exe",
            "COM¹.txt",
            "LPT2",
            "a/hello:stream",
            "space ",
            "trail.",
            "evil\0file",
            "a/CON .html",
        ] {
            assert!(validate_entry(path).is_err(), "{path:?}");
        }
        assert!(validate_entry(&"ab/".repeat(MAX_DEPTH)).is_err());
        assert!(validate_entry("普通目录/.gitignore").is_ok());
        assert!(validate_entry("项目 文档/123.456").is_ok());
    }

    #[test]
    fn links_traversal_and_overlapping_names_are_not_extracted() {
        let (_tmp, root) = sandbox();
        let zip = root.join("sample.zip");
        let output = root.join("out");
        for bytes in [
            fixture(&["safe", "../escape"], false),
            fixture(&["a.txt"], true),
            fixture(&["x.txt", "X.txt"], false),
            fixture(&["data", "data/child"], false),
            fixture(&["con.txt"], false),
        ] {
            fs::write(&zip, bytes).unwrap();
            assert!(run(true, std::slice::from_ref(&zip), &output).is_err());
            assert!(!output.exists());
            assert!(!root.join("escape").exists());
        }
    }

    #[test]
    fn crc_error_rolls_back_files_already_written() {
        let (_tmp, root) = sandbox();
        let zip = root.join("bad.zip");
        let output = root.join("new");
        let mut bytes = fixture(&["first.txt", "folder/second.txt"], false);
        let i = bytes
            .windows(11)
            .rposition(|p| p == b"sample-data")
            .unwrap();
        bytes[i] ^= 1;
        fs::write(&zip, bytes).unwrap();
        assert!(run(true, &[zip], &output).is_err());
        assert!(!output.exists());
    }

    #[test]
    fn metadata_and_streaming_limits_fail_closed() {
        let mut budget = Budget::default();
        budget.reserve("a", MAX_BYTES).unwrap();
        assert!(budget.reserve("b", 1).is_err());
        assert!(budget.reserve("b", u64::MAX).is_err());
        let mut count = Budget::default();
        for i in 0..MAX_COUNT {
            count.reserve(&format!("entry-{i}"), 0).unwrap();
        }
        assert!(count.reserve("extra", 0).is_err());
        let job = Job::default();
        assert!(copy_exact(&b"large"[..], &mut io::sink(), 3, &job).is_err());
        assert!(copy_exact(&b"small"[..], &mut io::sink(), 8, &job).is_err());
    }

    #[test]
    fn missing_confirmation_and_late_drop_cannot_start_jobs() {
        let (_tmp, root) = sandbox();
        let input = root.join("sample.txt");
        fs::write(&input, "hello").unwrap();
        let mut panel = Panel::default();
        let _ = panel.dropped(input);
        assert!(panel.running.is_none() && !panel.confirming);
        let _ = panel.update(Msg::Confirm);
        assert!(panel.running.is_none());
        let _ = panel.update(Msg::Review);
        assert!(panel.confirming);
        let _ = panel.dropped(root.join("late.txt"));
        assert!(!panel.confirming);
        let _ = panel.update(Msg::Confirm);
        assert!(panel.running.is_none());
        assert!(!root.join("sample.zip").exists());
    }

    #[test]
    fn cancel_interrupts_transfer_and_cleanup_preserves_unrelated_files() {
        let (_tmp, root) = sandbox();
        let target = root.join("out");
        let job = Job::default();
        let mut tree = OutputTree::new(&target).unwrap();
        let mut file = tree.add("generated/data.txt", false).unwrap().unwrap();
        fs::write(target.join("unrelated.txt"), "untouched").unwrap();
        job.clone().cancel();
        assert!(copy_exact(&b"data"[..], &mut file, 4, &job).is_err());
        drop(file);
        drop(tree);
        assert!(!target.join("generated").exists());
        assert_eq!(
            fs::read_to_string(target.join("unrelated.txt")).unwrap(),
            "untouched"
        );
    }
}
