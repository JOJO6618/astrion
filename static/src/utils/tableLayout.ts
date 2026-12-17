/**
 * Markdown 表格布局模式判定（换行 / 横向滚动）。
 *
 * 测量表格内容的自然宽度（所有单元格单行不折行时的宽度），与滚动容器可用宽度比较：
 * - 自然宽度 ≤ 可用宽度 × 阈值 → 换行模式（默认，单元格折行、表格占满内容区）
 * - 自然宽度 > 可用宽度 × 阈值 → 容器打 data-md-table-mode="scroll"，退化为整表横向滚动
 *
 * 样式侧见 styles/components/chat/_chat-area.scss 的表格段。
 */

/** 自然宽度超出可用宽度的该倍数以内时，仍用换行模式吸收（避免略宽一点的表被迫滚动） */
const SCROLL_RATIO_THRESHOLD = 1.35;

const MODE_ATTR = 'data-md-table-mode';

const TABLE_SCROLLER_SELECTOR = '.md-table-scroll, [data-md-table-scroll="1"]';

function measureNaturalWidth(table: HTMLTableElement): number {
  // 同一帧内临时切到「自然宽度 + 全部不折行」布局测量，读完立即恢复——
  // 浏览器不会在两次样式变更之间绘制，无闪烁
  const prevWidth = table.style.width;
  table.style.width = 'max-content';
  const cells = table.querySelectorAll('th, td');
  const savedWhiteSpace: string[] = [];
  cells.forEach((cell, i) => {
    const el = cell as HTMLElement;
    savedWhiteSpace[i] = el.style.whiteSpace;
    el.style.whiteSpace = 'nowrap';
  });
  const width = table.offsetWidth;
  table.style.width = prevWidth;
  cells.forEach((cell, i) => {
    (cell as HTMLElement).style.whiteSpace = savedWhiteSpace[i];
  });
  return width;
}

function availableWidth(scroller: HTMLElement): number {
  const style = getComputedStyle(scroller);
  return (
    scroller.clientWidth -
    parseFloat(style.paddingLeft || '0') -
    parseFloat(style.paddingRight || '0')
  );
}

function classifyOne(scroller: HTMLElement): void {
  const table = scroller.querySelector('table');
  if (!table) return;
  const avail = availableWidth(scroller);
  // 容器不可见（折叠块/未激活标签页内）时宽度为 0，跳过，等可见后由 ResizeObserver 补判
  if (avail <= 0) return;
  const natural = measureNaturalWidth(table);
  const mode = natural <= avail * SCROLL_RATIO_THRESHOLD ? 'wrap' : 'scroll';
  if (scroller.getAttribute(MODE_ATTR) !== mode) {
    scroller.setAttribute(MODE_ATTR, mode);
  }
}

/** 扫描 root 下所有 markdown 表格滚动容器，按当前可用宽度重新判定布局模式（幂等） */
export function classifyMarkdownTables(root: ParentNode): void {
  root.querySelectorAll<HTMLElement>(TABLE_SCROLLER_SELECTOR).forEach(classifyOne);
}

/** Keep observers attached to completed tables. A new tail must not force
 * the existing cells back into measurement mode or reset horizontal scroll. */
export function createTableObserver() {
  const observed = new Map<HTMLElement, { width: number; table: Element | null }>();
  let observer: ResizeObserver | undefined;
  function sync(root: ParentNode) {
    const current = new Set(root.querySelectorAll<HTMLElement>(TABLE_SCROLLER_SELECTOR));
    for (const el of observed.keys()) {
      if (current.has(el)) continue;
      observer?.unobserve(el);
      observed.delete(el);
    }
    if (current.size && !observer && typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver((entries) => {
        for (const entry of entries) {
          const el = entry.target as HTMLElement;
          const last = observed.get(el);
          if (!last || Math.abs(el.clientWidth - last.width) <= 1) continue;
          last.width = el.clientWidth;
          classifyOne(el);
        }
      });
    }
    for (const el of current) {
      const table = el.querySelector('table');
      if (observed.get(el)?.table === table) continue;
      observed.set(el, { width: el.clientWidth, table });
      classifyOne(el);
      observer?.observe(el);
    }
  }
  return {
    sync,
    dispose() {
      observer?.disconnect();
      observed.clear();
    }
  };
}
