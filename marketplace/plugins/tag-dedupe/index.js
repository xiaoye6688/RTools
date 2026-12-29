// 确认复制由 RTools 处理，插件不读取剪贴板。
import { Action, ActionPanel, Detail } from "@rtools/declarative-ui";

export default function Tags({ query }) {
    const tags = query.split(/[\s,，、;；]+/).filter(Boolean);
    if (!tags.length) {
        return Detail({ markdown: "输入几个标签后按回车试试，例如「苹果，香蕉，苹果」。" });
    }

    const unique = [...new Set(tags)];
    const result = unique.join("，");
    if (result.length > 32000) {
        return Detail({ markdown: "结果过长，请分批处理。" });
    }
    return Detail({
        navigationTitle: "保留 " + unique.length + " 项，去掉 " + (tags.length - unique.length) + " 项重复",
        markdown: result,
        actions: ActionPanel({}, [
            Action.CopyToClipboard({ title: "准备复制", content: result })
        ])
    });
}
