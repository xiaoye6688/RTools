mod updates;

use super::{hint, space};
use crate::launcher::library::tool_item;
use crate::launcher::{Launcher, Msg, OptionKey};
use crate::style::{action, line, pill, scroll, secondary, selectable};
use iced::widget::{button, column, container, pick_list, row, text};
use iced::{Center, Element, Fill, Right};
use rtools_i18n::{language, languages, tr, trf};
use rtools_store::Item;

#[derive(Clone, Copy, PartialEq)]
struct LanguageChoice {
    code: &'static str,
    label: &'static str,
}

impl std::fmt::Display for LanguageChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

fn language_row(preference: &str) -> Element<'static, Msg> {
    let system = LanguageChoice {
        code: "system",
        label: tr("跟随系统"),
    };
    let choices: Vec<_> = std::iter::once(system)
        .chain(languages().map(|(code, label)| LanguageChoice { code, label }))
        .collect();
    let code = rtools_i18n::preference_code(preference);
    let selected = choices
        .iter()
        .find(|c| c.code == code)
        .copied()
        .unwrap_or(system);
    let mut label = row![text(tr("界面语言")).size(14)]
        .spacing(10)
        .align_y(Center);
    if selected == system
        && let Some((_, name)) = languages().find(|(code, _)| *code == language())
    {
        label = label.push(hint(name));
    }
    let picker = pick_list(choices, Some(selected), |choice| {
        Msg::Change(OptionKey::Language(choice.code))
    })
    .text_size(14)
    .padding([6, 10])
    .style(crate::style::picker)
    .width(220);
    container(row![label, space(), picker].align_y(Center))
        .center_y(48)
        .into()
}

impl Launcher {
    pub(in crate::launcher) fn settings(&self) -> Element<'_, Msg> {
        let s = &self.state.settings;
        let mut themes = row![].spacing(4);
        for (name, id) in [("跟随系统", "system"), ("浅色", "light"), ("深色", "dark")] {
            themes = themes.push(
                button(text(tr(name)).size(13))
                    .style(selectable(s.theme == id))
                    .on_press(Msg::Change(OptionKey::Appearance(id)))
                    .padding([6, 10]),
            )
        }
        let idx = match self.index.as_ref() {
            Some(i) => trf!(
                "已索引 {} 项{}",
                i.count(),
                if i.is_scanning() {
                    tr(" · 更新中")
                } else if i.truncated() {
                    tr(" · 达到上限")
                } else {
                    ""
                }
            ),
            None => tr("未开启").to_string(),
        };
        let hotkey = if cfg!(target_os = "macos") {
            "双击 Option 唤起  ·  需要输入监控权限"
        } else {
            "双击 Alt 唤起"
        };
        let form = column![
            language_row(&s.language),
            line(),
            self.app_update_row(),
            line(),
            container(row![text(tr("外观")).size(14), space(), themes].align_y(Center))
                .center_y(45),
            line(),
            option(
                hotkey,
                if cfg!(target_os = "macos") {
                    "始终可用 Option + 空格"
                } else {
                    "关闭后使用 Ctrl + 空格"
                },
                s.double_alt,
                OptionKey::Alt
            ),
            option(
                "开机启动",
                "登录后在托盘运行",
                s.launch_at_login,
                OptionKey::AutoStart
            ),
            option(
                "文件搜索",
                "仅索引桌面、文档和下载目录的文件名与属性",
                s.file_search,
                OptionKey::Files
            ),
            option(
                "剪贴板历史",
                if cfg!(windows) {
                    "在当前 Windows 账户下加密保存，关闭后停止记录"
                } else {
                    "只在内存中保留，关闭后停止记录"
                },
                s.clipboard,
                OptionKey::Clipboard
            ),
            line(),
            container(
                row![
                    text(trf!("{} 个应用  ·  {}", self.library.apps.len(), idx))
                        .size(13)
                        .style(secondary),
                    space(),
                    pill(
                        if self.apps_loading {
                            tr("扫描中…")
                        } else {
                            tr("刷新应用和文件")
                        },
                        Msg::Change(OptionKey::Reindex)
                    )
                ]
                .align_y(Center)
            )
            .center_y(44),
            line(),
            container(
                row![
                    pill(
                        tr("数据目录"),
                        Msg::Launch(Item {
                            name: tr("数据目录").into(),
                            target: rtools_store::data_dir().to_string_lossy().into_owned()
                        })
                    ),
                    pill(tr("插件中心"), Msg::Launch(tool_item("plugins"))),
                    space(),
                    action(tr("退出程序"), Msg::Quit)
                ]
                .align_y(Center)
                .spacing(8)
            )
            .center_y(56)
        ]
        .spacing(3)
        .padding([0, 4]);
        scroll::list(form)
    }
}

fn option<'a>(title: &'a str, subtitle: &'a str, on: bool, option: OptionKey) -> Element<'a, Msg> {
    container(
        row![
            column![text(tr(title)).size(14), hint(tr(subtitle))].spacing(3),
            space(),
            container(
                iced::widget::toggler(on)
                    .on_toggle(move |_| Msg::Change(option))
                    .size(20)
            )
            .align_x(Right)
        ]
        .align_y(Center),
    )
    .center_y(57)
    .width(Fill)
    .into()
}
