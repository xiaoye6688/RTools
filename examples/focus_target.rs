//! Empty sibling window for manual outside-click tests, without touching another app.
#![cfg_attr(windows, windows_subsystem = "windows")]
fn view(_: &()) -> iced::Element<'_, ()> {
    iced::widget::container(iced::widget::text("ZTools Rust   /   Focus test"))
        .center(iced::Fill)
        .into()
}
fn main() -> iced::Result {
    iced::application(|| (), |_: &mut (), _: ()| (), view)
        .title("ZTools QA")
        .window_size((360., 210.))
        .position(iced::window::Position::Specific(iced::Point::new(30., 60.)))
        .run()
}
