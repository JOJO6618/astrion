// 与 _tokens.scss 的 --desktop-content-radius 同步。原生 View 使用 DIP。
const CONTENT_RADIUS = 16;
const groupedPages = new Set(['settings', 'schedules', 'git']);

/** 主窗口独有的底板。只绘制背景，不创建 WebContents，也不参加标签淘汰和拖出。 */
export class MainContentSurface {
  constructor(view, base, group) {
    this.view = view;
    this.grouped = false;
    this.setColors(base, group);
  }

  setColors(base, group) {
    this.base = base;
    this.group = group || base;
    this.paint();
  }

  select(pageType) {
    this.grouped = groupedPages.has(pageType);
    this.paint();
  }

  paint() {
    const color = this.grouped ? this.group : this.base;
    if (color === this.color) return;
    this.view.setBackgroundColor(color);
    this.color = color;
  }

  layout(bounds, zoom) {
    const radius = Math.round(CONTENT_RADIUS * zoom);
    if (radius !== this.radius) {
      this.view.setBorderRadius(radius);
      this.radius = radius;
    }
    // Electron 只支持四角同一半径。仅底板向窗口右边界外延伸，页面尺寸不变。
    this.view.setBounds({ ...bounds, width: bounds.width + radius });
  }
}
