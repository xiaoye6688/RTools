import { List, Detail } from "@ztools/declarative-ui";

export default function TextStats({ query }) {
    if (!query) return Detail({ markdown: "输入或粘贴一段文字后按回车。" });

    // 按 Unicode 码点计数。组合字符可能占多个码点。
    const row = (title, n) => List.Item({ title, subtitle: String(n) });
    return List({ navigationTitle: "字数统计" }, [
        row("全部字符", Array.from(query).length),
        row("非空白字符", Array.from(query.replace(/\s/g, "")).length),
        row("汉字", (query.match(/\p{Script=Han}/gu) || []).length),
        row("英文单词", (query.match(/[a-zA-Z]+(?:['’-][a-zA-Z]+)*/g) || []).length)
    ]);
}
