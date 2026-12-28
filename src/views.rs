use super::*;
use iced::{
    Center, Fill, Length, Right,
    widget::{
        Space, button, column, container, image, mouse_area, row, scrollable, svg, text, text_input,
    },
};
use style::{BOLD, action, glyph, key, line, pill, secondary, selectable, soft};

pub(super) fn shorten(s: &str, units: usize) -> String {
    let mut used = 0;
    let mut result = String::new();
    for c in s.chars() {
        let size = if c.is_ascii() { 1 } else { 2 };
        if used + size > units {
            result.push('…');
            break;
        }
        result.push(if c.is_control() { ' ' } else { c });
        used += size;
    }
    result
}
fn icon_button<'a>(name: &str, msg: Msg) -> Element<'a, Msg> {
    button(glyph(name, 17))
        .style(soft)
        .padding(7)
        .on_press(msg)
        .into()
}
fn space<'a>() -> Element<'a, Msg> {
    Space::new().width(Fill).into()
}
fn hint<'a>(label: &'a str) -> Element<'a, Msg> {
    text(label).size(12).style(secondary).into()
}
impl Launcher {
    pub fn view(&self, id: window::Id) -> Element<'_, Msg> {
        if id != self.window {
            return context_menu::Menu::layer(self.menu_for(id), self.main_view());
        }
        let body = match self.page {
            Page::Home | Page::Shelf(Shelf::Pinned) if self.pin_editor.is_some() => {
                self.pin_editor_view()
            }
            Page::Home | Page::Shelf(_) => column![
                self.search_bar(),
                line(),
                container(if self.searching() {
                    self.list()
                } else if let Page::Shelf(section) = self.page {
                    self.grid(section)
                } else {
                    self.home()
                })
                .padding([3, 12])
                .height(Fill)
                .width(Fill),
                line(),
                self.footer()
            ],
            Page::Tool(id) => {
                let body = match id {
                    "ocr" | "image" => self.pictures.view().map(Msg::Pictures),
                    "calendar" | "focus" => self.productivity.view().map(Msg::Productivity),
                    "archive" => self.archives.view().map(Msg::Archives),
                    "snippets" | "emoji" => self.snippets.view().map(Msg::Snippets),
                    "monitor" => self.monitor.view().map(Msg::Monitor),
                    "memo" | "todo" => self.notes.view(&self.state).map(Msg::Organizer),
                    "clipboard" => self.clips.view(self.history.as_ref()).map(Msg::History),
                    _ => self.tools.view().map(Msg::Toolkit),
                };
                let mut page = column![self.header(id), line()];
                if self.notice.is_some() {
                    page = page.push(self.notice_bar())
                }
                page.push(container(body).width(Fill).height(Fill).padding([12, 15]))
            }
        };
        let launcher = mouse_area(
            container(body.width(Fill).height(Fill))
                .padding(1)
                .style(style::surface)
                .width(Fill)
                .height(Fill)
                .clip(true),
        )
        .on_release(Msg::DropPin(None));
        context_menu::Menu::layer(self.menu_for(id), launcher.into())
    }
    pub(super) fn notice_bar(&self) -> Element<'_, Msg> {
        container(
            row![
                text(shorten(self.notice.as_deref().unwrap_or_default(), 97))
                    .size(12)
                    .color(style::ACCENT),
                space(),
                icon_button("close", Msg::Dismiss)
            ]
            .align_y(Center),
        )
        .padding([0, 12])
        .width(Fill)
        .into()
    }
    fn search_bar(&self) -> Element<'_, Msg> {
        let lead: Element<Msg> = if matches!(self.page, Page::Shelf(_)) {
            icon_button("back", Msg::Back)
        } else {
            mouse_area(
                container(
                    image(Handle::from_bytes(
                        include_bytes!("../assets/rtools.png").as_slice(),
                    ))
                    .width(28)
                    .height(28),
                )
                .center_x(34)
                .center_y(38),
            )
            .on_press(Msg::Drag)
            .into()
        };
        let mut bar = row![
            lead,
            text_input("搜索应用、文件或工具，输入算式直接计算", &self.query)
                .id(SEARCH)
                .on_input(Msg::Query)
                .on_submit_maybe(self.menu.is_none().then_some(Msg::Submit))
                .padding([6, 3])
                .size(20)
                .width(Fill)
                .style(style::search)
        ]
        .align_y(Center)
        .spacing(5);
        if self.searching() {
            bar = bar.push(icon_button("close", Msg::Query(String::new())))
        }
        bar = bar.push(
            button(
                row![glyph("grid", 16), text("主窗口").size(13)]
                    .spacing(6)
                    .align_y(Center),
            )
            .on_press(Msg::Native(desktop::Event::Main))
            .padding([7, 8])
            .style(soft),
        );
        container(bar)
            .center_y(57)
            .padding([0, 13])
            .width(Fill)
            .into()
    }
    fn header(&self, id: &'static str) -> Element<'_, Msg> {
        let item = tool_item(id);
        let pinned = self.state.is_pinned(&item.target);
        let title = mouse_area(
            container(
                row![
                    self.icon(&item, 24),
                    text(shorten(&item.name, 46)).font(BOLD).size(16)
                ]
                .spacing(10)
                .align_y(Center),
            )
            .width(Fill)
            .center_y(48),
        )
        .on_press(Msg::Drag);
        container(
            row![
                icon_button("back", Msg::Back),
                title,
                pill(
                    if pinned {
                        "取消固定"
                    } else {
                        "固定到首页"
                    },
                    Msg::Pin(item)
                ),
                icon_button("close", Msg::Hide)
            ]
            .spacing(8)
            .align_y(Center),
        )
        .center_y(54)
        .width(Fill)
        .padding([0, 12])
        .into()
    }
    pub(super) fn icon(&self, item: &Item, size: u32) -> Element<'static, Msg> {
        let length = Length::Fixed(size as f32);
        if let Some(id) = item.target.strip_prefix("tool:")
            && let Some(tool) = rtools_builtin::get(id)
        {
            svg(svg::Handle::from_memory(tool.icon))
                .width(length)
                .height(length)
                .into()
        } else if let Some(handle) = self.icons.get(&item.target) {
            image(handle.clone()).width(length).height(length).into()
        } else if item.target.starts_with(links::PREFIX) {
            glyph("search", size).into()
        } else if item.target.starts_with("copy:") {
            self.icon(&tool_item("calculator"), size)
        } else {
            glyph(
                if is_plugin(&item.target) {
                    "grid"
                } else {
                    "file"
                },
                size,
            )
            .into()
        }
    }
    fn tile(&self, index: usize, item: &Item, pin: Option<usize>) -> Element<'static, Msg> {
        let name = text(shorten(&item.name, 19))
            .size(12)
            .align_x(Center)
            .width(Fill);
        let content = column![
            self.icon(item, 32),
            container(name).height(34).width(Fill).clip(true)
        ]
        .spacing(5)
        .align_x(Center);
        let tile = container(content).width(Fill).height(72).clip(true);
        if let Some(pin) = pin {
            let selected = self.selected == index;
            let hover = self.pin_hover == Some(pin);
            let moving = self.pin_drag.is_some();
            let source = self.pin_drag.is_some_and(|(start, _)| start == pin);
            let content = container(tile)
                .width(75)
                .height(TILE_HEIGHT)
                .padding([4, 1])
                .style(move |theme: &Theme| {
                    let palette = style::palette(theme);
                    let bg = if source || selected {
                        palette.selected
                    } else if hover {
                        palette.hover
                    } else {
                        iced::Color::TRANSPARENT
                    };
                    let border = if moving && hover {
                        style::border(style::ACCENT, 8.)
                    } else {
                        iced::Border::default().rounded(8.)
                    };
                    container::Style {
                        background: Some(bg.into()),
                        border,
                        ..Default::default()
                    }
                });
            return mouse_area(content)
                .on_press(Msg::GrabPin(pin))
                .on_enter(Msg::HoverPin(pin, true))
                .on_exit(Msg::HoverPin(pin, false))
                .on_release(Msg::DropPin(Some(pin)))
                .interaction(if moving {
                    iced::mouse::Interaction::Grabbing
                } else {
                    iced::mouse::Interaction::Grab
                })
                .into();
        }
        button(tile)
            .width(75)
            .height(TILE_HEIGHT)
            .padding([4, 1])
            .style(selectable(self.selected == index))
            .on_press(Msg::Launch(item.clone()))
            .into()
    }
    fn tiles(
        &self,
        start: usize,
        items: &[Item],
        pin_start: Option<usize>,
    ) -> Element<'static, Msg> {
        let mut rows = column![].spacing(ROW_GAP);
        for (row_index, chunk) in items.chunks(COLUMNS).enumerate() {
            let mut tiles = row![].spacing(7);
            for (col, item) in chunk.iter().enumerate() {
                let i = row_index * COLUMNS + col;
                tiles = tiles.push(pointer::target(
                    context_menu::Target::Entry(start + i),
                    self.tile(start + i, item, pin_start.map(|base| base + i)),
                ));
            }
            rows = rows.push(tiles.height(TILE_HEIGHT));
        }
        rows.into()
    }
    fn home(&self) -> Element<'_, Msg> {
        let mut rows = column![].spacing(3);
        for group in self.library.home(&self.state) {
            let section = group.shelf;
            let count = group.total;
            let pinned = section == Shelf::Pinned;
            let mut header = row![text(section.title()).font(BOLD).size(13)]
                .spacing(9)
                .align_y(Center);
            if pinned {
                if count == 0 {
                    header = header.push(hint("右键选择「固定到首页」，或拖入文件和文件夹"));
                } else if count > MAX_PINS {
                    header = header.push(
                        text(format!("共 {count} 项，显示前 {MAX_PINS} 项"))
                            .size(12)
                            .style(secondary),
                    );
                } else {
                    header = header.push(
                        text(format!("{count} / {MAX_PINS}"))
                            .size(12)
                            .style(secondary),
                    );
                }
            }
            header = header.push(space());
            if pinned && count > 0 {
                header = header.push(self.edit_pins_button());
            } else {
                let more = match section {
                    Shelf::Pinned => "选择应用".to_owned(),
                    Shelf::Tools => format!("全部 {count}"),
                    _ => format!("展开 {count}"),
                };
                header = header.push(
                    button(
                        row![text(more).size(12), glyph("next", 13)]
                            .spacing(3)
                            .align_y(Center),
                    )
                    .on_press(Msg::Browse(if count == 0 { Shelf::Apps } else { section }))
                    .padding([3, 6])
                    .style(soft),
                );
            }
            let mut block = column![container(header).width(Fill).height(27).padding([0, 6])];
            if !group.range.is_empty() {
                block = block.push(self.tiles(
                    group.range.start,
                    &self.items[group.range],
                    pinned.then_some(0),
                ));
            }
            rows = rows.push(block);
        }
        container(rows).width(Fill).center_y(Fill).into()
    }
    fn edit_pins_button(&self) -> Element<'static, Msg> {
        button(
            row![glyph("sort", 15), text("整理").size(13)]
                .spacing(6)
                .align_y(Center),
        )
        .padding([4, 7])
        .style(soft)
        .on_press(Msg::EditPins)
        .into()
    }
    fn grid(&self, section: Shelf) -> Element<'_, Msg> {
        let mut tabs = row![].spacing(5).align_y(Center);
        for s in Shelf::ALL {
            tabs = tabs.push(
                button(text(s.title()).size(13))
                    .on_press(Msg::Browse(s))
                    .padding([6, 9])
                    .style(selectable(s == section)),
            )
        }
        tabs = tabs.push(space());
        if section == Shelf::Pinned && !self.items.is_empty() {
            tabs = tabs.push(self.edit_pins_button());
        }
        if section == Shelf::Plugins {
            tabs = tabs.push(pill("插件中心", Msg::Launch(tool_item("plugins"))))
        }
        let mut grid = column![container(tabs).center_y(42).width(Fill)].spacing(9);
        if self.items.is_empty() {
            let info = match section {
                Shelf::Pinned => "右键点击应用或工具，选择「固定到首页」",
                Shelf::Recent => "打开应用或工具后，最近记录会显示在这里",
                Shelf::Plugins => "前往插件中心管理插件",
                _ if self.apps_loading => "正在查找本地应用…",
                _ => "没有可显示的项目",
            };
            grid = grid.push(container(hint(info)).center(Fill))
        } else {
            grid = grid.push(self.tiles(
                self.offset,
                self.visible_items(),
                (section == Shelf::Pinned).then_some(self.offset),
            ));
        }
        grid.into()
    }
    fn list(&self) -> Element<'_, Msg> {
        if self.items.is_empty() {
            let status = if self.loading_files || self.apps_loading {
                "正在搜索…"
            } else {
                "没有匹配项，试试拼音首字母或 ext:pdf"
            };
            return container(hint(status)).center(Fill).into();
        }
        let mut list = column![].spacing(1);
        for (local, item) in self.visible_items().iter().enumerate() {
            let i = self.offset + local;
            let label = self.library.category(item);
            let path = Path::new(&item.target).is_absolute();
            let mut info = column![text(shorten(&item.name, 54)).size(14)].width(Fill);
            if path {
                info = info.push(text(shorten(&item.target, 77)).size(11).style(secondary))
            }
            let content = row![self.icon(item, 29), info, hint(label)]
                .align_y(Center)
                .spacing(12);
            let mut entry = row![
                button(content)
                    .on_press(Msg::Launch(item.clone()))
                    .style(selectable(i == self.selected))
                    .padding([6, 12])
                    .height(51)
                    .width(Fill)
            ]
            .align_y(Center);
            if path {
                entry = entry.push(icon_button("folder", Msg::Reveal(item.clone())))
            }
            if !item.target.starts_with("copy:") {
                entry = entry.push(
                    button(glyph("pin", 16))
                        .on_press(Msg::Pin(item.clone()))
                        .style(selectable(self.state.is_pinned(&item.target)))
                        .padding(7),
                )
            }
            list = list.push(pointer::target(context_menu::Target::Entry(i), entry))
        }
        // 列表始终从搜索框下方开始，结果变少或翻到末页时首行位置不变。
        list.width(Fill).height(Fill).into()
    }
    fn footer(&self) -> Element<'_, Msg> {
        if self.pin_drag.is_some() {
            return container(hint("拖到另一项上松开即可排序，移出固定区可取消"))
                .center_y(37)
                .padding([0, 15])
                .into();
        }
        if self.notice.is_some() {
            return self.notice_bar();
        }
        let mut bar = row![].align_y(Center).spacing(6);
        if self.items.len() > self.capacity() {
            bar = bar
                .push(icon_button("back", Msg::Turn(-1)))
                .push(
                    text(format!(
                        "{} / {}",
                        self.offset / self.capacity() + 1,
                        self.items.len().div_ceil(self.capacity())
                    ))
                    .size(12)
                    .style(secondary),
                )
                .push(icon_button("next", Msg::Turn(1)))
        }
        if let Some(item) = self.items.get(self.selected) {
            bar = bar
                .push(text(shorten(&item.name, 27)).size(12).style(secondary))
                .push(space());
            if self.page == Page::Shelf(Shelf::Recent) && !self.searching() {
                bar = bar.push(pill("移除记录", Msg::Forget(item.clone())));
            }
            if !item.target.starts_with("copy:") {
                let label = if self.state.is_pinned(&item.target) {
                    "取消固定"
                } else {
                    "固定"
                };
                bar = bar.push(pill(label, Msg::Pin(item.clone()))).push(key(
                    if cfg!(target_os = "macos") {
                        "⌘ P"
                    } else {
                        "Ctrl P"
                    },
                ));
            }
            bar = bar
                .push(hint(if item.target.starts_with("copy:") {
                    "复制"
                } else {
                    "打开"
                }))
                .push(key("Enter"));
        } else {
            bar = bar
                .push(hint("右键查看操作  ·  拖入文件添加"))
                .push(space());
        }
        bar = bar
            .push(hint(if self.page == Page::Home {
                "隐藏"
            } else {
                "返回"
            }))
            .push(key("Esc"));
        container(bar)
            .padding([0, 15])
            .center_y(37)
            .width(Fill)
            .into()
    }
    pub(super) fn settings(&self) -> Element<'_, Msg> {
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
                    text(concat!("RTools  ", env!("CARGO_PKG_VERSION")))
                        .size(13)
                        .font(BOLD),
                    space(),
                    pill(
                        "数据目录",
                        Msg::Launch(Item {
                            name: "数据目录".into(),
                            target: rtools_store::data_dir().to_string_lossy().into_owned()
                        })
                    ),
                    pill("插件中心", Msg::Launch(tool_item("plugins"))),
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
