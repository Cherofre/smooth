//! Labels specific to the desktop fork. The shared upstream catalogs stay in sync.
pub(super) fn label(en: &'static str) -> &'static str {
    let (cn, tw) = match en {
        "Bilibili" => ("哔哩哔哩（B站）", "嗶哩嗶哩（B站）"),
        "QQ Browser" => ("QQ 浏览器", "QQ 瀏覽器"),
        "Drag the cover or title to another screen" => ("拖动封面或歌名可跨屏移动", "拖曳封面或歌名可跨螢幕移動"),
        "Player screen" => ("悬浮窗所在屏幕", "浮動視窗所在螢幕"),
        "Player size" => ("悬浮窗大小", "浮動視窗大小"),
        "Drag a bottom corner or use Ctrl + wheel" => ("拖动底角或按 Ctrl 滚动滚轮", "拖曳底角或按 Ctrl 捲動滾輪"),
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
        "Estimate progress" => ("估算播放进度", "估算播放進度"),
        "Use the last local start time and duration. Seeking can shift lyrics." => {
            ("使用本机最近一次播放的开始时间和时长，拖动进度后歌词可能不同步", "使用本機最近一次播放的開始時間和時長，拖曳進度後歌詞可能不同步")
        }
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
