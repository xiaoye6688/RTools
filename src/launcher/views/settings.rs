mod updates;

use super::{hint, space};
use crate::launcher::auto_start::Event;
use crate::launcher::{Launcher, Msg, OptionKey, Section};
use crate::style::{self, action, line, pill, scroll, secondary, selectable};
use iced::widget::{Space, button, column, container, pick_list, row, svg, text};
use iced::{Center, Element, Fill, Right, Theme};
use rtools_i18n::{language, languages, tr, trf};
use rtools_store::{ColorScheme, Item};
use rtools_utilities::AutoStartStatus;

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
        .center_y(36)
        .into()
}

fn scheme_row(current: ColorScheme) -> Element<'static, Msg> {
    let mut options = row![].spacing(5).align_y(Center);
    for scheme in ColorScheme::ALL {
        let name = match scheme {
            ColorScheme::Iris => "鸢尾紫",
            ColorScheme::Terra => "陶土橙",
            ColorScheme::Mint => "薄荷青",
            ColorScheme::Slate => "雾蓝灰",
        };
        let selected = scheme == current;
        let check: Element<Msg> = if selected {
            style::glyph("check", 15)
                .style(|theme: &Theme, _| svg::Style {
                    color: Some(style::palette(theme).on_accent),
                })
                .into()
        } else {
            Space::new().into()
        };
        let dot = container(check).center(18).style(move |theme: &Theme| {
            container::Style::default()
                .background(style::swatch(scheme, theme.extended_palette().is_dark))
                .border(iced::Border::default().rounded(9.))
        });
        let option = button(
            row![dot, text(tr(name)).size(13)]
                .spacing(7)
                .align_y(Center),
        )
        .style(selectable(selected))
        .padding([7, 10])
        .on_press(Msg::Change(OptionKey::Scheme(scheme)));
        options = options.push(option);
    }
    let customize = Msg::Background(crate::launcher::background::Event::Edit(
        rtools_store::Surface::Search,
    ));
    container(
        row![
            text(tr("主题")).size(14),
            pill(tr("背景与透明度"), customize),
            space(),
            options
        ]
        .spacing(6)
        .align_y(Center),
    )
    .center_y(40)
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
                } else if i.from_cache() {
                    tr(" · 缓存")
                } else if i.truncated() {
                    tr(" · 达到上限")
                } else {
                    ""
                }
            ),
            None if s.file_search => trf!("已索引 {} 项{}", 0, ""),
            None if s.searches_files() => tr("仅查询外部索引").to_owned(),
            None => tr("文件搜索已关闭").to_owned(),
        };
        let form = column![
            language_row(&s.language),
            line(),
            self.app_update_row(),
            line(),
            self.webdav_settings(),
            line(),
            container(row![text(tr("外观")).size(14), space(), themes].align_y(Center))
                .center_y(37),
            scheme_row(s.color_scheme),
            line(),
            self.hotkey_settings(),
            line(),
            self.auto_start_row(),
            self.file_settings(),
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
            .center_y(34),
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
                    pill(tr("插件中心"), Msg::Section(Section::Plugins)),
                    pill(tr("关于 RTools"), crate::launcher::about::open()),
                    space(),
                    action(tr("退出程序"), Msg::Quit)
                ]
                .align_y(Center)
                .spacing(8)
            )
            .center_y(42)
        ]
        .spacing(1)
        .padding([0, 4]);
        scroll::named("main-settings", form)
    }

    fn auto_start_row(&self) -> Element<'_, Msg> {
        use AutoStartStatus::*;
        let state = self.auto_start.status.as_ref();
        let busy = self.auto_start.busy();
        let subtitle = match state {
            None => tr("正在读取启动项…"),
            Some(Err(reason)) => tr(reason),
            Some(Ok(RequiresApproval)) if cfg!(windows) => tr("请在“启动应用”中允许 RTools 启动"),
            Some(Ok(RequiresApproval)) => tr("请在“登录项”中允许 RTools 在后台运行"),
            Some(Ok(Unconfirmed)) => tr("已登记启动项，系统尚未确认"),
            Some(Ok(_)) if cfg!(target_os = "macos") => tr("登录后在菜单栏运行"),
            Some(Ok(_)) => tr("登录后在托盘运行"),
        };
        let label = column![text(tr("开机启动")).size(14), hint(subtitle)]
            .width(Fill)
            .spacing(3);
        let mut line = row![label].align_y(Center).spacing(8);
        match state {
            Some(Ok(Enabled | Disabled)) => {
                let toggle = iced::widget::toggler(matches!(state, Some(Ok(Enabled))))
                    .on_toggle_maybe((!busy).then_some(|on| Msg::AutoStart(Event::Set(on))))
                    .size(20);
                line = line.push(toggle);
            }
            Some(Ok(RequiresApproval | Unconfirmed)) if !busy => {
                line = line
                    .push(pill(tr("系统设置"), Msg::AutoStart(Event::OpenSettings)))
                    .push(pill(tr("移除"), Msg::AutoStart(Event::Set(false))));
            }
            Some(Err(_)) if !busy => {
                line = line.push(pill(tr("刷新"), Msg::AutoStart(Event::Refresh)));
            }
            _ => {}
        }
        container(line).center_y(44).width(Fill).into()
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
    .center_y(44)
    .width(Fill)
    .into()
}
