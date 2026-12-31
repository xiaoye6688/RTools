//! 注册和回滚不依赖消息循环，测试可以模拟其他应用已经占用的全局热键。
use super::{
    Broker, HHOOK, HWND, Hotkeys, KeyChord, LPARAM, MOD_NOREPEAT, WPARAM, modifiers, null_mut,
};

pub(super) trait Registrar {
    fn register(&mut self, id: i32, key: KeyChord) -> bool;
    fn unregister(&mut self, id: i32);
    fn listen(&mut self) -> HHOOK;
    fn unhook(&mut self, hook: HHOOK);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::windows) enum Target {
    Search,
    Panel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Binding {
    id: i32,
    key: KeyChord,
}

impl Binding {
    fn matches(self, id: WPARAM, keys: LPARAM) -> bool {
        // ID 可被后续注册复用，同时核对主键和修饰键，忽略先前排队的通知。
        self.id as usize == id
            && keys as u32 >> 16 == u32::from(self.key.key)
            && (keys as u32 & 0xffff & !MOD_NOREPEAT) == modifiers(self.key)
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::windows) struct Shortcut {
    // 启动时可能只有部分注册成功。保留原配置，以区分未修改的冲突项和新请求。
    requested: Hotkeys,
    search: Option<Binding>,
    panel: Option<Binding>,
    alt: HHOOK,
}

impl Shortcut {
    pub(in crate::windows) fn target(self, id: WPARAM, keys: LPARAM) -> Option<Target> {
        if self.search.is_some_and(|binding| binding.matches(id, keys)) {
            Some(Target::Search)
        } else if self.panel.is_some_and(|binding| binding.matches(id, keys)) {
            Some(Target::Panel)
        } else {
            None
        }
    }

    pub(in crate::windows) fn observes_alt(self) -> bool {
        !self.alt.is_null()
    }

    pub(super) fn has_search(self) -> bool {
        self.search.is_some() || self.observes_alt()
    }

    pub(super) fn complete(self, keys: Hotkeys) -> bool {
        self.search.map(|binding| binding.key) == keys.search
            && self.panel.map(|binding| binding.key) == Some(keys.panel)
            && self.observes_alt() == keys.double_alt
            && self.has_search()
    }

    fn bindings(self) -> impl Iterator<Item = Binding> {
        [self.search, self.panel].into_iter().flatten()
    }

    fn acquire(self, keys: Hotkeys, registrar: &mut impl Registrar) -> Self {
        // 两个旧组合和两个候选组合最多同时占用四个 ID。交换动作时可复用原注册。
        let mut free = (1..=4).filter(|&id| self.bindings().all(|binding| binding.id != id));
        let mut register = |key: KeyChord| {
            if !key.valid() {
                return None;
            }
            if let Some(existing) = self.bindings().find(|binding| binding.key == key) {
                return Some(existing);
            }
            let id = free.next()?;
            registrar.register(id, key).then_some(Binding { id, key })
        };
        let search = keys.search.and_then(&mut register);
        let panel = (keys.search != Some(keys.panel))
            .then_some(keys.panel)
            .and_then(register);
        let alt = if !keys.double_alt {
            null_mut()
        } else if self.observes_alt() {
            self.alt
        } else {
            registrar.listen()
        };
        Self {
            requested: keys,
            search,
            panel,
            alt,
        }
    }

    pub(super) fn install(keys: Hotkeys, registrar: &mut impl Registrar) -> Self {
        // 启动时各入口独立可用。保留原先双击监听失败时回退 Ctrl+Space 的行为。
        let active = Self::default().acquire(keys, registrar);
        if keys.double_alt
            && keys.search.is_none()
            && !active.has_search()
            && keys.panel != KeyChord::SEARCH
        {
            let fallback = active.acquire(
                Hotkeys {
                    search: Some(KeyChord::SEARCH),
                    double_alt: false,
                    ..keys
                },
                registrar,
            );
            return Self {
                requested: keys,
                ..fallback
            };
        }
        active
    }

    pub(super) fn replace(self, keys: Hotkeys, registrar: &mut impl Registrar) -> Option<Self> {
        if keys.search == Some(keys.panel) {
            return None;
        }
        let mut candidate = self.acquire(keys, registrar);
        let same_search =
            self.requested.search == keys.search && self.requested.double_alt == keys.double_alt;
        // 单独修改面板时保留双击监听失败后临时接管的 Ctrl+Space。
        if same_search && !candidate.has_search() && self.search != candidate.panel {
            candidate.search = self.search;
        }
        if candidate.complete(keys) || candidate.changed_keys_work(self) {
            self.release_except(candidate, registrar);
            Some(candidate)
        } else {
            candidate.release_except(self, registrar);
            None
        }
    }

    fn changed_keys_work(self, old: Self) -> bool {
        let before = old.requested;
        let keys = self.requested;
        // 只容许未改动的启动失败项继续缺失，不能让一次改键丢失已有的搜索入口。
        keys != before
            && (keys.panel == before.panel || self.panel.is_some())
            && (keys.search == before.search || self.search.map(|b| b.key) == keys.search)
            && (keys.double_alt == before.double_alt || self.observes_alt() == keys.double_alt)
            && (self.has_search()
                || (!old.has_search()
                    && keys.search == before.search
                    && keys.double_alt == before.double_alt))
    }

    fn release_except(self, keep: Self, registrar: &mut impl Registrar) {
        for binding in self.bindings() {
            if !keep.bindings().any(|active| active == binding) {
                registrar.unregister(binding.id);
            }
        }
        if self.observes_alt() && self.alt != keep.alt {
            registrar.unhook(self.alt);
        }
    }

    pub(in crate::windows) fn release(self, hwnd: HWND) {
        self.release_except(Self::default(), &mut Broker(hwnd));
    }
}

#[cfg(test)]
mod tests;
