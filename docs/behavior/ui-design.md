# UI 设计与交互开发规范（Electron）

本文件是 `ui-electron/renderer/` 的权威 UI 开发与验收手册，与根目录 [AGENTS.md](../../AGENTS.md) 第 3、4 节及自动化契约测试（`ui-electron/test/perf-contract.test.js`、`ui-electron/test/spring-motion.test.js`、`build/check-perf-budget.ps1`）绑定。[electron-shell.md](electron-shell.md) 描述窗口与业务流程，所有视觉层级、像素尺寸、物理反馈与弹簧动效实现均以本文件为准。

---

## 1. 视觉层级与表面系统

界面遵循 Apple 流体桌面层次：通过**表面明度、阴影权重、字重字号与语义色**自然拉开主次，而不是堆砌边框或装饰动画。

### 1.1 三层表面与颜色令牌

| 层级 | 用途 | 浅色（`styles.css`） | 暗色（`theme.css`） | 约束 |
|---|---|---|---|---|
| **L0 画布底层** | 页面背景渐变 | `#f5f5f7` → `#ededf1`（轻径向氛围光） | `#141416` → `#19191c`（Apple 石墨灰） | 禁止铺满高饱和渐变干扰读数 |
| **L1 辅助参考层** | 左侧信息侧栏 `.side .panel` | `--panel-side: rgba(255, 255, 255, 0.78)` + `--shadow-xs` | `--panel-side: rgba(30, 30, 34, 0.78)` + `--shadow-xs` | 刻意弱于右侧主卡片，避免抢夺视线；禁用 `backdrop-filter` |
| **L2 主交互内容层** | 游戏卡片 `.gcard`、资产卡片 `.asset-card`、表单面板 | `--card: #ffffff` + `--shadow` + `--card-inset` | `--card: #1e1e21` + `--shadow` + `--card-inset` | 第一视觉焦点；内部子块（如 `.about-link`、`.asset-file-row`）使用 `--field` 无阴影平铺，**禁止面板内再套带重阴影的 `.panel`** |
| **L3 浮动玻璃层（白名单）** | 仅限 `.nav`、`.select-menu`、`.modal`、`.toast`、`.global-progress` | `--glass-bg` / `--glass-bg-strong` + `backdrop-filter` | `--glass-bg` / `--glass-bg-strong` + `backdrop-filter` | **严禁向白名单外的任何选择器添加 `backdrop-filter`**；软件渲染（`data-sw-render="1"`）与 `prefers-reduced-transparency: reduce` 下必须自动回退为实色 `--card` |

语义色（浅色 / 暗色）：
- 主文字 `--ink`：`#1d1d1f` / `#f5f5f7`；次文字 `--muted`：`#6e6e73` / `#98989d`；分割线 `--line`：`rgba(0,0,0,0.085)` / `rgba(255,255,255,0.095)`。
- 强调色 `--accent`：`#007aff` / `#0a84ff`；成功 `--success`：`#248a3d` / `#30d158`；警告 `--warn`：`#b25000` / `#ff9f0a`；危险 `--danger`：`#d70015` / `#ff6961`。

### 1.2 光学排版标尺

系统字体栈：`-apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display", "PingFang SC", "Segoe UI Variable Text", "Microsoft YaHei UI", system-ui, sans-serif`；路径、哈希与日志使用 `"SF Mono", "Cascadia Mono", Consolas, monospace`。所有版本号、计数、百分比、大小与时间必须启用 `font-variant-numeric: tabular-nums`。

| 角色 | 选择器 | 字号 | 字重 | 字距 / 行高 | 颜色 |
|---|---|---|---|---|---|
| 页面主标题 | `.listhead h1`, `.page-head h1` | **23px**（全站统一，禁止各页混用） | `700` | `-0.024em` / `1.22` | `--ink` |
| 弹窗标题 | `.modal-head h2` | `22px`（`--text-xl`） | `700` | `-0.022em` / `1.25` | `--ink` |
| 关于页大版本号 | `.about-version` | `20px` | `700` | `-0.02em` | `--ink` |
| 卡片主标题 | `.gname`, `.asset-name` | `15.5px`（`--text-lg`） | `650` | `-0.015em` | `--ink` |
| 卡片/主区小节标题 | `.ctitle` | `14px`（`--text-md`） | `650` | `-0.015em` | `--ink` |
| 侧栏/区块引导标题 | `.side .ctitle`, `.assets-section > .ctitle` | `13px`（`--text-sm`） | `650` | `0.005em`–`0.01em` | `--muted` |
| 正文与设置主标签 | `body`, `.about-page .kv2 > span` | `14px`（`--text-md`） | `400` / `550` | `1.45`–`1.5` | `--ink` |
| 副说明、键值标签 | `.hint`, `.kv2`, `.sub` | `13px`（`--text-sm`） | `400` | `1.5`–`1.55` | `--muted` |
| 徽章、路径、小型胶囊 | `.badge`, `.chip`, `.gpath` | `12px`（`--text-xs`） | `600` / `650`（路径 `400`） | `1.4` | 语义色 / `--muted` |

### 1.3 按钮与操作权重

采用类 macOS 精工渐变斜边实体按钮（`styles.css` + `theme.css`）：
- **每区仅一个焦点主操作**：绿色 `.btn.success` / `.btn.scan`（部署、扫描游戏、检查更新、导出诊断包）或蓝色 `.btn.primary`（应用伪装、在线下载、导入模型）。
- **中性次操作**：默认 `.btn`（配置、添加游戏、刷新、打开目录）。
- **破坏性操作**：`.btn.danger` / `.btn.restore-all`（还原、移除、回退内置版、一键还原），浅红微底 + 鲜明红边与红字，明确警示但不喧宾夺主。
- **禁用态**：仅降透明度 `opacity: .42`，清除阴影，禁止按压缩放。

---

## 2. 页面布局与像素对齐规范

任何新增页面、卡片、工具栏或弹窗必须严格落齐以下基准尺寸与网格脊线：

| 区域 | 基准尺寸与规则 |
|---|---|
| **顶栏右侧控件** | 语言下拉（`.select-wrap-lang .select-trigger`）、日/月主题钮（`.theme-toggle`）、窗口三键（`.window-btn`）高度统一 **`32px`**，保证同一水平中线。 |
| **左右主布局** | `.layout` 固定左侧 **`332px`**（`<=980px` 收缩至 `272px`）+ 右侧 `minmax(0, 1fr)`，列间距 `20px`（`--space-5`）。 |
| **页面头部** | 列表页与普通页（含打赏页）统一用 `<header class="listhead"><div class="lh-text"><h1>...</h1><div class="sub">...</div></div>...</header>`，禁止把 `<h1>` 和 `<p>` 直接放进 `justify-content: space-between` 导致副标题飞到右侧。居中表单页（关于页）的 `.about-page > .page-head` 与 `.form-panel` 统一 `max-width: 760px; margin-inline: auto;` 左缘对齐。 |
| **游戏与资产卡片** | 封面 `52×70px`（圆角 `11px`）；操作区 `.gactions` / `.asset-actions` 顶部轻分割线；同行 `.btn.small` 与 `.btn.small.icon-only` 统一 **`28px` 高 / `7px` 圆角**（`.btn.small.icon-only` 固定 `28×28px`）。 |
| **日志工具栏** | `.log-filters`（`32px`，内按钮 `26px`）、`.log-search`（`32px`）与 `.log-toolbar .btn.small`（`32px`）全条严格等高。 |
| **弹窗表单脊线** | 弹窗内选项统一放进 `.options`（`grid-template-columns: max-content minmax(0, 1fr)`）；普通行用 `<label>`，非 `<label>` 行（如快捷键录制）用 `.option-row` 共享 `subgrid`；带输入框或按钮组的行用 `.option-inline-group`，与 `.deploy-modal .options .select-wrap` 统一右边界 **`max-width: 400px`**。 |
| **样式作用域隔离** | 后加载样式表（如 `styles-modals.css`）严禁写无作用域全局 `.hint` 覆盖基础间距；弹窗内说明必须限定为 `.modal > .hint`；禁止在 JS 模板里写内联 `style="margin-top:..."` 或内联 flex 宽度补丁。 |
| **侧栏防溢出与边距** | `.side .kv2 > .badge` 限制 `max-width: 68%` 单行省略并附 `title`（伪装显卡名与芯片走 `fitText` 自动缩字最低 `9px`）；`.panel > .ctitle + .kv2` 与 `.panel > .kv2:last-child` 去多余首尾边距；`<=1480px` 断点下 `.topbar`、`.announcement-bar`、`.pack-update-bar`、`.view` 统一 `16px`（`--space-4`）左右边距。 |

---

## 3. 即时物理反馈规范

核心原则：**指针按下瞬间立即反馈，释放时带克制的物理回弹，绝不等到 `click` 抬起才动。**

### 3.1 按压压缩 + 弹簧回弹矩阵（集中定义于 `motion.css`）

- **按下阶段（`:active`）**：统一 `80ms var(--motion-ease)`（`--motion-press`），零延迟跟手压缩。
- **释放阶段（回到静息态）**：统一 `380ms var(--motion-spring-snappy)`，平滑物理回弹。

| 控件类别 | 选择器 | `:active` 形变 |
|---|---|---|
| 各类主/次/危险按钮、导航项 | `.btn:not(:disabled)`, `.nav-item` | `scale(0.965)` |
| 图标钮、窗口控制、主题钮、横幅关闭钮 | `.icon-btn`, `.window-btn`, `.theme-toggle`, `.announcement-bar-*`, `.asset-banner-close`, `.anr-update-close` | `scale(0.92)`（`.theme-toggle:active .theme-icon` 附加 `rotate(-14deg) scale(0.92)`） |
| 分段按钮、筛选标签、批量还原标签、取消进度钮 | `.theme-choice`, `.log-filter-btn`, `.asset-channel-btn`, `.feedback-type`, `.br-cat-pill`, `.br-item-chip`, `.gp-cancel` | `scale(0.96)` |
| 下拉触发器与菜单选项 | `.select-trigger`, `.select-option` | `scale(0.985)` / `scale(0.982)` |
| 可点击卡片与海报瓦片 | `.media-link`, `.announcement-timeline-card`, `.br-sys-card` / `.tile` | `scale(0.988)` / `scale(0.982)` |
| 来源外链 | `.source-link`, `.mode-source` | `scale(0.975)` + `opacity: 0.78` |
| 开关滑块 | `.switch:active span::after` | 滑块横向微拉伸 `21px → 24px`（Apple iOS/macOS 物理手感） |

### 3.2 退场、悬停与可打断性

1. **严禁对 UI 退场使用 `ease-in`**：`cubic-bezier(0.4, 0, 1, 1)` 开头迟滞；所有退场必须使用 `--motion-exit: cubic-bezier(0.23, 1, 0.32, 1)`（强 `ease-out`），时长 `125–150ms`（略快于入场），且沿入场对称路径退出。
2. **悬停抬升必须受指针能力约束**：非背景/边框类的位移或放大悬停（如 `.tile:hover`）必须包在 `@media (hover: hover) and (pointer: fine)` 中。
3. **可打断交互组件**：
   - **下拉菜单（`select.js`）**：按需懒建选项（`buildMenu`），`transform-origin` 锚定触发器方向（`top center` / `bottom center`），弹簧展开 + `140ms` 对称收起；收起中途再次点开必须立刻 `flushClosingMenu()` 接管，零闪烁。
   - **Toast（`core.js`）**：已显示时收到新消息不得隐藏重播，原地更新文案与语义色并触发一次轻量 WAAPI 弹簧轻推（`scale(0.972) → 1`）；关闭态带 `visibility: hidden; pointer-events: none`。
   - **全局进度胶囊（`core.js`）**：通过 `.open` / `.closing` 走对称弹簧进退场，嵌套或连续调用 `showProgress` / `hideProgress` 时自动取消退场定时器。
   - **弹窗（`modal.js`）**：统一经 `openModal()` 挂载并同步 `body.modal-open`；关闭后 `155ms` 移除 DOM（与 `motion.css` `150ms` 退场对齐），ESC 与背景点击均走同一路径并恢复焦点。

---

## 4. 跟手弹簧动效系统

### 4.1 原生 CSS `linear(...)` 解析弹簧曲线（`motion.css`）

Chromium / Electron 45 原生支持在 GPU 合成器上执行 `linear(...)` 曲线。所有曲线均由阻尼谐振子解析求解生成，**严禁手写拍脑袋的 `cubic-bezier` 冒充弹簧**：

| 令牌 | 物理参数 | 时长令牌 | 用途 |
|---|---|---|---|
| `--motion-spring-snappy` | `k=480, c=36, ζ=0.822`（微过冲 ~1.07%） | `--motion-spring-snappy-dur: 380ms` | 按钮释放回弹、开关滑块、下拉菜单展开、箭头旋转、DLSS5 海报悬停 |
| `--motion-spring-fluid` | `k=320, c=28, ζ=0.783`（柔和过冲 ~1.92%） | `--motion-spring-fluid-dur: 440ms` | 弹窗入场、Toast 入场、全局浮动进度胶囊入场 |
| `--motion-spring-smooth` | `k=380, c=39, ζ=1.000`（临界阻尼 0% 过冲） | `--motion-spring-smooth-dur: 420ms` | 需要绝对克制无过冲的平滑位移动效 |
| `--motion-ease` / `--motion-exit` | `cubic-bezier(0.23, 1, 0.32, 1)` | `80ms` / `140–190ms` | 按下压缩、颜色/边框过渡、所有对称退场 |

### 4.2 可打断速度继承弹簧胶囊（分段控件标准范式）

`dom-utils.js`（由 `core.js` 重导出）提供 `stepSpringAxis`、`moveSpringIndicator` 与 `syncSegmentedIndicator`（双子步阻尼谐振子求解器，`k=440, c=34`，适配 60–240Hz 高刷屏，连续点击中途转向时继承实时位置与速度，静止后自动 `cancelAnimationFrame`，零空闲 CPU）。

已接入的 4 处分段控件：顶栏导航（`.nav-indicator`）、关于页外观三档（`.appearance-choices`）、日志级别筛选（`.log-filters`）、资产管理 REFramework 通道切换（`.asset-channel-switch`）。

**未来新增任意分段切换控件时，必须严格套用以下范式：**

```html
<!-- 1. 容器内放置独立胶囊，按钮置于 z-index: 1 -->
<div class="my-segmented" role="group">
  <span class="seg-indicator" aria-hidden="true"></span>
  <button class="my-seg-btn active" type="button">选项 A</button>
  <button class="my-seg-btn" type="button">选项 B</button>
</div>
```

```css
/* 2. 容器 position: relative；激活按钮背景透明，由 .seg-indicator 充当实底 */
.my-segmented { position: relative; display: inline-flex; padding: 3px; border-radius: 9px; background: var(--surface-subtle); }
.my-seg-btn { position: relative; z-index: 1; background: transparent; }
.my-seg-btn.active { background: transparent; box-shadow: none; color: var(--ink); }
```

```js
// 3. 首帧挂载与窗口 resize 传 instant: true；点击切换不传 instant 以触发弹簧滑行
import { syncSegmentedIndicator } from './core.js';

requestAnimationFrame(() => syncSegmentedIndicator(groupEl, { instant: true }));
// 点击某按钮并切换 .active 后：
syncSegmentedIndicator(groupEl);
```

### 4.3 Never Ship（严禁交付反模式）

以下任意一条出现即视为未通过审查（其中大部分已由 `perf-contract.test.js` 和 `spring-motion.test.js` 机器强制拦截）：

| 禁止写法 | 正确做法 |
|---|---|
| `transition: all ...` 或省略属性名 | 显式列出精确属性（优先 `transform` / `opacity`） |
| 退场使用 `ease-in` / `cubic-bezier(0.4, 0, 1, 1)` | 使用 `var(--motion-exit)`（强 `ease-out`） |
| 入场使用 `scale(0)` | 从 `scale(0.95–0.96)` + `opacity: 0` 起步 |
| 动画 `width`/`height`/`top`/`left`/`margin`/`padding`（`.nav-indicator`/`.seg-indicator` 独立 `contain` 胶囊除外） | 仅动画 `transform` 与 `opacity` |
| 给白名单外元素加 `backdrop-filter`，或写 `body:has(` / `html:has(` | 仅限 5 个浮动白名单；弹窗背景走 `body.modal-open .app-shell` 静态 `<=2px` 模糊 |
| 在 `motion.css` 之外声明 `.overlay` / `.modal` 动画，或给 `.panel` / `.options label` 加错峰入场动画 | 弹窗动画唯一收口在 `motion.css`，保持列表与面板零入场卡顿 |
| 在 `app.js` / `framegen.js` 新增顶层静态 `import`，或新增第 11 个 `<link rel="stylesheet">` | 非首屏模块一律 `await import(...)`；样式并入既有 CSS |
| 单文件超过 500 行（软上限 400 行） | 按职责拆分 view / state / modal 模块 |
| 可点击控件缺少 `:active` 反馈或未区分 `:disabled` | 按 3.1 矩阵在 `motion.css` 统一接入按下压缩 + 弹簧回弹 |

---

## 5. 主题、无障碍与软件渲染降级

- **三态主题**：`theme` 取值 `system` / `light` / `dark`（默认 `system`），`boot-theme.js` 在首帧样式解析前写入 `data-theme` 防白屏闪烁；`theme.js` 切换时优先走原生 GPU `document.startViewTransition`（280ms 丝滑交叉淡化），软件渲染或不支持环境自动回退 `.theme-switching` 颜色过渡；顶栏主题钮切换时同步驱动关于页外观分段弹簧胶囊联动。
- **减弱动态效果**：`@media (prefers-reduced-motion: reduce)` 下 CSS 动画/过渡压缩为瞬时落位，JS 弹簧求解器（`moveSpringIndicator`）与下拉/进度条退场自动走零位移即时模式。
- **降低透明度与软件渲染**：`html[data-sw-render="1"]` 与 `@media (prefers-reduced-transparency: reduce)` 下自动禁用所有浮动层 `backdrop-filter` 并切换为实色 `--card`，保证低配/无 GPU 加速环境同样清晰流畅。

---

## 6. UI 变更交付自检清单（AI 与人类协作者通用）

每次涉及前端 UI/样式/交互的任务，提交前必须逐项确认：

- [ ] **视觉层级**：侧栏退居辅助层，主内容卡片与主操作按钮焦点明确，无双层重阴影面板嵌套，浅色与暗色双主题对比度均清晰可读。
- [ ] **像素对齐**：全页 `h1` 保持 `23px`；同行按钮/输入框/图标钮高度与圆角一致（顶栏/日志 `32px`、卡片 `28px`）；弹窗选项全部落在 `.options` 网格脊线（`400px` 右边线）内；无裸 `.hint` 污染或内联 `style="margin-top:..."`。
- [ ] **物理反馈**：新增或修改的每个可点击控件均已覆盖 `80ms` 按下微压缩 + `--motion-spring-snappy` 释放回弹，无 `ease-in` 退场，快速连点可打断不卡死。
- [ ] **跟手弹簧**：所有分段切换均使用 `moveSpringIndicator` / `syncSegmentedIndicator`，其余动效仅引用 `motion.css` 令牌。
- [ ] **契约与实测门禁**：
  - `cd ui-electron; npm test`（含 `perf-contract.test.js` 与 `spring-motion.test.js`）全绿；
  - `powershell -ExecutionPolicy Bypass -File build\verify-rust-electron.ps1 -SkipPackage` 全绿（含 500 行硬上限）；
  - 涉及布局/动效/首屏路径改动时，同步便携版后运行 `powershell -ExecutionPolicy Bypass -File build\check-perf-budget.ps1` 验证冷启动、长任务、切页同步耗时与零渲染异常。
