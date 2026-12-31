//! 用固定的本地输入验证工具之间的数据传递，不读取桌面、剪贴板、真实网络或凭据。
use super::{Launcher, Msg, Page, Step, after};
use crate::toolkit::Msg as Tool;
use iced::{Task, window};
use std::time::Duration;

pub(super) const CONVERSIONS: &[&str] = &[
    "json-format",
    "json-escape",
    "json-unescape",
    "json-model",
    "timestamp",
    "time-ms",
    "time-reverse",
    "color-picker",
    "color-contrast",
    "file-compare",
    "number-money",
    "screenshot",
    "qr-read",
    "qr-back",
    "qr-wifi",
    "codec-encode",
    "codec-decode",
];

impl Launcher {
    pub(super) fn smoke_conversion(&mut self, page: &str) -> Task<Msg> {
        let action = match page {
            "json-format" => self.fill_example(
                "json-format",
                0,
                r#"{"name":"RTools","version":1,"tools":["时间戳","取色"]}"#,
            ),
            "json-escape" => self.update(Msg::Toolkit(Tool::Mode(3))),
            "json-unescape" => self.update(Msg::Toolkit(Tool::Reverse)),
            "json-model" => self.fill_example(
                "json-format",
                7,
                r#"{"name":"RTools","tools":["时间戳","取色"]}"#,
            ),
            "timestamp" => self.fill_example("timestamp", 0, "1704067200123"),
            "time-ms" => self.update(Msg::Toolkit(Tool::Mode(2))),
            "time-reverse" => self.update(Msg::Toolkit(Tool::Reverse)),
            "color-picker" => self.fill_example("color-picker", 0, "#0D716B"),
            "color-contrast" => self.update(Msg::Toolkit(Tool::Mode(6))),
            "file-compare" => {
                let open = self.fill_example("file-compare", 0, "计算器\n二维码工具\n时间戳");
                let swap = self.update(Msg::Toolkit(Tool::Swap));
                let edit = self.update(Msg::Toolkit(Tool::Example("计算器\n二维码生成\n时间戳")));
                Task::batch([open, swap, edit])
            }
            "number-money" => self.fill_example("calculator", 2, "12345.67"),
            "screenshot" => {
                let open = self.open_tool("screenshot", None);
                let png = rtools_tools::qr_png("RTools · 本地识别").expect("生成样例二维码");
                Task::batch([open, self.update(Msg::Captured(Ok(png)))])
            }
            "qr-read" => {
                assert!(self.tools.screenshot_bytes().is_some());
                let scan = self.update(Msg::Toolkit(Tool::ScreenshotTo("qr-code")));
                return Task::batch([scan, after(120, Msg::Smoke(Step::WaitQr(60)))]);
            }
            "qr-back" => {
                let task = self.update(Msg::Back);
                assert!(
                    self.page == Page::Tool("screenshot")
                        && self.tools.screenshot_bytes().is_some()
                );
                task
            }
            "qr-wifi" => self.tools.smoke_wifi().map(Msg::Toolkit),
            "codec-encode" => self.fill_example("crypto-tool", 4, "RTools · 你好，世界！"),
            "codec-decode" => self.update(Msg::Toolkit(Tool::Reverse)),
            _ => unreachable!(),
        };
        Task::batch([action, self.capture_drawn()])
    }

    pub(super) fn wait_qr(&self, remaining: u8) -> Task<Msg> {
        if let Some(result) = self.tools.recognized_qr() {
            assert_eq!(result, "RTools · 本地识别");
            return self.capture_drawn();
        }
        assert!(remaining > 0, "未能识别合成的二维码");
        after(120, Msg::Smoke(Step::WaitQr(remaining - 1)))
    }

    pub(in crate::launcher) fn capture_drawn(&self) -> Task<Msg> {
        if self.offscreen {
            return Task::done(Msg::Smoke(Step::Capture));
        }
        // 在编辑器绘制后直接捕获该帧，避免中间布局使上一帧的文本缓冲区失效。
        let id = self.window;
        Task::future(async { tokio::time::sleep(Duration::from_millis(500)).await })
            .then(move |_| window::screenshot(id))
            .map(|frame| Msg::Smoke(Step::Frame(frame)))
    }

    pub(super) fn smoke_ocr(&mut self) -> Task<Msg> {
        // 从截图回调开始走真实识别流程，不读取桌面或剪贴板。
        let image = include_bytes!("../../../crates/ocr/tests/data/focus-timer.png");
        Task::batch([
            self.update(Msg::Captured(Ok(image.to_vec()))),
            after(100, Msg::Smoke(Step::WaitOcr)),
        ])
    }

    pub(super) fn smoke_image_reuse(&mut self) -> Task<Msg> {
        let switch = self.update(Msg::Pictures(crate::pictures::Msg::Switch));
        assert_eq!(self.page, Page::Tool("image"));
        // 覆盖本机默认保存路径，不导出文件。
        let sample = self.update(Msg::Pictures(crate::pictures::Msg::Output(
            "示例图片.png".into(),
        )));
        Task::batch([switch, sample])
    }

    fn fill_example(&mut self, id: &'static str, mode: usize, text: &'static str) -> Task<Msg> {
        let open = self.open_tool(id, None);
        let selection = self.update(Msg::Toolkit(Tool::Mode(mode)));
        let input = self.update(Msg::Toolkit(Tool::Example(text)));
        Task::batch([open, selection, input])
    }
}
