//! 超级面板设置。手势和常用工具立即生效，网络配置需要单独保存。
mod models;
use super::{
    Event, Language, Launcher, Msg, Service,
    preferences::{Change, Draft},
    tool_item, translation,
};
use crate::style::{self, BOLD, card, glyph, line, scroll, secondary};
use iced::{
    Center, Element, Fill,
    widget::{Column, Space, button, column, container, pick_list, row, text, text_input, toggler},
};
use rtools_i18n::tr;

fn change(value: Change) -> Msg {
    Msg::Super(Event::Configure(value))
}
fn space() -> Space {
    Space::new().width(Fill)
}

pub(super) fn picker(theme: &iced::Theme, status: pick_list::Status) -> pick_list::Style {
    let p = style::palette(theme);
    pick_list::Style {
        text_color: p.fg,
        placeholder_color: p.subtle,
        handle_color: p.subtle,
        border: style::border(p.border, 7.),
        background: if matches!(status, pick_list::Status::Active) {
            p.bg
        } else {
            p.hover
        }
        .into(),
    }
}

fn field_style(theme: &iced::Theme, status: text_input::Status) -> text_input::Style {
    let p = style::palette(theme);
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: p.bg.into(),
        border: style::border(if focused { p.accent } else { p.border }, 7.),
        placeholder: p.muted,
        value: p.fg,
        ..text_input::default(theme, status)
    }
}

fn provider_hint(s: Service) -> &'static str {
    match s {
        Service::Google => tr(
            "无密钥时可打开 Google 网页，短句也可点 MyMemory 在线翻译。填写 Cloud Translation Basic 密钥后直接显示 Google 译文。",
        ),
        Service::Memory => tr(
            "免密钥短文本翻译，每次最多 500 字节。选文会出现在 MyMemory 请求网址中，请勿提交隐私内容。",
        ),
        Service::Libre => {
            tr("填写完整的 LibreTranslate 地址，例如 http://127.0.0.1:5000/translate。")
        }
        Service::Custom => tr(
            "向完整地址 POST JSON，发送 text、source、target，读取 translatedText、translation 或 text。密钥按 Bearer 发送。",
        ),
        Service::Chat => {
            tr("支持 Chat Completions 接口。可填中转站基础地址或完整的 /chat/completions 地址。")
        }
        Service::Responses => {
            tr("使用 OpenAI Responses 协议。可填基础地址或完整的 /responses 地址。")
        }
        Service::Claude => tr(
            "使用 Anthropic Messages 协议，密钥通过 x-api-key 发送。可填基础地址或完整的 /messages 地址。",
        ),
        Service::Gemini => tr(
            "使用 Gemini 原生 generateContent 接口。填写服务地址和模型 ID，密钥通过 x-goog-api-key 发送。",
        ),
        Service::Ollama => {
            tr("连接本机的 OpenAI 兼容服务。模型 ID 使用已下载的名称，默认本地服务可留空密钥。")
        }
    }
}

impl Launcher {
    pub(in crate::launcher) fn panel_settings(&self) -> Element<'_, Msg> {
        let settings = &self.state.settings.super_panel;
        let mut modes = row![].spacing(4);
        for (id, name) in [
            ("off", tr("关闭鼠标")),
            ("middle", tr("单击中键")),
            ("middle-hold", tr("长按中键")),
            ("hold", tr("长按右键")),
        ] {
            modes = modes.push(
                button(text(name).size(13))
                    .padding([7, 10])
                    .style(style::selectable(settings.gesture == id))
                    .on_press(change(Change::Gesture(id))),
            );
        }
        let access = if cfg!(target_os = "macos") {
            tr("读取选区需在“隐私与安全性”允许辅助功能。长按约 450 毫秒，原应用菜单可能同时出现。")
        } else {
            tr("长按约 450 毫秒打开。移动或滚动会取消，原应用菜单可能同时出现。")
        };
        let gestures = column![
            row![
                text(tr("唤起方式")).font(BOLD).size(15),
                self.panel_binding(),
                space(),
                style::pill(tr("打开面板"), Msg::QuickTool("super-panel"))
            ]
            .align_y(Center)
            .spacing(9),
            modes,
            text(access).size(12).style(secondary)
        ]
        .spacing(5);
        let body = column![
            gestures,
            self.media_plugins(),
            container(self.panel.draft.controls())
                .padding(16)
                .style(card)
                .width(Fill),
            self.favorites(),
        ]
        .spacing(17)
        .padding([1, 4]);
        scroll::list(body)
    }

    fn media_plugins(&self) -> Element<'_, Msg> {
        let s = &self.state.settings.super_panel;
        let toggle = |label, enabled, set: fn(bool) -> Change| {
            toggler(enabled)
                .label(label)
                .text_size(13)
                .spacing(7)
                .on_toggle(move |v| change(set(v)))
        };
        column![
            text(tr("可选媒体插件")).font(BOLD).size(15),
            row![
                toggle(tr("音视频转换 · FFmpeg"), s.ffmpeg, Change::Ffmpeg),
                toggle(tr("视频解析 · yt-dlp"), s.yt_dlp, Change::YtDlp)
            ]
            .spacing(20),
            text(tr(
                "使用本机安装的工具。选中文件或公开链接后唤起面板，点击解析时才会访问链接。"
            ))
            .size(12)
            .style(secondary),
        ]
        .spacing(7)
        .into()
    }

    fn favorites(&self) -> Element<'_, Msg> {
        let selected = &self.state.settings.super_panel.tools;
        let mut content = column![
            row![
                text(tr("常用工具")).size(15).font(BOLD),
                text(tr("按选择顺序排列，最多 5 个"))
                    .size(12)
                    .style(secondary)
            ]
            .align_y(Center)
            .spacing(10)
        ]
        .spacing(7);
        for ids in [
            [
                "screenshot",
                "ocr",
                "color-picker",
                "clipboard",
                "calculator",
            ],
            ["qr-code", "json-format", "file-compare", "image", "archive"],
        ] {
            let mut strip = row![].spacing(5);
            for id in ids {
                let item = tool_item(id);
                let index = selected.iter().position(|s| s == id);
                let mut choice = row![self.icon(&item, 19), text(item.name).size(12).width(Fill)]
                    .spacing(5)
                    .align_y(Center);
                if let Some(n) = index {
                    choice = choice.push(text((n + 1).to_string()).size(12).style(style::accent));
                }
                strip = strip.push(
                    button(choice)
                        .width(Fill)
                        .padding([8, 6])
                        .style(style::selectable(index.is_some()))
                        .on_press(change(Change::Favorite(id))),
                );
            }
            content = content.push(strip);
        }
        content.into()
    }
}

impl Draft {
    fn secret_field(&self) -> Element<'_, Msg> {
        let known = translation::has_key(&self.config);
        let hint = if self.forget {
            tr("保存后将移除密钥")
        } else if known {
            tr("已保存 · 留空保留，输入新密钥可替换")
        } else {
            tr("保存在系统凭据中，不写入配置文件")
        };
        let mut secret = row![
            text(tr("API 密钥")).size(13).width(88),
            text_input(hint, &self.secret)
                .secure(true)
                .style(field_style)
                .size(13)
                .padding(8)
                .on_input(|v| change(Change::Secret(v)))
        ]
        .align_y(Center)
        .spacing(8);
        if known {
            secret = secret.push(style::pill(
                if self.forget {
                    tr("撤销移除")
                } else {
                    tr("移除密钥")
                },
                change(Change::Forget(!self.forget)),
            ));
        }
        secret.into()
    }

    fn controls(&self) -> Column<'_, Msg> {
        let service = self.service();
        let protocol = service.format().is_some();
        let translations = pick_list(Service::ALL, Some(service), |s| change(Change::Provider(s)))
            .text_size(13)
            .width(188)
            .style(picker)
            .padding(8);
        let targets = pick_list(
            Language::ALL,
            Some(Language::from_code(&self.config.target)),
            |s| change(Change::Language(s)),
        )
        .text_size(13)
        .width(144)
        .style(picker)
        .padding(8);
        let settings = row![
            glyph("translate", 19),
            text(tr("选词翻译")).size(15).font(BOLD),
            space(),
            translations,
            targets
        ]
        .align_y(Center)
        .spacing(9);
        let mut body = column![
            settings,
            text(provider_hint(service)).size(12).style(secondary)
        ]
        .spacing(11);
        if protocol || matches!(service, Service::Libre | Service::Custom) {
            body = body.push(field(
                tr("接口地址"),
                "https://…",
                self.endpoint(),
                Change::Endpoint,
            ));
        }
        if service != Service::Memory {
            body = body.push(self.secret_field());
        }
        if protocol {
            let profile = self.config.ai.get(service.id());
            body = body.push(self.model_field(profile.map_or("", |x| x.model.as_str())));
            body = body.push(field(
                tr("附加提示"),
                tr("选填，例如保留代码、品牌名和 Markdown 格式"),
                profile.map_or("", |x| &x.instruction),
                Change::Prompt,
            ));
        }
        let ready = !self.testing && !self.saving && !self.models.loading();
        let web = service == Service::Google && !self.has_key();
        let auto = toggler(self.config.automatic)
            .label(tr("自动翻译"))
            .size(18)
            .text_size(14)
            .on_toggle_maybe((!web).then_some(|v| change(Change::Auto(v))));
        let info = if web {
            tr("自动翻译需要密钥，免密钥可选 MyMemory。")
        } else {
            tr("主动唤起面板时，将选中文字发给所选服务。请勿选中敏感内容。")
        };
        let test = button(
            text(if self.testing {
                tr("测试中…")
            } else {
                tr("测试翻译")
            })
            .size(13),
        )
        .padding([8, 12])
        .style(style::soft)
        .on_press_maybe((ready && !web).then_some(change(Change::Test)));
        let save = button(
            text(if self.saving {
                tr("保存中…")
            } else {
                tr("保存配置")
            })
            .size(13),
        )
        .padding([8, 15])
        .style(style::primary)
        .on_press_maybe(ready.then_some(change(Change::Save)));
        body = body.push(line()).push(
            row![auto, text(info).width(Fill).size(12).style(secondary)]
                .spacing(12)
                .align_y(Center),
        );
        let status = match &self.report {
            None => text(if self.models.loading() {
                tr("正在获取模型列表，不发送翻译内容。")
            } else if self.testing {
                tr("正在翻译示例问候语…")
            } else if !self.models.items.is_empty() {
                tr("列表中的模型可能不支持翻译，建议先测试。")
            } else {
                tr("测试只发送示例问候语，保存后生效。")
            })
            .style(secondary),
            Some(Err(e)) => text(e).style(text::danger),
            Some(Ok(s)) => text(s),
        };
        body.push(
            row![status.size(12).width(Fill), test, save]
                .align_y(Center)
                .spacing(6),
        )
    }
}

fn field<'a>(
    label: &'static str,
    hint: &'static str,
    value: &'a str,
    on_change: fn(String) -> Change,
) -> Element<'a, Msg> {
    row![
        text(label).size(13).width(88),
        text_input(hint, value)
            .style(field_style)
            .size(13)
            .padding(8)
            .on_input(move |v| change(on_change(v)))
    ]
    .align_y(Center)
    .spacing(8)
    .into()
}
