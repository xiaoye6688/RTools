// uTools 文本模板示例，只使用列表、通知和复制建议。
window.exports = {
    transform: {
        mode: "list",
        args: {
            placeholder: "输入要转换的文本",
            enter(action, show) {
                show([{ title: "编辑搜索词或在命令后输入文本", value: "" }]);
            },
            search(action, word, show) {
                const row = (description, value) => ({ title: value, description, value });
                show(word ? [
                    row("转大写", word.toUpperCase()),
                    row("转小写", word.toLowerCase()),
                    row("合并空白", word.trim().replace(/\s+/gu, " "))
                ] : []);
            },
            select(action, item) {
                if (item.value) utools.copyText(item.value);
            }
        }
    },
    length: {
        mode: "none",
        args: {
            enter({ payload }) {
                utools.showNotification("字符数 " + Array.from(payload).length);
            }
        }
    }
};
