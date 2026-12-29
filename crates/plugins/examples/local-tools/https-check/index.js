import { Action, ActionPanel, Detail, getLanguage, http, requestPin, useState } from "@rtools/declarative-ui";

// 单独维护文案。此处只提供两种语言，其他语言可以按插件自己的策略回退。
const labels = getLanguage().startsWith("zh") ? {
    title: "HTTPS 请求示例",
    ready: "尚未发送请求。只有点击下方「访问 example.com」才会连接示例网站。",
    visit: "访问 example.com",
    pin: "申请固定到首页",
    done: n => "请求完成，收到 " + n + " 个字符。重新运行可刷新结果。",
    failed: "请求失败，请检查授权和网络连接。"
} : {
    title: "HTTPS example",
    ready: "Choose Visit example.com to send a request.",
    visit: "Visit example.com",
    pin: "Request a home shortcut",
    done: n => "Received " + n + " characters. Run the plugin again to refresh.",
    failed: "Check the network connection and plugin permissions. "
};

export default function Check() {
    const [message, setMessage] = useState(labels.ready);
    async function visit() {
        // 固定请求目标，避免把搜索词、截图或选中文件传给网站。
        try {
            const response = await http.get("https://example.com/");
            setMessage(labels.done(Array.from(response).length));
        } catch (error) {
            setMessage(labels.failed + String(error.message || error));
        }
    }

    return Detail({
        navigationTitle: labels.title,
        markdown: message,
        actions: ActionPanel({}, [
            Action({ title: labels.visit, onAction: visit }),
            Action({ title: labels.pin, onAction: () => requestPin() })
        ])
    });
}
