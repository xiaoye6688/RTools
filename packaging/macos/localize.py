"""为临时应用包生成 macOS 根据当前用户语言选择的权限说明。"""

from pathlib import Path
import plistlib
import sys


# 用文字体系匹配简繁中文，覆盖 zh-CN、zh-TW 以及新加坡、港澳等地区。
WIFI_LOCATION = {
    "zh-Hans": "生成 Wi-Fi 二维码时，需要定位权限来读取当前连接的网络名称。RTools 不会获取或保存你的坐标。",
    "zh-Hant": "產生 Wi-Fi QR 碼時，需要定位權限來讀取目前連線的網路名稱。RTools 不會取得或儲存你的座標。",
    "ja": "Wi-Fi の QR コード作成時に接続中のネットワーク名を読み取るには、位置情報へのアクセス許可が必要です。"
          "RTools は位置座標の取得や保存を行いません。",
    "ko": "Wi-Fi QR 코드를 만들 때 현재 연결된 네트워크 이름을 읽으려면 위치 접근 권한이 필요합니다. "
          "RTools는 위치 좌표를 가져오거나 저장하지 않습니다.",
    "fr": "Pour créer le code QR Wi-Fi, RTools a besoin d’accéder à votre position pour lire le nom du réseau actuel. "
          "RTools ne lit ni ne conserve vos coordonnées géographiques.",
    "de": "Für den WLAN-QR-Code benötigt RTools die Standortfreigabe, um den Namen des aktuellen Netzwerks zu lesen. "
          "RTools erfasst und speichert keine Standortkoordinaten.",
    "es": "Para crear el código QR de Wi-Fi, RTools necesita acceso a la ubicación para leer el nombre de la red actual. "
          "RTools no obtiene ni guarda tus coordenadas.",
}


def localize(contents: Path):
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    keys = ("NSLocationUsageDescription", "NSLocationWhenInUseUsageDescription")
    messages = {"en": info[keys[0]], **WIFI_LOCATION}
    for locale, description in messages.items():
        folder = contents / "Resources" / f"{locale}.lproj"
        folder.mkdir()
        strings = {key: description for key in keys}
        (folder / "InfoPlist.strings").write_bytes(plistlib.dumps(strings))


if __name__ == "__main__":
    localize(Path(sys.argv[1]))
