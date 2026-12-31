//! Labels specific to the desktop fork. The shared upstream catalogs stay in sync.
pub(super) fn label(en: &'static str) -> &'static str {
    let (cn, tw) = match en {
        "Bilibili" => ("哔哩哔哩（B站）", "嗶哩嗶哩（B站）"),
        "QQ Browser" => ("QQ 浏览器", "QQ 瀏覽器"),
        "Drag the cover or title to another screen" => ("拖动封面或歌名可跨屏移动", "拖曳封面或歌名可跨螢幕移動"),
        "Float {}" => ("悬浮{}", "浮動{}"),
        "Float music" => ("悬浮音乐", "浮動音樂"),
        "Return music" => ("收回悬浮音乐", "收回浮動音樂"),
        "Return to Dock" => ("放回 Dock", "放回 Dock"),
        "Lock position" => ("锁定位置", "鎖定位置"),
        "Hold Ctrl to interact" => ("按住 Ctrl 临时操作", "按住 Ctrl 暫時操作"),
        "Player screen" => ("悬浮窗所在屏幕", "浮動視窗所在螢幕"),
        "Player size" => ("悬浮窗大小", "浮動視窗大小"),
        "Drag a bottom corner or use Ctrl + wheel" => ("拖动底角或按 Ctrl 滚动滚轮", "拖曳底角或按 Ctrl 捲動滾輪"),
        "Idle opacity" => ("智能透明 · 空闲不透明度", "智慧透明 · 閒置不透明度"),
        "Full opacity on hover" => ("悬停时恢复清晰，选 100% 可关闭", "停留時恢復清晰，選 100% 可關閉"),
        "Lock position and size" => ("锁定位置和大小", "鎖定位置和大小"),
        "Disable dragging and resizing, keep buttons active" => ("禁用拖动和缩放，按钮仍可用", "停用拖曳和縮放，按鈕仍可用"),
        "Click through" => ("点击穿透", "點擊穿透"),
        "Hold Ctrl to interact, release to pass clicks through" => ("按住 Ctrl 临时操作，松开后恢复穿透", "按住 Ctrl 暫時操作，放開後恢復穿透"),
        "Auto-hide at an edge" => ("贴边自动隐藏", "貼邊自動隱藏"),
        "Dock at a free edge and point there to reveal" => ("拖到没有任务栏的屏幕边缘，移开后收起，指向原处唤回", "拖到沒有工作列的螢幕邊緣，移開後收起，指向原處喚回"),
        "Media sources" => ("媒体来源", "媒體來源"),
        "Show videos" => ("显示视频", "顯示影片"),
        "Applies to sessions that Windows identifies as video" => ("仅影响 Windows 标记为视频的内容", "僅影響 Windows 標記為影片的內容"),
        "Other apps appear when they play. A browser switch applies to all its sites." => {
            ("其他应用播放时会出现在这里。关闭浏览器的媒体开关后，所有网站的媒体都会隐藏。", "其他應用程式播放時會出現在這裡。瀏覽器開關適用於其中所有網站。")
        }
        "NetEase Cloud Music" => ("网易云音乐", "網易雲音樂"),
        "Recognize the desktop player" => ("识别网易云桌面客户端", "辨識網易雲桌面用戶端"),
        "Use the window title when Windows has no NetEase session" => ("当 Windows 未提供网易云播放信息时，从窗口标题识别歌曲", "當 Windows 未提供網易雲播放資訊時，從視窗標題辨識歌曲"),
        "Prefer NetEase Cloud Music" => ("优先显示网易云音乐", "優先顯示網易雲音樂"),
        "You can still choose another player on the music card" => ("仍可在音乐卡片上手动切换播放器", "仍可在音樂卡片上手動切換播放器"),
        "Show music in the pill" => ("在胶囊中显示音乐", "在膠囊中顯示音樂"),
        "Show the music card" => ("显示音乐卡片", "顯示音樂卡片"),
        "Open NetEase to control playback while other media sessions are present" => ("其他应用占用媒体键，点击打开网易云控制播放", "其他程式使用媒體鍵，按一下開啟網易雲控制播放"),
        _ => return smooth_core::i18n::tr(en),
    };
    match smooth_core::i18n::language_code() {
        "zh-cn" => cn,
        "zh-tw" => tw,
        _ => en,
    }
}
