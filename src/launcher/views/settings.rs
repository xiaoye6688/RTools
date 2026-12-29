use super::{hint, space};
use crate::launcher::library::tool_item;
use crate::launcher::updates::{Event, Link, Trigger};
use crate::launcher::{Launcher, Msg, OptionKey};
use crate::style::{BOLD, action, line, pill, secondary, selectable};
use iced::widget::{button, column, container, row, scrollable, text, toggler};
use iced::{Center, Element, Fill, Right};
use rtools_store::Item;

impl Launcher {
    pub(in crate::launcher) fn settings(&self) -> Element<'_, Msg> {
        let s = &self.state.settings;
        let mut themes = row![].spacing(4);
        for (name, id) in [("跟随系统", "system"), ("浅色", "light"), ("深色", "dark")] {
            themes = themes.push(
                button(text(name).size(13))
                    .style(selectable(s.theme == id))
                    .on_press(Msg::Change(OptionKey::Appearance(id)))
                    .padding([6, 10]),
            )
        }
        let idx = match self.index.as_ref() {
            Some(i) => format!(
                "已索引 {} 项{}",
                i.count(),
                if i.is_scanning() {
                    " · 更新中"
                } else if i.truncated() {
                    " · 达到上限"
                } else {
                    ""
                }
            ),
            None => "未开启".to_string(),
        };
        let hotkey = if cfg!(target_os = "macos") {
            "双击 Option 唤起  ·  需要输入监控权限"
        } else {
            "双击 Alt 唤起"
        };
        let form = column![
            self.app_update_row(),
            line(),
            container(row![text("外观").size(14), space(), themes].align_y(Center)).center_y(45),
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
                    text(format!("{} 个应用  ·  {idx}", self.library.apps.len()))
                        .size(13)
                        .style(secondary),
                    space(),
                    pill(
                        if self.apps_loading {
                            "扫描中…"
                        } else {
                            "刷新应用和文件"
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
                        "数据目录",
                        Msg::Launch(Item {
                            name: "数据目录".into(),
                            target: rtools_store::data_dir().to_string_lossy().into_owned()
                        })
                    ),
                    pill("插件中心", Msg::Launch(tool_item("plugins"))),
                    space(),
                    action("退出程序", Msg::Quit)
                ]
                .align_y(Center)
                .spacing(8)
            )
            .center_y(56)
        ]
        .spacing(3)
        .padding([0, 10]);
        scrollable(form).height(Fill).into()
    }

    fn app_update_row(&self) -> Element<'_, Msg> {
        let update = &self.updates;
        let check = if update.checking() {
            text("检查中…").size(13).style(secondary).into()
        } else {
            pill("检查更新", Msg::AppUpdate(Event::Check(Trigger::Manual)))
        };
        let open = |link| Msg::AppUpdate(Event::Open(link));
        let mut buttons = row![check].align_y(Center).spacing(4);
        let mut title = format!("RTools  {}", env!("CARGO_PKG_VERSION"));
        if let Some(release) = &update.available {
            title.push_str(&format!("  →  {}", release.version));
            buttons = buttons.push(pill("版本说明", open(Link::Notes)));
            if release.portable.is_some() {
                buttons = buttons.push(pill("便携 ZIP", open(Link::Portable)));
            }
            if release.download.is_some() {
                let label = if cfg!(target_os = "macos") {
                    "下载 DMG"
                } else {
                    "下载安装包"
                };
                buttons = buttons.push(action(label, open(Link::Installer)));
            }
        } else {
            buttons = buttons.push(pill("发布页", open(Link::Notes)));
        }
        let summary = column![text(title).size(15).font(BOLD), hint(update.status())]
            .spacing(4)
            .width(Fill);
        let automatic = toggler(self.state.settings.check_app_updates)
            .on_toggle(|on| Msg::AppUpdate(Event::Toggle(on)))
            .size(20);
        column![
            container(row![summary, buttons].align_y(Center)).center_y(56),
            container(
                row![
                    text("自动检查应用更新").size(14),
                    hint("启动后及每 12 小时检查一次，仅提示新版"),
                    space(),
                    automatic
                ]
                .align_y(Center)
                .spacing(12)
            )
            .center_y(40)
        ]
        .into()
    }
}

fn option<'a>(title: &'a str, subtitle: &'a str, on: bool, option: OptionKey) -> Element<'a, Msg> {
    container(
        row![
            column![text(title).size(14), hint(subtitle)].spacing(3),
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
