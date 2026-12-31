// 由离线 WebView 在页面沙箱中加载。仅使用本次已授权输入和浏览器内的生命周期事件。
(routes) => {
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
    const ready = callback => {
        if (document.readyState === "loading") {
            document.addEventListener("DOMContentLoaded", callback, { once: true });
        } else {
            queueMicrotask(callback);
        }
    };
    const mac = /Mac/.test(navigator.platform);
    window.utools = Object.freeze({
        onPluginReady: callback => ready(() => callback()),
        onPluginEnter: callback => ready(() => callback({ ...action })),
        onPluginOut: callback => window.addEventListener("pagehide", () => callback(), { once: true }),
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
}
