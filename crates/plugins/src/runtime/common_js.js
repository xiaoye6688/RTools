// 仅在独立的 Boa 工作进程中使用。这里的路径全部是插件内的虚拟路径。
(function initialize(snapshot) {
    const [entry, files, links, platform, arch, denied] = JSON.parse(snapshot);
    const cache = new Map();
    const fail = name => { throw new Error(denied + ": " + name); };
    const dir = name => name.includes("/") ? "/" + name.slice(0, name.lastIndexOf("/")) : "/";
    const createModule = name => ({ exports: {}, filename: "/" + name, loaded: false });
    // 先入缓存再执行，以便循环引用看到尚未初始化完的 exports。
    function load(parent, request) {
        if (typeof request !== "string" || !Object.hasOwn(links, parent) ||
            !Object.hasOwn(links[parent], request)) fail(request);
        const name = links[parent][request];
        if (name.startsWith(":")) return builtins.get(name) ?? fail(request);
        if (cache.has(name)) return cache.get(name).exports;
        if (!Object.hasOwn(files, name)) fail(request);
        const source = files[name].replace(/^\uFEFF/, "");
        const mod = createModule(name);
        cache.set(name, mod);
        try {
            if (name.endsWith(".json")) {
                mod.exports = JSON.parse(source);
            } else {
                // Boa 0.21 的非严格动态函数在顶层声明 class 时会丢失词法环境。
                // 子模块使用严格函数体，preload 本身仍按经典脚本的规则执行。
                const run = new Function("exports", "require", "module", "__filename", "__dirname",
                    '"use strict";\n' + source);
                run.call(mod.exports, mod.exports, key => load(name, key), mod, mod.filename, dir(name));
            }
            mod.loaded = true;
            return mod.exports;
        } catch (e) {
            cache.delete(name);
            throw e;
        }
    }

    // 借用已有 UTF-8 和 Base64 转换，不引入 Node 运行时或原生内存接口。
    class Buffer extends Uint8Array {
        static from(value, encoding = "utf8") {
            if (typeof value === "number") throw new TypeError("Buffer.from");
            if (typeof value !== "string") return new Buffer(value);
            switch (String(encoding).toLowerCase()) {
                case "utf8": case "utf-8": return new Buffer(__encodeUtf8(value));
                case "base64": case "base64url":
                    return new Buffer(Array.from(atob(value.replace(/-/g, "+").replace(/_/g, "/")), c => c.charCodeAt(0)));
                case "hex": {
                    const hex = value.match(/^[0-9a-f]*/i)[0];
                    return new Buffer((hex.match(/../g) || []).map(s => parseInt(s, 16)));
                }
                case "binary": case "latin1": return new Buffer(value.split("").map(c => c.charCodeAt(0)));
                default: return fail(encoding);
            }
        }
        static isBuffer(value) { return value instanceof Buffer; }
        static byteLength(value, enc) { return Buffer.from(value, enc).length; }
        static alloc(size, fill = 0) {
            if (!Number.isSafeInteger(size) || size < 0 || size > 2097152 || typeof fill !== "number") fail("alloc");
            return new Buffer(size).fill(fill);
        }
        static concat(items) {
            const result = Buffer.alloc(items.reduce((n, item) => n + item.length, 0));
            let offset = 0;
            for (const item of items) { result.set(item, offset); offset += item.length; }
            return result;
        }
        toString(encoding = "utf8", start = 0, end = this.length) {
            const value = this.subarray(Math.max(start, 0), Math.max(end, 0));
            switch (String(encoding).toLowerCase()) {
                case "utf8": case "utf-8": return __decodeUtf8(value, false);
                case "hex": return Array.from(value, byte => byte.toString(16).padStart(2, "0")).join("");
                case "base64": return btoa(value.toString("binary"));
                case "base64url":
                    return value.toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
                case "binary": case "latin1": return Array.from(value, byte => String.fromCharCode(byte)).join("");
                default: return fail(encoding);
            }
        }
    }

    function path(sep) {
        const windows = sep === "\\";
        const split = value => value.split(windows ? /[\\/]/ : "/");
        const isAbsolute = value => windows ? /^([A-Za-z]:)?[\\/]/.test(value) : value.startsWith("/");
        function normalize(value) {
            const drive = windows ? value.match(/^[A-Za-z]:/)?.[0] ?? "" : "";
            const absolute = isAbsolute(value);
            const parts = [];
            for (const part of split(value.slice(drive.length))) {
                if (!part || part === ".") continue;
                if (part === "..") {
                    if (parts.length && parts.at(-1) !== "..") { parts.pop(); continue; }
                    if (absolute) continue;
                }
                parts.push(part);
            }
            return drive + ((absolute ? sep : "") + parts.join(sep) || ".");
        }
        function basename(value, suffix) {
            const last = split(value).filter(Boolean).pop() ?? "";
            return suffix && last.endsWith(suffix) ? last.slice(0, -suffix.length) : last;
        }
        function dirname(value) {
            const parts = split(value);
            while (parts.length && !parts.at(-1)) parts.pop();
            parts.pop();
            return parts.join(sep) || (isAbsolute(value) ? sep : ".");
        }
        function extname(value) {
            const name = basename(value);
            const dot = name.lastIndexOf(".");
            return dot <= 0 || name === ".." ? "" : name.slice(dot);
        }
        const join = (...args) => normalize(args.filter(Boolean).join(sep));
        return { sep, delimiter: windows ? ";" : ":", isAbsolute, basename, dirname, extname, join, normalize };
    }

    // 本地字符串转换，既不解析远程地址，也不会发起请求。
    const decode = value => {
        try { return decodeURIComponent(value.replace(/\+/g, " ")); } catch { return value; }
    };
    const query = {
        escape: encodeURIComponent, unescape: decode,
        parse(value, sep = "&", eq = "=") {
            const obj = Object.create(null);
            for (const pair of value.split(sep, 1000)) {
                if (!pair) continue;
                const [key, ...rest] = pair.split(eq);
                const name = decode(key);
                const text = decode(rest.join(eq));
                if (name in obj) obj[name] = [].concat(obj[name], text);
                else obj[name] = text;
            }
            return obj;
        },
        stringify(obj, sep = "&", eq = "=") {
            const encode = value => encodeURIComponent(["string", "number", "bigint", "boolean"].includes(typeof value) ? value : "");
            return Object.entries(obj).flatMap(([key, value]) =>
                [].concat(value).map(item => encode(key) + eq + encode(item))
            ).join(sep);
        }
    };
    query.encode = query.stringify;
    query.decode = query.parse;
    const posix = path("/"), win32 = path("\\");
    for (const item of [posix, win32]) Object.assign(item, { posix, win32 });
    // 优先使用插件自带的依赖。未附带 lodash 时，只提供无系统副作用的常用数组操作。
    const arrays = {
        uniq: values => [...new Set(values)],
        compact: values => values.filter(Boolean),
        shuffle(values) {
            const result = Array.from(values);
            for (let i = result.length - 1; i > 0; i--) {
                const j = Math.floor(Math.random() * (i + 1));
                [result[i], result[j]] = [result[j], result[i]];
            }
            return result;
        }
    };
    const builtins = new Map([
        [":path", platform === "win32" ? win32 : posix], [":path/posix", posix], [":path/win32", win32],
        [":querystring", query], [":buffer", { Buffer }], [":lodash", arrays],
        // writeText 与 utools.copyText 相同，只生成待用户确认的文本。
        [":electron", { clipboard: { writeText: text => utools.copyText(String(text)) } }]
    ]);
    const root = createModule(entry);
    const initial = root.exports = window.exports;
    cache.set(entry, root);
    Object.assign(globalThis, {
        Buffer, module: root, process: Object.freeze({ platform, arch }),
        __dirname: dir(entry), __filename: root.filename, require: key => load(entry, key)
    });
    return () => {
        root.loaded = true;
        if (window.exports === initial) window.exports = root.exports;
    };
})
