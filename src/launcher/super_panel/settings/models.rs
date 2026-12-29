//! 获取列表与手动输入共用模型 ID。仅点击选项或按回车才替换已有值。
use super::super::preferences::models::{Action, PAGE, Picker, SEARCH};
use super::{Change, Draft, Msg, change, field_style};
use crate::style::{self, glyph, secondary};
use iced::{
    Center, Element, Fill, Theme,
    widget::{Space, button, column, container, row, text, text_input},
};
use rtools_i18n::{tr, trf};

fn message(action: Action) -> Msg {
    change(Change::Models(action))
}

impl Draft {
    pub(super) fn model_field<'a>(&'a self, model: &'a str) -> Element<'a, Msg> {
        let picker = &self.models;
        let ready = !self.saving && !self.testing;
        let mut fields = row![
            text(tr("模型 ID")).size(13).width(88),
            text_input(tr("手动填写或从列表选择"), model)
                .style(field_style)
                .on_input(|id| change(Change::Model(id)))
                .size(13)
                .padding(8)
        ]
        .spacing(8)
        .align_y(Center);
        if !picker.items.is_empty() && !picker.loading() {
            let label = if picker.open {
                tr("收起列表").to_string()
            } else {
                trf!("选择模型 · {}", picker.items.len())
            };
            fields = fields.push(
                button(text(label).size(13))
                    .style(style::selectable(picker.open))
                    .padding([8, 10])
                    .on_press_maybe(ready.then_some(message(Action::Toggle))),
            );
        }
        let (label, action) = if picker.loading() {
            (tr("取消获取"), Action::Cancel)
        } else if picker.items.is_empty() {
            (tr("获取模型"), Action::Fetch)
        } else {
            (tr("刷新列表"), Action::Fetch)
        };
        fields = fields.push(
            button(text(label).size(13))
                .style(style::selectable(true))
                .padding([8, 12])
                .on_press_maybe(ready.then_some(message(action))),
        );
        let mut body = column![fields].spacing(6);
        if let Some(e) = &picker.error {
            body = body.push(row![
                Space::new().width(96),
                text(e).width(Fill).size(12).color(style::ACCENT)
            ]);
        }
        if picker.open {
            let current = model.trim();
            let current = if self.service() == super::Service::Gemini {
                current.strip_prefix("models/").unwrap_or(current)
            } else {
                current
            };
            body = body.push(row![Space::new().width(96), picker.list(current)]);
        }
        body.into()
    }
}

impl Picker {
    fn list<'a>(&'a self, model: &str) -> Element<'a, Msg> {
        let filtered = self.matches();
        let count = filtered.len();
        let pages = count.div_ceil(PAGE);
        let first = self.page * PAGE;
        let search = text_input(tr("搜索模型名称"), &self.query)
            .id(SEARCH)
            .on_input(|q| message(Action::Filter(q)))
            .on_submit_maybe(
                filtered
                    .get(first)
                    .map(|id| message(Action::Pick((*id).to_owned()))),
            )
            .padding([5, 1])
            .size(13)
            .style(style::search);
        let mut head = row![
            glyph("search", 15),
            search,
            style::clear_search(&self.query, message(Action::Filter(String::new()))),
            text(trf!("{} 个模型", count)).size(12).style(secondary),
        ]
        .align_y(Center)
        .spacing(7);
        if pages > 1 {
            let arrow = |name, page: Option<usize>| {
                button(glyph(name, 14))
                    .padding(4)
                    .style(style::soft)
                    .on_press_maybe(page.map(|p| message(Action::Page(p))))
            };
            head = head
                .push(arrow("back", self.page.checked_sub(1)))
                .push(
                    text(format!("{} / {pages}", self.page + 1))
                        .size(12)
                        .style(secondary),
                )
                .push(arrow(
                    "forward",
                    (self.page + 1 < pages).then_some(self.page + 1),
                ));
        }
        let mut list = column![container(head).padding([0, 7]), style::line(),].spacing(3);
        if count == 0 {
            list = list.push(
                container(
                    text(tr("没有匹配的模型，可更换关键词或手动填写 ID"))
                        .size(12)
                        .style(secondary),
                )
                .padding(7),
            );
        }
        for id in filtered.into_iter().skip(first).take(PAGE) {
            let selected = id == model;
            let mut content = row![
                text(id)
                    .size(13)
                    .width(Fill)
                    .wrapping(text::Wrapping::WordOrGlyph)
            ]
            .align_y(Center);
            if selected {
                content = content.push(text(tr("当前")).size(12).color(style::ACCENT));
            }
            list = list.push(
                button(content)
                    .padding([6, 8])
                    .style(style::selectable(selected))
                    .on_press(message(Action::Pick(id.into())))
                    .width(Fill),
            );
        }
        container(list)
            .padding(6)
            .width(Fill)
            .style(|theme: &Theme| {
                let p = style::palette(theme);
                container::Style {
                    background: Some(p.bg.into()),
                    border: style::border(p.border, 8.),
                    ..Default::default()
                }
            })
            .into()
    }
}
