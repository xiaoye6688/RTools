// 每次运行都在新的 Boa 上下文中重放。宿主只接收文本视图和数据快照，
// 不向 preload 暴露剪贴板、窗口、文件、网络或 Node.js 系统接口。
import { createStorage } from "rtools-utools-db";

const MAX_ROWS = 160;
const storage = createStorage(ui);
const ready = [];
const handlers = [];
const random = [];
let initialized = false;
let pendingSave = false;
let pendingCopy = false;
let proposed = null;
let notice = "";
let title = "";
let text = "";
let items = [];
let select = null;
let search = null;

// 在执行 preload 的顶层代码前，由受信任的启动模块调用。
export function initializeUtools(initial, replayRandom) {
    if (initialized) return;
    initialized = true;
    storage.load(initial);
    const next = Math.random;
    Math.random = () => {
        if (random.length >= 256) throw new Error(ui.randomLimit);
        const value = replayRandom[random.length] ?? String(next());
        random.push(value);
        return Number(value);
    };
}

// 无浏览器事件循环。仅在本次快照生成前执行有限的零延时回调，不保留后台任务。
const timers = new Set();
const tasks = [];
globalThis.setTimeout = (fn, delay = 0, ...args) => {
    if (typeof fn !== "function") throw new Error(ui.missingCallback);
    if (Number(delay) !== 0 || tasks.length >= 128) throw new Error(ui.systemDenied);
    const id = tasks.length + 1;
    timers.add(id);
    tasks.push(Promise.resolve().then(() => {
        if (timers.delete(id)) return fn(...args);
    }));
    return id;
};
globalThis.clearTimeout = id => { timers.delete(id); };
let completed = 0;
async function finishTimers() {
    while (completed < tasks.length) await tasks[completed++];
}

globalThis.TextEncoder = class {
    get encoding() { return "utf-8"; }
    encode(value = "") { return __encodeUtf8(value); }
};
globalThis.TextDecoder = class {
    constructor(label = "utf-8", options = {}) {
        if (!/^utf-?8$/i.test(label)) throw new Error(ui.utf8Only);
        this.fatal = options.fatal === true;
    }
    get encoding() { return "utf-8"; }
    decode(value = new Uint8Array(), options = {}) {
        if (options.stream) throw new Error(ui.systemDenied);
        const bytes = ArrayBuffer.isView(value)
            ? new Uint8Array(value.buffer, value.byteOffset, value.byteLength)
            : new Uint8Array(value);
        return __decodeUtf8(bytes, this.fatal);
    }
};

const noop = () => {};
// 精简 Boa 未附带 Intl 数据。仅补齐常用语言的安全整数分组，其余保留引擎行为。
if (typeof Intl === "undefined" && (12345).toLocaleString() === "12345") {
    const fallback = Number.prototype.toLocaleString;
    Number.prototype.toLocaleString = function toLocaleString() {
        const [locale = __rtoolsLanguage, options] = arguments;
        const value = Number.prototype.valueOf.call(this);
        if (options === undefined && typeof locale === "string" && Number.isSafeInteger(value)) {
            const lang = locale.toLowerCase().split("-")[0];
            const group = { zh: ",", en: ",", ja: ",", ko: ",", fr: "\u202f", de: ".", es: "." };
            if (Object.hasOwn(group, lang) && !(lang === "es" && Math.abs(value) < 10000)) {
                const digits = Object.is(value, -0) ? "-0" : String(value);
                return digits.replace(/\B(?=(\d{3})+(?!\d))/g, group[lang]);
            }
        }
        return fallback.apply(this, arguments);
    };
}
globalThis.window = globalThis;
globalThis.exports = {};
globalThis.console = { debug: noop, log: noop, info: noop, warn: noop, error: noop };
globalThis.utools = {
    db: storage.db,
    dbStorage: storage.dbStorage,
    isMacOS: () => ui.os === "macos",
    isMacOs: () => ui.os === "macos",
    isWindows: () => ui.os === "windows",
    isLinux: () => ui.os === "linux",
    isDev: () => false,
    // RTools 扩展，跟随本次运行使用的界面语言。
    getLanguage: () => __rtoolsLanguage,
    onPluginReady(callback) {
        if (typeof callback !== "function") throw new Error(ui.missingCallback);
        ready.push(callback);
    },
    onPluginEnter(callback) {
        if (typeof callback !== "function") throw new Error(ui.missingCallback);
        handlers.push(callback);
    },
    setSubInput(callback, placeholder) {
        if (typeof callback !== "function") throw new Error(ui.missingCallback);
        search = inputField(placeholder, "", value => invoke(callback, window, { text: value }));
        return true;
    },
    setSubInputValue(value) {
        if (!search) return false;
        search.value = String(value);
        return true;
    },
    removeSubInput() {
        const visible = !!search;
        search = null;
        return visible;
    },
    showNotification(message) {
        notice = String(message);
    },
    copyText(value) {
        proposed = String(value);
        return true;
    },
    // 一些文本插件生成结果后请求关闭窗口。这里保留结果供用户确认。
    hideMainWindow: () => false,
    outPlugin: () => false
};

// 优先匹配最长的完整命令，避免“翻译”截走“翻译 英文”的参数。
function matchCommand(features, query) {
    const input = query.trim();
    let match = null;
    for (const feature of features) {
        for (const name of feature.cmds) {
            const command = name.trim();
            if (!command || (match && command.length < match.command.length)) continue;
            if (input.slice(0, command.length).toLowerCase() !== command.toLowerCase()) continue;
            // 同名入口优先保留旧版文本命令，避免被新增的规则标签截走。
            const alias = feature.rules.some(r => r.alias && r.label === name);
            if (match && command.length === match.command.length && (!match.alias || alias)) continue;
            const tail = input.slice(command.length);
            if (!tail || /^\s/.test(tail)) match = { feature, command, alias, word: tail.trimStart() };
        }
    }
    return match;
}

function setList(list) {
    if (!Array.isArray(list)) throw new Error(ui.invalidList);
    items = list.slice(0, MAX_ROWS);
}

function inputField(label, value, change) {
    return {
        label: label || ui.search,
        value,
        update(next) {
            this.value = next;
            return change(next);
        }
    };
}

async function invoke(fn, receiver, ...args) {
    if (typeof fn !== "function") throw new Error(ui.missingHandler);
    try {
        const result = await fn.call(receiver, ...args);
        if (Array.isArray(result)) setList(result);
        if (typeof result === "string") text = result;
    } catch (error) {
        throw new Error(ui.unsupported.replace(/\{0?\}/, () => String(error?.message ?? error)));
    }
}

// 只在限时工作进程内、用户运行插件之后解释第三方规则。
function accepts(rule, input) {
    if (!input || input.length < rule.min || input.length > rule.max) return false;
    const test = literal => {
        const end = literal.lastIndexOf("/");
        return new RegExp(literal.slice(1, end), literal.slice(end + 1)).test(input);
    };
    try {
        return (!rule.pattern || test(rule.pattern)) && (!rule.exclude || !test(rule.exclude));
    } catch {
        return false;
    }
}

async function enter(feature, word, command = feature.cmds[0], type = "text") {
    title = feature.cmds[0] || feature.code;
    items = [];
    select = null;
    const action = { code: feature.code, type, payload: word || command, from: "main" };
    for (const callback of handlers) await invoke(callback, window, action);
    const templates = window.exports;
    if (!templates || !Object.prototype.hasOwnProperty.call(templates, feature.code)) {
        if (handlers.length) return;
        throw new Error(ui.missingFeature);
    }
    const { mode, args } = templates[feature.code] ?? {};
    if (mode !== "list" && mode !== "none") {
        throw new Error(ui.invalidTemplate);
    }
    if (mode === "none") {
        await invoke(args?.enter, args, action);
        return;
    }
    if (!args?.enter && !args?.search) throw new Error(ui.missingListHandler);
    if (args.select) select = item => invoke(args.select, args, action, item, setList);
    // 有些插件在 enter 时立即回填算式，须先创建输入框。
    if (args.search) {
        search = inputField(args.placeholder, word,
            value => invoke(args.search, args, action, value, setList));
    }
    const field = search;
    if (args.enter) await invoke(args.enter, args, action, setList);
    if (args.search && field === search && (field.value || !args.enter)) await field.update(field.value);
}

async function start(features, query) {
    if (!features.length) throw new Error(ui.noCommands);
    const match = matchCommand(features, query);
    if (match) {
        const { feature, word, command } = match;
        const aliases = feature.rules.filter(r => r.alias && r.label === command);
        if (!aliases.length) return enter(feature, word, command);
        const rule = aliases.find(r => accepts(r, word));
        if (!rule) throw new Error(ui.noMatch);
        return enter(feature, word, command, rule.kind);
    }
    const eligible = [];
    for (const feature of features) {
        const rule = feature.rules.find(r => accepts(r, query));
        if (rule || !feature.rules.some(r => r.alias)) eligible.push({ feature, rule });
    }
    if (!eligible.length) throw new Error(ui.noMatch);
    const matched = eligible.filter(choice => choice.rule);
    const options = matched.length ? matched : eligible;
    const launch = ({feature, rule}) => enter(feature, query, rule?.label, rule?.kind);
    if (options.length === 1) return launch(options[0]);
    title = ui.chooseFeature;
    items = options.map(({feature, rule}) => ({
        title: rule?.label || feature.cmds[0], description: feature.explain, feature, rule
    }));
    select = launch;
}

function clip(value, limit) {
    const content = String(value ?? "");
    if (content.length <= limit) return content;
    return content.slice(0, limit).replace(/[\uD800-\uDBFF]$/, "") + "…";
}

function saveData() {
    notice = ui.saved;
}

function project() {
    const callbacks = [];
    const rows = [];
    function add(label, description, callback, value = null) {
        const action = callback ? rows.length : null;
        callbacks.push(callback);
        rows.push({
            title: clip(label, 256), subtitle: clip(description, 512), action,
            editable: value !== null, value: value ?? ""
        });
    }
    const reserve = Number(pendingCopy) + Number(pendingSave) + Number(!!search);
    for (const item of items.slice(0, MAX_ROWS - reserve)) {
        const label = item?.title ?? (typeof item === "string" ? item : ui.untitled);
        const choose = select;
        add(label, item?.description, choose && (() => choose(item)));
    }
    if (pendingCopy) {
        const value = proposed;
        add(ui.copy, value, () => { proposed = value; });
    }
    if (pendingSave) add(ui.save, ui.saveHint, saveData);
    if (search) add(search.label, "", value => search.update(value), search.value);
    return { rows, callbacks };
}

export async function renderUtools(features, query, history, allowed, initial, replayRandom) {
    if (!initialized) initializeUtools(initial, replayRandom);
    for (const callback of ready.slice()) await callback();
    await start(features, query);
    await finishTimers();
    pendingSave = storage.dirty;
    pendingCopy = allowed && proposed !== null;
    let frame = project();
    let commit = false;
    for (const [index, input] of history) {
        const callback = frame.callbacks[index];
        if (!callback || frame.rows[index].editable !== (input !== null)) {
            throw new Error(ui.actionChanged);
        }
        // 保存只提交当前数据，不丢掉待复制的结果，也不代用户确认复制。
        if (callback !== saveData) {
            pendingCopy = false;
            proposed = null;
            notice = "";
            text = "";
        }
        storage.reset();
        await callback(input);
        await finishTimers();
        commit = callback === saveData || storage.dirty;
        if (commit) pendingSave = false;
        frame = project();
    }
    const copy = history.length && allowed && !pendingCopy ? proposed : null;
    // 插件可能在提出复制建议时就通知“已复制”，实际仍须由用户确认。
    if (copy !== null || pendingCopy) notice = ui.copyReady;
    if (proposed !== null && !allowed) notice = ui.copyDenied;
    if (!text && copy === null && !frame.rows.length) {
        text = notice || ui.noResult;
        notice = "";
    }
    return {
        title: clip(title, 256), rows: frame.rows, text: clip(text, 48000),
        notice: clip(notice, 1500), copy, random,
        storage: commit ? storage.snapshot() : null
    };
}
