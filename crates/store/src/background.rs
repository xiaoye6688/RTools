//! 按界面保存背景。只记录用户选择的本机文件位置，不复制图片到配置或备份。
use serde::{Deserialize, Serialize};
use std::{
    ops::{Index, IndexMut},
    path::PathBuf,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Surface {
    #[default]
    Search,
    Main,
    Panel,
    Tool,
}

impl Surface {
    pub const ALL: [Self; 4] = [Self::Search, Self::Main, Self::Panel, Self::Tool];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    pub image: Option<PathBuf>,
    pub image_opacity: u8,
    pub blur: u8,
    pub window_opacity: u8,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            image: None,
            image_opacity: 18,
            blur: 0,
            window_opacity: 100,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Backgrounds {
    search: Background,
    main: Background,
    panel: Background,
    tool: Background,
}

impl Index<Surface> for Backgrounds {
    type Output = Background;

    fn index(&self, surface: Surface) -> &Background {
        match surface {
            Surface::Search => &self.search,
            Surface::Main => &self.main,
            Surface::Panel => &self.panel,
            Surface::Tool => &self.tool,
        }
    }
}

impl IndexMut<Surface> for Backgrounds {
    fn index_mut(&mut self, surface: Surface) -> &mut Background {
        match surface {
            Surface::Search => &mut self.search,
            Surface::Main => &mut self.main,
            Surface::Panel => &mut self.panel,
            Surface::Tool => &mut self.tool,
        }
    }
}

impl Backgrounds {
    pub(super) fn normalize(&mut self) {
        for target in Surface::ALL {
            let prefs = &mut self[target];
            prefs.window_opacity = prefs.window_opacity.clamp(30, 100);
            prefs.image_opacity = prefs.image_opacity.min(100);
            prefs.blur = prefs.blur.min(100);
            if prefs.image.as_ref().is_some_and(|p| !p.is_absolute()) {
                prefs.image = None;
            }
        }
    }
}
