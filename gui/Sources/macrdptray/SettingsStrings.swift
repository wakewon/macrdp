// User-facing text for the settings sections and About panel. Configuration
// keys, client data, device names and protocol identifiers stay unchanged.
enum SettingsStrings {
    static let entries: [String: Translation] = [
        // Connection
        "Network": Translation("网络", "網路", "ネットワーク"),
        "Allow connections from the network": Translation("允许通过网络连接", "允許透過網路連線", "ネットワーク経由の接続を許可"),
        "Allow connections from the network?": Translation(
            "允许其他设备通过网络连接吗？",
            "允許其他裝置透過網路連線嗎？",
            "ネットワーク経由の接続を許可しますか？"),
        "macrdp will listen on all interfaces (0.0.0.0), so other devices on your network can connect. Access still requires TLS and your macOS account password — enable only on a network you trust.": Translation(
            "macrdp 将在所有网络接口（0.0.0.0）上监听，同一网络中的其他设备都可尝试连接。连接仍需 TLS 和你的 macOS 账户密码。请仅在可信网络上开启。",
            "macrdp 會監聽所有網路介面（0.0.0.0），同一網路中的其他裝置都可嘗試連線。連線仍需 TLS 和你的 macOS 帳號密碼。請只在可信任的網路上開啟。",
            "macrdp はすべてのネットワークインターフェイス（0.0.0.0）で接続を待ち受け、同じネットワーク上のほかのデバイスからも接続できるようになります。接続には引き続き TLS と macOS のアカウントパスワードが必要です。信頼できるネットワークでのみ有効にしてください。"),
        "Allow": Translation("允许", "允許", "許可"),
        "Listening on": Translation("监听地址", "監聽位址", "待ち受けアドレス"),
        "Off = loopback only (127.0.0.1), reachable from this Mac only.": Translation(
            "关闭时仅监听本机回环地址（127.0.0.1），只有这台 Mac 能连接。",
            "關閉時僅監聽本機回送位址（127.0.0.1），只有這台 Mac 能連線。",
            "オフの場合はループバック（127.0.0.1）のみで待ち受けるため、この Mac からしか接続できません。"),
        "Report connection quality to the client": Translation(
            "向客户端报告连接质量",
            "向用戶端回報連線品質",
            "接続品質をクライアントに通知"),
        "Measures round-trip time and bandwidth (a short burst at login, then small probes) and reports them to clients that show connection quality, such as mstsc and Windows App. Without it they can warn “Your network might be slow” on a fast network.": Translation(
            "登录时短暂测速，随后用少量数据测量往返延迟和带宽，并将结果发送给 mstsc、Windows App 等客户端。关闭后，客户端可能在网络流畅时仍提示网速慢。",
            "登入時短暫測速，接著用少量資料測量往返延遲和頻寬，並將結果傳給 mstsc、Windows App 等用戶端。關閉後，即使網路順暢，用戶端仍可能提示網速過慢。",
            "ログイン時に短時間の通信を行い、その後は少量のデータで往復時間と帯域幅を測定し、mstsc や Windows App などに通知します。オフにすると、高速な回線でも速度低下の警告が出ることがあります。"),
        "Account": Translation("账户", "帳號", "アカウント"),
        "Change Account Password…": Translation("更改已存的账户密码…", "更改已儲存的帳號密碼…", "保存したパスワードを変更…"),
        "Set Account Password…": Translation("设置账户密码…", "設定帳號密碼…", "パスワードを設定…"),
        "Your password is stored in the login Keychain. RDP clients sign in with your Mac account.": Translation(
            "密码保存在登录钥匙串中。RDP 客户端使用你的 Mac 账户登录。",
            "密碼儲存在登入鑰匙圈中。RDP 用戶端使用你的 Mac 帳號登入。",
            "パスワードはログインキーチェーンに保存されます。RDP クライアントは Mac のアカウントでログインします。"),
        "Quick setup": Translation("快速设置", "快速設定", "クイック設定"),
        "Set Up Remote Desktop preset": Translation("载入远程桌面预设", "載入遠端桌面預設", "リモートデスクトップのプリセットを読み込む"),
        "Enable a headless virtual display, detach the physical screen and turn on H.264 and the app switcher. Review Display and Media, then click Apply.": Translation(
            "预设会启用虚拟屏、断开本机屏幕，并开启 H.264 和应用切换浮层。请先检查“显示”和“媒体”，再点“应用”。",
            "預設會啟用虛擬顯示器、中斷本機螢幕，並開啟 H.264 和 App 切換浮層。請先檢查「顯示器」和「媒體」，再按「套用」。",
            "仮想ディスプレイを作成し、Mac の画面を切り離して、H.264 とアプリ切り替え表示を有効にします。「ディスプレイ」と「メディア」の設定を確認してから「適用」をクリックしてください。"),

        // Media
        "H.264 video (EGFX / AVC420)": Translation(
            "H.264 视频（EGFX / AVC420）",
            "H.264 影片（EGFX / AVC420）",
            "H.264 ビデオ（EGFX / AVC420）"),
        "RemoteFX Progressive for clients without H.264": Translation(
            "为未启用 H.264 的客户端使用 RemoteFX Progressive",
            "未啟用 H.264 的用戶端使用 RemoteFX Progressive",
            "H.264 非使用時に RemoteFX Progressive を使う"),
        "Keep H.264 video on to enable EGFX. Compatible single-screen clients that disable H.264 can receive compressed tiles over TCP. Turn off Progressive if a client has trouble displaying them.": Translation(
            "请保持 H.264 视频开启以启用 EGFX。未启用 H.264 的兼容单屏客户端可通过 TCP 接收压缩图块。若画面异常，请尝试关闭 Progressive。",
            "請保持 H.264 影片開啟以啟用 EGFX。未啟用 H.264 的相容單螢幕用戶端可透過 TCP 接收壓縮圖塊。若畫面異常，請嘗試關閉 Progressive。",
            "EGFX を使うには H.264 ビデオをオンにしてください。H.264 を無効にした対応クライアントでも、画面が 1 台なら TCP 経由で圧縮タイルを受信できます。表示に問題がある場合は Progressive をオフにしてください。"),
        "Bitrate": Translation("码率", "位元率", "ビットレート"),
        "Target %@ Mbps": Translation("目标 %@ Mbps", "目標 %@ Mbps", "目標 %@ Mbps"),
        "Adaptive bitrate (lower under congestion)": Translation(
            "自适应码率（拥塞时降低）",
            "自動調整位元率（壅塞時降低）",
            "混雑時にビットレートを自動で下げる"),
        "Adaptive bitrate lowers the H.264 target under congestion. Progressive uses this value to pace updates. Large redraws can exceed it.": Translation(
            "网络拥塞时自动降低 H.264 的目标码率。Progressive 按目标码率控制刷新频率，大面积重绘时可能超出目标。",
            "網路壅塞時自動降低 H.264 的目標位元率。Progressive 依目標位元率控制更新頻率，大範圍重繪時可能超出目標。",
            "回線の混雑時に H.264 の目標ビットレートを下げます。Progressive はこの値で更新間隔を調整しますが、広い範囲を再描画すると目標を超えることがあります。"),
        "HiDPI capture (Retina pixels)": Translation(
            "HiDPI 采集（视网膜分辨率）",
            "HiDPI 擷取（Retina 解析度）",
            "HiDPI キャプチャ（Retina 解像度）"),
        "Capture the main screen at Retina resolution for a sharper picture with about 4 times as many pixels. Use H.264 and a fast client. mstsc may lag at HiDPI.": Translation(
            "以视网膜分辨率采集主屏，画面更清晰，像素量约为原来的 4 倍。建议配合 H.264 和高性能客户端使用。mstsc 可能出现延迟。",
            "以 Retina 解析度擷取主螢幕，畫面更清晰，像素量約為原來的 4 倍。建議搭配 H.264 和高效能用戶端使用。mstsc 可能有延遲。",
            "メイン画面を Retina 解像度で取り込みます。鮮明になりますが、ピクセル数は約 4 倍です。H.264 と高速なクライアントを推奨します。mstsc では遅延が生じることがあります。"),
        "AAC audio": Translation("AAC 音频", "AAC 音訊", "AAC オーディオ"),
        "Compresses forwarded audio as AAC-LC (~11× less bandwidth than PCM). Clients without AAC fall back to PCM. Adds ~40–50 ms latency, so it's off by default.": Translation(
            "用 AAC-LC 压缩转发的音频，带宽约为 PCM 的 1/11。不支持 AAC 的客户端仍使用 PCM。压缩会增加约 40 至 50 毫秒延迟，默认关闭。",
            "用 AAC-LC 壓縮轉送的音訊，頻寬約為 PCM 的 1/11。不支援 AAC 的用戶端仍使用 PCM。壓縮會增加約 40 至 50 毫秒延遲，預設關閉。",
            "転送する音声を AAC-LC で圧縮し、帯域使用量を PCM の約 1/11 に抑えます。AAC 非対応の場合は PCM を使用します。約 40〜50 ミリ秒の遅延が加わるため、初期設定はオフです。"),

        // Display
        "Detach and remote main display mode move windows automatically.": Translation(
            "断开物理屏或将远程屏幕设为主屏时，窗口会自动移到远程桌面。",
            "中斷實體螢幕或將遠端螢幕設為主螢幕時，視窗會自動移至遠端桌面。",
            "画面を切り離すか、リモート画面をメインにすると、ウインドウは自動で移動します。"),
        "Virtual display": Translation("虚拟屏", "虛擬顯示器", "仮想ディスプレイ"),
        "Headless virtual display": Translation("启用虚拟屏（无需外接显示器）", "啟用虛擬顯示器（無須連接實體螢幕）", "ヘッドレス仮想ディスプレイを使う"),
        "The display follows the client's size. Resolution is the fallback when resizing is disabled or the client supplies no size. All virtual displays are removed when the session ends, regardless of window and lock settings.": Translation(
            "虚拟屏默认跟随客户端分辨率。禁用调整或客户端未提供尺寸时，使用下方分辨率。会话结束后移除所有虚拟屏，不受窗口迁移和锁定设置影响。",
            "虛擬顯示器預設跟隨用戶端解析度。停用調整或用戶端未提供尺寸時，使用下方解析度。工作階段結束後移除所有虛擬顯示器，不受視窗移動和鎖定設定影響。",
            "解像度は通常クライアントに合わせ、変更が無効な場合や指定がない場合は下の設定を使います。セッション終了時には移動やロックの設定に関係なく、すべての仮想ディスプレイを削除します。"),
        "Resolution": Translation("分辨率", "解析度", "解像度"),
        "Move windows to the remote session while connected": Translation(
            "连接时将窗口移到远程桌面",
            "連線時將視窗移到遠端桌面",
            "接続時にウインドウをリモート画面に移動"),
        "Gather windows on connect and return them to the Mac on disconnect. Even when off, macOS may move windows when the display disappears.": Translation(
            "连接时集中窗口，断开后移回 Mac。即使关闭此项，移除虚拟屏时 macOS 也可能移动窗口。",
            "連線時集中視窗，中斷後移回 Mac。即使關閉此項，移除虛擬顯示器時 macOS 仍可能移動視窗。",
            "接続時にウインドウを集め、切断時に Mac に戻します。オフでも画面の削除時に macOS が移動する場合があります。"),
        "Make the remote display the main one while connected": Translation(
            "连接期间将远程屏幕设为主屏",
            "連線期間將遠端螢幕設為主螢幕",
            "接続中はリモート画面をメインにする"),
        "The Dock, menu bar and new windows appear in the remote session. The Mac’s screen stays on as a second display. When the last client disconnects, the Mac’s screen becomes the main display again and windows return to it.": Translation(
            "程序坞、菜单栏和新窗口显示在远程桌面，本机屏幕保持点亮并作为副屏。最后一个客户端断开后，本机屏幕恢复为主屏，窗口也会移回。",
            "Dock、選單列和新視窗會顯示在遠端桌面，本機螢幕保持開啟並作為副螢幕。最後一個用戶端中斷連線後，本機螢幕恢復為主螢幕，視窗也會移回。",
            "Dock、メニューバー、新しいウインドウがリモート画面に表示され、Mac の画面はサブとして点灯します。最後のクライアントが切断すると、Mac の画面がメインに戻り、ウインドウも戻ります。"),
        "Use all of the client's monitors (experimental)": Translation(
            "使用客户端的所有显示器（实验性）",
            "使用用戶端的所有顯示器（實驗性）",
            "クライアントの全ディスプレイを使う（試験中）"),
        "Using multiple displays in mstsc or Windows App creates one virtual display per client screen at 1×. A single Retina display still uses 2× when HiDPI is enabled.": Translation(
            "在 mstsc 或 Windows App 中启用多显示器后，每台客户端显示器对应一块虚拟屏。多屏会话使用 1 倍缩放。虚拟屏启用 HiDPI 时，单屏视网膜客户端仍可使用 2 倍缩放。",
            "在 mstsc 或 Windows App 中啟用多部顯示器後，用戶端的每部顯示器各對應一部虛擬顯示器。多螢幕連線使用 1 倍縮放。虛擬顯示器啟用 HiDPI 時，單螢幕 Retina 用戶端仍可使用 2 倍縮放。",
            "mstsc や Windows App で複数画面を有効にすると、クライアントの各画面に仮想ディスプレイを 1 台ずつ割り当てます。複数画面では等倍、HiDPI 有効時に Retina 画面が 1 台なら 2 倍で表示します。"),
        "Needs the headless virtual display and “Keep local screen on” below.": Translation(
            "需要先启用虚拟屏，并在下方选择“保持本机屏幕开启”。",
            "請先啟用虛擬顯示器，並在下方選擇「保持本機螢幕開啟」。",
            "仮想ディスプレイを有効にして、下の「Mac の画面をオンのままにする」を選択してください。"),
        "Primary screen (while connected)": Translation("连接期间的主屏", "連線期間的主螢幕", "接続中のメイン画面"),
        "Physical panel": Translation("本机屏幕", "本機螢幕", "Mac の画面"),
        "Keep local screen on": Translation("保持本机屏幕开启", "保持本機螢幕開啟", "Mac の画面をオンのままにする"),
        "Detach — move apps to remote": Translation(
            "断开屏幕，将应用移到远程桌面",
            "中斷螢幕，將 App 移至遠端桌面",
            "切り離してアプリをリモートに移動"),
        "Blank (lockable)": Translation(
            "黑屏（可锁屏）",
            "黑畫面（可鎖定）",
            "黒画面（ロック可）"),
        "Blank (can't lock)": Translation(
            "黑屏（不可锁屏）",
            "黑畫面（無法鎖定）",
            "黒画面（ロック不可）"),
        "Detach/Blank auto-enable the virtual display. “Blank (can't lock)” uses capture — while engaged the Mac CANNOT be locked. “Blank (lockable)” shields with a black window and stays lockable.": Translation(
            "断开屏幕或黑屏时会自动启用虚拟屏。“不可锁屏”模式会独占屏幕，期间无法锁定 Mac。“可锁屏”模式用黑色窗口遮挡屏幕，仍可锁定 Mac。",
            "中斷螢幕或顯示黑畫面時會自動啟用虛擬顯示器。「無法鎖定」模式會獨佔螢幕，期間無法鎖定 Mac。「可鎖定」模式以黑色視窗遮住螢幕，仍可鎖定 Mac。",
            "切り離しと黒画面では仮想ディスプレイが自動的に有効になります。「ロック不可」は画面を占有するため、使用中は Mac をロックできません。「ロック可」は黒いウインドウで画面を覆うため、ロックできます。"),
        "Lock while away (experimental)": Translation("离开时锁屏（实验性）", "離開時鎖定螢幕（實驗性）", "離席時にロック（試験中）"),
        "Screens stay hidden until lock confirmation (about 25 s by default).": Translation(
            "确认锁定后才恢复本机屏幕，默认约需 25 秒。",
            "確認鎖定後才恢復本機螢幕，預設約需 25 秒。",
            "ロックを確認するまで画面を隠します（通常約 25 秒）。"),
        "Automatically unlock a fresh session": Translation(
            "建立新会话时自动解锁",
            "建立新工作階段時自動解鎖",
            "新規セッションで自動的にロック解除"),
        "Needs one of the Detach/Blank modes above.": Translation(
            "需要先在上方选择断开屏幕或黑屏。",
            "請先在上方選擇中斷螢幕或黑畫面。",
            "上で切り離しまたは黒画面を選択してください。"),
        "Lock the Mac when the last client disconnects": Translation(
            "最后一个客户端断开时锁定 Mac", "最後一個用戶端中斷連線時鎖定 Mac", "最後のクライアントの切断時に Mac をロック"),
        "After a 2.5 s reconnect window, anyone at the Mac may see and use your desktop.": Translation(
            "断开 2.5 秒后，本机旁的人可能看到并操作你的桌面。",
            "中斷 2.5 秒後，本機旁的人可能看到並操作你的桌面。",
            "切断から 2.5 秒後、Mac の前にいる人がデスクトップを見たり操作したりできる場合があります。"),
        "Detach locks before wake. Automatic unlock types your password. A fast reconnect or takeover requires manual unlock. Secure input can bypass local filtering.": Translation(
            "断开物理屏模式会在唤醒前锁定 Mac。自动解锁会代为输入密码，快速重连或接管需手动解锁。安全输入可能绕过本机输入过滤。",
            "中斷實體螢幕模式會在喚醒前鎖定 Mac。自動解鎖會代為輸入密碼，快速重新連線或接管需手動解鎖。安全輸入可能略過本機輸入過濾。",
            "切り離し時はスリープ解除前にロックします。自動解除ではパスワードが入力されます。再接続や引き継ぎ時は手動で解除してください。セキュア入力はフィルターを通らない場合があります。"),

        // Input
        "Keyboard": Translation("键盘", "鍵盤", "キーボード"),
        "Layout": Translation("布局", "佈局", "配列"),
        "The client layout is detected automatically. You can override it without changing the Mac’s input source.": Translation(
            "默认自动识别客户端键盘布局，也可手动指定。不会更改 Mac 的输入法。",
            "預設自動偵測用戶端鍵盤佈局，也可手動指定。不會更改 Mac 的輸入方式。",
            "通常はクライアントの配列を自動検出します。手動で指定しても Mac の入力ソースは変わりません。"),
        "Windows shortcuts": Translation("Windows 快捷键", "Windows 快速鍵", "Windows ショートカット"),
        "Remap Ctrl → Cmd (copy/paste etc.)": Translation(
            "将 Ctrl 映射为 Cmd（复制、粘贴等）",
            "將 Ctrl 對應至 Cmd（拷貝、貼上等）",
            "Ctrl を Cmd に割り当てる（コピー、ペーストなど）"),
        "Mouse": Translation("鼠标", "滑鼠", "マウス"),
        "Reverse scroll direction": Translation("反转滚动方向", "反轉捲動方向", "スクロール方向を反転"),
        "For a Mac with natural scrolling on, if remote scrolling comes out backwards.": Translation(
            "Mac 启用自然滚动后，若远程滚动方向相反，请开启此项。",
            "Mac 啟用自然捲動後，若遠端捲動方向相反，請開啟此項。",
            "Mac のナチュラルなスクロールがオンで、リモート操作で逆向きに動く場合に有効にします。"),
        "App switching": Translation("切换应用", "切換 App", "アプリの切り替え"),
        "Option+Tab switches apps": Translation(
            "用 Option+Tab 切换应用",
            "用 Option+Tab 切換 App",
            "Option+Tab でアプリを切り替える"),
        "Option+Q quits apps": Translation("用 Option+Q 退出应用", "用 Option+Q 結束 App", "Option+Q でアプリを終了"),
        "App-switcher HUD overlay": Translation("显示应用切换浮层", "顯示 App 切換浮層", "アプリ切り替え画面を表示"),
        "Un-minimize on Cmd+Tab": Translation(
            "用 Cmd+Tab 恢复最小化窗口",
            "用 Cmd+Tab 還原已縮到最小的視窗",
            "Cmd+Tab で最小化したウインドウを戻す"),
        "Keep Ctrl unmapped in these apps (e.g. editors with an embedded terminal, so Ctrl+C stays SIGINT). Standalone terminals are auto-excluded.": Translation(
            "在以下应用中保留 Ctrl 原有功能。例如，在带内置终端的编辑器中，Ctrl+C 仍发送 SIGINT。独立终端应用会自动排除。",
            "在下列 App 中保留 Ctrl 原有功能。例如，在內建終端機的編輯器中，Ctrl+C 仍會傳送 SIGINT。獨立的終端機 App 會自動排除。",
            "次のアプリでは Ctrl の割り当てを変えません。例えばエディタ内のターミナルで Ctrl+C を押すと従来どおり SIGINT を送信できます。単体のターミナルアプリは自動的に除外されます。"),
        "Add app…": Translation("添加应用…", "加入 App…", "アプリを追加…"),
        "Clear list": Translation("清空列表", "清除列表", "リストを消去"),

        // Redirection
        "The connecting client must also opt in to each redirection.": Translation(
            "每项重定向也需要在连接的客户端上开启。",
            "每項重新導向也需在連線的用戶端開啟。",
            "各リダイレクトは接続元のクライアント側でも有効にしてください。"),
        "Drive": Translation("驱动器", "磁碟機", "ドライブ"),
        "Drive redirection": Translation("驱动器重定向", "磁碟機重新導向", "ドライブのリダイレクト"),
        "The client's drive mounts on the Mac as a real volume (read-write).": Translation(
            "将客户端驱动器挂载为 Mac 上可读写的宗卷。",
            "將用戶端磁碟機掛載為 Mac 上可讀寫的卷宗。",
            "クライアントのドライブを Mac に読み書き可能なボリュームとしてマウントします。"),
        "Smart card": Translation("智能卡", "智慧卡", "スマートカード"),
        "Smart-card redirection": Translation("智能卡重定向", "智慧卡重新導向", "スマートカードのリダイレクト"),
        "Update smart-card handler…": Translation("更新智能卡驱动…", "更新智慧卡驅動程式…", "スマートカードドライバを更新…"),
        "Install smart-card handler…": Translation("安装智能卡驱动…", "安裝智慧卡驅動程式…", "スマートカードドライバをインストール…"),
        "The installed handler is too old. Update it to use smart cards.": Translation(
            "已安装的驱动版本过旧，更新后才能使用智能卡。",
            "已安裝的驅動程式版本過舊，更新後才能使用智慧卡。",
            "ドライバのバージョンが古いため、更新するまでスマートカードは使えません。"),
        "Handler installed": Translation("已安装驱动", "已安裝驅動程式", "ドライバはインストール済みです"),
        "The handler must be installed once (needs admin + a USB trigger device).": Translation(
            "首次安装驱动需要管理员权限和一个用于加载驱动的 USB 设备。",
            "首次安裝驅動程式需要管理員權限和一個用來載入驅動程式的 USB 裝置。",
            "初回はドライバのインストールに管理者権限とドライバの読み込みに使う USB デバイスが必要です。"),
        "Camera": Translation("摄像头", "相機", "カメラ"),
        "Camera redirection": Translation("摄像头重定向", "相機重新導向", "カメラのリダイレクト"),
        "Enable macrdp Camera…": Translation(
            "启用 macrdp Camera…",
            "啟用 macrdp Camera…",
            "macrdp Camera を有効にする…"),
        "Presents the client's webcam as a “macrdp Camera” in Photo Booth / Zoom / FaceTime. The system extension must be enabled once.": Translation(
            "在 Photo Booth、Zoom 和 FaceTime 中以“macrdp Camera”显示客户端摄像头。首次使用需启用系统扩展。",
            "在 Photo Booth、Zoom 和 FaceTime 中以「macrdp Camera」顯示用戶端相機。初次使用需啟用系統延伸功能。",
            "Photo Booth、Zoom、FaceTime でクライアントのカメラが「macrdp Camera」として表示されます。初回のみシステム機能拡張を有効にしてください。"),
        "Show “macrdp Microphone” only during a session": Translation("仅在会话期间显示“macrdp Microphone”", "僅在工作階段期間顯示「macrdp Microphone」", "セッション中のみ「macrdp Microphone」を表示"),
        "Update macrdp Microphone to use this.": Translation("请先更新 macrdp Microphone。", "請先更新 macrdp Microphone。", "macrdp Microphone を更新してください。"),
        "Show the device during redirection or recording. This takes effect immediately. Some apps may need to select it again.": Translation("仅在麦克风重定向或录音期间显示设备。立即生效，部分应用可能需要重新选择设备。", "僅在麥克風重新導向或錄音期間顯示裝置。立即生效，部分 App 可能需要重新選擇裝置。", "転送中または録音中のみデバイスを表示します。すぐに反映されます。一部のアプリでは再選択が必要です。"),
        "Microphone": Translation("麦克风", "麥克風", "マイク"),
        "Microphone redirection": Translation("麦克风重定向", "麥克風重新導向", "マイクのリダイレクト"),
        "Update macrdp Microphone…": Translation(
            "更新 macrdp Microphone…",
            "更新 macrdp Microphone…",
            "macrdp Microphone を更新…"),
        "Install macrdp Microphone…": Translation(
            "安装 macrdp Microphone…",
            "安裝 macrdp Microphone…",
            "macrdp Microphone をインストール…"),
        "Remove…": Translation("移除…", "移除…", "削除…"),
        "Driver not installed": Translation("尚未安装驱动程序", "尚未安裝驅動程式", "ドライバ未インストール"),
        "Driver installed. A newer version is available.": Translation(
            "驱动程序已安装，此版 macrdp 附带更新版本。",
            "驅動程式已安裝，此版 macrdp 隨附更新版本。",
            "ドライバはインストール済みです。この macrdp に新しいバージョンが含まれています。"),
        "Driver installed": Translation("已安装驱动程序", "已安裝驅動程式", "ドライバはインストール済みです"),
        "Use the client’s microphone as “macrdp Microphone” in Zoom, FaceTime and QuickTime. Installing the driver requires an administrator. Core Audio restarts, briefly interrupting sound. Other accounts on this Mac can listen to the live stream.": Translation(
            "在 Zoom、FaceTime 和 QuickTime 中以“macrdp Microphone”显示客户端麦克风。首次安装驱动程序需要管理员权限。安装时会重启 Core Audio，声音会短暂中断。这台 Mac 上的其他账户也可收听实时音频。",
            "在 Zoom、FaceTime 和 QuickTime 中以「macrdp Microphone」顯示用戶端麥克風。首次安裝驅動程式需要管理員權限。安裝時會重新啟動 Core Audio，聲音會短暫中斷。這台 Mac 上的其他帳號也能收聽即時音訊。",
            "Zoom、FaceTime、QuickTime でクライアントのマイクが「macrdp Microphone」として表示されます。初回は管理者権限でドライバをインストールします。Core Audio が再起動し、一時的に音声が途切れます。この Mac のほかのアカウントも配信中の音声を聞くことができます。"),

        // Advanced
        "UDP multitransport": Translation("UDP 多传输", "UDP 多重傳輸", "UDP マルチトランスポート"),
        "Offer UDP multitransport": Translation("允许使用 UDP 多传输", "允許使用 UDP 多重傳輸", "UDP マルチトランスポートを許可"),
        "Move video onto UDP (experimental, clean link only)": Translation(
            "通过 UDP 发送视频（实验性，仅适用于稳定网络）",
            "透過 UDP 傳送影片（實驗性，僅適用於穩定網路）",
            "UDP でビデオを送信（試験中、安定回線のみ）"),
        "Moving video onto the reliable UDP tunnel helps on a clean, low-latency link. Under packet loss the picture can stall for a few seconds until it moves back to TCP. Auto-enables H.264. High-latency links never get UDP.": Translation(
            "在低延迟且稳定的链路上，使用可靠 UDP 隧道可改善视频传输。发生丢包时，画面可能停顿几秒后才切回 TCP。此项会自动启用 H.264。高延迟链路不会使用 UDP。",
            "在低延遲且穩定的網路上，使用可靠 UDP 通道可改善影片傳輸。發生封包遺失時，畫面可能停頓幾秒後才切回 TCP。此選項會自動啟用 H.264。高延遲網路不會使用 UDP。",
            "安定した低遅延の回線では、再送機能付き UDP トンネルによって映像転送を改善できます。パケット損失時は TCP に戻るまで数秒間、映像が止まることがあります。H.264 が自動的に有効になります。遅延の大きい回線では UDP を使いません。"),
        "Diagnostics": Translation("诊断", "診斷", "診断"),
        "Live statistics endpoint": Translation("实时统计接口", "即時統計介面", "リアルタイム統計用ソケット"),
        "Show live video bitrate, link RTT and frame rate in Status. Only your account can read the private socket. Nothing is written to disk. Click Apply to enable.": Translation(
            "在“状态”中查看实时视频码率、网络往返延迟和帧率。统计数据通过仅你的账户可读取的私有套接字提供，不写入磁盘。点击“应用”后生效。",
            "在「狀態」中查看即時影片位元率、網路往返延遲和影格率。統計資料透過只有你的帳號可讀取的私有通訊端提供，不會寫入磁碟。按「套用」後生效。",
            "「状態」でビデオのビットレート、往復時間、フレームレートを確認できます。自分のアカウントのみが読み取れる専用ソケットを使い、ディスクには書き込みません。「適用」で有効になります。"),
        "Local relay": Translation("本机中继", "本機轉送", "ローカル中継"),
        "Accept connections from a local relay": Translation(
            "接受本机中继转发的连接",
            "接受本機轉送的連線",
            "この Mac の中継サービスからの接続を許可"),
        "A tunnel or reverse proxy on this Mac can forward connections and report each client’s real address for sign-in limits and the audit log. Only your account can access the private socket. Click Apply to enable.": Translation(
            "供这台 Mac 上的隧道或反向代理使用。它们通过仅你的账户可访问的私有套接字转发连接，并向 macrdp 报告客户端真实地址，用于登录限制和审计日志。点击“应用”后生效。",
            "供這台 Mac 上的通道或反向代理伺服器使用。它們透過只有你的帳號可存取的私有通訊端轉送連線，並向 macrdp 回報用戶端實際位址，供登入限制和稽核記錄使用。按「套用」後生效。",
            "この Mac のトンネルやリバースプロキシ用です。自分のアカウント専用のソケットで接続を転送し、ログイン制限や監査ログに使うクライアントの実際のアドレスを macrdp に伝えます。「適用」で有効になります。"),
        "Extra flags": Translation("附加参数", "額外參數", "追加オプション"),
        "e.g. --bitrate 6": Translation("例如 --bitrate 6", "例如 --bitrate 6", "例 --bitrate 6"),
        "Passed verbatim to the server for anything not covered above.": Translation(
            "在此填写其他选项。内容将原样传给服务端。",
            "在此填寫其他選項。內容將原樣傳給伺服器。",
            "ここに入力した追加オプションはそのままサーバに渡されます。"),
        "Edit config.env directly…": Translation(
            "直接编辑 config.env…",
            "直接編輯 config.env…",
            "config.env を直接編集…"),
        "Open Logs": Translation("打开日志", "打開記錄", "ログを開く"),

        // Permissions
        "Permissions": Translation("权限", "權限", "アクセス権"),
        "Refresh status": Translation("刷新状态", "更新狀態", "状態を更新"),
        "The server reports its own permissions. Use the setup guide to add macrdp.app.": Translation(
            "此处显示服务端报告的权限。请通过向导将 macrdp.app 添加到权限列表。",
            "這裡顯示伺服器回報的權限。請透過設定指南將 macrdp.app 加入權限列表。",
            "サーバ自身が報告したアクセス権です。設定ガイドから macrdp.app を許可リストに追加できます。"),

        // Status
        "Server": Translation("服务", "伺服器", "サーバ"),
        "Running (PID %@)": Translation("运行中（PID %@）", "執行中（PID %@）", "実行中（PID %@）"),
        "Stopped": Translation("已停止", "已停止", "停止中"),
        "Uptime": Translation("运行时长", "執行時間", "稼働時間"),
        "Memory": Translation("内存", "記憶體", "メモリ"),
        "%@ MB (%@% of RAM)": Translation("%@ MB（占总内存的 %@%）", "%@ MB（佔總記憶體的 %@%）", "%@ MB（メモリ全体の %@%）"),
        "Client": Translation("客户端", "用戶端", "クライアント"),
        "connected": Translation("已连接", "已連線", "接続中"),
        "Address": Translation("地址", "位址", "アドレス"),
        "Windows build": Translation("Windows 内部版本", "Windows 組建", "Windows ビルド"),
        "No client connected.": Translation("暂无客户端连接。", "目前沒有用戶端連線。", "接続中のクライアントはありません。"),
        "Server not running.": Translation("服务未运行。", "伺服器未執行。", "サーバが停止しています。"),
        "Video (H.264)": Translation("视频（H.264）", "影片（H.264）", "ビデオ（H.264）"),
        "Frame rate": Translation("帧率", "影格率", "フレームレート"),
        "Link RTT": Translation("网络往返延迟", "網路往返延遲", "往復時間（RTT）"),
        "Standing queue": Translation("排队延迟", "排隊延遲", "キューの待ち時間"),
        "Frames sent": Translation("已发送帧数", "已傳送影格數", "送信フレーム数"),
        "Turn on “Live statistics endpoint” in Advanced (then Apply) to see bitrate, link RTT and frame-rate here. Shown only over H.264.": Translation(
            "在“高级”中开启“实时统计接口”并点击“应用”，即可查看码率、网络往返延迟和帧率。仅支持 H.264 会话。",
            "在「進階」中開啟「即時統計介面」並按「套用」，即可查看位元率、網路往返延遲及影格率。僅支援 H.264 連線。",
            "「詳細」で「リアルタイム統計用ソケット」をオンにして「適用」をクリックすると、ビットレート、往復時間、フレームレートが表示されます。H.264 接続時のみ利用できます。"),
        "%@ Mbps (ceiling %@)": Translation("%@ Mbps（上限 %@）", "%@ Mbps（上限 %@）", "%@ Mbps（上限 %@）"),

        // About
        "Version %@": Translation("版本 %@", "版本 %@", "バージョン %@"),
        "Server running (PID %@)": Translation("服务正在运行（PID %@）", "伺服器執行中（PID %@）", "サーバは実行中です（PID %@）"),
        "Server installed and stopped": Translation("服务已安装，当前已停止", "伺服器已安裝，目前已停止", "サーバはインストール済みで停止中です"),
        "Server not installed": Translation("尚未安装服务", "尚未安裝伺服器", "サーバはインストールされていません"),
        "Native RDP server for macOS.\n\nRDP clients connect over TLS to your Mac and get the desktop with keyboard, mouse, clipboard and audio, plus optional H.264 video, headless virtual displays, and drive, smart-card, camera and USB redirection.": Translation(
            "适用于 macOS 的原生 RDP 服务。\n\nRDP 客户端通过 TLS 连接到这台 Mac，可使用远程桌面、键盘、鼠标、剪贴板和音频。还可选用 H.264 视频、无头虚拟屏，以及驱动器、智能卡、摄像头和 USB 重定向。",
            "適用於 macOS 的原生 RDP 伺服器。\n\nRDP 用戶端透過 TLS 連接這台 Mac，可使用遠端桌面、鍵盤、滑鼠、剪貼板和音訊。另支援 H.264 影片、無實體螢幕的虛擬顯示器，以及磁碟機、智慧卡、相機和 USB 重新導向。",
            "macOS 用のネイティブ RDP サーバです。\n\nRDP クライアントから TLS 経由でこの Mac に接続し、デスクトップ、キーボード、マウス、クリップボード、オーディオを利用できます。H.264 ビデオ、ヘッドレス仮想ディスプレイ、ドライブ、スマートカード、カメラ、USB のリダイレクトにも対応します。"),
    ]
}
