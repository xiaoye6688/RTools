//! Opt-in rendering checks. Capture only this process's Iced surface, never the desktop.
//! Require a separate, empty profile with hotkeys disabled.
use super::*;
use std::fs;

#[derive(Debug, Clone)]
pub enum Step {
    Inspect,
    Focused(bool),
    Capture,
    Frame(window::Screenshot),
    Reopen,
    InspectReopened,
    Finish(bool),
}
pub struct Run {
    pub dir: PathBuf,
    frame: usize,
    focus: Vec<bool>,
}
const PAGES: &[&str] = &[
    "home",
    "query",
    "pinned",
    "edit-pins",
    "settings",
    "calculator",
    "memo",
    "todo",
    "json-format",
    "clipboard",
    "plugins",
    "qr-code",
    "snippets",
    "emoji",
    "archive",
    "calendar",
    "focus",
    "ocr",
    "image",
    "dark",
];
impl Run {
    pub fn from_env() -> Option<Self> {
        if !std::env::args().any(|a| a == "--smoke-test")
            || std::env::var("ZTOOLS_NO_HOTKEYS").as_deref() != Ok("1")
        {
            return None;
        }
        let dir = PathBuf::from(std::env::var_os("ZTOOLS_RUST_DATA_DIR")?);
        if !dir.is_absolute() || dir.join("state.json").exists() {
            return None;
        }
        fs::create_dir_all(&dir).ok()?;
        Some(Self {
            dir,
            frame: 0,
            focus: vec![],
        })
    }
}
pub fn prepare(state: &mut State) {
    *state = State::default();
    state.settings.file_search = false;
    state.settings.theme = "light".into();
    state.pins = [
        "calculator",
        "memo",
        "todo",
        "screenshot",
        "qr-code",
        "timestamp",
        "json-format",
        "file-compare",
        "color-picker",
    ]
    .map(tool_item)
    .into();
    state.recent = ztools_catalog::system_apps()
        .into_iter()
        .take(9)
        .map(|app| Item {
            name: app.name,
            target: app.target,
        })
        .collect();
}
impl Launcher {
    pub fn test_step(&mut self, step: Step) -> Task<Msg> {
        let Some(run) = &mut self.smoke else {
            return Task::none();
        };
        let Some(id) = self.window else {
            return iced::exit();
        };
        match step {
            Step::Inspect => {
                operation::is_focused(SEARCH).map(|yes| Msg::Smoke(Step::Focused(yes)))
            }
            Step::Focused(yes) => {
                run.focus.extend([self.focused, yes]);
                after(60, Msg::Smoke(Step::Capture))
            }
            Step::Capture => window::screenshot(id).map(|frame| Msg::Smoke(Step::Frame(frame))),
            Step::Frame(frame) => {
                let filename = run.dir.join(format!("{}.png", PAGES[run.frame]));
                image::save_buffer(
                    filename,
                    &frame.rgba,
                    frame.size.width,
                    frame.size.height,
                    image::ColorType::Rgba8,
                )
                .expect("write Iced frame");
                run.frame += 1;
                let next = PAGES.get(run.frame).copied();
                let action = match next {
                    Some("query") => self.update(Msg::Query("jsq".into())),
                    Some("pinned") => {
                        assert!(
                            self.items
                                .iter()
                                .any(|item| item.target == "tool:calculator")
                        );
                        self.navigate(Page::Shelf(Shelf::Pinned))
                    }
                    Some("edit-pins") => {
                        let original = self.state.pins.clone();
                        let _ = self.update(Msg::GrabPin(0));
                        let _ = self.update(Msg::HoverPin(1, true));
                        let _ = self.update(Msg::DropPin(Some(1)));
                        assert_eq!(self.state.pins[1], original[0]);
                        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
                        let _ = self.update(Msg::Shift(1, -1));
                        assert_eq!(self.state.pins, original);
                        assert_eq!(ztools_store::load().pins, original);
                        let _ = self.update(Msg::GrabPin(0));
                        let _ = self.update(Msg::HoverPin(0, false));
                        let _ = self.update(Msg::DropPin(Some(0)));
                        assert_eq!(self.page, Page::Shelf(Shelf::Pinned));
                        self.update(Msg::EditPins)
                    }
                    Some("dark") => {
                        self.state.settings.theme = "dark".into();
                        self.navigate(Page::Home)
                    }
                    Some(tool) => self.open_tool(tool, None),
                    None => {
                        // Exercise the same message handlers as the OS events,
                        // without generating global keystrokes or focus theft.
                        let _ = self.update(Msg::Query("jsq".into()));
                        let _ = self.update(Msg::Key(
                            Key::Named(Named::Escape),
                            keyboard::Modifiers::default(),
                        ));
                        assert!(!self.visible && self.query.is_empty());
                        return after(180, Msg::Smoke(Step::Reopen));
                    }
                };
                Task::batch([action, after(360, Msg::Smoke(Step::Capture))])
            }
            Step::Reopen => {
                Task::batch([self.show(), after(420, Msg::Smoke(Step::InspectReopened))])
            }
            Step::InspectReopened => {
                operation::is_focused(SEARCH).map(|yes| Msg::Smoke(Step::Finish(yes)))
            }
            Step::Finish(yes) => {
                run.focus.extend([self.focused, yes]);
                let report = format!(
                    "frames={} window_input_focus={:?} icons={}",
                    run.frame,
                    run.focus,
                    self.icons.len()
                );
                let dir = run.dir.clone();
                self.smoke = None;
                let _ = self.update(Msg::Focus(false));
                assert!(!self.visible);
                fs::write(
                    dir.join("smoke.txt"),
                    format!("{report} handler_checks=pin-reorder,reload,escape,blur"),
                )
                .expect("write diagnostics");
                iced::exit()
            }
        }
    }
}
