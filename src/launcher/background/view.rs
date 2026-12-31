use super::{Event, Launcher, Msg};
use crate::style::{self, BOLD, glyph, line, pill, scroll, secondary};
use iced::widget::{Space, button, column, container, image, row, slider, stack, text};
use iced::{Center, ContentFit, Element, Fill, Right, Theme};
use rtools_i18n::tr;
use rtools_store::Surface;

fn title(target: Surface) -> &'static str {
    tr(match target {
        Surface::Search => "快捷搜索",
        Surface::Main => "主窗口",
        Surface::Panel => "超级面板",
        Surface::Tool => "内置工具",
    })
}

fn adjustment<'a>(
    label: &'static str,
    min: u8,
    value: u8,
    change: impl Fn(u8) -> Event + 'a,
) -> Element<'a, Msg> {
    row![
        text(tr(label)).size(14).width(180),
        slider(min..=100, value, move |n| Msg::Background(change(n))).width(Fill),
        text(format!("{value}%")).size(14).width(56).align_x(Right)
    ]
    .spacing(15)
    .align_y(Center)
    .padding([9, 0])
    .into()
}

impl Launcher {
    pub(in crate::launcher) fn with_background<'a>(
        &self,
        target: Surface,
        body: impl Into<Element<'a, Msg>>,
    ) -> Element<'a, Msg> {
        let body = body.into();
        let photo = self
            .background_ui
            .slots
            .get(&target)
            .and_then(|slot| slot.photo.as_ref());
        let opacity = self.state.settings.backgrounds[target].image_opacity;
        // 保持内容在 Stack 中的位置，图片加载完成或透明度经过零时不丢焦点。
        let wallpaper: Element<'a, Msg> = if let Some(photo) = photo.filter(|_| opacity > 0) {
            let radius = if target == Surface::Main {
                0.
            } else {
                rtools_desktop::LAUNCHER_RADIUS
            };
            image(photo.image.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Cover)
                .border_radius(radius)
                .opacity(f32::from(opacity) / 100.)
                .into()
        } else {
            Space::new().width(Fill).height(Fill).into()
        };
        // Stack 的首层没有独立的裁剪区。Cover 超出预览框时必须按视口裁剪。
        stack![Space::new().width(Fill).height(Fill), wallpaper, body]
            .width(Fill)
            .height(Fill)
            .clip(true)
            .into()
    }

    pub(in crate::launcher) fn background_settings(&self, target: Surface) -> Element<'_, Msg> {
        let prefs = &self.state.settings.backgrounds[target];
        let slot = self.background_ui.slots.get(&target);
        let busy = slot.is_some_and(|s| s.loading);
        let mut tabs = row![].spacing(5);
        for surface in Surface::ALL {
            tabs = tabs.push(
                button(text(title(surface)).size(13))
                    .on_press(Msg::Background(Event::Edit(surface)))
                    .padding([7, 12])
                    .style(style::selectable(surface == target)),
            );
        }
        let heading = row![
            button(
                row![glyph("back", 16), text(tr("返回")).size(13)]
                    .spacing(5)
                    .align_y(Center)
            )
            .on_press(Msg::Background(Event::Done))
            .style(style::soft),
            text(tr("背景与透明度")).font(BOLD).size(17),
            Space::new().width(Fill),
            pill(tr("恢复默认"), Msg::Background(Event::Reset(target))),
        ]
        .align_y(Center)
        .spacing(10);
        let mut controls = row![
            button(
                text(if busy {
                    tr("载入中…")
                } else {
                    tr("选择背景图")
                })
                .size(13)
            )
            .on_press_maybe((!busy).then_some(Msg::Background(Event::Choose(target))))
            .style(style::primary)
            .padding([7, 12]),
            text(tr("也可拖入 PNG 或 JPEG 图片"))
                .size(12)
                .style(secondary),
            Space::new().width(Fill)
        ]
        .spacing(12)
        .align_y(Center);
        if prefs.image.is_some() {
            controls = controls.push(pill(tr("移除图片"), Msg::Background(Event::Remove(target))));
        }

        let mut form = column![
            heading,
            line(),
            tabs,
            self.background_preview(target),
            controls,
        ]
        .spacing(12);
        if let Some(error) = slot.and_then(|s| s.error.as_deref()) {
            form = form.push(text(error).size(13).style(text::danger));
        }
        if slot.is_some_and(|s| s.photo.is_some()) && !busy {
            form = form
                .push(adjustment(
                    "图片不透明度",
                    0,
                    prefs.image_opacity,
                    move |n| Event::Image(target, n),
                ))
                .push(adjustment("背景模糊", 0, prefs.blur, move |n| {
                    Event::Blur(target, n)
                }));
        }
        form = form
            .push(line())
            .push(adjustment(
                "窗口不透明度",
                30,
                prefs.window_opacity,
                move |n| Event::Window(target, n),
            ))
            .push(
                text(tr("窗口不透明度也会影响文字和控件。设置自动保存。"))
                    .size(12)
                    .style(secondary),
            );
        scroll::list(container(form).padding(16).width(Fill).style(style::popup))
    }

    fn background_preview(&self, target: Surface) -> Element<'static, Msg> {
        let label = row![
            style::accent_icon("picture", 22),
            text(title(target)).size(18).font(BOLD),
            text(tr("预览")).size(13).style(secondary)
        ]
        .spacing(10)
        .align_y(Center);
        let sample = container(label).center(Fill);
        container(self.with_background(target, sample))
            .height(128)
            .width(Fill)
            .clip(true)
            .style(|theme: &Theme| {
                let p = style::palette(theme);
                container::Style::default()
                    .background(p.bg)
                    .border(style::border(p.border, 10.))
            })
            .into()
    }
}
