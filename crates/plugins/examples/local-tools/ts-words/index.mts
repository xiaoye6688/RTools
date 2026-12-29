import { readFileSync } from "node:fs";

// 本机 Node.js 擦除类型标注。示例无需 npm 依赖或项目配置。
type Input = { query: string; language?: string };
const { query, language = "zh-CN" }: Input = JSON.parse(readFileSync(0, "utf8"));
const counts = new Map<string, number>();
for (const word of query.toLowerCase().match(/[a-z]+/g) || []) {
    counts.set(word, (counts.get(word) || 0) + 1);
}
const rows = [...counts].sort((a, b) => b[1] - a[1]).slice(0, 10);
const empty = language.startsWith("zh") ? "请输入英文单词。" : "Enter English words.";
process.stdout.write(rows.map(([word, count]) => word + " × " + count).join("\n") || empty);
