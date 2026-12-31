//! 供离屏自检使用的固定内容，不启动监听，也不打开历史文件。
use super::{Content, Entry, History, content::encode_image, now};
use std::path::PathBuf;

impl History {
    /// 创建完全隔离的展示样本。轮询、回放和文件状态检查均不接触系统数据。
    pub fn sample() -> Self {
        let zh = rtools_i18n::language().starts_with("zh");
        let choose = |cn, en| if zh { cn } else { en };
        let path = |cn, en| PathBuf::from(choose(cn, en));
        let timestamp = now().unwrap_or_default();
        let values = [
            Content::Text(
                choose(
                    "产品设计评审\n周四 10:30，讨论首页与快捷搜索的交互细节。",
                    "Product design review\nThursday at 10:30. Review Home and Quick Search.",
                )
                .into(),
            ),
            landscape(),
            Content::Files(vec![path(
                "文档/产品设计稿.pdf",
                "Documents/Design notes.pdf",
            )]),
            Content::Text("https://github.com/xiaoye6688/RTools".into()),
            Content::Files(vec![
                path("文档/方案一.pdf", "Documents/Plan A.pdf"),
                path("文档/方案二.pdf", "Documents/Plan B.pdf"),
                path("文档/草稿.txt", "Documents/Draft.txt"),
            ]),
            Content::Text(
                choose(
                    "湖畔日落 · 周末出行计划",
                    "Weekend plans · Sunset by the lake",
                )
                .into(),
            ),
        ];
        let mut history = Self {
            entries: Vec::new(),
            next_id: values.len() as u64 + 1,
            sequence: None,
            #[cfg(windows)]
            capture_scope: std::sync::Arc::new(()),
            capture: None,
            storage: None,
            error: None,
        };
        for (i, value) in values.into_iter().enumerate() {
            let mut entry = Entry::new(i as u64 + 1, value);
            entry.pinned = i < 2;
            entry.copied_at = Some(timestamp.saturating_sub([60, 300, 600, 900, 3600, 7200][i]));
            entry.sample = true;
            history.entries.push(entry);
        }
        history
    }
}

fn landscape() -> Content {
    let mut bytes = Vec::with_capacity(480 * 288 * 4);
    for y in 0_i32..288 {
        for x in 0_i32..480 {
            let [r, g, b] = if y >= 210 {
                if (x - 330).abs() < 55 - (y % 7) * 6 && y % 10 < 3 {
                    [255, 205, 132]
                } else {
                    [34, (160 - (y - 210)) as u8, 202]
                }
            } else if y > 113 + (x - 82).abs() / 2 || y > 138 + (x - 450).abs() / 2 {
                [50, 59, 137]
            } else if y > 91 + (x - 182).abs() / 2 {
                [114, 84, 186]
            } else if (x - 330).pow(2) + (y - 105).pow(2) <= 41 * 41 {
                [255, 233, 150]
            } else {
                [
                    (108 + y * 7 / 10) as u8,
                    (87 + y / 3) as u8,
                    (248 - y / 2) as u8,
                ]
            };
            bytes.extend_from_slice(&[r, g, b, 255]);
        }
    }
    encode_image(arboard::ImageData {
        width: 480,
        height: 288,
        bytes: bytes.into(),
    })
    .expect("fixed sample is within PNG limits")
}
