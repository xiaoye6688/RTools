//! 只根据选区快照和已确认的结果构造子菜单，不访问磁盘、选区或网络。
use super::super::menu::Choice;
use super::{ALGORITHMS, Action, Event, Page, Panel, digest, media};
use rtools_i18n::{tr, trf};

// 仅对预览断行，避免窄面板里的 SHA-1 末位单独换行。复制时仍取原始校验值。
fn hash_preview(value: &str) -> String {
    if value.len() > 32
        && let Some((first, last)) = value.split_at_checked(value.len() / 2)
    {
        format!("{first}\n{last}")
    } else {
        value.to_owned()
    }
}

impl Panel {
    pub(in crate::launcher::super_panel) fn uses_list(&self) -> bool {
        !self.session.files.is_empty() || self.session.file_page.is_detail()
    }

    pub(in crate::launcher::super_panel) fn file_choice(
        &self,
        name: &str,
        icon: &'static str,
        action: Action,
    ) -> Choice {
        Choice::new(name, icon, Event::File(self.revision, action))
    }

    pub(in crate::launcher::super_panel) fn media_choices(&self, actions: &mut Vec<Choice>) {
        if self.session.with_folder || media::formats(&self.session.files).is_empty() {
            return;
        }
        let video = media::all_video(&self.session.files);
        let name = if video {
            tr("提取音频")
        } else {
            tr("音频格式转换")
        };
        actions.insert(
            0,
            self.file_choice(name, "music", Action::Audio)
                .hint("FFmpeg"),
        );
        if video {
            actions.insert(
                0,
                self.file_choice(tr("视频格式转换"), "video", Action::Video)
                    .hint("FFmpeg"),
            );
        }
    }

    pub(in crate::launcher::super_panel) fn detail_choices(&self) -> Vec<Choice> {
        match &self.session.file_page {
            Page::Hashing | Page::Inspecting => {
                vec![self.file_choice(tr("取消"), "close", Action::Back)]
            }
            Page::Hashes(values) => ALGORITHMS
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    self.file_choice(name, "copy", Action::Digest(i)).hint(
                        values
                            .first()
                            .map(|h| hash_preview(digest(h, i)))
                            .unwrap_or_default(),
                    )
                })
                .collect(),
            Page::Formats(action) => self
                .formats(*action)
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let name = trf!("转为 {}", f.label());
                    self.file_choice(
                        &name,
                        if f.is_video() { "video" } else { "music" },
                        Action::Convert(i),
                    )
                })
                .collect(),
            Page::Online(info) => info
                .formats
                .iter()
                .enumerate()
                .map(|(i, f)| self.file_choice(&f.label, "save", Action::Download(i)))
                .collect(),
            Page::List => vec![],
        }
    }
}
