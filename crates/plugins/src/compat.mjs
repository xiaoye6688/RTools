// Compatibility ABI evaluated by Boa in a short-lived worker.
const noop = () => {};
const unsupported = async () => { throw new Error(ui.unsupported); };
const text = value => {
    if (typeof value === "string" || typeof value === "number") return String(value);
    if (value && typeof value === "object") return text(value.text ?? value.title ?? value.label);
    return "";
};
const flatten = values => [values].flat(12).filter(Boolean);
const join = values => values.map(text).filter(Boolean).join(" · ");
const widget = type => (props, children) => ({
    type, props: props || {}, children: flatten(children ?? props?.children ?? [])
});
function parts(parent, keys) {
    for (const key of keys.split(" ")) {
        const [section, name] = [key.split("."), key.split(".").pop()];
        let element = parent;
        for (const part of section.slice(0, -1)) element = element[part];
        element[name] = widget(key);
    }
    return parent;
}
export const Action = parts(widget("Action"), "CopyToClipboard Paste OpenInBrowser SubmitForm");
Action.Style = { Regular: "regular", Destructive: "destructive" };
export const ActionPanel = parts(widget("ActionPanel"), "Submenu Section");
export const Detail = parts(widget("Detail"),
    "Metadata Metadata.Label Metadata.Separator Metadata.TagList Metadata.TagList.Item");
export const List = parts(widget("List"), "Section Item EmptyView Dropdown Dropdown.Item");
List.Item.Detail = Detail;
export const Form = parts(widget("Form"),
    "TextField TextArea PasswordField Checkbox Dropdown Dropdown.Item Description Separator");
const names = new Proxy({}, { get: (_, key) => String(key) });
export const Icon = names;
export const Color = names;
export const Toast = { Style: names };
export const Fragment = widget("Fragment");
export function createElement(type, props, ...children) {
    if (typeof type !== "function") return null;
    return type({ ...props, children }, children);
}
export default { createElement, Fragment };

export const getLanguage = () => __rtoolsLanguage;
export const getLocale = getLanguage;
export const useLocale = getLocale;
export function createTranslator(messages, options = {}) {
    return (key, values = {}) => {
        const template = messages[getLocale()]?.[key] ?? messages[options.defaultLocale]?.[key] ?? key;
        if (typeof template !== "string") return template;
        return template.replace(/\{([a-zA-Z0-9_]+)\}/g, (match, name) => String(values[name] ?? match));
    };
}
let notice = "", copy = null, canCopy = false;
let pinRequested = false;
export function requestPin() { pinRequested = true; }
const send = typeof __rtoolsRequest === "function" ? __rtoolsRequest : () => {
    throw new Error(ui.networkDenied);
};
export const http = {
    async get(url) { return send(url); },
    async post(url, json) { return send(url, JSON.stringify(json)); }
};
export const getHostTransport = () => null;
export const getDeclarativeBridge = () => null;
let pendingPrompt = null, approvedPrompt = null;
export async function confirmAlert(options = {}) {
    const message = join([options.title, options.message]);
    const key = JSON.stringify([message, text(options.primaryAction)]);
    if (approvedPrompt === key) {
        approvedPrompt = null;
        return true;
    }
    pendingPrompt = { message, key, label: text(options.primaryAction) };
    return false;
}
export async function showToast(style, title, message) {
    notice = typeof style === "object" ? join([style.title, style.message]) : join([title, message]);
    return { hide: noop, show: noop };
}
export async function showHUD(message) { notice = text(message); }
export const Clipboard = {
    async copy(value) {
        if (!canCopy) throw new Error(ui.copyDenied);
        copy = text(value);
    },
    read: unsupported, readText: unsupported, paste: unsupported
};
// Only the caller can publish a new storage snapshot. Keys never become paths.
const storage = new Map();
let wroteStorage = false;
export const LocalStorage = {
    async getItem(key) { return storage.get(key); },
    async setItem(key, value) { storage.set(key, value); wroteStorage = true; },
    async removeItem(key) { storage.delete(key); wroteStorage = true; },
    async updateItem(key, update) {
        const value = update(storage.get(key));
        await this.setItem(key, value);
        return value;
    },
    async compareAndSet(key, expected, value) {
        if (JSON.stringify(storage.get(key)) !== JSON.stringify(expected)) return false;
        await this.setItem(key, value);
        return true;
    }
};
globalThis.console = { debug: noop, log: noop, warn: noop, error: noop, info: noop };
globalThis.window = globalThis;
globalThis.clearTimeout = globalThis.clearInterval = noop;
globalThis.setInterval = () => 0;
globalThis.setTimeout = callback => { Promise.resolve().then(callback); return 0; };
globalThis.TextEncoder = class {
    encode(value = "") { return __encodeUtf8(value); }
};
globalThis.TextDecoder = class {
    constructor(label = "utf-8", options = {}) {
        if (!/^utf-?8$/i.test(label)) throw new Error(ui.utf8Only);
        this.fatal = options.fatal === true;
    }
    decode(value = new Uint8Array()) {
        return __decodeUtf8(value instanceof Uint8Array ? value : new Uint8Array(value), this.fatal);
    }
};
// Keep generated identifiers consistent when replaying earlier interactions.
// The host retains these bytes only inside the bounded in-memory session.
let random = [], randomCursor = 0;
function randomBytes(size) {
    const previous = random[randomCursor];
    if (previous !== undefined) {
        const bytes = Uint8Array.from(atob(previous), c => c.charCodeAt(0));
        if (bytes.length !== size) throw new Error(ui.stateChanged);
        randomCursor++;
        return bytes;
    }
    const bytes = __randomBytes(size);
    let binary = "";
    for (const byte of bytes) binary += String.fromCharCode(byte);
    random[randomCursor++] = btoa(binary);
    return bytes;
}
globalThis.crypto = {
    getRandomValues(array) {
        if (!(array instanceof Uint8Array)) throw new Error(ui.bytesOnly);
        array.set(randomBytes(array.length));
        return array;
    },
    randomUUID() {
        const bytes = randomBytes(16);
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        const hex = Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
        return [hex.slice(0,8), hex.slice(8,12), hex.slice(12,16), hex.slice(16,20), hex.slice(20)].join("-");
    }
};
globalThis.Intl = {
    DateTimeFormat: function (_locale, { timeZone = __timeZone } = {}) {
        __zoneOffset(timeZone, 0);
        return {
            resolvedOptions: () => ({ timeZone }),
            formatToParts(date) {
                const ms = Number(date);
                const d = new Date(ms + 1000 * __zoneOffset(timeZone, ms));
                const parts = {
                    year: d.getUTCFullYear(), month: d.getUTCMonth() + 1, day: d.getUTCDate(),
                    hour: d.getUTCHours(), minute: d.getUTCMinutes(), second: d.getUTCSeconds()
                };
                return Object.entries(parts).map(([type, value]) => ({
                    type, value: String(value).padStart(type === "year" ? 4 : 2, "0")
                }));
            }
        };
    }
};
// Without Boa's full optional ICU feature these two methods throw. The
// bundled memo/todo plugins only request numeric Chinese date/time fields.
Date.prototype.toLocaleDateString = function (_locale, options) {
    const pad = value => String(value).padStart(2, "0");
    const year = options && !options.year ? "" : this.getFullYear() + "/";
    return year + pad(this.getMonth() + 1) + "/" + pad(this.getDate());
};
Date.prototype.toLocaleTimeString = function () {
    return [this.getHours(), this.getMinutes(), this.getSeconds()]
        .map(value => String(value).padStart(2, "0")).join(":");
};

// Each navigation layer has its own hook cursor and effect lifetimes.
const pages = [];
const current = () => pages.at(-1);
const createPage = render => ({ render, hooks: [], cursor: 0, effects: [] });
const nav = {
    push(render) { pages.push(createPage(typeof render === "function" ? render : () => render)); },
    pop() {
        if (pages.length < 2) return;
        for (const hook of pages.pop().hooks) {
            if (typeof hook.cleanup === "function") hook.cleanup();
        }
    }
};
export const useNavigation = () => nav;
function slot(init) {
    const page = current();
    const index = page.cursor++;
    return page.hooks[index] ??= init();
}
let dirty = false;
export function useState(initial) {
    const state = slot(() => {
        const cell = { value: typeof initial === "function" ? initial() : initial };
        cell.set = update => {
            const next = typeof update === "function" ? update(cell.value) : update;
            if (!Object.is(next, cell.value)) dirty = true;
            cell.value = next;
        };
        return cell;
    });
    return [state.value, state.set];
}
export const usePopoutState = (_key, initial) => useState(initial);
export const useRef = initial => slot(() => ({ current: initial }));
function same(a, b) {
    return a && b && a.length === b.length && a.every((value, i) => Object.is(value, b[i]));
}
export function useMemo(make, deps) {
    const memo = slot(() => ({}));
    if (!same(memo.deps, deps)) {
        memo.deps = deps;
        memo.value = make();
    }
    return memo.value;
}
export const useCallback = (callback, deps) => useMemo(() => callback, deps);
export function useEffect(effect, deps) {
    const record = slot(() => ({}));
    if (same(record.deps, deps)) return;
    record.deps = deps;
    current().effects.push(() => {
        if (typeof record.cleanup === "function") record.cleanup();
        record.cleanup = effect();
    });
}
async function settle() {
    let tree;
    for (let frame = 0; frame < 8; frame++) {
        const page = current();
        page.cursor = 0;
        dirty = false;
        tree = await page.render();
        for (const start of page.effects.splice(0)) start();
        // Let local asynchronous storage and effect continuations finish.
        for (let step = 0; step < 16; step++) await Promise.resolve();
        if (!dirty && page === current()) break;
    }
    if (!tree || !tree.props) throw new Error(ui.unsupportedView);
    return tree;
}
function walk(node, visit, depth = 0) {
    if (!node || typeof node !== "object" || depth > 18) return;
    visit(node);
    for (const child of node.children ?? []) walk(child, visit, depth + 1);
}
async function search(tree, query) {
    if (!query) return tree;
    let change = tree.props.onSearchTextChange;
    if (!change) walk(tree, ({type, props}) => {
        if (!change && (type === "TextField" || type === "TextArea")) change = props.onChange;
    });
    if (change) {
        await change(query);
        return settle();
    }
    return tree;
}

function openMenu(title, choices) {
    nav.push(() => List({ navigationTitle: title }, choices.map(choice => List.Item({
        title: choice.title, subtitle: choice.subtitle,
        onAction: async () => {
            if (current() === menu) nav.pop();
            return choice.handler();
        }
    }))));
    const menu = current();
}

function project(tree) {
    const rows = [], callbacks = [], info = [], fields = Object.create(null);
    const secondary = [];
    const props = tree.props;
    let qr = null, firstDetail = null;
    const addRow = (title, subtitle, callback, value) => {
        if (!title || rows.length >= 160) return;
        rows.push({
            title: text(title).slice(0, 1500), subtitle: text(subtitle).slice(0, 3000),
            action: typeof callback === "function" ? callbacks.push(callback) - 1 : null,
            editable: value !== undefined && typeof callback === "function",
            value: value ?? ""
        });
    };
    function actions(panel) {
        const items = [];
        walk(panel, ({ type, props: p }) => {
            let handler = p.onAction;
            if (type === "SubmitForm") handler = () => p.onSubmit(fields);
            if (type === "CopyToClipboard") handler = () => Clipboard.copy(p.content);
            if (type === "Paste" || type === "OpenInBrowser") handler = unsupported;
            if (handler) items.push({ title: p.title || type, handler });
        });
        return items;
    }
    info.push(props.filterBar?.summaryText, props.markdown);
    walk(tree, ({ type, props: p, children }) => {
        if (type === "Item") {
            const [primary, ...other] = actions(p.actions);
            for (const action of other) secondary.push({ ...action, subtitle: p.title });
            const subtitle = join([p.subtitle, ...(p.accessories || []).map(a => a.text || a.tag)]);
            const detail = text(p.detail?.props?.markdown);
            const preview = detail.match(/^!\[[^\]]*\]\(data:image\/svg\+xml;utf8,([^)\n]+)\)\n*/);
            let source = "";
            if (preview) {
                try { source = decodeURIComponent(preview[1]); } catch { /* Unsupported image. */ }
            }
            if (source && source.includes('shape-rendering="crispEdges"') && source.includes("h1v1h-1z")) {
                if (!qr) qr = source;
                addRow(p.title, detail.slice(preview[0].length), null);
            } else {
                addRow(p.title, subtitle, primary?.handler || p.onAction);
                if (detail && !detail.includes("data:image/") && !firstDetail) firstDetail = detail;
            }
        } else if (type === "EmptyView" || type === "Description") {
            info.push(join([p.title, p.description, p.text]));
        } else if (["TextField", "TextArea", "PasswordField", "Checkbox", "Dropdown"].includes(type)) {
            fields[p.id] = p.value ?? p.defaultValue;
            const value = fields[p.id];
            if (type === "Checkbox") {
                addRow(p.title || p.label, value ? ui.selected : ui.notSelected, p.onChange && (() => p.onChange(!value)));
            } else if (type === "Dropdown" && p.onChange) {
                const index = children.findIndex(c => c.props.value === value);
                const next = children[(index + 1) % children.length];
                addRow(p.title || p.id, children[index]?.props.title || value, next && (() => p.onChange(next.props.value)));
            } else if (type !== "PasswordField") {
                addRow(p.title || p.id, join([value || p.placeholder, p.error]),
                    p.onChange && !p.readOnly && !p.disabled ? p.onChange : null, text(value));
            }
        }
    });
    const seen = new Set();
    for (const item of actions(props.actions)) {
        addRow(item.title, "", item.handler);
        seen.add(item.title);
    }
    for (const item of props.filterBar?.actions ?? []) {
        if (!seen.has(item.title)) addRow(item.title || item.label, "", item.onAction);
    }
    if (firstDetail && !props.markdown) info.push(firstDetail);
    const filter = props.searchBarAccessory;
    if (filter?.props?.onChange) {
        const choices = filter.children.map(({props: option}) => ({
            title: option.title, subtitle: option.value === filter.props.value ? ui.selected : "",
            handler: () => filter.props.onChange(option.value)
        }));
        const active = choices.find(choice => choice.subtitle);
        addRow(ui.filter, active?.title || "", () => openMenu(ui.filter, choices));
    }
    if (secondary.length) {
        addRow(ui.moreActions, "", () => openMenu(ui.moreActions, secondary));
    }
    if (pages.length > 1) addRow(ui.back, "", nav.pop);
    return {
        callbacks,
        view: {
            title: text(props.navigationTitle),
            text: info.map(text).filter(Boolean).join("\n").slice(0, 48000),
            rows, qr
        }
    };
}
export async function renderPlugin(entry, query, history, allowed, initial, replayRandom) {
    if (typeof entry !== "function") throw new Error(ui.missingExport);
    for (const [key, value] of JSON.parse(initial)) storage.set(key, value);
    random = replayRandom;
    const { files = [], screenshot = null } = __rtoolsInput ?? {};
    nav.push(() => entry({ query, searchText: query, arguments: {}, language: getLanguage(), files, screenshot }));
    let projected = project(await search(await settle(), query));
    for (const [index, input] of history) {
        const callback = projected.callbacks[index];
        if (!callback) throw new Error(ui.actionChanged);
        copy = null;
        pinRequested = false;
        notice = "";
        wroteStorage = false;
        pendingPrompt = null;
        canCopy = allowed;
        const invoke = () => input === null ? callback() : callback(input);
        try {
            await invoke();
        } catch (error) { notice = String(error.message || error); }
        canCopy = false;
        projected = project(await settle());
        if (pendingPrompt) {
            // A first pass receives "cancelled". Only the matching second
            // click can replay that callback with one authorized answer.
            const prompt = pendingPrompt;
            wroteStorage = false;
            copy = null;
            projected = {
                view: {
                    title: ui.confirmAction, text: prompt.message,
                    rows: [
                        { title: ui.cancel, action: 0 },
                        { title: prompt.label || ui.confirm, action: 1 }
                    ]
                },
                callbacks: [noop, async () => {
                    approvedPrompt = prompt.key;
                    try { await invoke(); } finally { approvedPrompt = null; }
                }]
            };
        }
    }
    if (copy !== null) notice = ui.copyReady;
    return {
        ...projected.view, notice, copy, random, pin_requested: pinRequested,
        storage: history.length && wroteStorage ? JSON.stringify(Array.from(storage)) : null
    };
}
