"""dmgbuild 通过 -D 传入应用和背景路径。图标位置以窗口左上角为原点。"""

format = "UDZO"
files = [defines["app"]]
symlinks = {"Applications": "/Applications"}
hide_extensions = ["ZTools Rust.app"]
icon = "assets/ZTools.icns"
background = defines["background"]

window_rect = ((160, 140), (620, 398))
default_view = "icon-view"
show_toolbar = show_sidebar = show_status_bar = show_pathbar = show_tab_view = False
arrange_by = None
icon_size = 108
text_size = 14
icon_locations = {"ZTools Rust.app": (154, 169), "Applications": (466, 169)}
