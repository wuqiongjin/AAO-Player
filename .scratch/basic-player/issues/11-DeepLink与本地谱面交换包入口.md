# 11: Deep Link 与 `.aaopkg` 本地谱面交换包入口

- **Type**: `feature`
- **Status**: `open`
- **Blocked by**: `02`, `08`, `09`, `10`
- **Milestone**: M3

## 目标

在 V1 就将自定义 URL Scheme（`aaoplayer://`）与本地谱面交换包（`.aaopkg` / `.zip`）做成一等入口，兼顾离线传谱分享与未来「AAO Editor 移动端」离线秒拉起试玩并一键返回的生态联动。

## 范围

1. **URL Scheme / Deep Link 注册**：
   - Android `AndroidManifest.xml` 与 iOS `Info.plist` 注册 `aaoplayer://` 协议及 `.aaopkg` 文件关联（Open In / 分享菜单直达）；
   - 支持三类路由：
     - `aaoplayer://play?package=<fileUri>&start=<sec>&returnUrl=<scheme>`（拉起即进入试玩，结算或退出时若带合法 `returnUrl` 可一键跳转回调用方 App）；
     - `aaoplayer://lan?host=...&port=...&token=...`（直达局域网配对）；
     - `aaoplayer://source?url=<manifestUrl>`（一键打开新增资源来源确认弹窗）。
2. **`.aaopkg` 本地交换包规范与解析**：
   - 标准 ZIP 封装：`meta.json`（标题/歌手/谱师署名/难度/等级/时长/规则版本）+ `chart.json` + 可选 `audio.*` + 可选 `cover.*`；
   - 校验压缩包大小、路径穿越（Zip Slip 防护）与字段合法性；导入后可选择「立即试玩」或「存入离线曲库」。

## 锁测 / 验证

- 单测：三类 Deep Link 参数校验、`.aaopkg` 正常解析与恶意 Zip Slip / 缺 `chart.json` / 超大文件拦截测试。
- 真机验证：通过系统文件管理器 / 聊天软件点开 `.aaopkg` 文件拉起 AAO Player 并成功游玩；通过浏览器/ADB/iOS 快捷指令触发 `aaoplayer://` 链接验证冷启动与热启动均可正确路由。

## Comments
