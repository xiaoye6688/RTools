use super::{Command, Editor, Event, Msg, input::Surface, selection};
use crate::style::{self, glyph};
use iced::{
    Center, Color, ContentFit, Element, Fill, Point, Rectangle, Size, Theme,
    widget::{
        Space, button, column, container, image, opaque, pin, responsive, row, stack, text, tooltip,
    },
};
use rtools_i18n::tr;

const OUTLINE: Color = iced::color!(0x38bdf8);
const DIM: Color = Color::from_rgba(0.02, 0.04, 0.08, 0.49);

impl Editor {
    pub(in crate::launcher) fn view(&self) -> Element<'_, Msg> {
        responsive(move |size| self.layers(size)).into()
    }

    fn layers(&self, size: Size) -> Element<'_, Msg> {
        let desktop = image(self.frame.clone())
            .width(Fill)
            .height(Fill)
            .content_fit(ContentFit::Fill)
            .filter_method(image::FilterMethod::Nearest);
        let bounds = Rectangle::new(Point::ORIGIN, size);
        let mut layers = stack![desktop, mask(bounds, self.selection.rect)];
        if !self.busy {
            // 保持输入层在控件树中的位置不变，拖动中增减选框控件不会丢失按下状态。
            layers = layers.push(Element::new(Surface(&self.selection)));
        }
        let monitor = self.monitor_bounds(size);
        if let Some(r) = self.selection.rect {
            if let Some(px) = self.pixels() {
                let tag = dark_label(format!("{} × {}", px.width, px.height));
                let y = if r.y >= monitor.y + 32. {
                    r.y - 31.
                } else {
                    r.y + 9.
                };
                let x =
                    r.x.clamp(monitor.x, (monitor.x + monitor.width - 116.).max(monitor.x));
                let y = y.clamp(monitor.y, (monitor.y + monitor.height - 28.).max(monitor.y));
                layers = layers.push(pin(tag).position(Point::new(x, y)));
            }
            if !self.selection.dragging() {
                let wide =
                    matches!(rtools_i18n::language(), "zh-CN" | "zh-TW") && monitor.width >= 565.;
                let width: f32 = if wide { 534. } else { 398. };
                let width = width.min((monitor.width - 20.).max(1.));
                let height = if self.error.is_some() { 77. } else { 48. };
                let pos = selection::toolbar(r, monitor, Size::new(width, height));
                layers = layers.push(pin(opaque(self.tools(wide, width))).position(pos));
            }
        } else if !self.selection.dragging() {
            let prompt = row![
                text(tr("拖动框选    Esc 取消")).size(14),
                button(text(tr("全屏截图")).size(13))
                    .on_press(Msg::Screen(Event::Full(size)))
                    .style(style::primary)
                    .padding([7, 12]),
                close(),
            ]
            .spacing(14)
            .align_y(Center);
            let bar = container(prompt).padding([6, 10]).style(style::popup);
            layers = layers.push(pin(opaque(bar)).position(Point::new(
                monitor.x + (monitor.width * 0.5 - 155.).max(0.),
                monitor.y + 24.,
            )));
        }
        layers.into()
    }

    fn tools(&self, wide: bool, width: f32) -> Element<'_, Msg> {
        let controls: Element<'_, Msg> = if self.busy {
            container(text(tr("处理中…")).size(14))
                .center_x(Fill)
                .center_y(34)
                .into()
        } else {
            let copy = row![
                text(tr("复制")).size(14).font(style::BOLD),
                text("Enter").size(11)
            ]
            .spacing(8)
            .align_y(Center);
            row![
                tool("text-scan", "提取文字", Command::Ocr, wide),
                tool("qr", "识别二维码", Command::Qr, wide),
                tool("picture", "转换图片", Command::Convert, wide),
                Space::new().width(Fill),
                tool("save", "保存", Command::Save, wide),
                button(copy)
                    .padding([8, 12])
                    .style(style::primary)
                    .on_press(Msg::Screen(Event::Run(Command::Copy))),
                close(),
            ]
            .align_y(Center)
            .spacing(4)
            .into()
        };
        let mut content = column![controls].spacing(5);
        if let Some(error) = &self.error {
            content = content.push(text(error).size(13).style(text::danger));
        }
        container(content)
            .width(width)
            .padding(7)
            .style(style::popup)
            .into()
    }
}

fn tool(icon: &str, name: &'static str, cmd: Command, wide: bool) -> Element<'static, Msg> {
    let mut label = row![glyph(icon, 17)].align_y(Center).spacing(6);
    if wide {
        label = label.push(text(tr(name)).size(13));
    }
    let control = button(label)
        .padding([8, 9])
        .style(style::soft)
        .on_press(Msg::Screen(Event::Run(cmd)));
    if wide {
        control.into()
    } else {
        tooltip(control, text(tr(name)).size(12), tooltip::Position::Top)
            .style(style::popup)
            .into()
    }
}

fn close() -> Element<'static, Msg> {
    button(glyph("close", 17))
        .padding(8)
        .style(style::soft)
        .on_press(Msg::Screen(Event::Cancel))
        .into()
}

fn dark_label(label: String) -> Element<'static, Msg> {
    container(text(label).size(12).color(Color::WHITE))
        .padding([4, 8])
        .style(|_: &Theme| {
            container::Style::default()
                .background(iced::color!(0x172236))
                .border(iced::Border::default().rounded(5))
        })
        .into()
}

fn mask(bounds: Rectangle, selected: Option<Rectangle>) -> Element<'static, Msg> {
    let mut layer = stack![Space::new().width(Fill).height(Fill)];
    let r = selected.unwrap_or_default();
    for (x, y, w, h) in [
        (0., 0., bounds.width, r.y),
        (0., r.y, r.x, r.height),
        (r.x + r.width, r.y, bounds.width - r.x - r.width, r.height),
        (
            0.,
            r.y + r.height,
            bounds.width,
            bounds.height - r.y - r.height,
        ),
    ] {
        if w > 0. && h > 0. {
            let panel = container(Space::new())
                .width(w)
                .height(h)
                .style(|_| container::Style::default().background(DIM));
            layer = layer.push(pin(panel).position(Point::new(x, y)));
        }
    }
    if selected.is_some() {
        let frame = container(Space::new())
            .width(r.width)
            .height(r.height)
            .style(|_| {
                container::Style::default().border(iced::Border::default().width(2).color(OUTLINE))
            });
        layer = layer.push(pin(frame).position(r.position()));
        if r.width > 20. && r.height > 20. {
            for (u, v) in [
                (0., 0.),
                (0.5, 0.),
                (1., 0.),
                (1., 0.5),
                (1., 1.),
                (0.5, 1.),
                (0., 1.),
                (0., 0.5),
            ] {
                let pos = Point::new(r.x + u * r.width - 4., r.y + v * r.height - 4.);
                let grip = container(Space::new()).width(8).height(8).style(|_| {
                    container::Style::default()
                        .background(Color::WHITE)
                        .border(iced::Border::default().width(1.5).color(OUTLINE).rounded(2))
                });
                layer = layer.push(pin(grip).position(pos));
            }
        }
    }
    layer.into()
}
