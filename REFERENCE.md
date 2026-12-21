# Only Tunnel 参考与验收记录

## 本地程序包

使用 reverse-engineer-anything 的 REA CLI 7.2.0 对本机 Termius resources/app.asar 执行静态清单分析。仅选择 package.json，结构模式，完整本地证据保存在已忽略的 app-evidence.json，不加入发布包。

- Evidence ID `ev_1b7bb4a4fbf266541101b191a49500e2e091c28d484a30c1ad23bda9fb85bd29`
- ASAR SHA-256 `521e816f26e544d6ba9b70bd52de5a04241ea052494877463b7e858cd513c05f`
- 清单中可见 ui-process/assets/SftpSettings-63d9f877.js 与 @termius/node-pty 资源。高可信度仅限资源存在。REA 报告打包后签名的 winpty-agent.exe 与清单摘要不一致，使用 record-and-continue 保留差异，没有运行该组件。
- 未选择的 5773 个文件没有逐个进行语义分析。未检查 Termius 用户数据，未验证其运行时 SFTP 并发上限。独立面板、文件转发与 Agent API 源于本项目需求。

## 配色

从用户提供的两张截图统计主要实色。主机页顶栏 #282B3D，工具栏 #F7F9FA，主区 #EDF1F2，卡片 #FFFFFF，选中态 #E6EBED，图标 #004878、#EFA720、#CE0056、#E95420。会话页底色 #141729，标签 #202436，选中标签 #173636，文字 #21B568。卡片图标按名称确定颜色，不推断远端操作系统。终端 ANSI 转义可改变实际文字颜色。

## 验证边界

Windows Release 和隔离的 WebView2 桌面测试覆盖了真实 SSH/SFTP 协议、两条独立连接和提示词的 PowerShell 发现与状态调用。tests/integration.py 与 tests/ui.mjs 为复现入口。使用独立回环服务，未访问截图中的真实主机。桌面测试拦截复制内容，未改动系统剪贴板。未验证公网延迟、生产主机策略、第三方 AI 的实际权限配置和长时间大文件传输。
