// 同一插件的文档与键值对独立读写，共享宿主原有的快照、容量与用户确认边界。
const META = "\0rtools.utools.db";
const FORMAT = "utools-docs-v1";
const LIMIT = 256;

function validKey(key) {
    return typeof key === "string" && key.length <= LIMIT && new TextEncoder().encode(key).length <= LIMIT;
}

export function createStorage(ui) {
    const values = new Map();
    const docs = new Map();
    let revision = 0;
    let dirty = false;

    function load(initial) {
        for (const [key, value] of JSON.parse(initial)) values.set(key, value);
        const meta = values.get(META);
        if (meta?.format !== FORMAT) return;
        if (!Number.isSafeInteger(meta.revision) || meta.revision < 0 || !Array.isArray(meta.docs)) {
            throw new Error(ui.invalidData);
        }
        revision = meta.revision;
        for (const doc of meta.docs) {
            if (!doc?._id || !validKey(doc._id) || docs.has(doc._id) || typeof doc._rev !== "string") {
                throw new Error(ui.invalidData);
            }
            docs.set(doc._id, doc);
        }
        values.delete(META);
        if (Object.hasOwn(meta, "value")) values.set(META, meta.value);
        if (docs.size + values.size > LIMIT) throw new Error(ui.invalidData);
    }

    function snapshot() {
        if (!revision && values.get(META)?.format !== FORMAT) return JSON.stringify(Array.from(values));
        // 避免占用同名的历史 dbStorage 键。即使文档全删也保留版本号，防止重建后接收过期更新。
        const result = new Map(values);
        result.set(META, {
            format: FORMAT, revision, docs: Array.from(docs.values()), value: values.get(META)
        });
        return JSON.stringify(Array.from(result));
    }

    // 对象按 JSON 复制，调用方不能通过修改读取结果隐式更改存储。
    function clone(value) {
        const encoded = JSON.stringify(value);
        if (encoded === undefined) throw new Error(ui.invalidData);
        return JSON.parse(encoded);
    }

    const dbStorage = {
        getItem(key) {
            const name = String(key);
            return values.has(name) ? clone(values.get(name)) : null;
        },
        setItem(key, value) {
            const name = String(key);
            if (!validKey(name) || (!values.has(name) && values.size + docs.size >= LIMIT)) {
                throw new Error(ui.invalidData);
            }
            values.set(name, clone(value));
            dirty = true;
        },
        removeItem(key) {
            if (values.delete(String(key))) dirty = true;
        },
        clear() {
            if (values.size) dirty = true;
            values.clear();
        }
    };

    function failure(id, name) {
        return { id, name, error: true, message: name };
    }

    function write(doc, remove) {
        const id = doc?._id;
        if (!id || !validKey(id)) return failure("", "bad_request");
        const current = docs.get(id);
        if (remove && !current) return failure(id, "not_found");
        if (doc._rev !== current?._rev) return failure(id, "conflict");
        if (!current && docs.size + values.size >= LIMIT) return failure(id, "quota_exceeded");
        if (!Number.isSafeInteger(revision + 1)) throw new Error(ui.invalidData);
        const rev = String(++revision);
        if (remove) docs.delete(id);
        else docs.set(id, { ...doc, _rev: rev });
        dirty = true;
        return { id, rev, ok: true };
    }

    const db = {
        get(id) {
            return docs.has(id) ? clone(docs.get(id)) : null;
        },
        put(value) {
            const doc = clone(value);
            return write(doc, doc?._deleted === true);
        },
        remove(value) {
            if (typeof value !== "string") return write(clone(value), true);
            return write(docs.get(value) ?? { _id: value }, true);
        },
        allDocs(filter = "") {
            const ids = Array.isArray(filter) ? new Set(filter) : null;
            const result = [];
            for (const [id, doc] of docs) {
                if (ids ? ids.has(id) : id.startsWith(filter)) result.push(clone(doc));
            }
            return result;
        },
        bulkDocs(list) {
            if (!Array.isArray(list)) throw new Error(ui.invalidList);
            return list.map(db.put);
        }
    };
    db.promises = Object.fromEntries(Object.entries(db).map(([name, fn]) => [name, async arg => fn(arg)]));
    return {
        db, dbStorage, load, snapshot,
        get dirty() { return dirty; },
        reset() { dirty = false; }
    };
}
