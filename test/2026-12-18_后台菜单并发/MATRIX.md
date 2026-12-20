# 70 种应用与操作组合

键盘偏离按毫秒列出本组最小至最大观测值。0 表示未采到，横线表示本列没有可用样本。保留报错后真实展开及点击前自行关闭的结果。

仅展示官方发行版与第五版主补丁。并发栏合计这两版中前后空白对照完整、左键确实发出的记录。其余版本和排除原因见 [报告](README.md) 与 [记录索引](series.json)。末列列出对应 [数据](results.jsonl) 行号，含早期版本和探索样本。

`.ax` 按元素操作，`.point` 点击截图位置，`.arrow` 点击控件右缘，`.show` 请求展开菜单，`.right` 右键，`.value` 直接设值，`.invoke` 直接执行菜单路径。元素控件的类型由系统报告。

## AppKit 与 SwiftUI

| 入口 | AX 角色 | 官方 · ms | 第五版 · ms | 有效前台点击 | 数据行 |
|---|---|---|---|---|---|
| `bar.ax` | AXMenuBarItem | 菜单×2、未确认×1 · 0.00–82.12 | 菜单×2 · 1.56–3.21 | 收到，菜单关闭×2 | 1, 3, 5, 7, 108 |
| `bar.invoke` | AXMenuBarItem | 回读成功×4 · 0.00 | 回读成功×3 · 0.00 | 收到，无展开证据×3 | 2, 4, 6, 8, 107, 131, 137, 143, 154 |
| `color.ax` | AXButton | 面板×2 · 0.00 | — | 收到，面板保留×1 | 106, 153 |
| `combo.arrow` | AXComboBox | 面板×1 · 0.00 | — | — | 118 |
| `combo.show` | AXComboBox | 拒绝×1 · 0.00 | — | — | 102 |
| `combo.value` | AXComboBox | 回读成功×1、未确认×1 · 0.00 | — | — | 94, 117 |
| `comboButton.ax` | AXButton | 面板×4 · 0.00 | — | 收到，面板保留×1 | 101, 119, 150, 160, 166 |
| `editor.right` | AXTextArea | 拒绝×1 · 0.00 | 拒绝×2 · 0.00 | — | 26, 27, 28, 29, 30, 31, 80, 85, 121, 179, 220, 223, 227 |
| `nested.ax` | AXButton | 菜单×2 · 67.73–80.46 | 菜单×2 · 2.47–5.34 | 收到，菜单关闭×2 | 100, 130, 136, 142, 149, 159, 165, 172 |
| `nested.point` | AXButton | 菜单×1 · 2716.89 | 菜单×2 · 2.73–4.55 | 收到，菜单关闭×1 | 125, 175, 182 |
| `plain.ax` | AXButton | 回读成功×1 · 0.00 | 回读成功×1 · 0.00 | — | 95, 126, 132, 138, 155 |
| `plain.point` | AXButton | 回读成功×1 · 0.00 | 回读成功×1 · 0.00 | — | 122, 176 |
| `popover.ax` | AXButton | 面板×3 · 0.00 | — | 收到，面板保留×1 | 104, 151, 161, 167 |
| `popup.ax` | AXPopUpButton | 拒绝×1 · 0.00 | 拒绝×2 · 0.00 | — | 32, 81, 83, 96, 144, 177, 218, 221, 224, 225 |
| `popup.down` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 88, 111 |
| `popup.point` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 90, 109 |
| `popup.return` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 89, 113 |
| `popup.space` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 86, 110 |
| `popup.up` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 87, 112 |
| `popup.value` | AXPopUpButton | 回读成功×1 · 0.00 | — | — | 91, 114 |
| `pull.ax` | AXMenuButton | 菜单×2 · 62.18–87.78 | 菜单×2 · 2.92–3.37 | 收到，菜单关闭×2 | 98, 127, 133, 139, 146, 156, 162, 169 |
| `pull.point` | AXMenuButton | 菜单×1 · 216.23 | 菜单×2 · 3.92–4.60 | 收到，菜单关闭×1 | 123, 173, 180 |
| `segment.ax` | AXMenuButton | 菜单×3 · 73.62–87.19 | 菜单×2 · 3.34–4.83 | 收到，菜单关闭×2 | 103, 120, 128, 134, 140, 147, 157, 163, 170 |
| `sheet.ax` | AXButton | 面板×3 · 0.00 | — | 收到，面板保留×1 | 105, 152, 168 |
| `swift.ax` | AXPopUpButton | 拒绝×1 · 0.00 | 拒绝×2 · 0.00 | — | 33, 82, 84, 97, 145, 178, 219, 222, 226 |
| `swift.point` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 92, 115 |
| `swift.value` | AXPopUpButton | 拒绝×2 · 0.00 | — | — | 93, 116 |
| `toolbar.ax` | AXButton | 菜单×2 · 51.86–79.33 | 菜单×2 · 3.30–6.73 | 收到，菜单关闭×2 | 99, 129, 135, 141, 148, 158, 164, 171 |
| `toolbar.point` | AXButton | 菜单×1 · 2192.36 | 菜单×2 · 2.40–3.26 | 收到，菜单关闭×1 | 124, 174, 181 |

## Word

| 入口 | AX 角色 | 官方 · ms | 第五版 · ms | 有效前台点击 | 数据行 |
|---|---|---|---|---|---|
| `border.show` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 196 |
| `bullets.show` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 191 |
| `case.ax` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 202, 240 |
| `font.arrow` | AXComboBox | 菜单短现×3 · 106.83–160.13 | 菜单×5 · 2.27–150.10 | 收到，菜单关闭×1、收到，点击前已关×1 | 183, 184, 186, 187, 188, 189, 198, 210, 214, 228, 232 |
| `font.show` | AXComboBox | 拒绝×1 · 0.00 | — | — | 208 |
| `fontColor.arrow` | AXMenuButton | 仅探索 | — | — | 200 |
| `fontColor.show` | AXMenuButton | 面板×2 · 0.00 | — | 收到，面板保留×1 | 203, 237 |
| `format.ax` | AXMenuBarItem | 菜单×4 · 78.68–123.74 | 菜单×2 · 2.52–2.79 | 收到，菜单关闭×1 | 185, 190, 207, 213, 217, 231, 235, 236 |
| `highlight.arrow` | AXMenuButton | 仅探索 | — | — | 201 |
| `highlight.show` | AXMenuButton | 面板×2 · 0.00 | — | 收到，面板保留×1 | 204, 238 |
| `layout.show` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 197 |
| `levels.show` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 193 |
| `numbering.show` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 192 |
| `quick.ax` | AXMenuButton | 菜单×2 · 83.06–112.91 | 菜单×1 · 3.41 | 收到，菜单关闭×2 | 206, 212, 216, 230, 234 |
| `shading.show` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 195 |
| `size.arrow` | AXComboBox | 菜单短现×1 · 66.40 | 菜单×1 · 1.70 | 收到，菜单关闭×1、收到，点击前已关×1 | 199, 211, 215, 229, 233 |
| `size.show` | AXComboBox | 拒绝×1 · 0.00 | — | — | 209 |
| `spacing.show` | AXMenuButton | 面板×1 · 0.00 | — | 收到，面板保留×1 | 194 |
| `underline.show` | AXMenuButton | 面板×2 · 0.00 | — | 收到，面板保留×1 | 205, 239 |

## Chrome

| 入口 | AX 角色 | 官方 · ms | 第五版 · ms | 有效前台点击 | 数据行 |
|---|---|---|---|---|---|
| `color.point` | AXColorWell | 仅探索 | — | — | 13 |
| `context.right` | AXButton | 自绘×1 · 0.00 | 自绘×1 · 0.00 | 收到，自绘保留×1 | 18, 24, 37, 48 |
| `custom.ax` | AXButton | 自绘×2 · 0.00 | — | 收到，自绘保留×1 | 17, 23, 40 |
| `date.arrow` | AXDateField | 仅探索 | — | — | 12 |
| `date.ax` | AXDateField | 未确认×1 · 0.00 | 未确认×1 · 0.00 | 收到，无展开证据×2 | 9, 41 |
| `date.show` | AXDateField | 菜单×1 · 91.80 | 菜单×2 · 2.25–3.55 | 收到，菜单关闭×3 | 11, 43, 44 |
| `date.space` | AXDateField | 未确认×1 · 0.00 | 未确认×1 · 0.00 | 收到，无展开证据×2 | 10, 42 |
| `default.right` | AXButton | 菜单×2 · 104.64–121.22 | 菜单×2 · 3.91–4.33 | 收到，菜单关闭×3 | 19, 25, 35, 36, 39, 46, 47 |
| `select.arrow` | AXPopUpButton | 菜单短现×2 · 45.67–76.18 | 菜单×1 · 2.69 | 收到，点击前已关×1、收到，菜单关闭×1 | 15, 21, 34, 38, 45 |
| `select.ax` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 14, 20 |
| `select.value` | AXPopUpButton | 回读成功×1 · 0.00 | — | — | 16, 22 |

## Electron

| 入口 | AX 角色 | 官方 · ms | 第五版 · ms | 有效前台点击 | 数据行 |
|---|---|---|---|---|---|
| `color.point` | AXColorWell | 面板×1 · 0.00 | — | — | 53 |
| `context.right` | AXButton | 自绘×2 · 0.00 | — | 收到，自绘保留×1 | 58, 64, 70, 76 |
| `custom.ax` | AXButton | 自绘×1 · 0.00 | 自绘×1 · 0.00 | 收到，自绘保留×1 | 57, 63, 69, 73, 79 |
| `date.arrow` | AXDateField | 未确认×1 · 0.00 | — | 收到，无展开证据×1 | 52 |
| `date.ax` | AXDateField | 未确认×1 · 0.00 | — | 收到，无展开证据×1 | 49 |
| `date.show` | AXDateField | 未确认×1 · 0.00 | — | 收到，无展开证据×1 | 51 |
| `date.space` | AXDateField | 拒绝×1 · 0.00 | — | — | 50 |
| `default.right` | AXButton | 未确认×2 · 0.00 | 未确认×1 · 0.00 | 收到，无展开证据×2 | 59, 65, 71, 75, 78 |
| `select.arrow` | AXPopUpButton | 菜单短现×2 · 69.83–80.08 | 菜单×1 · 6.18 | 收到，点击前已关×1、收到，菜单关闭×1 | 55, 61, 67, 72, 74, 77 |
| `select.ax` | AXPopUpButton | 拒绝×1 · 0.00 | — | — | 54, 60, 66 |
| `select.value` | AXPopUpButton | 回读成功×1 · 0.00 | — | — | 56, 62, 68 |
