//! 链接和文本子节点可能由上层文档提供选区。只沿当前焦点的父链查找，
//! 并在取文字前证明选区与该子节点相关，避免拿到同一窗口中的旧选区。
use super::{Request, belongs_to_window};
use ::windows::Win32::UI::Accessibility::{
    IUIAutomation2, IUIAutomationElement, IUIAutomationTextChildPattern, IUIAutomationTextPattern,
    IUIAutomationTextRange, TextPatternRangeEndpoint_End as END,
    TextPatternRangeEndpoint_Start as START, UIA_CONTROLTYPE_ID, UIA_CustomControlTypeId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_GroupControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_PaneControlTypeId, UIA_TextChildPatternId,
    UIA_TextControlTypeId, UIA_TextPatternId,
};

const MAX_DEPTH: usize = 16;

fn is_editor(kind: UIA_CONTROLTYPE_ID) -> bool {
    [UIA_EditControlTypeId, UIA_DocumentControlTypeId].contains(&kind)
}

fn can_ascend(kind: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_TextControlTypeId,
        UIA_HyperlinkControlTypeId,
        UIA_GroupControlTypeId,
        UIA_PaneControlTypeId,
        UIA_CustomControlTypeId,
    ]
    .contains(&kind)
}

pub(super) fn text_candidate(kind: UIA_CONTROLTYPE_ID) -> bool {
    can_ascend(kind) || is_editor(kind)
}

pub(super) struct Scope<'a> {
    automation: &'a IUIAutomation2,
    focused: &'a IUIAutomationElement,
    owner: IUIAutomationElement,
    anchor: Option<IUIAutomationTextRange>,
    pub(super) pattern: IUIAutomationTextPattern,
}

impl<'a> Scope<'a> {
    pub(super) fn nearest(
        automation: &'a IUIAutomation2,
        focused: &'a IUIAutomationElement,
        kind: Option<UIA_CONTROLTYPE_ID>,
        request: &Request,
    ) -> Option<Self> {
        if !can_ascend(kind?) {
            return None;
        }
        // SAFETY: RawViewWalker 仅在原 COM 工作线程上使用。每个节点都由接口强引用持有。
        unsafe {
            let walker = automation.RawViewWalker().ok()?;
            let mut node = focused.clone();
            for _ in 0..MAX_DEPTH {
                request.check().ok()?;
                node = walker.GetParentElement(&node).ok()?;
                let kind = node.CurrentControlType().ok()?;
                if !text_candidate(kind) || node.CurrentIsPassword().ok()?.as_bool() {
                    return None;
                }
                if let Ok(pattern) =
                    node.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                {
                    if !belongs_to_window(automation, &node, request) {
                        return None;
                    }
                    let anchor = child_range(automation, focused, &node, &pattern);
                    return Some(Self {
                        automation,
                        focused,
                        owner: node,
                        anchor,
                        pattern,
                    });
                }
                // 即使编辑器未实现 TextPattern，也不能穿过它去读取外层文档。
                if is_editor(kind) {
                    return None;
                }
            }
        }
        None
    }

    pub(super) fn includes(&self, range: &IUIAutomationTextRange, request: &Request) -> bool {
        self.check_range(range, request).unwrap_or(false)
    }

    fn check_range(&self, range: &IUIAutomationTextRange, request: &Request) -> Option<bool> {
        request.check().ok()?;
        // SAFETY: 只比较同一提供器的选区边界。验证所属控件时不请求其名称或值。
        unsafe {
            let overlap = self.anchor.as_ref().and_then(|child| {
                let start_to_end = range.CompareEndpoints(START, child, END).ok()?;
                let end_to_start = range.CompareEndpoints(END, child, START).ok()?;
                Some(overlaps(start_to_end, end_to_start))
            });
            if overlap == Some(false) {
                return Some(false);
            }
            // 部分提供器没有 RangeFromChild。此时只接受由焦点自身或其后代包围的选区。
            let walker = self.automation.RawViewWalker().ok()?;
            let mut node = range.GetEnclosingElement().ok()?;
            for _ in 0..=MAX_DEPTH {
                request.check().ok()?;
                if node.CurrentIsPassword().ok()?.as_bool() {
                    return None;
                }
                if self
                    .automation
                    .CompareElements(&node, self.focused)
                    .ok()?
                    .as_bool()
                {
                    return Some(true);
                }
                if self
                    .automation
                    .CompareElements(&node, &self.owner)
                    .ok()?
                    .as_bool()
                {
                    return overlap;
                }
                if !can_ascend(node.CurrentControlType().ok()?) {
                    return None;
                }
                node = walker.GetParentElement(&node).ok()?;
            }
        }
        None
    }
}

fn overlaps(start_to_end: i32, end_to_start: i32) -> bool {
    start_to_end < 0 && end_to_start > 0
}

fn child_range(
    automation: &IUIAutomation2,
    focused: &IUIAutomationElement,
    owner: &IUIAutomationElement,
    pattern: &IUIAutomationTextPattern,
) -> Option<IUIAutomationTextRange> {
    // SAFETY: TextChild 和 TextPattern 都属于本次读取。只有同一容器的范围才可比较。
    unsafe {
        if let Ok(child) =
            focused.GetCurrentPatternAs::<IUIAutomationTextChildPattern>(UIA_TextChildPatternId)
            && let Ok(container) = child.TextContainer()
            && automation
                .CompareElements(owner, &container)
                .is_ok_and(|ok| ok.as_bool())
            && let Ok(range) = child.TextRange()
        {
            return Some(range);
        }
        pattern.RangeFromChild(focused).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::UI::Accessibility::{
        UIA_ButtonControlTypeId, UIA_ListItemControlTypeId, UIA_ToolBarControlTypeId,
        UIA_WindowControlTypeId,
    };

    #[test]
    fn virtual_text_children_can_reach_but_not_cross_an_editor() {
        for child in [
            UIA_HyperlinkControlTypeId,
            UIA_TextControlTypeId,
            UIA_PaneControlTypeId,
            UIA_GroupControlTypeId,
        ] {
            assert!(can_ascend(child));
        }
        for boundary in [UIA_EditControlTypeId, UIA_DocumentControlTypeId] {
            assert!(text_candidate(boundary));
            assert!(!can_ascend(boundary));
        }
        for kind in [
            UIA_ToolBarControlTypeId,
            UIA_WindowControlTypeId,
            UIA_ListItemControlTypeId,
            UIA_ButtonControlTypeId,
        ] {
            assert!(!text_candidate(kind));
        }
    }

    #[test]
    fn adjacent_or_disjoint_selections_do_not_belong_to_the_focused_child() {
        assert!(overlaps(-2, 3));
        assert!(!overlaps(-1, 0));
        assert!(!overlaps(0, 1));
        assert!(!overlaps(1, 2));
        assert!(!overlaps(-2, -1));
    }
}
