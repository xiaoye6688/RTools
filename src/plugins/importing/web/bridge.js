// 由离线 WebView 在页面沙箱中加载。仅使用本次已授权输入和浏览器内的生命周期事件。
(routes, createStorage) => {
    const host = window.rtools;
    const query = String(host.input.query ?? "");
    const input = query.trimStart();
    let route = routes[0];
    let matched = "";
    const isAlias = item => item.rules.some(rule => rule.alias);
    for (const item of routes) {
        for (const word of item.cmds) {
            if (word.length < matched.length) continue;
            if (word.length === matched.length && (!isAlias(route) || isAlias(item))) continue;
            if (input.slice(0, word.length).toLowerCase() !== word.toLowerCase()) continue;
            if (!input[word.length] || /\s/.test(input[word.length])) {
                route = item;
                matched = word;
            }
        }
    }
    const payload = matched ? input.slice(matched.length).trimStart() : query;
    const kind = route.rules.find(rule => rule.alias && rule.label === (matched || route.cmds[0]))?.kind;
    const action = Object.freeze({
        code: route.code,
        type: kind || "text",
        payload: payload || (kind ? "" : matched || route.cmds[0]),
        from: "main"
    });
    // 无论脚本注册的顺序如何，先通知所有 ready，再发送本次的 enter。
    const ready = [], enter = [];
    let started = false;
    const register = (queue, callback) => started ? queueMicrotask(callback) : void queue.push(callback);
    const dispatch = () => {
        started = true;
        for (const cb of [...ready, ...enter]) queueMicrotask(cb);
        ready.length = enter.length = 0;
    };
    if (document.readyState === "complete") dispatch();
    else document.addEventListener("DOMContentLoaded", dispatch, { once: true });
    const mac = /Mac/.test(navigator.platform);
    window.utools = Object.freeze({
        ...database(host.input.utoolsStorage),
        onPluginReady: callback => register(ready, () => callback()),
        onPluginEnter: callback => register(enter, () => callback({ ...action })),
        onPluginOut: callback => window.addEventListener("pagehide", e => callback(!e.persisted), { once: true }),
        onPluginDetach: () => {},
        getWindowType: () => "detach",
        getAppName: () => "RTools",
        getAppVersion: () => host.input.utoolsAppVersion,
        isDev: () => false,
        getLanguage: host.getLanguage,
        isMacOs: () => mac,
        isWindows: () => !mac,
        isLinux: () => false,
        isDarkColors: () => matchMedia("(prefers-color-scheme: dark)").matches,
        setExpendHeight: () => false,
        copyText: () => false,
        hideMainWindow: () => false,
        outPlugin: () => false
    });

    // 仅发完整快照给当前窗口对应的存储。容量溢出时撤回本次改动，保留旧值。
    function database(initial) {
        if (typeof initial !== "string") return {};
        const open = data => {
            const storage = createStorage({ invalidData: "Invalid JSON data", invalidList: "Expected an array" });
            storage.load(data);
            return storage;
        };
        let storage = open(initial);
        const encoder = new TextEncoder();
        const send = window.ipc.postMessage.bind(window.ipc);
        function wrap(api) {
            const methods = {};
            for (const [key, fn] of Object.entries(storage[api])) {
                if (typeof fn !== "function") continue;
                methods[key] = (...args) => {
                    try {
                        const result = storage[api][key](...args);
                        if (storage.dirty) {
                            const data = storage.snapshot();
                            const entries = JSON.parse(data);
                            if (entries.length > 256 || encoder.encode(data).length > 131072 ||
                                entries.some(([k]) => encoder.encode(k).length > 256)) {
                                throw new RangeError("Web plugin storage quota exceeded");
                            }
                            send("utools.storage:" + data);
                            initial = data;
                            storage.reset();
                        }
                        return result;
                    } catch (error) {
                        storage = open(initial);
                        throw error;
                    }
                };
            }
            return methods;
        }
        const db = wrap("db");
        db.promises = Object.fromEntries(Object.entries(db).map(([key, fn]) => [key, async (...args) => fn(...args)]));
        return { db: Object.freeze(db), dbStorage: Object.freeze(wrap("dbStorage")) };
    }
}
