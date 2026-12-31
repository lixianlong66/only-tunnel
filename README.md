# Only Tunnel 0.1.10

Windows x64 本地 SSH 工作台。Rust 负责 SSH、SFTP、本地转发、DPAPI 和 Agent-First Tool API，Tao / Wry 与 WebView2 承载离线界面，xterm.js 渲染终端。运行时无需 Node、Python 或 MCP。

## 开始使用

**AI 助手** 使用独立的 Only Agent SDK。启动 Only TeleAgent 0.2.1，点击 Only Tunnel 右上角机器人图标或按 Ctrl+Shift+J，点击「请求配对」。核对两端验证码和应用名 `only-tunnel`，在消息中心允许。已添加的应用不需要重复创建。也可以在消息中心的「应用接入」复制该应用的令牌，点击侧栏「从剪贴板导入令牌」。旧版中心 0.2.0 仅支持导入。请不要使用飞书 App Secret 或 Only Tunnel 自己的 Tool API 令牌。

从主机卡片悬停按钮或当前 SSH 终端打开助手，会附上主机 ID。可点击上下文右侧的叉号移除。名称仅用于本地预览，应用不自动上传地址、账号、密码、密钥、剪贴板或终端输出。Ctrl+Enter 发送，Esc 收起。任务经飞书发给 TeleAgent，技能字段为 `only-tunnel`，需要 TeleAgent 已能使用对应技能才能操作主机。侧栏仅保留当前窗口内的任务状态，完整记录以消息中心为准。不会自动把回复写入 SSH 终端。

双击 only-tunnel.exe。系统需要 Microsoft Edge WebView2 Runtime。只允许同一 Windows 用户同时运行一个实例。

可拖动顶部标签栏空白处移动窗口，双击切换最大化，右上角提供窗口控制。点击「新建分组」可先创建空分组。进入分组后可重命名或移除，移除分组会保留主机。新建或编辑主机可选择已有分组，也可以直接输入新名称。

1. 在「主机」点击「新建主机」，输入地址、端口、用户名及密码，或填写本地私钥路径和对应口令。保存时需能访问该服务器。通过管理员或独立可信渠道核对 SHA256 主机密钥指纹后再确认。密钥变化会阻止认证，核实后可重新建档。
2. 双击主机卡片打开终端，悬停可编辑、删除或打开 SFTP。终端标签、文件面板在页面切换时保留。命令片段可以插入当前终端，多行内容可能立即执行。
3. 在 SSH 页点击「打开 SFTP」可在右侧显示同一主机的目录。优先复用该主机已打开的面板，没有时自动连接并进入远端默认目录。收起不会断开文件连接。如需断开，请进入 SFTP 页面关闭对应面板。在「SFTP」重复点击「连接主机」。每个面板独占一条 SSH 连接和一个当前目录。可重复打开同一主机。面板较多时水平滚动。
4. 双击目录进入，双击 UTF-8 文本编辑。单击文件可在底栏下载、复制到另一面板、重命名或删除。跨主机复制经本机内存转发到目标面板当前目录。下载、跨面板复制和默认 API 上传均拒绝覆盖已有文件。编辑保存允许确认后覆盖。传输中断可能留下不完整文件，请核验后处理。
5. 「端口转发」提供本地 TCP 转发。仅绑定 127.0.0.1，目标地址从 SSH 主机访问。本机其他进程也可以访问监听端口。关闭窗口结束所有连接，删除主机记录不会主动关闭已打开的会话。

## SFTP 菜单与文件上传

全局关闭 WebView2 默认菜单。终端和编辑器保留右键粘贴。右键文件可打开、选择打开方式、复制到目标目录、重命名、删除、刷新、新建目录或编辑权限。打开方式包括内置文本编辑器、十六进制预览（前 4 KiB）和适用的压缩包浏览器。目录菜单省略前两项。权限支持勾选读写执行位或输入三至四位八进制值，服务器需支持 SETSTAT。复制目录包含子目录和空目录，拒绝链接、特殊文件和超过十万项的目录树。删除目录仅支持空目录。

从 Windows 资源管理器拖入一个或多个普通文件，或点击「上传」多选文件，按顺序上传到目标面板当时显示的目录。遇到同名项时可停止本批、跳过当前项、替换普通文件或保留两份（自动编号）。关窗或 Esc 停止本批，不撤销已完成的上传。替换会先在同目录写入临时文件，保留原文件的普通权限位，再改名切换。需要所在目录有创建、重命名和删除权限。替换不是原子操作，属主、ACL 等可能改变。断线时请核查目标文件和 .only-tunnel- 开头的临时文件或备份。

## SFTP 传输与重连

上传、下载和跨面板复制单独连接，传输期间可继续浏览目录。面板底部显示文件名、已传输大小、总大小和百分比。收起侧栏不会中止传输。Agent 可在另一个请求中通过 app.state 的 transfers 查询进行中的任务。传输失败可能留下部分文件，重试前请核对目标文件。

重新展开 SSH 侧栏时刷新目录。目录读取遇到连接错误时自动重连一次，也可点击面板顶部的插头按钮手动重连。不会自动重放写操作。SSH 断开后点击「重新连接」在原标签发起新登录，保留历史输出、侧栏和最小化草稿，远端 shell 的工作目录和运行状态由服务器决定。

## SSH 终端外观

打开 SSH 终端，点击右上角调色板按钮。字体、字号（9–40）、行高（1–2）、光标样式、闪烁和 10 套主题对所有 SSH 会话即时生效。面板显示「已自动保存」后，重启会自动恢复。点击面板顶部的复位按钮可恢复默认值。外观设置随本机保管库保存，不改变远程服务器或文件编辑器的配置。

程序内置 Source Code Pro，字体下拉框还会列出检测到的常用等宽字体。打开外观面板会暂时隐藏右侧 SFTP，再次点击调色板或关闭面板即可恢复原目录。

## SSH 和编辑器剪贴板

鼠标选中文字后自动复制到 Windows 剪贴板。右键在终端粘贴，编辑器右键替换选区或在点击位置插入文本。SSH 支持 Ctrl+V 和 Ctrl+Shift+V。Ctrl+C 有选区时复制，无选区时仍发送中断。SSH 粘贴含换行或控制字符时先确认。原生读写剪贴板仅供桌面交互，不作为 HTTP 工具开放。

## 远程代码编辑

从 SSH 右侧打开的文件最小化后，只在当前 SSH 会话底栏「插入片段」左侧显示。切换会话时自动隐藏，切回来即可恢复。同一主机的多个终端也各自保留标签。从独立 SFTP 页面打开的文件和已关闭 SSH 会话遗留的草稿，可在非终端页面底部状态栏恢复。橙色圆点表示尚未保存。最小化仅在内存中保留草稿，不会写回主机。请在断开对应 SFTP 面板或退出程序前保存修改。

从 SSH 右侧或 SFTP 面板双击文件。编辑器用 SFTP 读取 UTF-8 文本到内存，应用不主动创建本地文件副本。可编辑上限 32 MiB（UTF-8 编码后的字节数，含 BOM 和换行）。超过约 400 万字符时默认用纯文本模式，可手动切换高亮。保存时直接写入远端，已有文件先确认，再对照打开时的内容，若远端已变化则停止写入。此检查无法排除核对后到写入之间的并发修改，断线也可能造成部分写入。重要配置请先备份。

- Ctrl+F 查找，Ctrl+H 替换，支持正则、全字匹配及大小写选项。Ctrl+G 跳转行，Ctrl+S 保存。
- Shift+Alt+F 用 Prettier 离线格式化 YAML、JSON、JSONC、JavaScript、TypeScript、HTML、CSS、SCSS、Markdown。可用 Ctrl+Z 撤销，格式化本身不会写入远端。
- 右下角切换语言。CodeMirror 6 支持行号、折叠、语法高亮和自动换行，Shell、Python、Java、SQL、XML 等模式仅提供编辑和高亮。
- 保留 UTF-8 BOM。换行按原文件选择 CRLF 或 LF，混合换行统一为 CRLF。未保存时关闭编辑器会询问是否放弃。

## 远程压缩包

从独立 SFTP 面板或 SSH 右侧双击 ZIP、JAR、WAR、EAR、TAR、TAR.GZ、TGZ、GZ。点击目录进入，搜索框可按路径在整个包里查找。选择 UTF-8 文件后使用原编辑器。二进制文件显示前 4 KiB 的十六进制预览，不能反编译或修改 Java 字节码。

编辑后按 Ctrl+S，确认新包名称，再点击「另存新包」。程序重新读取源包并核对版本，在内存里重建并核验修改条目和条目数量，再上传到远端同一目录。源包和已有同名文件不会被覆盖。一次另存只改变一个条目，继续修改其他文件时请打开刚保存的新包。传输中断可能留下不完整的新包。ZIP 扩展元数据可能变化，部署前请自行验证应用兼容性。

- 输入和输出包各限 128 MiB，最多 50000 个条目，GZip 展开后上限 256 MiB，单个打开的条目上限 32 MiB。每次列目录、读取条目或保存都会经 SFTP 读取整个包，内存和网络消耗随包大小增加。
- ZIP 系列支持 Store 和 Deflate。检测到签名文件、加密条目或启动前缀时禁用另存。签名标记检查不验证签名。链接、特殊条目和加密内容不能打开。暂不支持 7z、RAR 或直接编辑嵌套包。
- 归档不解压到本机目录，也不调用远程 shell。文本和二进制分类依据 UTF-8 解码与空字节检查。

## Agent-First Tool API

在「Agent 工具」查看 37 项工具、参数与完整提示词，点击「复制提示词」交给可在同一 Windows 用户下运行 PowerShell 的可信 AI。仅能聊天、无本机执行权限的 AI 无法直接访问本机回环接口。

应用启动时监听随机回环端口。%LOCALAPPDATA%\OnlyTunnel\agent.json 包含当前 url 与随机 token，重启轮换，正常关闭窗口时移除。不要分享此文件。能读取它的进程具有全部工具权限，包括远程执行命令、读取终端输出和传输本地文件。提示词本身不包含 token。confirm 是调用参数，不能代替人工权限隔离。请只向可信程序授予本机访问权限。

```powershell
$s = Get-Content -Raw "$env:LOCALAPPDATA\OnlyTunnel\agent.json" | ConvertFrom-Json
$h = @{Authorization="Bearer $($s.token)"}
Invoke-RestMethod "$($s.url)/v1/tools" -Headers $h
function Invoke-OnlyTunnel($name,$arguments=@{}) {
  $body = @{name=$name;arguments=$arguments} | ConvertTo-Json -Depth 12 -Compress
  Invoke-RestMethod "$($s.url)/v1/call" -Headers $h -Method Post -ContentType "application/json; charset=utf-8" -Body ([Text.Encoding]::UTF8.GetBytes($body))
}
$state = Invoke-OnlyTunnel app.state
$state.result.hosts | Select-Object id,label
```

GET /v1/tools 返回工具名到中文说明及参数的映射。POST /v1/call 接受 name 和 arguments，请求体上限 96 MiB（含 JSON 转义）。检查响应 ok，再读取 result 或 error。拒绝跨源浏览器请求。工具名及页面状态均与桌面共享。命令行参数 --headless 可只启动 API。

- host.probe 仅读取指纹，host.save 需要已核实的 fingerprint。主机 ID 传给 terminal.open、sftp.open、forward.open 的 host。app.state 返回的主机不含 secret，但片段、会话输出和路径可能敏感。
- terminal.write 发送原始文本，执行命令请附回车。terminal.read 从 cursor 增量读取，按返回的 cursor 继续。保留约 2 MiB 输出，truncated 提示早期数据已丢失，base64 保留原始字节。
- sftp.open 返回独立面板 id。建议始终使用绝对路径。sftp.copy 的 id 与 target 分别为源和目标面板 ID，path 与 dest 均为完整文件名。同一面板的目录请求串行处理，传输独立连接。
- sftp.upload 的 conflict 默认为 fail。ask 遇到同名项时返回 conflict 和 replaceable，否则直接上传。duplicate 自动编号，replace 仅在授权后使用。sftp.preview 提供十六进制预览，sftp.chmod 的 mode 为八进制字符串。
- sftp.read 同时返回 text 和 revision。覆盖时建议传 overwrite=true 和原 revision。returnRevision=true 可取得写入后的版本。
- archive.list 传 id、path，返回 entries、revision 和 readonly。archive.read 再传 entry 和 revision 读取内容。archive.save 使用相同参数，另传 text 和同目录新包的完整 dest 路径，必须提供源包 revision。
- group.create 接收 label，group.rename 接收 label 和 newLabel，group.delete 接收 label 与 confirm=true。app.state 的 groups 包含空分组。
- app.view 传入 page=terminal、终端 id 和同主机 SFTP 面板 pane 可展开右侧目录。pane 为 null 时收起。
- app.view 可切换 hosts、terminal、sftp、snippets、forward、agent。终端可指定 id。终端和 SFTP 可在后台独立运行。
- appearance.get 返回 current、defaults、候选字体和主题列表。appearance.set 支持部分更新，例如 `Invoke-OnlyTunnel appearance.set @{fontFamily='Source Code Pro';fontSize=18;theme='Tunnel Dark'}`，传 reset=true 可恢复默认。

保管库 %LOCALAPPDATA%\OnlyTunnel\vault.dat 使用当前用户 Windows DPAPI 加密。私钥仍位于原路径，不会复制进保管库。数据只在本机保存。

## 构建与测试

需要同级目录 `../only-agent-sdk`、Rust MSVC、Visual Studio C++ 工具链、Perl、NASM、Node。协议测试需要安装 Paramiko 的 Python，桌面测试需要 Edge 与 PowerShell 7，侧栏模拟测试使用 Chrome。

```powershell
npm ci
node bundle.mjs
cargo build --release --locked
node tests/ui.mjs
node tests/agent.mjs
python -X utf8 tests/integration.py --desktop
python -X utf8 package-release.py
```

协议测试使用临时配置目录和两个本机 Paramiko 端点，使用生成的 RSA 密钥和随机密码。测试服务器只回显 PTY 及转发通道数据，不执行实际 Shell 命令。桌面测试在独立 WebView2 配置中启动临时调试端口，拦截剪贴板写入以免修改系统剪贴板。

## 范围

当前支持单文件传输和不超过 32 MiB 的 UTF-8 文本预览。不含目录递归传输、断点续传、云同步、团队共享、串口、跳板链、远程或动态端口转发。未签名，未做生产环境验收。
