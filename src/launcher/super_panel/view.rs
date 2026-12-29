//! 鼠标旁的短操作区，选中文字与文件使用不同操作，译文和错误可独立收起。
use super::{
    Event, INPUT, Language, Launcher, MAX_TOOLS, Msg, Section, Service, dispatch, tool_item,
};
use crate::{
    launcher::views::shorten,
    style::{self, BOLD, glyph, line, scroll, secondary},
};
use iced::{
    Center, Element, Fill, Theme,
    keyboard::{Key, key::Named},
    widget::{
        Column, Space, button, column, container, mouse_area, pick_list, row, text, text_editor,
    },
};

#[derive(Clone, PartialEq)]
struct PluginName(super::Item);

impl std::fmt::Display for PluginName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&shorten(&self.0.name, 8))
    }
}

fn icon(name: &str, msg: Msg) -> Element<'static, Msg> {
    button(glyph(name, 16))
        .on_press(msg)
        .padding(6)
        .style(style::soft)
        .into()
}
fn option(name: &'static str, symbol: &str, event: Event) -> Element<'static, Msg> {
    button(
        row![glyph(symbol, 14), text(name).size(12)]
            .spacing(5)
            .align_y(Center),
    )
    .padding([6, 5])
    .on_press(Msg::Super(event))
    .style(style::soft)
    .into()
}

impl Launcher {
    pub(in crate::launcher) fn panel_view(&self) -> Column<'_, Msg> {
        let config = &self.state.settings.super_panel;
        let s = &self.panel.session;
        let title = mouse_area(
            row![
                self.icon(&tool_item("super-panel"), 23),
                text("超级面板").size(15).font(BOLD),
                Space::new().width(Fill)
            ]
            .align_y(Center)
            .spacing(8),
        )
        .on_press(Msg::Drag);
        let head = row![
            title,
            icon("settings", Msg::Section(Section::Super)),
            icon("close", Msg::Hide)
        ]
        .align_y(Center)
        .spacing(3)
        .padding([6, 12]);
        let mut front = if s.files.is_empty() {
            self.panel_translation()
        } else {
            self.panel_files()
        };
        if let Some(note) = &s.notice {
            front = front.push(
                container(text(shorten(note, 100)).size(12).style(secondary))
                    .width(Fill)
                    .height(34),
            );
        }
        let mut content = column![
            head,
            line(),
            container(front).width(Fill).height(Fill).padding([10, 14])
        ];
        if !config.tools.is_empty() {
            let mut strip = row![].spacing(6);
            for tool in config
                .tools
                .iter()
                .filter_map(|id| rtools_builtin::get(id))
                .filter(|tool| tool.id != "super-panel")
                .take(MAX_TOOLS)
            {
                let item = tool_item(tool.id);
                strip = strip.push(
                    button(
                        column![
                            self.icon(&item, 26),
                            text(tool.name).size(12).align_x(Center).width(Fill)
                        ]
                        .spacing(5)
                        .align_x(Center),
                    )
                    .style(style::selectable(false))
                    .padding([7, 1])
                    .width(Fill)
                    .on_press(Msg::Super(Event::Tool(tool.id))),
                );
            }
            content = content
                .push(line())
                .push(container(strip).width(Fill).padding([6, 12]));
        }
        content
    }

    fn panel_source<'a>(&'a self, input: &str) -> Element<'a, Msg> {
        let s = &self.panel.session;
        // 选区以只读原文呈现，允许滚动查看多行，点击编辑再把焦点交给输入框。
        if s.preview {
            let source = scroll::list(
                text(input.to_owned())
                    .size(15)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .width(Fill),
            );
            return container(row![source, option("编辑", "edit", Event::EditSource)].spacing(8))
                .style(style::card)
                .height(78)
                .width(Fill)
                .padding([9, 10])
                .into();
        }
        text_editor(&s.input)
            .placeholder("输入或粘贴文字，也可以拖入文件")
            .id(INPUT)
            .height(78)
            .size(15)
            .padding(10)
            .style(editor_style)
            .on_action(|action| Msg::Super(Event::Edit(action)))
            .key_binding(|k| {
                if k.modifiers.command() && matches!(k.key, Key::Named(Named::Enter)) {
                    None
                } else {
                    text_editor::Binding::from_key_press(k)
                }
            })
            .into()
    }

    fn panel_translation(&self) -> Column<'_, Msg> {
        let s = &self.panel.session;
        let input = s.input.text();
        let config = &self.state.settings.super_panel.translator;
        let service = Service::from(config);
        let web = service.web(config);
        let target = pick_list(Language::ALL, Some(s.language), |l| {
            Msg::Super(Event::Language(l))
        })
        .text_size(12)
        .padding(6)
        .width(109)
        .style(super::settings::picker);
        let caption = if s.translating {
            "翻译中…"
        } else if web {
            "网页翻译 ↗"
        } else if s.language == Language::Smart && !input.trim().is_empty() {
            match s.language.target(&input) {
                "en" => "译为英语",
                "zh-CN" => "译为中文",
                _ => "翻译",
            }
        } else {
            "翻译"
        };
        let submit = button(
            text(caption)
                .font(BOLD)
                .size(13)
                .align_x(Center)
                .width(Fill),
        )
        .width(100)
        .padding([7, 6])
        .style(style::primary)
        .on_press_maybe(
            (!input.trim().is_empty() && !s.translating).then_some(Msg::Super(Event::Translate)),
        );
        let controls = row![
            button(
                row![glyph("translate", 16), text(service.to_string()).size(13)]
                    .spacing(7)
                    .align_y(Center)
            )
            .style(style::soft)
            .on_press(Msg::Section(Section::Super))
            .padding([5, 2]),
            Space::new().width(Fill),
            target,
            submit
        ]
        .align_y(Center)
        .spacing(10);
        let editor = self.panel_source(&input);
        let mut body = column![editor, controls].spacing(8);
        if s.secondary_text().is_some() || s.translating {
            body = body.push(self.panel_result(&input));
        }
        body.push(self.text_actions(&input, web))
    }

    fn panel_result(&self, input: &str) -> Element<'_, Msg> {
        let s = &self.panel.session;
        let original = s.previous.is_some();
        let title = if original {
            "上次原文".to_owned()
        } else {
            let name = Language::from_code(s.language.target(input));
            format!("译文  ·  {name}")
        };
        let mut header = row![
            text(title).size(12).style(secondary),
            Space::new().width(Fill)
        ]
        .align_y(Center);
        if s.secondary_text().is_some() {
            let reuse = if original {
                option("恢复原文", "back", Event::RestoreOriginal)
            } else {
                option("用作原文", "sort", Event::UseTranslation)
            };
            header = header
                .push(reuse)
                .push(option(s.copy_label(true), "copy", Event::Copy(true)));
        }
        let output = s.secondary_text().unwrap_or("等待翻译服务返回…");
        container(
            column![
                header,
                scroll::list(
                    text(output)
                        .size(15)
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .width(Fill)
                )
            ]
            .spacing(4),
        )
        .height(108)
        .padding([7, 11])
        .style(style::card)
        .into()
    }

    fn text_actions(&self, input: &str, web: bool) -> Element<'_, Msg> {
        let mut actions = row![].spacing(1).align_y(Center);
        if input.trim().is_empty() {
            actions = actions
                .push(option("粘贴", "copy", Event::Paste))
                .push(Space::new().width(Fill))
                .push(
                    text(if web {
                        "将在浏览器中打开 Google 翻译"
                    } else if cfg!(target_os = "macos") {
                        "⌘ Enter 翻译"
                    } else {
                        "Ctrl Enter 翻译"
                    })
                    .size(12)
                    .style(secondary),
                );
        } else {
            let id = dispatch::suggested(input);
            let link =
                dispatch::web_action(input.trim()).is_some_and(|i| i.name.starts_with("http"));
            actions = actions
                .push(option(
                    self.panel.session.copy_label(false),
                    "copy",
                    Event::Copy(false),
                ))
                .push(option(
                    if link {
                        "打开网址"
                    } else {
                        "Google 搜索"
                    },
                    if link { "open" } else { "search" },
                    Event::Web,
                ))
                .push(option(
                    rtools_builtin::get(id).map_or("工具", |t| t.name),
                    "grid",
                    Event::Tool(id),
                ));
            let plugins = self.plugin.entries();
            if let Some(item) = plugins
                .iter()
                .find(|i| self.library.matches_command(&i.target, input))
                .or_else(|| (plugins.len() == 1).then(|| &plugins[0]))
            {
                let label = shorten(&item.name, 10);
                actions = actions.push(
                    button(text(label).size(12))
                        .padding([6, 5])
                        .style(style::soft)
                        .on_press(Msg::Super(Event::Plugin(item.clone()))),
                );
            } else if !plugins.is_empty() {
                actions = actions.push(
                    pick_list(
                        plugins.into_iter().map(PluginName).collect::<Vec<_>>(),
                        None::<PluginName>,
                        |p| Msg::Super(Event::Plugin(p.0)),
                    )
                    .style(super::settings::picker)
                    .placeholder("发送到插件")
                    .padding(5)
                    .width(116)
                    .text_size(12),
                );
            }
            actions = actions
                .push(Space::new().width(Fill))
                .push(icon("close", Msg::Super(Event::Clear)));
        }
        actions.into()
    }

    fn panel_files(&self) -> Column<'_, Msg> {
        let paths = &self.panel.session.files;
        let first = &paths[0];
        let label = first.file_name().unwrap_or_default().to_string_lossy();
        let subtitle = if paths.len() == 1 {
            first
                .parent()
                .unwrap_or(first)
                .to_string_lossy()
                .into_owned()
        } else {
            format!("共选中 {} 项", paths.len())
        };
        let summary = row![
            glyph("file", 26),
            column![
                text(shorten(&label, 42)).font(BOLD).size(15),
                text(shorten(&subtitle, 52)).size(12).style(secondary)
            ]
            .width(Fill)
            .spacing(4),
            icon("close", Msg::Super(Event::Clear))
        ]
        .spacing(10)
        .align_y(Center);
        let mut actions = row![
            option("复制路径", "copy", Event::Copy(false)),
            option("定位", "folder", Event::Reveal),
            option("压缩", "box", Event::Tool("archive"))
        ]
        .spacing(4)
        .align_y(Center);
        if paths.len() == 1 && dispatch::image_file(first) {
            actions = actions
                .push(option("提取文字", "file", Event::Tool("ocr")))
                .push(option("转格式", "grid", Event::Tool("image")))
                .push(option("识别二维码", "qr", Event::Tool("qr-code")));
        }
        column![
            container(summary)
                .style(style::card)
                .padding(12)
                .width(Fill),
            actions
        ]
        .spacing(10)
    }
}

fn editor_style(theme: &Theme, _: text_editor::Status) -> text_editor::Style {
    let p = style::palette(theme);
    text_editor::Style {
        background: p.field.into(),
        border: style::border(p.border, 8.),
        placeholder: p.muted,
        value: p.fg,
        selection: theme.extended_palette().primary.weak.color,
    }
}
