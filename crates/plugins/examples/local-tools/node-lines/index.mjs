import { readFileSync } from "node:fs";

// 文件描述符 0 是 RTools 传入的标准输入。仅处理用户填写的文本。
const { query, language = "zh-CN" } = JSON.parse(readFileSync(0, "utf8"));
const lines = query.split(/[,，\r\n]+/).map(line => line.trim()).filter(Boolean);
const unique = [...new Set(lines)];
const empty = language.startsWith("zh") ? "请输入一段文字。" : "Enter some text.";
process.stdout.write(unique.join("\n") || empty);
