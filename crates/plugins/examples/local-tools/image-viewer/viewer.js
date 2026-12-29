// 只显示宿主交付的快照。切换时创建新图片，避免迟到的加载事件覆盖当前尺寸。
const host = window.rtools;
const input = host?.input || {};
const pictures = [...(input.files || [])];
if (input.screenshot) pictures.push(input.screenshot);
const byId = id => document.getElementById(id);
let current = 0;

// 优先使用 RTools 当前的界面语言。较早的宿主可能只在输入中提供语言。
const language = window.rtools?.getLanguage?.() || window.rtools?.input?.language || "zh-CN";
const translations = {
    "zh-CN": {
        title: "图片预览", pin: "申请固定到首页", preview: "预览区",
        navigation: "切换图片", previous: "上一张", next: "下一张",
        empty: "请选择图片或截取屏幕区域",
        help: "回到插件运行页选择文件或勾选截图，然后重新运行。",
        error: "这张图片无法显示",
        check: "请确认文件内容为有效的 PNG 或 JPEG 格式。"
    },
    "zh-TW": {
        title: "圖片預覽", pin: "申請釘選至首頁", preview: "預覽區",
        navigation: "切換圖片", previous: "上一張", next: "下一張",
        empty: "請選擇圖片或擷取螢幕區域",
        help: "請回到外掛程式頁面選擇檔案或勾選螢幕截圖，然後重新執行。",
        error: "無法顯示這張圖片",
        check: "請確認檔案內容為有效的 PNG 或 JPEG 格式。"
    },
    en: {
        title: "Image preview", pin: "Pin to Home…", preview: "Preview area",
        navigation: "Browse images", previous: "Previous image", next: "Next image",
        empty: "Select an image or capture part of your screen",
        help: "Go back to the plugin, select files or enable screen capture, then run it again.",
        error: "Unable to display this image",
        check: "Check that the file is a valid PNG or JPEG image."
    },
    ja: {
        title: "画像プレビュー", pin: "ホームに固定…", preview: "プレビュー領域",
        navigation: "画像の切り替え", previous: "前の画像", next: "次の画像",
        empty: "画像を選択するか、画面の一部を撮影してください",
        help: "プラグイン画面に戻り、ファイルを選択するかスクリーンショットを有効にして、もう一度実行してください。",
        error: "この画像を表示できません",
        check: "ファイルが正しい PNG または JPEG 形式かどうか確認してください。"
    },
    ko: {
        title: "이미지 미리 보기", pin: "홈에 고정…", preview: "미리 보기 영역",
        navigation: "이미지 탐색", previous: "이전 이미지", next: "다음 이미지",
        empty: "이미지를 선택하거나 화면 일부를 캡처하세요",
        help: "플러그인 화면으로 돌아가 파일을 선택하거나 화면 캡처를 켠 다음 다시 실행하세요.",
        error: "이 이미지를 표시할 수 없습니다",
        check: "파일이 올바른 PNG 또는 JPEG 이미지인지 확인하세요."
    },
    fr: {
        title: "Aperçu de l’image", pin: "Épingler à l’accueil…", preview: "Zone d’aperçu",
        navigation: "Parcourir les images", previous: "Image précédente", next: "Image suivante",
        empty: "Sélectionnez une image ou capturez une partie de l’écran.",
        help: "Revenez au module, sélectionnez des fichiers ou activez la capture d’écran, puis relancez le module.",
        error: "Impossible d’afficher cette image",
        check: "Vérifiez que le fichier est une image PNG ou JPEG valide."
    },
    de: {
        title: "Bildvorschau", pin: "An Startseite anheften…", preview: "Vorschaubereich",
        navigation: "Bilder durchsuchen", previous: "Vorheriges Bild", next: "Nächstes Bild",
        empty: "Wählen Sie ein Bild aus oder nehmen Sie einen Bildschirmausschnitt auf.",
        help: "Wählen Sie im Plugin Dateien aus oder aktivieren Sie die Bildschirmaufnahme. Starten Sie dann das Plugin erneut.",
        error: "Das Bild kann nicht angezeigt werden",
        check: "Prüfen Sie, ob die Datei ein gültiges PNG- oder JPEG-Bild ist."
    },
    es: {
        title: "Vista previa", pin: "Fijar en Inicio…", preview: "Área de vista previa",
        navigation: "Explorar imágenes", previous: "Imagen anterior", next: "Imagen siguiente",
        empty: "Selecciona una imagen o captura parte de la pantalla.",
        help: "Vuelve al complemento, selecciona archivos o activa la captura de pantalla y ejecútalo de nuevo.",
        error: "No se puede mostrar esta imagen",
        check: "Comprueba que el archivo sea una imagen PNG o JPEG válida."
    }
};

// 按 BCP 47 标签辨认字形，显式写明的脚本优先于地区，如 zh-Hans-HK。
function localeFor(tag) {
    const base = tag.toLowerCase().split("-")[0];
    if (base === "zh") return /^zh-(?:Hant|TW|HK|MO)(?:-|$)/i.test(tag) ? "zh-TW" : "zh-CN";
    return Object.prototype.hasOwnProperty.call(translations, base) ? base : "en";
}

const locale = localeFor(language);
const labels = translations[locale];
document.documentElement.lang = locale;
document.title = labels.title;
byId("title").textContent = labels.title;
byId("pin").textContent = labels.pin;
byId("message").textContent = labels.empty;
byId("help").textContent = labels.help;
byId("preview").setAttribute("aria-label", labels.preview);
byId("navigation").setAttribute("aria-label", labels.navigation);
for (const id of ["previous", "next"]) {
    byId(id).setAttribute("aria-label", labels[id]);
    byId(id).title = labels[id] + " (" + byId(id).textContent + ")";
}

function displaySize(bytes) {
    if (bytes < 1024) return bytes + " B";
    if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KiB";
    return (bytes / (1024 * 1024)).toFixed(2) + " MiB";
}

function show(index) {
    if (!pictures.length) return;
    current = (index + pictures.length) % pictures.length;
    const file = pictures[current];
    const format = file.extension.toLowerCase();
    const size = displaySize(file.size);
    byId("name").textContent = file.name;
    byId("name").title = file.name;
    byId("details").textContent = format.toUpperCase() + " · " + size;
    byId("position").textContent = (current + 1) + " / " + pictures.length;
    byId("status").hidden = true;
    document.querySelector("#preview img")?.remove();

    const image = document.createElement("img");
    image.alt = file.name;
    image.onload = () => {
        if (!image.isConnected) return;
        byId("details").textContent += " · " + image.naturalWidth + " × " + image.naturalHeight + " px";
    };
    image.onerror = () => {
        if (!image.isConnected) return;
        image.remove();
        byId("message").textContent = labels.error;
        byId("help").textContent = labels.check;
        byId("status").hidden = false;
    };
    byId("preview").append(image);
    const mime = format === "png" ? "image/png" : "image/jpeg";
    image.src = "data:" + mime + ";base64," + file.base64;
}

byId("controls").hidden = !pictures.length;
byId("previous").disabled = byId("next").disabled = pictures.length < 2;
byId("previous").onclick = () => show(current - 1);
byId("next").onclick = () => show(current + 1);
document.addEventListener("keydown", event => {
    if (event.altKey || event.metaKey || event.ctrlKey || pictures.length < 2) return;
    if (event.key === "ArrowLeft") show(current - 1);
    if (event.key === "ArrowRight") show(current + 1);
});
if (host) {
    // 交还给 RTools 显示确认选项。网页没有直接修改固定列表的权限。
    byId("pin").disabled = false;
    byId("pin").onclick = () => {
        host.requestPin();
        host.close();
    };
}
show(0);
